#![warn(missing_docs)]

use super::{InvertGraphGuard, OpticGraph};
use crate::{
    analyzers::{
        RayTraceConfig, propagation_strategy::PropagationStrategy, raytrace::AnalysisRayTrace,
    },
    core_optics::{NodeAttrExt, OpticNodeExt, OpticRef, PortType, node_attr::NodePositioning},
    error::{OpmResult, OpossumError},
    joule,
    light::{LightRays, Ray, Rays},
    millimeter,
    nodes::{NodeGroup, PositioningStop, SourcePort},
    radian,
    utils::geom_transformation::Isometry,
};
use log::{info, warn};
use nalgebra::{Point3, Vector3};
use num_traits::Zero;
use petgraph::{
    Direction,
    algo::is_cyclic_directed,
    graph::{EdgeIndex, NodeIndex},
    visit::EdgeRef,
};
use std::collections::{BTreeSet, HashMap};
use uom::si::f64::Length;

/// Mutable run state carried through a positioning walk of an [`OpticGraph`].
struct PositioningState<'a> {
    incoming_data: &'a LightRays,
    edge_data: HashMap<EdgeIndex, Rays>,
    config: &'a RayTraceConfig,
    light_result: LightRays,
    ray_ends: Option<&'a mut Vec<Rays>>,
    stops: &'a mut Vec<PositioningStop>,
}

impl OpticGraph {
    /// Performs ray tracing analysis through the optical graph.
    ///
    /// # Arguments
    ///
    /// * `incoming_data` - the light entering the graph through its external input ports.
    /// * `config` - the ray tracing configuration.
    /// * `ray_ends` - if given, collects the ray bundles leaving through output ports that are
    ///   neither connected nor mapped outward.
    ///
    /// # Errors
    ///
    /// This function returns an error if underlying functions fail.
    pub fn analyze_raytrace(
        &mut self,
        incoming_data: &LightRays,
        config: &RayTraceConfig,
        mut ray_ends: Option<&mut Vec<Rays>>,
    ) -> OpmResult<LightRays> {
        let is_inverted = self.is_inverted();
        let mut guard = InvertGraphGuard::new(self, is_inverted);

        if !guard.is_single_tree() {
            warn!("group contains unconnected sub-trees. Analysis might not be complete.");
        }

        let sorted = guard.topologically_sorted()?;
        let mut edge_data = HashMap::<EdgeIndex, Rays>::new();
        let mut light_result = incoming_data.clone();

        for idx in sorted {
            let node_id = guard.g[idx].uuid();
            let node_info = format!("{}", guard.g[idx]);

            if guard.is_stale_node(node_id)? {
                warn!("graph contains stale (completely unconnected) node {node_info}. Skipping.");
            } else {
                let incoming_edges = guard.take_incoming(node_id, incoming_data, &mut edge_data)?;

                // Evaluate node or reference proxy using shared helper
                let outgoing_edges = guard.evaluate_node_or_reference(idx, |node| {
                    AnalysisRayTrace::analyze(&mut **node, incoming_edges, config)
                })?;

                for (port, data) in outgoing_edges {
                    let leftover = guard.set_outgoing_edge_data(
                        idx,
                        &port,
                        data,
                        &mut edge_data,
                        &mut light_result,
                    );
                    // Only an actual output port can be an end: a nested group returns its
                    // incoming data along with its outputs, so input-port keys show up here too.
                    if let Some(ray_ends) = ray_ends.as_deref_mut()
                        && let Some(rays) = leftover
                        && guard.g[idx]
                            .ports()
                            .names(&PortType::Output)
                            .contains(&port)
                    {
                        ray_ends.push(rays);
                    }
                }
            }
        }

        Ok(light_result)
    }

    /// Positions nodes in the graph based on optical ray propagation. A model states distances, not
    /// positions: this is where its nodes get theirs (see [`NodeGroup::reposition`]).
    ///
    /// The nodes are visited in the order `PlacingOrder` describes. A node no axis reaches is
    /// placed in front of what it feeds; if nothing it feeds is placed yet, it is deferred. Once
    /// every other node was visited, the deferred nodes are placed back to front (see
    /// [`place_nodes_back_to_front`](OpticGraph::place_nodes_back_to_front)).
    ///
    /// Where handling a node fails, the run notes a stop (see [`stop_at`](OpticGraph::stop_at)):
    /// it ends the run if it leaves nodes unplaced, else only the optical axis through that node.
    ///
    /// # Arguments
    ///
    /// * `incoming_data` - the optical axis entering the graph through its external input ports.
    /// * `config` - the ray tracing configuration of the positioning run.
    /// * `ray_ends` - if given, collects the ray bundles leaving through output ports that are
    ///   neither connected nor mapped outward.
    /// * `stops` - receives the stops the run notes.
    ///
    /// # Errors
    ///
    /// This function returns an error if the graph contains a cycle, or if handling a node fails
    /// and leaves nodes unplaced (e.g. the optical axis misses a component with something after
    /// it).
    pub fn calc_node_positions(
        &mut self,
        incoming_data: &LightRays,
        config: &RayTraceConfig,
        ray_ends: Option<&mut Vec<Rays>>,
        stops: &mut Vec<PositioningStop>,
    ) -> OpmResult<LightRays> {
        let mut order = PlacingOrder::new(self)?;
        let mut state = PositioningState {
            incoming_data,
            edge_data: HashMap::new(),
            config,
            light_result: LightRays::default(),
            ray_ends,
            stops,
        };
        for flow in self.g.edge_weights_mut() {
            flow.set_placed_by_distance(false);
        }

        while let Some(idx) = order.next_node() {
            if let Err(reason) = self.visit_node(idx, &mut order, &mut state) {
                self.stop_at(idx, reason, &mut state)?;
            }
        }

        let deferred_nodes = order.into_deferred_nodes();
        self.place_nodes_back_to_front(&deferred_nodes, &mut state)?;
        Ok(state.light_result)
    }

    /// Places the `deferred_nodes` back to front, each in front of what it feeds, and then traces
    /// their axes front to back (see [`trace_deferred_node`](OpticGraph::trace_deferred_node)):
    /// an axis meeting a node visited before ends there, checked against where that node sits.
    /// Where handling a node fails, the run notes a stop (see [`stop_at`](OpticGraph::stop_at)).
    ///
    /// Back to front, because a deferred node can only stand in front of what it feeds once that
    /// is placed, and what it feeds may be deferred as well.
    ///
    /// # Arguments
    ///
    /// * `deferred_nodes` - the deferred nodes, in the order they were deferred.
    /// * `state` - the run state of the positioning walk.
    ///
    /// # Errors
    ///
    /// Returns an error if handling a node fails and leaves nodes unplaced.
    fn place_nodes_back_to_front(
        &mut self,
        deferred_nodes: &[NodeIndex],
        state: &mut PositioningState<'_>,
    ) -> OpmResult<()> {
        for &idx in deferred_nodes.iter().rev() {
            let placed = self
                .placement_of(idx)
                .and_then(|placement| match placement {
                    Some(_) => Ok(()),
                    None => self
                        .place_in_front_of_successor(idx, state.config)
                        .map(|_| ()),
                });
            if let Err(reason) = placed {
                self.stop_at(idx, reason, state)?;
            }
        }
        for &idx in deferred_nodes {
            if let Err(reason) = self.trace_deferred_node(idx, deferred_nodes, state) {
                self.stop_at(idx, reason, state)?;
            }
        }
        Ok(())
    }

    /// Handles the node at `idx`, the next one `order` visits: places it on the optical axis and
    /// passes the axis on (see [`calculate_single_node_position`]). A node no axis reaches is
    /// placed in front of what it feeds instead, or deferred if nothing it feeds is placed yet.
    ///
    /// It returns its failure rather than noting it, so the run turns every failure into a stop
    /// at one place, [`stop_at`](OpticGraph::stop_at).
    ///
    /// # Arguments
    ///
    /// * `idx` - the node.
    /// * `order` - the order the run visits the nodes in, told what became of the node.
    /// * `state` - the run state of the positioning walk.
    ///
    /// # Errors
    ///
    /// Returns an error if the node cannot be placed or the axis cannot be passed on through it.
    fn visit_node(
        &mut self,
        idx: NodeIndex,
        order: &mut PlacingOrder,
        state: &mut PositioningState<'_>,
    ) -> OpmResult<()> {
        let node_id = self.g[idx].uuid();
        if self.placement_of(idx)?.is_none()
            && self
                .get_incoming(node_id, state.incoming_data, &state.edge_data)?
                .is_empty()
        {
            // What feeds it was deferred, so it is traced after that.
            if self.has_input_connections(node_id)? {
                order.defer_node(self, idx);
                return Ok(());
            }
            match self.place_in_front_of_successor(idx, state.config)? {
                InFront::Placed => {}
                InFront::NothingPlaced => {
                    order.defer_node(self, idx);
                    return Ok(());
                }
                InFront::Refused => {
                    order.release_successors(self, idx);
                    return Ok(());
                }
            }
        }
        calculate_single_node_position(self, idx, state)?;
        order.release_successors(self, idx);
        Ok(())
    }

    /// Traces the axis of the node at `idx`, which was deferred and has been placed in front of
    /// what it feeds since, and ends it where it meets the nodes visited before (see
    /// [`end_axes_where_they_arrive`](OpticGraph::end_axes_where_they_arrive)). A node that could
    /// not be placed there either is passed over with a warning.
    ///
    /// Like [`visit_node`](OpticGraph::visit_node), it returns its failure for
    /// [`stop_at`](OpticGraph::stop_at) to note.
    ///
    /// # Arguments
    ///
    /// * `idx` - the node.
    /// * `deferred_nodes` - the deferred nodes, whose axes are passed on rather than ended.
    /// * `state` - the run state of the positioning walk.
    ///
    /// # Errors
    ///
    /// Returns an error if the axis cannot be passed on through the node or ended where it
    /// arrives.
    fn trace_deferred_node(
        &mut self,
        idx: NodeIndex,
        deferred_nodes: &[NodeIndex],
        state: &mut PositioningState<'_>,
    ) -> OpmResult<()> {
        if self.placement_of(idx)?.is_none() {
            warn!(
                "{} cannot be placed: no optical axis reaches it, and it stands in front of nothing it feeds. Skipping.",
                self.g[idx]
            );
            return Ok(());
        }
        calculate_single_node_position(self, idx, state)?;
        self.end_axes_where_they_arrive(idx, deferred_nodes, state)
    }

    /// Notes a stop at the node at `idx`, whose handling failed for `reason`, and ends the optical
    /// axis arriving at the node where it sits. It is the one place a failure becomes a stop, which
    /// the editor marks and the 3D view draws the axis up to.
    ///
    /// A failure that leaves nothing unplaced does not end the run: the node has nothing after it
    /// and, if it is a group, every node in it is placed. The run then goes on without the axis
    /// through the node, which is only drawn up to it.
    ///
    /// # Arguments
    ///
    /// * `idx` - the node.
    /// * `reason` - why handling it failed.
    /// * `state` - the run state of the positioning walk.
    ///
    /// # Errors
    ///
    /// Returns `reason` if the failure leaves nodes unplaced, or an error if the axis arriving at
    /// the node cannot be ended there.
    fn stop_at(
        &self,
        idx: NodeIndex,
        reason: OpossumError,
        state: &mut PositioningState<'_>,
    ) -> OpmResult<()> {
        let node_id = self.g[idx].uuid();
        state
            .stops
            .push(PositioningStop::new(node_id, reason.clone()));
        if let Some(ray_ends) = state.ray_ends.as_deref_mut() {
            let arriving = self.get_incoming(node_id, state.incoming_data, &state.edge_data)?;
            for port in self.g[idx].ports().names(&PortType::Input) {
                if let Some(light) = arriving.get(&port) {
                    ray_ends.push(self.axis_arriving_at(node_id, &port, light)?);
                }
            }
        }
        let leaves_a_node_inside_unplaced = self.g[idx]
            .as_any()
            .downcast_ref::<NodeGroup>()
            .is_some_and(|group| !group.every_node_placed());
        if self.has_output_connections(node_id)? || leaves_a_node_inside_unplaced {
            return Err(reason);
        }
        warn!(
            "The optical axis ends at {}: {reason}. Nothing after it is left unplaced.",
            self.g[idx]
        );
        Ok(())
    }

    /// Ends the axes the node at `idx`, traced after the nodes it feeds were visited, sent to those
    /// nodes: each one is checked against where the node it meets sits (see
    /// [`set_node_isometry`](OpticGraph::set_node_isometry)) and becomes a ray end there.
    ///
    /// # Arguments
    ///
    /// * `idx` - the node traced after the nodes it feeds.
    /// * `still_traced` - the nodes traced the same way, whose axes are passed on rather than
    ///   ended.
    /// * `state` - the run state of the positioning walk.
    ///
    /// # Errors
    ///
    /// Returns an error if an axis cannot be carried to where it arrives.
    fn end_axes_where_they_arrive(
        &mut self,
        idx: NodeIndex,
        still_traced: &[NodeIndex],
        state: &mut PositioningState<'_>,
    ) -> OpmResult<()> {
        let edges: Vec<(EdgeIndex, NodeIndex)> = self
            .g
            .edges_directed(idx, Direction::Outgoing)
            .filter(|edge| !still_traced.contains(&edge.target()))
            .map(|edge| (edge.id(), edge.target()))
            .collect();
        for (edge, target) in edges {
            let Some(light) = state.edge_data.remove(&edge) else {
                continue;
            };
            let Some(flow) = self.g.edge_weight(edge) else {
                continue;
            };
            let port = flow.target_port().to_owned();
            let target_id = self.g[target].uuid();
            if self.placement_of(target)?.is_some() {
                self.set_node_isometry(
                    &LightRays::from([(port.clone(), light.clone())]),
                    target_id,
                )?;
            }
            if let Some(ray_ends) = state.ray_ends.as_deref_mut() {
                ray_ends.push(self.axis_arriving_at(target_id, &port, &light)?);
            }
        }
        Ok(())
    }

    /// Returns whether no axis can reach the node at `idx`, as it has no input connection, while
    /// it is not placed yet, neither absolutely nor by an earlier run.
    ///
    /// # Errors
    ///
    /// Returns an error if the node cannot be found in the graph.
    fn is_unreached_and_unplaced(&self, idx: NodeIndex) -> OpmResult<bool> {
        Ok(!self.has_input_connections(self.g[idx].uuid())?
            && self.g[idx].positioning().effective_position().is_none())
    }

    /// Returns the node a pass through the node at `idx` goes through: the node itself, or for a
    /// reference the node it refers to.
    ///
    /// # Errors
    ///
    /// Returns an error if the node a reference refers to cannot be found.
    fn passed_node_mut(&mut self, idx: NodeIndex) -> OpmResult<&mut OpticRef> {
        match self.g[idx].referenced_node_id() {
            Some(target) => self.reference_target_mut(target),
            None => Ok(&mut self.g[idx]),
        }
    }

    /// Returns where the node a pass through the node at `idx` goes through is placed (see
    /// [`passed_node_mut`](OpticGraph::passed_node_mut)), if it is.
    ///
    /// # Errors
    ///
    /// Returns an error if the node a reference refers to cannot be found.
    fn placement_of(&mut self, idx: NodeIndex) -> OpmResult<Option<Isometry>> {
        Ok(self
            .passed_node_mut(idx)?
            .positioning()
            .effective_position()
            .copied())
    }

    /// Places the node at `idx`, which no axis reaches, in front of the first of its successors
    /// that is placed, so that the axis it sends on through the connecting port arrives where the
    /// axis enters that successor, the connection's distance away. That is the face the connecting
    /// port names, also if the pass goes against the one that placed the successor: a forward
    /// reference to a lens an inverted reference placed is entered at its front face.
    ///
    /// A node light passes through is placed by its own response to the axis (see
    /// [`axis_response`](OpticGraph::axis_response)), alignment included: a mirror is turned so
    /// that its reflection meets the successor. A node nothing feeds, a source, stands with the
    /// face of its output port there, facing the successor; its alignment then moves it from
    /// there. A reference hands the placement to the node it refers to.
    ///
    /// A placed successor is passed over, with a warning, if it has no surface at the port to tell
    /// where the light enters it, as a group, or if no axis leaves the node at the connecting port.
    ///
    /// # Arguments
    ///
    /// * `idx` - the node to place.
    /// * `config` - the ray tracing configuration of the positioning run.
    ///
    /// # Returns
    ///
    /// Whether the node was placed, or why not.
    ///
    /// # Errors
    ///
    /// Returns an error if the target of a reference cannot be found, if the geometry of the node
    /// cannot be built, if its response to the axis cannot be found, or if its placement cannot be
    /// set.
    fn place_in_front_of_successor(
        &mut self,
        idx: NodeIndex,
        config: &RayTraceConfig,
    ) -> OpmResult<InFront> {
        let mut refused = false;
        let node_info = format!("{}", self.g[idx]);
        // A reference placing its target gives it its anchor; set before the probe clones it.
        let placing_pass = self.g[idx]
            .referenced_node_id()
            .map(|_| self.g[idx].passes_inverted());
        self.passed_node_mut(idx)?
            .node_attr_mut()
            .set_placing_pass_inverted(placing_pass);
        let geometry = self.passed_node_mut(idx)?.create_geometry()?;
        for port in self.g[idx].ports().names(&PortType::Output) {
            let Some((successor, entrance, distance)) = self
                .g
                .edges_directed(idx, Direction::Outgoing)
                .find(|edge| edge.weight().src_port() == port)
                .map(|edge| {
                    let flow = edge.weight();
                    (
                        edge.target(),
                        flow.target_port().to_owned(),
                        *flow.distance(),
                    )
                })
            else {
                continue;
            };
            let passed = self.passed_node_mut(successor)?;
            let Some(placed) = passed.positioning().effective_position().copied() else {
                continue;
            };
            if passed.face_of_port(&entrance).is_err() {
                warn!(
                    "{node_info} cannot be placed in front of {passed}: it has no surface at port '{entrance}' to tell where the light enters it"
                );
                refused = true;
                continue;
            }
            let exit = if self.g[idx].ports().names(&PortType::Input).is_empty() {
                self.passed_node_mut(idx)?
                    .face_of_port(&port)
                    .ok()
                    .and_then(|face| geometry.as_ref()?.face(face))
                    .map(|face| *face.frame())
            } else {
                self.axis_response(idx, &port, config)?
            };
            let Some(exit) = exit else {
                warn!(
                    "{node_info} cannot be placed in front of what it feeds: no optical axis leaves it at port '{port}'"
                );
                refused = true;
                continue;
            };
            let successor_id = self.g[successor].uuid();
            let in_front = placed
                .append(&self.axis_entrance_frame_of(successor_id, &entrance)?)
                .append(&Isometry::new_along_z(-distance)?)
                .append(&Isometry::new_from_transform(exit.get_inv_transform()));
            self.passed_node_mut(idx)?
                .set_positioning(NodePositioning::Automatic(Some(in_front)))?;
            self.mark_placed_by_distance(successor, &entrance);
            return Ok(InFront::Placed);
        }
        self.passed_node_mut(idx)?
            .node_attr_mut()
            .set_placing_pass_inverted(None);
        Ok(if refused {
            InFront::Refused
        } else {
            InFront::NothingPlaced
        })
    }

    /// Returns the frame in which the optical axis leaves the node at `idx` through its output
    /// port `port` when the node sits at the origin and the axis enters it through its first
    /// connected input: the node's own response to the axis, alignment included. A reference
    /// answers for the node it refers to, passed the way the reference is.
    ///
    /// # Arguments
    ///
    /// * `idx` - the node.
    /// * `port` - the output port the axis has to leave by.
    /// * `config` - the ray tracing configuration of the positioning run, for the ambient medium.
    ///   The axis has the wavelength of the source feeding the node (see
    ///   [`feeding_wavelength`](OpticGraph::feeding_wavelength)).
    ///
    /// # Returns
    ///
    /// The frame, or `None` if the node has no geometry or no connected input, or if no axis
    /// leaves it at `port`.
    ///
    /// # Errors
    ///
    /// Returns an error if the target of a reference cannot be found, if the node cannot be placed
    /// at the origin or turned the way the reference is, if the axis cannot be built, or if the
    /// node cannot pass it.
    fn axis_response(
        &mut self,
        idx: NodeIndex,
        port: &str,
        config: &RayTraceConfig,
    ) -> OpmResult<Option<Isometry>> {
        let Some(entrance) = self.g[idx]
            .ports()
            .names(&PortType::Input)
            .into_iter()
            .find(|input| {
                self.g
                    .edges_directed(idx, Direction::Incoming)
                    .any(|edge| edge.weight().target_port() == input)
            })
        else {
            return Ok(None);
        };
        let wavelength = self.feeding_wavelength(idx)?;
        let inverted = self.g[idx].passes_inverted();
        let mut probe = self.passed_node_mut(idx)?.clone();
        if probe.create_geometry()?.is_none() {
            return Ok(None);
        }
        if probe.passes_inverted() != inverted {
            probe.reverse_pass();
        }
        probe.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let frame = probe.axis_entrance_frame(&entrance)?;
        let mut axis = Ray::new_collimated(millimeter!(0.0, 0.0, 0.0), wavelength, joule!(1.0))?;
        axis.set_refractive_index(
            config
                .ambient_refractive_index()
                .get_refractive_index(wavelength)?,
        )?;
        let mut axis = axis.transformed_ray(&frame);
        axis.set_up_direction(frame.transform_vector_f64(&Vector3::y()));
        let left = AnalysisRayTrace::calc_node_positions(
            &mut *probe,
            LightRays::from([(entrance, Rays::from(axis))]),
            config,
        )?;
        let Some(rays) = left.get(port) else {
            return Ok(None);
        };
        rays.iter()
            .next()
            .filter(|ray| ray.valid())
            .map(Ray::to_isometry)
            .transpose()
    }

    /// Returns the wavelength of the optical axis the node at `idx` gets: the alignment wavelength
    /// of the source port at the start of the connections leading to it, followed back through
    /// the first connection into each node; the default alignment wavelength if they start at
    /// something else, as at an input of this group. A node no axis reaches is placed with an axis
    /// of this wavelength (see [`axis_response`](OpticGraph::axis_response)), so it stands where
    /// the light of its source would put it.
    ///
    /// # Errors
    ///
    /// Returns an error if that wavelength cannot be read.
    fn feeding_wavelength(&self, idx: NodeIndex) -> OpmResult<Length> {
        let mut start = idx;
        while let Some(edge) = self.g.edges_directed(start, Direction::Incoming).next() {
            start = edge.source();
        }
        self.g[start]
            .as_any()
            .downcast_ref::<SourcePort>()
            .map_or_else(
                SourcePort::default_alignment_wavelength,
                SourcePort::alignment_wavelength,
            )
    }

    /// Returns whether the node at `idx` is the same component as a node feeding it directly: a
    /// node and a reference to it, or two references to the same node.
    fn passes_its_predecessor_again(&self, idx: NodeIndex) -> bool {
        let passed = |idx: NodeIndex| {
            self.g[idx]
                .referenced_node_id()
                .unwrap_or_else(|| self.g[idx].uuid())
        };
        self.g
            .neighbors_directed(idx, Direction::Incoming)
            .any(|predecessor| passed(predecessor) == passed(idx))
    }

    /// Marks the connection into port `port` of the node at `idx` as one whose distance placed a
    /// node in this positioning run (see
    /// [`LightFlow::placed_by_distance`](crate::light::LightFlow::placed_by_distance)).
    pub(super) fn mark_placed_by_distance(&mut self, idx: NodeIndex, port: &str) {
        let edge = self
            .g
            .edges_directed(idx, Direction::Incoming)
            .find(|edge| edge.weight().target_port() == port)
            .map(|edge| edge.id());
        if let Some(flow) = edge.and_then(|edge| self.g.edge_weight_mut(edge)) {
            flow.set_placed_by_distance(true);
        }
    }
}

/// What became of placing a node in front of what it feeds (see
/// [`OpticGraph::place_in_front_of_successor`]).
enum InFront {
    /// The node stands in front of one of its successors.
    Placed,
    /// A successor is placed, but the node cannot stand in front of it; a warning said why.
    Refused,
    /// None of its successors is placed yet.
    NothingPlaced,
}

/// The order in which a positioning run visits the nodes of a graph, worked out as it goes.
///
/// It is a topological order that, of the nodes ready to be visited, takes ordinary nodes first,
/// then references, and last the nodes no axis reaches that are not placed yet. A component
/// reached directly and through a reference is thus placed by its own input, whatever order the
/// nodes were added in; a reference only places it when the light reaches the reference first on
/// the same path. A node no axis reaches comes last, so what it feeds is placed if anything
/// places it, and it can stand in front of it. A deferred node - nothing it feeds is placed yet,
/// a combiner waiting for its light, say - lets the nodes after it go on without it. Ties go by
/// node index.
struct PlacingOrder {
    /// The rank of every node, by its index.
    ranks: Vec<Rank>,
    /// How many of its predecessors every node, by its index, still waits for.
    waiting: Vec<usize>,
    /// The nodes ready to be visited, by rank and index.
    ready: BTreeSet<(Rank, NodeIndex)>,
    /// The deferred nodes, in the order they were deferred.
    deferred_nodes: Vec<NodeIndex>,
}

impl PlacingOrder {
    /// Starts the order of the nodes of `graph`, with the nodes no connection leads to ready.
    ///
    /// # Errors
    ///
    /// Returns an [`OpossumError::Analysis`] if the graph contains a cycle, or an error if a node
    /// cannot be found in it.
    fn new(graph: &OpticGraph) -> OpmResult<Self> {
        if is_cyclic_directed(&graph.g) {
            return Err(OpossumError::Analysis("topological sort failed".into()));
        }
        let ranks = graph
            .g
            .node_indices()
            .map(|idx| {
                Ok(if graph.is_unreached_and_unplaced(idx)? {
                    Rank::Unreached
                } else if graph.g[idx].referenced_node_id().is_some() {
                    Rank::Reference
                } else {
                    Rank::Ordinary
                })
            })
            .collect::<OpmResult<Vec<Rank>>>()?;
        let waiting: Vec<usize> = graph
            .g
            .node_indices()
            .map(|idx| graph.g.edges_directed(idx, Direction::Incoming).count())
            .collect();
        let ready = graph
            .g
            .node_indices()
            .filter(|idx| waiting.get(idx.index()) == Some(&0))
            .map(|idx| (ranks.get(idx.index()).copied().unwrap_or_default(), idx))
            .collect();
        Ok(Self {
            ranks,
            waiting,
            ready,
            deferred_nodes: Vec::new(),
        })
    }
    /// Returns the next node to visit, or `None` once no node is ready any more.
    fn next_node(&mut self) -> Option<NodeIndex> {
        self.ready.pop_first().map(|(_, idx)| idx)
    }
    /// Consumes the order and returns the nodes it deferred, in the order they were deferred: a
    /// topological order of them.
    fn into_deferred_nodes(self) -> Vec<NodeIndex> {
        self.deferred_nodes
    }
    /// Lets the nodes after the node at `idx` of `graph` stop waiting for it.
    fn release_successors(&mut self, graph: &OpticGraph, idx: NodeIndex) {
        for edge in graph.g.edges_directed(idx, Direction::Outgoing) {
            let next = edge.target();
            if let Some(count) = self.waiting.get_mut(next.index()) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    let rank = self.ranks.get(next.index()).copied().unwrap_or_default();
                    self.ready.insert((rank, next));
                }
            }
        }
    }
    /// Defers the node at `idx` of `graph`: the nodes after it go on without it.
    fn defer_node(&mut self, graph: &OpticGraph, idx: NodeIndex) {
        self.release_successors(graph, idx);
        self.deferred_nodes.push(idx);
    }
}

/// How early a positioning run visits a node that is ready (see `PlacingOrder`).
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// An ordinary node, visited first.
    #[default]
    Ordinary,
    /// A reference, visited after the ordinary nodes.
    Reference,
    /// A node no axis reaches that is not placed yet, visited last.
    Unreached,
}

fn position_node(
    graph: &mut OpticGraph,
    node_idx: NodeIndex,
    incoming_edges: &LightRays,
) -> OpmResult<()> {
    let node_attr = graph.g[node_idx].node_attr().clone();
    let node_id = node_attr.uuid();

    if let Some((align_id, distance)) = node_attr.get_align_like_node_at_distance() {
        let align_ref_iso = graph
            .node(*align_id)?
            .positioning()
            .effective_position()
            .copied();

        if let Some(align_ref_iso) = align_ref_iso {
            let align_iso = Isometry::new(
                Point3::new(Length::zero(), Length::zero(), *distance),
                radian!(0., 0., 0.),
            )?;
            let new_iso = align_ref_iso.append(&align_iso);

            graph.g[node_idx].set_positioning(NodePositioning::Automatic(Some(new_iso)))?;
        } else {
            warn!(
                "Cannot align node like NodeIdx:{}. Fall back to standard positioning method",
                node_idx.index()
            );
            graph.set_node_isometry(incoming_edges, *align_id)?;
        }
    } else {
        graph.set_node_isometry(incoming_edges, node_id)?;
    }
    Ok(())
}

/// Places the node at `node_idx` on the axis arriving at it, unless it is placed already. A
/// reference to a placed node takes that node's placement; a reference to an unplaced node places
/// that node by its own pass, which also gives it its anchor.
///
/// # Arguments
///
/// * `graph` - the graph holding the node.
/// * `node_idx` - the node to place.
/// * `incoming_edges` - the axis arriving at the node, by input port.
///
/// # Errors
///
/// Returns [`OpossumError::Unplaceable`] if an inverted reference reaches a group before the
/// group is placed, as a group cannot be placed backwards. Returns an error if the target of a
/// reference cannot be found or the node cannot be placed.
fn ensure_node_isometry(
    graph: &mut OpticGraph,
    node_idx: NodeIndex,
    incoming_edges: &LightRays,
) -> OpmResult<()> {
    let node_attr = graph.g[node_idx].node_attr().clone();
    let node_info = format!("{}", graph.g[node_idx]);

    match node_attr.positioning() {
        NodePositioning::Absolute(_) => {
            info!("Node {node_info} has an absolute position. Leaving untouched.");
            return Ok(());
        }
        NodePositioning::Automatic(Some(_)) => {
            info!("Node {node_info} has already been placed. Leaving untouched.");
            return Ok(());
        }
        NodePositioning::Automatic(None) => {}
    }

    if let Some(target_uuid) = graph.g[node_idx].referenced_node_id() {
        let target_iso = graph
            .reference_target_mut(target_uuid)?
            .positioning()
            .effective_position()
            .copied();

        if let Some(target_iso) = target_iso {
            info!("Target node for reference {node_info} is already placed. Adopting isometry.");
            graph.g[node_idx].set_positioning(NodePositioning::Automatic(Some(target_iso)))?;
            return Ok(());
        }

        let placing_pass = graph.g[node_idx].passes_inverted();
        let target = graph.reference_target_mut(target_uuid)?;
        if placing_pass && target.as_any().is::<NodeGroup>() {
            return Err(OpossumError::Unplaceable(format!(
                "inverted reference {node_info} reaches group '{}' before the group is placed; a group cannot be placed backwards, connect the group forward first",
                target.name()
            )));
        }
        // The reference places its target, so its pass gives the target its anchor; set first, as
        // the entrance frame placing the reference is measured from it.
        graph
            .reference_target_mut(target_uuid)?
            .node_attr_mut()
            .set_placing_pass_inverted(Some(placing_pass));
        position_node(graph, node_idx, incoming_edges)?;

        let calculated_iso = graph.g[node_idx]
            .positioning()
            .effective_position()
            .copied();

        let target_node = graph.reference_target_mut(target_uuid)?;
        if let Some(calculated_iso) = calculated_iso {
            info!(
                "Forward reference {node_info} positioned target node {}.",
                target_node.name()
            );
            target_node.set_positioning(NodePositioning::Automatic(Some(calculated_iso)))?;
        } else {
            target_node.node_attr_mut().set_placing_pass_inverted(None);
        }
        return Ok(());
    }

    position_node(graph, node_idx, incoming_edges)?;
    Ok(())
}

fn execute_node_calculation(
    graph: &mut OpticGraph,
    node_idx: NodeIndex,
    incoming_edges: LightRays,
    config: &RayTraceConfig,
) -> OpmResult<LightRays> {
    if graph.passes_its_predecessor_again(node_idx) {
        return Err(OpossumError::Analysis(format!(
            "{} is passed twice in a row, which only an energy analysis can follow: a ray needs \
             something between the passes to turn it back",
            graph.g[node_idx]
        )));
    }
    if graph.g[node_idx].referenced_node_id().is_some() {
        graph.evaluate_node_or_reference(node_idx, |node| {
            AnalysisRayTrace::analyze(&mut **node, incoming_edges, config)
        })
    } else {
        let node = &mut graph.g[node_idx];
        AnalysisRayTrace::calc_node_positions(&mut **node, incoming_edges, config)
    }
}

/// Places one node of the graph on the optical axis and passes the axis on to its successors.
///
/// A node with inputs that no axis reaches - one in a strand no source feeds - is passed over
/// with a warning: there is nothing to place it along, and nothing to pass on.
///
/// # Arguments
///
/// * `graph` - The optical graph to operate on.
/// * `node_idx` - Index of the node to place.
/// * `incoming_data` - The optical axis entering the graph through its external input ports.
/// * `config` - The ray tracing configuration of the positioning run.
/// * `light_result` - Collects what leaves the graph through its mapped output ports.
/// * `ray_ends` - Optional collector for unconnected, unmapped ray bundles.
///
/// # Errors
///
/// This function returns an error if the node cannot be placed, if its calculation fails, if no
/// axis leaves it at one of its output ports, or if its outgoing beams cannot be passed on.
fn calculate_single_node_position(
    graph: &mut OpticGraph,
    node_idx: NodeIndex,
    state: &mut PositioningState<'_>,
) -> OpmResult<()> {
    let node_id = graph.g[node_idx].uuid();
    let node_info = format!("{}", graph.g[node_idx]);
    let incoming_edges: LightRays =
        graph.get_incoming(node_id, state.incoming_data, &state.edge_data)?;

    ensure_node_isometry(graph, node_idx, &incoming_edges)?;

    if incoming_edges.is_empty() && !graph.g[node_idx].ports().names(&PortType::Input).is_empty() {
        warn!(
            "{node_info} got no valid optical axis data from previous node and can thus not being placed. Skipping."
        );
        return Ok(());
    }
    let outgoing_edges = execute_node_calculation(graph, node_idx, incoming_edges, state.config)
        .map_err(|e| {
            OpossumError::Analysis(format!(
                "calculation of optical axis for node {node_info} failed: {e}"
            ))
        })?;

    for (port, rays) in &outgoing_edges {
        // The first ray of a bundle carries the axis. Swallowed by the node or stopped beside it
        // (`RayTraceConfig::for_positioning`), it gives no direction to go on along.
        if rays.iter().next().is_none_or(|ray| !ray.valid()) {
            return Err(OpossumError::Analysis(format!(
                "no light leaves {node_info} at port '{port}' within its clear aperture: the \
                 optical axis ends there"
            )));
        }
    }
    for (port, data) in outgoing_edges {
        let leftover = graph.set_outgoing_edge_data(
            node_idx,
            &port,
            data,
            &mut state.edge_data,
            &mut state.light_result,
        );
        if let Some(ray_ends) = state.ray_ends.as_deref_mut()
            && let Some(rays) = leftover
        {
            ray_ends.push(rays);
        }
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use crate::{
        analyzers::{RayTraceConfig, raytrace::AnalysisRayTrace},
        apertures::{CircleShape, OpticShape},
        coatings::SplittingConfigBuilder,
        core_optics::{
            Alignable, OpticNode, OpticNodeExt, OpticRef, PortType, node_attr::NodePositioning,
        },
        degree,
        error::{OpmResult, OpossumError},
        geometry::body::default_optic_shape,
        joule,
        light::LightRays,
        material::Material,
        millimeter, nanometer,
        nodes::{
            BeamSplitter, Dummy, IdealFilter, Lens, NodeGroup, NodeReference, ParaxialSurface,
            ReflectiveGrating, SourcePort, SpotDiagram, ThinMirror, Wedge,
            round_collimated_ray_builder,
        },
        opm_document::{OpmDocument, PositioningRun},
        percent,
        utils::{geom_transformation::Isometry, test_helper::helper::assert_warned},
    };
    use approx::assert_relative_eq;
    use nalgebra::{MatrixXx3, Point3, Vector3};
    use num_traits::Zero;
    use uom::si::f64::Length;
    use uuid::Uuid;

    /// How far the lens behind which the screen is placed is shifted off the axis, in millimeter.
    const DECENTRE: f64 = 20.0;
    /// The focal length of the default N-BK7 lens in millimeter: a thick lens with
    /// R1 = -R2 = 500 mm and d = 10 mm, so 1/f = (n-1) (2/R - (n-1) d / (n R²)).
    fn default_lens_focal_length() -> OpmResult<f64> {
        let wavelength = SourcePort::default_alignment_wavelength()?;
        let n = Material::n_bk7().refractive_index(wavelength)?;
        let (radius, thickness) = (500.0, 10.0);
        Ok(1.0 / ((n - 1.0) * (2.0 / radius - (n - 1.0) * thickness / (n * radius * radius))))
    }
    /// A default lens shifted [`DECENTRE`] up, so the optical axis crosses it that far below its
    /// own axis, with the given optic shape.
    fn decentred_lens(optic_shape: OpticShape) -> OpmResult<Lens> {
        let mut lens = Lens::default().with_decenter(Point3::new(
            Length::zero(),
            millimeter!(DECENTRE),
            Length::zero(),
        ))?;
        lens.set_optic_shape(optic_shape)?;
        Ok(lens)
    }
    /// Put a source in front of the given row of nodes, 100 mm apart, and position the row.
    ///
    /// # Returns
    ///
    /// The positioned scenery.
    ///
    /// # Errors
    ///
    /// Returns an error if positioning fails.
    fn position_behind_a_source(mut scenery: NodeGroup, row: &[Uuid]) -> OpmResult<NodeGroup> {
        let source = scenery.add_node(SourcePort::default())?;
        let mut upstream = source;
        for &node in row {
            scenery.connect_nodes(upstream, "output_1", node, "input_1", millimeter!(100.0))?;
            upstream = node;
        }
        position_from_source(&mut scenery, source)?;
        Ok(scenery)
    }
    /// Position `scenery` along the optical axis of its source `source`.
    ///
    /// # Errors
    ///
    /// Returns an error if positioning fails.
    fn position_from_source(scenery: &mut NodeGroup, source: Uuid) -> OpmResult<()> {
        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            scenery,
            LightRays::default(),
            &config.for_positioning(),
        )?;
        Ok(())
    }
    /// Put a source 100 mm in front of port `entry` of the node `first` of `scenery` and a screen
    /// 100 mm behind its port `exit`, and position the scenery.
    ///
    /// # Returns
    ///
    /// The positioned scenery and where the screen was placed.
    ///
    /// # Errors
    ///
    /// Returns an error if positioning fails or does not place the screen.
    fn place_screen_behind_port(
        mut scenery: NodeGroup,
        first: Uuid,
        (entry, exit): (&str, &str),
    ) -> OpmResult<(NodeGroup, Isometry)> {
        let source = scenery.add_node(SourcePort::default())?;
        let screen = scenery.add_node(Dummy::default())?;
        scenery.connect_nodes(source, "output_1", first, entry, millimeter!(100.0))?;
        scenery.connect_nodes(first, exit, screen, "input_1", millimeter!(100.0))?;
        position_from_source(&mut scenery, source)?;
        let screen = placement(&scenery, screen)?;
        Ok((scenery, screen))
    }
    /// Put a source in front of and a screen behind the given row of nodes, 100 mm apart, and
    /// position the row.
    ///
    /// # Returns
    ///
    /// Where the screen was placed.
    ///
    /// # Errors
    ///
    /// Returns an error if positioning fails or does not place the screen.
    fn place_screen_behind(mut scenery: NodeGroup, row: &[Uuid]) -> OpmResult<Isometry> {
        let screen = scenery.add_node(Dummy::default())?;
        position_behind_a_source(scenery, &[row, &[screen]].concat())?
            .node(screen)?
            .effective_position()
            .copied()
            .ok_or_else(|| OpossumError::Other("the screen was not placed".into()))
    }
    /// Assert that the screen was placed along the optical axis as the decentred lens bends it:
    /// towards the lens's own axis, by h / f.
    fn assert_bent_by_the_decentred_lens(screen: &Isometry) -> OpmResult<()> {
        let direction = screen.transform_vector_f64(&Vector3::z());
        assert_relative_eq!(
            direction.y / direction.z,
            DECENTRE / default_lens_focal_length()?,
            max_relative = 0.01
        );
        Ok(())
    }
    /// The optical axis has to pass every component it is connected through: running outside one,
    /// it would be bent where there is no glass. Positioning stops there and names the component.
    #[test]
    fn positioning_stops_when_the_axis_misses_a_component() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let lens = scenery.add_node(decentred_lens(default_optic_shape())?)?;
        let error = place_screen_behind(scenery, &[lens])
            .expect_err("the axis runs outside the lens's optic shape of 12.5 mm");
        assert!(error.to_string().contains("optical axis"), "{error}");
        assert!(error.to_string().contains("lens"), "{error}");
        // With an optic shape of 50 mm the axis passes the lens and is bent by it.
        let mut scenery = NodeGroup::default();
        let large = CircleShape::new(millimeter!(50.0))?.into();
        let lens = scenery.add_node(decentred_lens(large)?)?;
        assert_bent_by_the_decentred_lens(&place_screen_behind(scenery, &[lens])?)?;
        Ok(())
    }
    /// With nothing after it, a component the optical axis misses leaves nothing unplaced: the run
    /// finishes and the component itself is placed.
    #[test]
    fn positioning_passes_a_missed_component_with_nothing_after_it() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let lens = scenery.add_node(decentred_lens(default_optic_shape())?)?;
        let scenery = position_behind_a_source(scenery, &[lens])?;
        assert!(scenery.node(lens)?.effective_position().is_some());
        Ok(())
    }
    /// The axis is placed by geometry alone: a filter blocking it entirely leaves it running on,
    /// and the lens behind still bends it.
    #[test]
    fn positioning_does_not_depend_on_energy() -> OpmResult<()> {
        let blocking = IdealFilter::new(
            "blocking filter",
            &SplittingConfigBuilder::FixedRatio(percent!(0.0)),
        )?;
        let mut scenery = NodeGroup::default();
        let filter = scenery.add_node(blocking)?;
        let large = CircleShape::new(millimeter!(50.0))?.into();
        let lens = scenery.add_node(decentred_lens(large)?)?;
        assert_bent_by_the_decentred_lens(&place_screen_behind(scenery, &[filter, lens])?)?;
        Ok(())
    }
    /// A detector does not bend the axis, so the axis running outside its optic shape does not
    /// stop positioning: it only warns that the detector's measurement may fail. A detector the
    /// axis passes within its optic shape gives no such warning.
    #[test]
    fn positioning_warns_when_the_axis_misses_a_detector() -> OpmResult<()> {
        for (decentre, warns) in [(DECENTRE, true), (0.0, false)] {
            let mut detector = SpotDiagram::default().with_decenter(Point3::new(
                Length::zero(),
                millimeter!(decentre),
                Length::zero(),
            ))?;
            detector.set_optic_shape(default_optic_shape())?;
            let mut scenery = NodeGroup::default();
            let detector = scenery.add_node(detector)?;
            testing_logger::setup();
            let screen = place_screen_behind(scenery, &[detector])?;
            let direction = screen.transform_vector_f64(&Vector3::z());
            assert_relative_eq!(direction.z, 1.0, epsilon = 1e-12);
            testing_logger::validate(|logs| {
                let warned = logs.iter().any(|log| {
                    log.level == log::Level::Warn
                        && log.body.contains("misses the optic shape of detector")
                });
                assert_eq!(warned, warns, "detector decentred by {decentre} mm");
            });
        }
        Ok(())
    }
    /// Add `row` to `group` as a chain, 100 mm apart, each node's first output feeding the next
    /// node's first input.
    ///
    /// # Returns
    ///
    /// The uuids of the first and the last node of the row.
    fn chain(group: &mut NodeGroup, row: &[OpticRef]) -> OpmResult<(Uuid, Uuid)> {
        let mut ids = Vec::new();
        for node in row {
            ids.push(group.add_node_ref(node.clone())?);
        }
        for pair in row.windows(2) {
            let output = pair[0].ports().names(&PortType::Output)[0].clone();
            let input = pair[1].ports().names(&PortType::Input)[0].clone();
            group.connect_nodes(
                pair[0].uuid(),
                &output,
                pair[1].uuid(),
                &input,
                millimeter!(100.0),
            )?;
        }
        Ok((ids[0], ids[ids.len() - 1]))
    }
    /// A group holding `row` as a chain, with the row's first input and last output mapped outward.
    fn grouped(row: &[OpticRef]) -> OpmResult<OpticRef> {
        let mut group = NodeGroup::new("group");
        let (first, last) = chain(&mut group, row)?;
        group.map_input_port(first, "input_1", "input_1")?;
        group.map_output_port(last, "output_1", "output_1")?;
        Ok(OpticRef::new(Box::new(group)))
    }
    /// Put a source 100 mm in front of `row`, position the model and return where each of the
    /// nodes `placed` was put, wherever it sits in the model.
    fn placements(row: &[OpticRef], placed: &[Uuid]) -> OpmResult<Vec<Isometry>> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let (first, _) = chain(&mut scenery, row)?;
        scenery.connect_nodes(source, "output_1", first, "input_1", millimeter!(100.0))?;
        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightRays::default(),
            &config.for_positioning(),
        )?;
        placed
            .iter()
            .map(|id| {
                scenery
                    .node_recursive(*id)?
                    .0
                    .effective_position()
                    .copied()
                    .ok_or_else(|| OpossumError::Other(format!("node {id} was not placed")))
            })
            .collect()
    }
    /// Assert that both rows of placements put every node at the same place, turned the same way.
    fn assert_same_placements(expected: &[Isometry], actual: &[Isometry]) {
        assert_eq!(expected.len(), actual.len());
        for (expected, actual) in expected.iter().zip(actual) {
            assert_relative_eq!(
                expected.get_transform().to_homogeneous(),
                actual.get_transform().to_homogeneous(),
                epsilon = 1e-9
            );
        }
    }
    /// The bridge of `workshop_09_phelix`: a mirror sending the axis up, one sending it aside, a
    /// lens, then a mirror whose tilt folds the axis in a plane given by the up direction the axis
    /// arrives with, and a screen.
    fn bridge() -> OpmResult<[OpticRef; 5]> {
        Ok([
            OpticRef::new(Box::new(
                ThinMirror::new("up").with_tilt(degree!(45.0, 0.0, 0.0))?,
            )),
            OpticRef::new(Box::new(
                ThinMirror::new("aside").with_tilt(degree!(0.0, 45.0, 0.0))?,
            )),
            OpticRef::new(Box::new(ParaxialSurface::new("lens", millimeter!(1000.0))?)),
            OpticRef::new(Box::new(
                ThinMirror::new("fold").with_tilt(degree!(0.0, 45.0, 0.0))?,
            )),
            OpticRef::new(Box::new(Dummy::new("screen"))),
        ])
    }
    /// A group only organizes a model: grouping components, whether the group ends behind the
    /// mirrors that turn the up direction or starts after them, places every component exactly as
    /// the flat model does.
    #[test]
    fn grouping_does_not_change_placement() -> OpmResult<()> {
        let [up, aside, lens, fold, screen] = bridge()?;
        let ids = [&up, &aside, &lens, &fold, &screen].map(OpticRef::uuid);
        let flat = placements(
            &[
                up.clone(),
                aside.clone(),
                lens.clone(),
                fold.clone(),
                screen.clone(),
            ],
            &ids,
        )?;
        let turning_mirrors_grouped = placements(
            &[
                grouped(&[up.clone(), aside.clone(), lens.clone()])?,
                fold.clone(),
                screen.clone(),
            ],
            &ids,
        )?;
        assert_same_placements(&flat, &turning_mirrors_grouped);
        let fold_grouped = placements(&[up, aside, lens, grouped(&[fold, screen])?], &ids)?;
        assert_same_placements(&flat, &fold_grouped);
        Ok(())
    }
    /// The transmitted arm of a beam splitter continues the incoming axis unchanged, whatever the
    /// reflected arm does: it is placed exactly as behind a plain window, even when the splitter
    /// reflects out of the plane the up direction lies in.
    #[test]
    fn the_transmitted_arm_of_a_splitter_is_placed_as_behind_a_window() -> OpmResult<()> {
        let fold = OpticRef::new(Box::new(
            ThinMirror::new("fold").with_tilt(degree!(0.0, 45.0, 0.0))?,
        ));
        let screen = OpticRef::new(Box::new(Dummy::new("screen")));
        let ids = [&fold, &screen].map(OpticRef::uuid);
        let splitter = BeamSplitter::default().with_tilt(degree!(45.0, 0.0, 0.0))?;
        let behind_splitter = placements(
            &[
                OpticRef::new(Box::new(splitter)),
                fold.clone(),
                screen.clone(),
            ],
            &ids,
        )?;
        let window = OpticRef::new(Box::new(Dummy::new("window")));
        let behind_window = placements(&[window, fold, screen], &ids)?;
        assert_same_placements(&behind_window, &behind_splitter);
        Ok(())
    }
    /// Feed a lens directly by `first` and, through a reference, by `second`, both 100 mm in front
    /// of it, and position the model.
    ///
    /// # Arguments
    ///
    /// * `first` - the source feeding the lens directly.
    /// * `second` - the source feeding the reference.
    /// * `reference_strand_first` - whether `second` and the reference are added to the model
    ///   before `first`.
    ///
    /// # Returns
    ///
    /// The positioned model, the uuid of the lens and the uuid of `second`.
    ///
    /// # Errors
    ///
    /// Returns an error if the model cannot be built or positioning fails.
    fn lens_fed_twice(
        first: SourcePort,
        second: SourcePort,
        reference_strand_first: bool,
    ) -> OpmResult<(NodeGroup, Uuid, Uuid)> {
        let mut scenery = NodeGroup::default();
        let lens = scenery.add_node(Dummy::new("lens"))?;
        let reference = NodeReference::from_node(&scenery.node(lens)?)?;
        let (first, second, reference) = if reference_strand_first {
            let second = scenery.add_node(second)?;
            let reference = scenery.add_node(reference)?;
            (scenery.add_node(first)?, second, reference)
        } else {
            let first = scenery.add_node(first)?;
            let second = scenery.add_node(second)?;
            (first, second, scenery.add_node(reference)?)
        };
        scenery.connect_nodes(first, "output_1", lens, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(second, "output_1", reference, "input_1", millimeter!(100.0))?;
        let mut config = RayTraceConfig::default();
        for source in [first, second] {
            config.map_source(
                source,
                round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
            );
        }
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightRays::default(),
            &config.for_positioning(),
        )?;
        Ok((scenery, lens, second))
    }
    /// Where the node `id` of `scenery` was placed.
    fn placement(scenery: &NodeGroup, id: Uuid) -> OpmResult<Isometry> {
        scenery
            .node(id)?
            .effective_position()
            .copied()
            .ok_or_else(|| OpossumError::Other(format!("node {id} was not placed")))
    }
    /// A source whose position is left to the positioning run.
    fn automatic_source(name: &str) -> OpmResult<SourcePort> {
        let mut source = SourcePort::new(name);
        source.set_positioning(NodePositioning::Automatic(None))?;
        Ok(source)
    }
    /// A component reached directly and through a reference is placed by its own input, whatever
    /// order the nodes were added in: a second source standing aside does not move it.
    #[test]
    fn a_component_is_placed_by_its_own_input_not_through_a_reference() -> OpmResult<()> {
        for reference_strand_first in [false, true] {
            let mut aside = SourcePort::new("aside");
            aside.set_positioning(NodePositioning::Absolute(Isometry::new(
                millimeter!(5.0, 0.0, 0.0),
                degree!(0.0, 0.0, 0.0),
            )?))?;
            let (scenery, lens, _) =
                lens_fed_twice(SourcePort::default(), aside, reference_strand_first)?;
            let at = placement(&scenery, lens)?.translation();
            assert!(
                at.x.value.abs() < 1e-12 && (at.z.value - 0.1).abs() < 1e-12,
                "reference strand added first: {reference_strand_first}, lens at {at:?}"
            );
        }
        Ok(())
    }
    /// An automatic source feeding a reference stands 100 mm in front of the lens it refers to,
    /// along the lens's axis, whatever order the nodes were added in. Its alignment moves it from
    /// there.
    #[test]
    fn an_automatic_source_stands_in_front_of_the_component_it_feeds() -> OpmResult<()> {
        let decenter = millimeter!(0.0, 2.0, 0.0);
        for reference_strand_first in [false, true] {
            let mut tilted = SourcePort::new("tilted");
            tilted.set_positioning(NodePositioning::Absolute(Isometry::new(
                millimeter!(0.0, 0.0, 0.0),
                degree!(0.0, 30.0, 0.0),
            )?))?;
            let automatic = automatic_source("automatic")?.with_decenter(decenter)?;
            let (scenery, lens, automatic) =
                lens_fed_twice(tilted, automatic, reference_strand_first)?;
            let in_front =
                placement(&scenery, lens)?.append(&Isometry::new_along_z(millimeter!(-100.0))?);
            let aligned = in_front.append(&Isometry::new(decenter, degree!(0.0, 0.0, 0.0))?);
            let source = scenery.node(automatic)?;
            assert_same_placements(
                &[in_front, aligned],
                &[
                    placement(&scenery, automatic)?,
                    source.effective_surface_iso("output_1")?,
                ],
            );
        }
        Ok(())
    }
    /// An automatic source feeding the second input of an absolutely placed beam splitter stands
    /// 50 mm in front of it on the side that input faces, aimed at the splitter's center.
    #[test]
    fn an_automatic_source_faces_the_second_input_of_a_splitter() -> OpmResult<()> {
        let (scenery, splitter, second) = splitter_fed_on_its_second_input(false)?;
        assert_aimed_at(
            &placement(&scenery, second)?,
            &placement(&scenery, splitter)?,
            0.05,
        );
        Ok(())
    }
    /// A splitter placed by a source on its first input combines it with the light of an
    /// automatic source on its second input. The splitter waits for both sources, and the
    /// automatic one for the splitter to be placed: it is deferred, the splitter is placed by the
    /// first source, and then the automatic source stands in front of the second input. Its axis
    /// ends at the splitter's center, which was visited before it.
    #[test]
    fn an_automatic_source_stands_in_front_of_a_combiner_placed_by_another_source() -> OpmResult<()>
    {
        let (scenery, splitter, second) = splitter_fed_on_its_second_input(true)?;
        let center = placement(&scenery, splitter)?;
        assert_relative_eq!(center.translation().z.value, 0.1, epsilon = 1e-12);
        let start = placement(&scenery, second)?;
        assert_aimed_at(&start, &center, 0.05);
        let runs_from_to = |path: &MatrixXx3<Length>, from: &Isometry, to: &Isometry| {
            let near = |row: usize, point: Point3<Length>| {
                (0..3).all(|i| (path[(row, i)] - point[i]).value.abs() < 1e-9)
            };
            path.nrows() == 2 && near(0, from.translation()) && near(1, to.translation())
        };
        let ends_at_center = scenery.ray_ends().iter().any(|end| {
            end.iter().next().is_some_and(|ray| {
                runs_from_to(&ray.position_history_with_current(), &start, &center)
            })
        });
        assert!(
            ends_at_center,
            "the axis of the automatic source ends at the splitter"
        );
        Ok(())
    }
    /// A beam splitter turned by 45° whose center is 100 mm along z, fed on its second input by an
    /// automatic source 50 mm away, positioned with the ends of its axes collected.
    ///
    /// # Arguments
    ///
    /// * `placed_by_a_source` - whether a source at the origin, feeding the first input, places the
    ///   splitter; otherwise it is placed there absolutely.
    ///
    /// # Returns
    ///
    /// The positioned model, the uuid of the splitter and the uuid of the automatic source.
    ///
    /// # Errors
    ///
    /// Returns an error if the model cannot be built or positioning fails.
    fn splitter_fed_on_its_second_input(
        placed_by_a_source: bool,
    ) -> OpmResult<(NodeGroup, Uuid, Uuid)> {
        let mut scenery = NodeGroup::default();
        let mut splitter = BeamSplitter::default().with_tilt(degree!(45.0, 0.0, 0.0))?;
        if !placed_by_a_source {
            splitter.set_positioning(NodePositioning::Absolute(Isometry::new_along_z(
                millimeter!(100.0),
            )?))?;
        }
        let splitter = scenery.add_node(splitter)?;
        let second = scenery.add_node(automatic_source("second")?)?;
        scenery.connect_nodes(second, "output_1", splitter, "input_2", millimeter!(50.0))?;
        let mut sources = vec![second];
        if placed_by_a_source {
            let first = scenery.add_node(SourcePort::default())?;
            scenery.connect_nodes(first, "output_1", splitter, "input_1", millimeter!(100.0))?;
            sources.push(first);
        }
        let mut config = RayTraceConfig::default();
        for source in sources {
            config.map_source(
                source,
                round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
            );
        }
        let mut config = config.for_positioning();
        config.set_collect_ray_ends(true);
        AnalysisRayTrace::calc_node_positions(&mut scenery, LightRays::default(), &config)?;
        Ok((scenery, splitter, second))
    }
    /// Assert that `source` stands `distance` meters from `target`, aimed at it from the side,
    /// across the z axis.
    fn assert_aimed_at(source: &Isometry, target: &Isometry, distance: f64) {
        let (from, to) = (source.translation(), target.translation());
        let offset = Vector3::new(
            (to.x - from.x).value,
            (to.y - from.y).value,
            (to.z - from.z).value,
        );
        let direction = source.transform_vector_f64(&Vector3::z());
        assert_relative_eq!(offset.norm(), distance, epsilon = 1e-12);
        assert_relative_eq!(offset.normalize(), direction, epsilon = 1e-12);
        assert_relative_eq!(direction.z, 0.0, epsilon = 1e-12);
    }
    /// An automatic source is not placed in front of a group, which has no surface of its own to
    /// tell where the light enters it. It says why.
    #[test]
    fn an_automatic_source_is_not_placed_in_front_of_a_group() -> OpmResult<()> {
        testing_logger::setup();
        let mut group = NodeGroup::new("group");
        let inner = group.add_node(Dummy::default())?;
        group.map_input_port(inner, "input_1", "input_1")?;
        group.set_positioning(NodePositioning::Absolute(Isometry::new_along_z(
            millimeter!(100.0),
        )?))?;
        let mut scenery = NodeGroup::default();
        let group = scenery.add_node(group)?;
        let source = scenery.add_node(automatic_source("into group")?)?;
        scenery.connect_nodes(source, "output_1", group, "input_1", millimeter!(50.0))?;
        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightRays::default(),
            &config.for_positioning(),
        )?;
        assert!(scenery.node(source)?.effective_position().is_none());
        testing_logger::validate(|logs| {
            assert!(logs.iter().any(
                |log| log.level == log::Level::Warn && log.body.contains("no surface at port")
            ));
        });
        Ok(())
    }
    /// The source and target of every connection of `scenery` whose distance placed a node.
    fn placed_by_distance(scenery: &NodeGroup) -> Vec<(Uuid, Uuid)> {
        scenery
            .graph()
            .connections_placing_by_distance()
            .into_iter()
            .map(|connection| (connection.src_id, connection.target_id))
            .collect()
    }
    /// A connection's distance places a node when the node is placed along it, or when the node
    /// it comes from stands in front of where it leads. A reference taking the placement of its
    /// lens, or a source placed absolutely, is placed by no distance.
    #[test]
    fn the_connections_whose_distance_places_a_node_are_known() -> OpmResult<()> {
        let (scenery, lens, automatic) =
            lens_fed_twice(SourcePort::default(), automatic_source("automatic")?, false)?;
        let placing = placed_by_distance(&scenery);
        assert!(placing.iter().any(|(_, to)| *to == lens), "{placing:?}");
        assert!(
            placing.iter().any(|(from, _)| *from == automatic),
            "{placing:?}"
        );

        let mut aside = SourcePort::new("aside");
        aside.set_positioning(NodePositioning::Absolute(Isometry::new(
            millimeter!(5.0, 0.0, 0.0),
            degree!(0.0, 0.0, 0.0),
        )?))?;
        let (scenery, lens, aside) = lens_fed_twice(SourcePort::default(), aside, false)?;
        let placing = placed_by_distance(&scenery);
        assert!(placing.iter().any(|(_, to)| *to == lens), "{placing:?}");
        assert!(
            !placing.iter().any(|(from, _)| *from == aside),
            "{placing:?}"
        );
        Ok(())
    }
    /// A reference the light reaches before the lens it refers to places that lens by the distance
    /// into it. The lens, reached again behind a mirror, is placed already: the distance into it
    /// places nothing.
    #[test]
    fn the_distance_into_a_forward_reference_places_its_lens() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let mut lens = Dummy::new("lens");
        let ahead = NodeReference::from_node(&OpticRef::new(Box::new(lens.clone())))?;
        lens.set_inverted(true)?;
        let lens = scenery.add_node(lens)?;
        let ahead = scenery.add_node(ahead)?;
        let mirror =
            scenery.add_node(ThinMirror::new("mirror").with_tilt(degree!(1.0, 0.0, 0.0))?)?;
        scenery.connect_nodes(source, "output_1", ahead, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(ahead, "output_1", mirror, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(mirror, "output_1", lens, "output_1", millimeter!(100.0))?;
        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightRays::default(),
            &config.for_positioning(),
        )?;
        let placing = placed_by_distance(&scenery);
        assert!(placing.contains(&(source, ahead)), "{placing:?}");
        assert!(!placing.contains(&(mirror, lens)), "{placing:?}");
        // A second run, as a ray trace makes, finds every node placed: no distance places one.
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightRays::default(),
            &config.for_positioning(),
        )?;
        assert_eq!(placed_by_distance(&scenery), Vec::<(Uuid, Uuid)>::new());
        Ok(())
    }
    /// A component chained to a reference to it says the light passes it twice - a shorthand only
    /// an energy analysis can follow, as no ray meets a component again without something turning
    /// it back in between. Placing such a model says so: as an error while components after the
    /// second pass are still to be placed, as a warning when it ends the setup.
    #[test]
    fn a_component_passed_twice_in_a_row_cannot_be_placed() -> OpmResult<()> {
        for with_successor in [true, false] {
            let mut scenery = NodeGroup::default();
            let source = scenery.add_node(SourcePort::default())?;
            let lens = scenery.add_node(Dummy::new("lens"))?;
            let again = scenery.add_node(NodeReference::from_node(&scenery.node(lens)?)?)?;
            scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(100.0))?;
            scenery.connect_nodes(lens, "output_1", again, "input_1", millimeter!(10.0))?;
            if with_successor {
                let screen = scenery.add_node(Dummy::new("screen"))?;
                scenery.connect_nodes(again, "output_1", screen, "input_1", millimeter!(10.0))?;
            }
            let mut config = RayTraceConfig::default();
            config.map_source(
                source,
                round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
            );
            testing_logger::setup();
            let placed = AnalysisRayTrace::calc_node_positions(
                &mut scenery,
                LightRays::default(),
                &config.for_positioning(),
            );
            if with_successor {
                let error = placed.expect_err("the components after the second pass are lost");
                assert!(error.to_string().contains("twice in a row"), "{error}");
            } else {
                placed?;
                assert_warned("twice in a row");
            }
        }
        Ok(())
    }
    /// How far apart two points are, in meters.
    fn distance_between(a: Point3<Length>, b: Point3<Length>) -> f64 {
        Vector3::new((a.x - b.x).value, (a.y - b.y).value, (a.z - b.z).value).norm()
    }
    /// A source with an automatic position feeds a lens that feeds a placed beam splitter. No axis
    /// reaches either, so both are deferred and placed back to front - the lens 50 mm in front of
    /// the splitter, the source 100 mm in front of the lens - and the source's axis then runs
    /// through the lens to the splitter's center, consistent with where the splitter sits. It does
    /// not matter whether the splitter is placed absolutely or by another source, nor whether the
    /// light passes the lens itself or a reference to it, which then hands the lens its placement.
    #[test]
    fn a_chain_no_axis_reaches_is_placed_in_front_of_what_it_feeds() -> OpmResult<()> {
        for (splitter_placed_by_a_source, through_reference) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut scenery = NodeGroup::default();
            let mut splitter = BeamSplitter::default().with_tilt(degree!(45.0, 0.0, 0.0))?;
            if !splitter_placed_by_a_source {
                splitter.set_positioning(NodePositioning::Absolute(Isometry::new_along_z(
                    millimeter!(200.0),
                )?))?;
            }
            let splitter = scenery.add_node(splitter)?;
            let source = scenery.add_node(automatic_source("chain")?)?;
            let lens = scenery.add_node(Lens::default())?;
            let passed = if through_reference {
                scenery.add_node(NodeReference::from_node(&scenery.node(lens)?)?)?
            } else {
                lens
            };
            scenery.connect_nodes(source, "output_1", passed, "input_1", millimeter!(100.0))?;
            scenery.connect_nodes(passed, "output_1", splitter, "input_1", millimeter!(50.0))?;
            let mut sources = vec![source];
            if splitter_placed_by_a_source {
                let other = scenery.add_node(SourcePort::default())?;
                scenery.connect_nodes(
                    other,
                    "output_1",
                    splitter,
                    "input_2",
                    millimeter!(200.0),
                )?;
                sources.push(other);
            }
            let mut config = RayTraceConfig::default();
            for source in sources {
                config.map_source(
                    source,
                    round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
                );
            }
            let mut config = config.for_positioning();
            config.set_collect_ray_ends(true);
            testing_logger::setup();
            AnalysisRayTrace::calc_node_positions(&mut scenery, LightRays::default(), &config)?;

            let case = format!(
                "splitter placed by a source: {splitter_placed_by_a_source}, through a reference: \
                 {through_reference}"
            );
            let center = placement(&scenery, splitter)?.translation();
            let lens_node = scenery.node(lens)?;
            let rear = lens_node.effective_surface_iso("output_1")?.translation();
            assert_relative_eq!(distance_between(rear, center), 0.05, epsilon = 1e-9);
            let front = lens_node.effective_surface_iso("input_1")?.translation();
            let start = placement(&scenery, source)?.translation();
            assert_relative_eq!(distance_between(start, front), 0.1, epsilon = 1e-9);
            let ends_at_center = scenery.ray_ends().iter().any(|end| {
                end.iter().next().is_some_and(|ray| {
                    let path = ray.position_history_with_current();
                    let first = Point3::new(path[(0, 0)], path[(0, 1)], path[(0, 2)]);
                    distance_between(first, start) < 1e-9
                        && distance_between(ray.position(), center) < 1e-9
                })
            });
            assert!(
                ends_at_center,
                "{case}: the source's axis ends at the splitter"
            );
            testing_logger::validate(|logs| {
                assert!(
                    !logs.iter().any(|log| log.body.contains("not consistent")
                        || log.body.contains("cannot be placed")),
                    "{case}"
                );
            });
        }
        Ok(())
    }
    /// A source with an automatic position feeds a component that turns the light - a mirror, a
    /// grating at the source's wavelength - which feeds a screen placed absolutely. Placed back to
    /// front, the component is turned so that the light it sends on meets the screen, and the
    /// source stands 100 mm in front of it where that light has to come from: the source's axis
    /// reaches the screen's center, consistent with where the screen sits.
    #[test]
    fn a_chain_is_placed_back_to_front_through_a_component_that_turns_the_light() -> OpmResult<()> {
        let mirror = ThinMirror::new("mirror").with_tilt(degree!(45.0, 0.0, 0.0))?;
        let grating = ReflectiveGrating::default()
            .with_rot_from_littrow(nanometer!(1053.0), degree!(10.0))?;
        for turning in [
            OpticRef::new(Box::new(mirror)),
            OpticRef::new(Box::new(grating)),
        ] {
            let case = format!("{turning}");
            let mut scenery = NodeGroup::default();
            let mut screen = Dummy::new("screen");
            screen.set_positioning(NodePositioning::Absolute(Isometry::new_along_z(
                millimeter!(200.0),
            )?))?;
            let screen = scenery.add_node(screen)?;
            let source =
                automatic_source("chain")?.with_alignment_wavelength(nanometer!(1053.0))?;
            let source = scenery.add_node(source)?;
            let turning = scenery.add_node_ref(turning)?;
            scenery.connect_nodes(source, "output_1", turning, "input_1", millimeter!(100.0))?;
            scenery.connect_nodes(turning, "output_1", screen, "input_1", millimeter!(50.0))?;
            let light = round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?;
            let mut config = RayTraceConfig::default();
            config.map_source(source, light);
            let mut config = config.for_positioning();
            config.set_collect_ray_ends(true);
            testing_logger::setup();
            AnalysisRayTrace::calc_node_positions(&mut scenery, LightRays::default(), &config)?;

            let center = placement(&scenery, screen)?.translation();
            let start = placement(&scenery, source)?.translation();
            let turned_at = placement(&scenery, turning)?.translation();
            assert_relative_eq!(distance_between(start, turned_at), 0.1, epsilon = 1e-9);
            let ends_at_center = scenery.ray_ends().iter().any(|end| {
                end.iter().next().is_some_and(|ray| {
                    let path = ray.position_history_with_current();
                    let first = Point3::new(path[(0, 0)], path[(0, 1)], path[(0, 2)]);
                    distance_between(first, start) < 1e-9
                        && distance_between(ray.position(), center) < 1e-9
                })
            });
            assert!(
                ends_at_center,
                "{case}: the source's axis ends at the screen"
            );
            testing_logger::validate(|logs| {
                assert!(
                    !logs.iter().any(|log| log.body.contains("not consistent")
                        || log.body.contains("cannot be placed")),
                    "{case}"
                );
            });
        }
        Ok(())
    }
    /// A model whose automatic source feeds `chain`, 100 mm and then 10 mm apart, the last node
    /// feeding a screen placed absolutely 200 mm along z, 50 mm away: no axis reaches the chain,
    /// so it is deferred and placed back to front.
    fn chain_in_front_of_a_placed_screen(chain: &[OpticRef]) -> OpmResult<NodeGroup> {
        let mut scenery = NodeGroup::default();
        let mut screen = Dummy::new("screen");
        screen.set_positioning(NodePositioning::Absolute(Isometry::new_along_z(
            millimeter!(200.0),
        )?))?;
        let screen = scenery.add_node(screen)?;
        let source = scenery.add_node(automatic_source("chain")?)?;
        let mut upstream = (source, millimeter!(100.0));
        for node in chain {
            let node = scenery.add_node_ref(node.clone())?;
            scenery.connect_nodes(upstream.0, "output_1", node, "input_1", upstream.1)?;
            upstream = (node, millimeter!(10.0));
        }
        scenery.connect_nodes(upstream.0, "output_1", screen, "input_1", millimeter!(50.0))?;
        Ok(scenery)
    }
    /// The nodes the stops of `run` name, with their reasons.
    fn stops_of(run: &PositioningRun) -> Vec<(Uuid, String)> {
        run.stops()
            .iter()
            .map(|stop| (stop.node(), stop.reason().to_string()))
            .collect()
    }
    /// A deferred node that cannot be placed in front of what it feeds stops the run there: an
    /// untilted grating, whose order does not propagate at the source's alignment wavelength, lets
    /// no axis out to aim at the screen. The stop names the grating and says why.
    #[test]
    fn a_deferred_node_that_cannot_be_placed_is_where_the_run_stops() -> OpmResult<()> {
        let grating = OpticRef::new(Box::new(ReflectiveGrating::default()));
        let scenery = chain_in_front_of_a_placed_screen(std::slice::from_ref(&grating))?;

        let run = OpmDocument::new(scenery).run_positioning()?;

        assert!(run.positioned_scenery().is_err());
        let stops = stops_of(&run);
        assert_eq!(stops.len(), 1, "{stops:?}");
        assert_eq!(stops[0].0, grating.uuid());
        assert!(stops[0].1.contains("evanescent"), "{}", stops[0].1);
        Ok(())
    }
    /// A deferred chain that passes a lens twice in a row is placed back to front - the second
    /// pass hands the lens its place - but cannot be traced: the run stops at the second pass, says
    /// why, and ends the axis there, 10 mm behind the lens.
    #[test]
    fn a_deferred_node_that_cannot_be_traced_is_where_the_run_stops() -> OpmResult<()> {
        let lens = OpticRef::new(Box::new(Lens::default()));
        let again = OpticRef::new(Box::new(NodeReference::from_node(&lens)?));
        let scenery = chain_in_front_of_a_placed_screen(&[lens.clone(), again.clone()])?;

        let run = OpmDocument::new(scenery).run_positioning()?;

        assert!(run.positioned_scenery().is_err());
        let stops = stops_of(&run);
        assert_eq!(stops.len(), 1, "{stops:?}");
        assert_eq!(stops[0].0, again.uuid());
        assert!(stops[0].1.contains("twice in a row"), "{}", stops[0].1);
        let rear = run
            .scenery()
            .node(lens.uuid())?
            .effective_surface_iso("output_1")?
            .translation();
        let ends_behind_the_lens = run.optical_axis().iter().any(|end| {
            end.iter()
                .next()
                .is_some_and(|ray| (distance_between(ray.position(), rear) - 0.01).abs() < 1e-9)
        });
        assert!(ends_behind_the_lens, "the axis ends at the second pass");
        Ok(())
    }
    /// Assert that the geometry of the default lens `lens` of `scenery`, nested in a group or not,
    /// stands turned around on the optical axis, with the vertex of its rear face, where the axis
    /// enters, 100 mm along it.
    fn assert_turned_around_on_the_axis(scenery: &NodeGroup, lens: Uuid) -> OpmResult<()> {
        let geometry = scenery
            .node_recursive(lens)?
            .0
            .effective_node_iso()?
            .ok_or_else(|| OpossumError::Other("the lens was not placed".into()))?;
        assert_relative_eq!(
            geometry.transform_vector_f64(&Vector3::z()),
            -Vector3::z(),
            epsilon = 1e-12
        );
        let rear_vertex = geometry.transform_point(&millimeter!(0.0, 0.0, 10.0));
        assert_relative_eq!(rear_vertex.x.value, 0.0, epsilon = 1e-12);
        assert_relative_eq!(rear_vertex.y.value, 0.0, epsilon = 1e-12);
        assert_relative_eq!(rear_vertex.z.value, 0.1, epsilon = 1e-12);
        Ok(())
    }
    /// A lens the light passes inverted on its first pass is placed by it, turned around, and the
    /// axis leaves it through its front face, running on straight to the screen 100 mm behind it.
    /// Its position is its anchor, the vertex of its rear face: the frame of the axis entering it.
    ///
    /// Regression test: the lens stood as if passed forward, so the axis missed its front face.
    #[test]
    fn an_inverted_lens_reached_first_stands_turned_around_on_the_axis() -> OpmResult<()> {
        let mut lens = Lens::default();
        lens.set_inverted(true)?;
        let mut scenery = NodeGroup::default();
        let lens = scenery.add_node(lens)?;
        let (scenery, screen) = place_screen_behind_port(scenery, lens, ("output_1", "input_1"))?;
        assert_turned_around_on_the_axis(&scenery, lens)?;
        let anchor = placement(&scenery, lens)?;
        assert_relative_eq!(anchor.translation().z.value, 0.1, epsilon = 1e-12);
        assert_relative_eq!(
            anchor.transform_vector_f64(&Vector3::z()),
            Vector3::z(),
            epsilon = 1e-12
        );
        assert_relative_eq!(screen.translation().z.value, 0.21, epsilon = 1e-12);
        assert_relative_eq!(
            screen.transform_vector_f64(&Vector3::z()),
            Vector3::z(),
            epsilon = 1e-12
        );
        Ok(())
    }
    /// An inverted reference the light reaches before the lens it refers to places that lens
    /// turned around, as an inverted lens of its own is placed.
    #[test]
    fn an_inverted_reference_reached_first_turns_the_lens_it_places() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let lens = scenery.add_node(Lens::default())?;
        let mut reference = NodeReference::from_node(&scenery.node(lens)?)?;
        reference.set_inverted(true)?;
        let reference = scenery.add_node(reference)?;
        let (scenery, _) = place_screen_behind_port(scenery, reference, ("output_1", "input_1"))?;
        assert_turned_around_on_the_axis(&scenery, lens)
    }
    /// Places the default lens, aligned by `alignment`, by the first pass through it, inverted:
    /// by the lens itself if `by_reference` is `false`, else by an inverted reference to the lens
    /// standing forward.
    ///
    /// # Returns
    ///
    /// The scenery and the uuid of the lens.
    fn lens_placed_inverted(
        alignment: impl Fn(Lens) -> OpmResult<Lens>,
        by_reference: bool,
    ) -> OpmResult<(NodeGroup, Uuid)> {
        let mut lens = alignment(Lens::default())?;
        lens.set_inverted(!by_reference)?;
        let mut scenery = NodeGroup::default();
        let lens = scenery.add_node(lens)?;
        let first = if by_reference {
            let mut reference = NodeReference::from_node(&scenery.node(lens)?)?;
            reference.set_inverted(true)?;
            scenery.add_node(reference)?
        } else {
            lens
        };
        let (scenery, _) = place_screen_behind_port(scenery, first, ("output_1", "input_1"))?;
        Ok((scenery, lens))
    }
    /// An inverted lens reached first and a lens reached first through an inverted reference are
    /// the same setup, so a tilted and decentered lens stands the same in both: the pass that
    /// places it gives it its anchor.
    ///
    /// Regression test: placed through the reference, the lens was aligned about its front vertex.
    #[test]
    fn a_lens_placed_by_an_inverted_reference_stands_as_an_inverted_lens() -> OpmResult<()> {
        let aligned = |lens: Lens| {
            lens.with_decenter(millimeter!(0.0, 1.0, 0.0))?
                .with_tilt(degree!(2.0, -1.0, 0.0))
        };
        let geometry = |by_reference| -> OpmResult<Isometry> {
            let (scenery, lens) = lens_placed_inverted(aligned, by_reference)?;
            scenery
                .node(lens)?
                .effective_node_iso()?
                .ok_or_else(|| OpossumError::Other("the lens was not placed".into()))
        };
        assert_same_placements(&[geometry(false)?], &[geometry(true)?]);
        Ok(())
    }
    /// A lens placed by an inverted reference tilts about its anchor, the vertex of its rear face
    /// where the light enters it: tilted by θ about x, that vertex stays on the axis 100 mm from the
    /// source, and the front vertex swings by `d·sin θ` across the axis.
    #[test]
    fn a_lens_placed_by_an_inverted_reference_tilts_about_its_rear_vertex() -> OpmResult<()> {
        let tilt = 2.0_f64.to_radians();
        let (scenery, lens) =
            lens_placed_inverted(|lens| lens.with_tilt(degree!(2.0, 0.0, 0.0)), true)?;
        let geometry = scenery
            .node(lens)?
            .effective_node_iso()?
            .ok_or_else(|| OpossumError::Other("the lens was not placed".into()))?;
        let vertex = |z| {
            let at = geometry.transform_point(&millimeter!(0.0, 0.0, z));
            Vector3::new(at.x.value, at.y.value, at.z.value)
        };
        assert_relative_eq!(vertex(10.0), Vector3::new(0.0, 0.0, 0.1), epsilon = 1e-12);
        assert_relative_eq!(
            vertex(0.0),
            Vector3::new(0.0, -0.01 * tilt.sin(), 0.1 + 0.01 * tilt.cos()),
            epsilon = 1e-12
        );
        Ok(())
    }
    /// An automatic source feeding a second reference to a 10 mm lens that an inverted reference
    /// placed, rear vertex at z = 100 mm, stands 100 mm in front of the face that reference enters:
    /// passed inverted as well, in front of the rear vertex at z = 0, facing +z; passed forward, in
    /// front of the front vertex at z = 110 mm, at z = 210 mm, facing −z.
    ///
    /// Regression test: a reference passing the lens against its placing pass was refused.
    #[test]
    fn a_source_stands_in_front_of_the_face_its_reference_enters() -> OpmResult<()> {
        for (second_inverted, z, direction) in [(true, 0.0, 1.0), (false, 0.21, -1.0)] {
            let mut scenery = NodeGroup::default();
            let lens = scenery.add_node(Lens::default())?;
            let lens_node = scenery.node(lens)?;
            let reference = |inverted| -> OpmResult<(NodeReference, String)> {
                let mut reference = NodeReference::from_node(&lens_node)?;
                reference.set_inverted(inverted)?;
                let entrance = reference.ports().names(&PortType::Input)[0].clone();
                Ok((reference, entrance))
            };
            let (first, first_entrance) = reference(true)?;
            let (second, second_entrance) = reference(second_inverted)?;
            let first = scenery.add_node(first)?;
            let second = scenery.add_node(second)?;
            let source = scenery.add_node(SourcePort::default())?;
            let automatic = scenery.add_node(automatic_source("automatic")?)?;
            scenery.connect_nodes(
                source,
                "output_1",
                first,
                &first_entrance,
                millimeter!(100.0),
            )?;
            scenery.connect_nodes(
                automatic,
                "output_1",
                second,
                &second_entrance,
                millimeter!(100.0),
            )?;
            let mut config = RayTraceConfig::default();
            for source in [source, automatic] {
                config.map_source(
                    source,
                    round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
                );
            }
            AnalysisRayTrace::calc_node_positions(
                &mut scenery,
                LightRays::default(),
                &config.for_positioning(),
            )?;
            let at = placement(&scenery, automatic)?;
            assert_relative_eq!(
                Vector3::new(
                    at.translation().x.value,
                    at.translation().y.value,
                    at.translation().z.value
                ),
                Vector3::new(0.0, 0.0, z),
                epsilon = 1e-12
            );
            assert_relative_eq!(
                at.transform_vector_f64(&Vector3::z()),
                Vector3::new(0.0, 0.0, direction),
                epsilon = 1e-12
            );
        }
        Ok(())
    }
    /// A group holding one dummy, its input and output mapped to the group.
    fn group_of_a_dummy() -> OpmResult<NodeGroup> {
        let mut group = NodeGroup::new("group");
        let inner = group.add_node(Dummy::default())?;
        group.map_input_port(inner, "input_1", "input_1")?;
        group.map_output_port(inner, "output_1", "output_1")?;
        Ok(group)
    }
    /// An inverted reference the light reaches before the group it refers to cannot place that
    /// group, as a group cannot be placed backwards: the positioning stops, saying so.
    #[test]
    fn an_inverted_reference_reaching_an_unplaced_group_first_is_unplaceable() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let group = scenery.add_node(group_of_a_dummy()?)?;
        let mut reference = NodeReference::from_node(&scenery.node(group)?)?;
        reference.set_inverted(true)?;
        let reference = scenery.add_node(reference)?;
        let error =
            place_screen_behind_port(scenery, reference, ("output_1", "input_1")).unwrap_err();
        assert!(
            matches!(&error, OpossumError::Unplaceable(m) if m.contains("connect the group forward first")),
            "{error}"
        );
        Ok(())
    }
    /// A group placed by its forward pass is passed back through an inverted reference behind a 0°
    /// mirror without complaint: only placing a group backwards is refused.
    #[test]
    fn a_double_pass_through_an_inverted_reference_to_a_placed_group_is_placeable() -> OpmResult<()>
    {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let group = scenery.add_node(group_of_a_dummy()?)?;
        let mirror = scenery.add_node(ThinMirror::default())?;
        let mut back = NodeReference::from_node(&scenery.node(group)?)?;
        back.set_inverted(true)?;
        let back = scenery.add_node(back)?;
        scenery.connect_nodes(source, "output_1", group, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(group, "output_1", mirror, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(mirror, "output_1", back, "output_1", millimeter!(100.0))?;
        let outcome = position_from_source(&mut scenery, source);
        assert!(
            !matches!(outcome, Err(OpossumError::Unplaceable(_))),
            "{outcome:?}"
        );
        Ok(())
    }
    /// An inverted wedge bends the axis as much as a forward one: entered square to its tilted
    /// rear face, the axis meets the front face at the wedge angle α, as it meets the rear face on
    /// a forward pass. Both bend it by `asin(n·sin α) − α`.
    #[test]
    fn an_inverted_wedge_bends_the_axis_as_much_as_a_forward_one() -> OpmResult<()> {
        let bend = |inverted: bool| -> OpmResult<f64> {
            let mut wedge =
                Wedge::new("wedge", millimeter!(10.0), degree!(5.0), Material::n_bk7())?;
            wedge.set_inverted(inverted)?;
            let mut scenery = NodeGroup::default();
            let wedge = scenery.add_node(wedge)?;
            let ports = if inverted {
                ("output_1", "input_1")
            } else {
                ("input_1", "output_1")
            };
            let (_, screen) = place_screen_behind_port(scenery, wedge, ports)?;
            Ok(screen.transform_vector_f64(&Vector3::z()).z.acos())
        };
        let n = Material::n_bk7().refractive_index(SourcePort::default_alignment_wavelength()?)?;
        let alpha = 5.0_f64.to_radians();
        let expected = (n * alpha.sin()).asin() - alpha;
        assert_relative_eq!(bend(false)?, expected, max_relative = 1e-6);
        assert_relative_eq!(bend(true)?, expected, max_relative = 1e-6);
        Ok(())
    }
    /// A tilted and decentered lens passed back through an inverted reference behind a 0° mirror
    /// stays where its forward pass placed it: the return pass enters it through `output_1`, and
    /// neither during nor after that pass does the lens move.
    #[test]
    fn a_double_pass_through_an_inverted_reference_leaves_the_lens_in_place() -> OpmResult<()> {
        let lens = Lens::default()
            .with_decenter(millimeter!(0.0, 1.0, 0.0))?
            .with_tilt(degree!(1.0, 0.0, 0.0))?;
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let lens = scenery.add_node(lens)?;
        let mirror = scenery.add_node(ThinMirror::default())?;
        let mut back = NodeReference::from_node(&scenery.node(lens)?)?;
        back.set_inverted(true)?;
        let back = scenery.add_node(back)?;
        let screen = scenery.add_node(Dummy::default())?;
        scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(lens, "output_1", mirror, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(mirror, "output_1", back, "output_1", millimeter!(100.0))?;
        scenery.connect_nodes(back, "input_1", screen, "input_1", millimeter!(100.0))?;
        position_from_source(&mut scenery, source)?;
        let placed = scenery.node(lens)?.effective_node_iso()?;
        assert!(placed.is_some(), "the forward pass places the lens");

        let graph = scenery.graph_mut();
        let back = graph
            .node_idx_by_uuid(back)
            .ok_or_else(|| OpossumError::Other("reference not added".into()))?;
        let (during, entry) = graph.evaluate_node_or_reference(back, |node| {
            Ok((
                node.effective_node_iso()?,
                node.ports().names(&PortType::Input),
            ))
        })?;
        assert_eq!(entry, vec!["output_1".to_owned()]);
        assert_eq!(during, placed, "during the return pass");
        assert_eq!(
            scenery.node(lens)?.effective_node_iso()?,
            placed,
            "after it"
        );
        Ok(())
    }
    /// In an asymmetric double pass (tilted return mirror), the return axis arrives at the second
    /// pass off-axis and at an angle relative to the first pass. Positioning must adopt the
    /// existing placement silently without warning about an inconsistent optical axis, whether the
    /// original node or its reference is reached first.
    #[test]
    fn an_asymmetric_double_pass_through_a_reference_emits_no_positioning_warning() -> OpmResult<()>
    {
        for forward_reference in [false, true] {
            let mut scenery = NodeGroup::default();
            let source = scenery.add_node(SourcePort::default())?;
            let mut lens = Lens::default();
            let mut reference = NodeReference::from_node(&OpticRef::new(Box::new(lens.clone())))?;
            if forward_reference {
                lens.set_inverted(true)?;
            } else {
                reference.set_inverted(true)?;
            }
            let lens = scenery.add_node(lens)?;
            let reference = scenery.add_node(reference)?;
            let mirror =
                scenery.add_node(ThinMirror::new("mirror").with_tilt(degree!(1.0, 0.0, 0.0))?)?;
            let screen = scenery.add_node(Dummy::default())?;

            let (first, second) = if forward_reference {
                (reference, lens)
            } else {
                (lens, reference)
            };
            scenery.connect_nodes(source, "output_1", first, "input_1", millimeter!(100.0))?;
            scenery.connect_nodes(first, "output_1", mirror, "input_1", millimeter!(40.0))?;
            scenery.connect_nodes(mirror, "output_1", second, "output_1", millimeter!(40.0))?;
            scenery.connect_nodes(second, "input_1", screen, "input_1", millimeter!(100.0))?;

            testing_logger::setup();
            position_from_source(&mut scenery, source)?;

            assert_same_placements(
                &[placement(&scenery, lens)?],
                &[placement(&scenery, reference)?],
            );
            testing_logger::validate(|logs| {
                let warnings: Vec<&str> = logs
                    .iter()
                    .filter(|log| log.level == log::Level::Warn)
                    .map(|log| log.body.as_str())
                    .collect();
                assert!(
                    warnings.is_empty(),
                    "forward_reference={forward_reference}: unexpected warnings: {warnings:?}"
                );
            });
        }
        Ok(())
    }
}
