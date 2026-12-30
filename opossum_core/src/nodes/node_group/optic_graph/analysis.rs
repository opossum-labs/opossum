use log::warn;
use nalgebra::Vector3;
use petgraph::{Direction, algo::toposort, graph::NodeIndex, visit::EdgeRef};
use std::ops::{Deref, DerefMut};
use uom::si::{
    angle::degree,
    f64::Length,
    length::{meter, millimeter},
};
use uuid::Uuid;

use crate::{
    analyzers::energy::{AnalysisEnergy, EnergyConfig},
    core_optics::{NodeAttrExt, OpticRef, PortType, node_attr::NodePositioning},
    error::{OpmResult, OpossumError},
    light::{LightData, LightResult, Rays},
    nanometer,
    nodes::NodeGroup,
    radian,
    utils::geom_transformation::{AxisMismatch, Isometry},
};

use super::OpticGraph;

/// A guard that safely manages the inversion state of an `OpticGraph`.
pub struct InvertGraphGuard<'a> {
    graph: &'a mut OpticGraph,
    needs_revert: bool,
}

impl<'a> InvertGraphGuard<'a> {
    /// Creates a new guard, inverting the graph if `invert` is true (see
    /// [`OpticGraph::invert_graph`]); dropping the guard inverts it back.
    pub(crate) fn new(graph: &'a mut OpticGraph, invert: bool) -> Self {
        if invert {
            graph.invert_graph();
        }
        Self {
            graph,
            needs_revert: invert,
        }
    }
}

impl Drop for InvertGraphGuard<'_> {
    fn drop(&mut self) {
        if self.needs_revert {
            self.graph.invert_graph();
        }
    }
}

impl Deref for InvertGraphGuard<'_> {
    type Target = OpticGraph;

    fn deref(&self) -> &Self::Target {
        self.graph
    }
}

impl DerefMut for InvertGraphGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.graph
    }
}

/// Logs an actionable warning that the axis reaching `port` is inconsistent with the node's placement.
///
/// Reports the angular deviation, how far the beam arrives off along and across the axis (with the
/// connection length that would fix the axial part), and the pose the beam at `port` would need at
/// its predecessor to be consistent. For a directly connected source that pose is the absolute
/// position and direction to give that source. The node keeps the placement it already has.
fn warn_inconsistent_axis(
    node_name: &str,
    primary_port: Option<&str>,
    port: &str,
    distance: Length,
    expected_entrance: &Isometry,
    mismatch: &AxisMismatch,
) {
    let placed_from = primary_port.map_or_else(
        || "its fixed position".to_owned(),
        |p| format!("input port '{p}'"),
    );
    let direction = expected_entrance.transform_vector_f64(&Vector3::z());
    let origin = expected_entrance.translation();
    let corrected = distance - mismatch.axial;
    // Point on the predecessor from which the axis must start to reach the node consistently.
    let d = distance.get::<meter>();
    let start_x = d.mul_add(-direction.x, origin.x.get::<meter>()) * 1.0e3;
    let start_y = d.mul_add(-direction.y, origin.y.get::<meter>()) * 1.0e3;
    let start_z = d.mul_add(-direction.z, origin.z.get::<meter>()) * 1.0e3;
    warn!(
        "Node '{node_name}' is placed from {placed_from}, but the beam reaching input port '{port}' is not consistent with that placement:"
    );
    warn!(
        "  - its direction differs by {:.4}°",
        mismatch.angle.get::<degree>()
    );
    warn!(
        "  - it arrives {:.3} mm off along the axis (connection length should be {:.3} mm instead of {:.3} mm)",
        mismatch.axial.get::<millimeter>(),
        corrected.get::<millimeter>(),
        distance.get::<millimeter>()
    );
    warn!(
        "  - it misses the axis sideways by {:.3} mm",
        mismatch.lateral.get::<millimeter>()
    );
    warn!(
        "  - to be consistent, the beam at '{port}' must start at ({start_x:.3}, {start_y:.3}, {start_z:.3}) mm and travel along ({:.4}, {:.4}, {:.4})",
        direction.x, direction.y, direction.z
    );
    warn!("  keeping the placement from {placed_from}.");
}

impl OpticGraph {
    /// Evaluates an analysis action on the node at `idx`.
    ///
    /// If the node is a reference proxy (`referenced_node_id` is present), this method
    /// looks up the target node, runs the pass through it the way the reference is passed for the
    /// duration of `action`, restores the pass as it was, and attaches proper error context. The
    /// target's orientation stays as it is: a reference passes a component, it does not turn it.
    /// The reference's own pass decides, since an inverted walk has reversed the passes through
    /// both the reference and the target.
    /// If the node is a standard node, `action` is executed directly.
    ///
    /// # Errors
    ///
    /// Returns an [`OpossumError::Analysis`] if:
    /// - A referenced node with the target UUID is not found in the graph.
    /// - The analysis `action` closure fails on the target node.
    pub fn evaluate_node_or_reference<F, R>(&mut self, idx: NodeIndex, action: F) -> OpmResult<R>
    where
        F: FnOnce(&mut OpticRef) -> OpmResult<R>,
    {
        if let Some(target_uuid) = self.g[idx].referenced_node_id() {
            let pass_inverted = self.g[idx].passes_inverted();
            let target_node = self.reference_target_mut(target_uuid)?;
            let reversed = pass_inverted != target_node.passes_inverted();
            if reversed {
                target_node.reverse_pass();
            }

            let res = action(target_node);

            if reversed {
                target_node.reverse_pass();
            }

            let node_name = format!("{target_node}");
            res.map_err(|e| {
                OpossumError::Analysis(format!("analysis of node {node_name} failed: {e}"))
            })
        } else {
            let node = &mut self.g[idx];
            let node_name = format!("{node}");
            action(node).map_err(|e| {
                OpossumError::Analysis(format!("analysis of node {node_name} failed: {e}"))
            })
        }
    }

    /// Returns the incoming data of a node in this [`OpticGraph`].
    ///
    /// This function returns the incoming data of a node with the given [`Uuid`]. If the node is an external node, the
    /// incoming data is mapped to the internal node names.
    ///
    /// # Errors
    ///
    /// Returns an error if the given `node_id` does not exist in the graph.
    pub fn get_incoming(
        &self,
        node_id: Uuid,
        incoming_data: &LightResult,
    ) -> OpmResult<LightResult> {
        if self.is_incoming_node(node_id)? {
            let portmap = if self.is_inverted() {
                &self.output_port_map
            } else {
                &self.input_port_map
            };

            let mut mapped_light_result = LightResult::default();

            for incoming in incoming_data {
                if let Some(mapping) = portmap.get(incoming.0)
                    && node_id == mapping.0
                {
                    mapped_light_result.insert(mapping.1.clone(), incoming.1.clone());
                }
            }

            for edge in self.incoming_edges(node_id) {
                mapped_light_result.insert(edge.0, edge.1);
            }

            Ok(mapped_light_result)
        } else {
            Ok(self.incoming_edges(node_id))
        }
    }

    /// Moves out the incoming data of a node in this [`OpticGraph`].
    ///
    /// This function returns the incoming data of a node with the given [`Uuid`]. If the node is an external node, the
    /// incoming data is mapped to the internal node names. This function is similar to `get_incoming` but it has move semantics.
    ///
    /// # Errors
    ///
    /// Returns an error if the given `node_id` does not exist in the graph.
    pub fn take_incoming(
        &mut self,
        node_id: Uuid,
        incoming_data: &LightResult,
    ) -> OpmResult<LightResult> {
        if self.is_incoming_node(node_id)? {
            let portmap = if self.is_inverted() {
                &self.output_port_map
            } else {
                &self.input_port_map
            };

            let mut mapped_light_result = LightResult::default();

            for incoming in incoming_data {
                if let Some(mapping) = portmap.get(incoming.0)
                    && node_id == mapping.0
                {
                    mapped_light_result.insert(mapping.1.clone(), incoming.1.clone());
                }
            }

            let internal_data = self.take_incoming_edges(node_id);
            for (port, data) in internal_data {
                mapped_light_result.insert(port, data);
            }

            Ok(mapped_light_result)
        } else {
            Ok(self.take_incoming_edges(node_id))
        }
    }

    fn take_incoming_edges(&mut self, node_id: Uuid) -> LightResult {
        let node_idx = self.node_idx_by_uuid(node_id).unwrap();
        let mut edges_data = LightResult::new();
        let mut edge_indices = Vec::new();

        for edge in self.g.edges_directed(node_idx, Direction::Incoming) {
            edge_indices.push(edge.id());
        }

        for edge_idx in edge_indices {
            if let Some(edge_weight) = self.g.edge_weight_mut(edge_idx)
                && edge_weight.data().is_some()
                && let Some(data) = edge_weight.data_mut().take()
            {
                edges_data.insert(edge_weight.target_port().to_owned(), data);
            }
        }
        edges_data
    }

    /// Clear the [`LightData`] stored in the edges of this [`OpticGraph`]. Useful for back-
    /// and forth-propagation in ghost focus analysis.
    pub fn clear_edges(&mut self) {
        for edge in self.g.edge_weights_mut() {
            edge.set_data(None);
        }
    }

    /// Returns the topologically sorted indices of this [`OpticGraph`].
    ///
    /// # Errors
    ///
    /// Returns an [`OpossumError::Analysis`] if topological sorting fails because
    /// the graph contains directed cycles.
    pub fn topologically_sorted(&self) -> OpmResult<Vec<NodeIndex>> {
        toposort(&self.g, None)
            .map_err(|_| OpossumError::Analysis("topological sort failed".into()))
    }

    /// Performs an energy flow analysis of this graph.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - Inverting the graph fails.
    /// - Topological sorting of the graph fails due to cyclic connections.
    /// - Resolving a node index to its UUID fails.
    /// - Checking connectivity status (`is_stale_node` or `is_incoming_node`) fails.
    /// - Retrieving incoming light data for a node fails.
    /// - Analysis of any individual or referenced node fails.
    pub fn analyze_energy(
        &mut self,
        incoming_data: &LightResult,
        config: &EnergyConfig,
    ) -> OpmResult<LightResult> {
        let is_inverted = self.is_inverted();
        let mut guard = InvertGraphGuard::new(self, is_inverted);

        if !guard.is_single_tree() {
            warn!("group contains unconnected sub-trees. Analysis might not be complete.");
        }

        let sorted = guard.topologically_sorted()?;
        let mut light_result = LightResult::default();

        for idx in sorted {
            let node_id = guard.node_by_idx(idx)?.uuid();

            if guard.is_stale_node(node_id)? {
                let node_name = format!("{}", guard.g[idx]);
                warn!("graph contains stale (completely unconnected) node {node_name}. Skipping.");
            } else {
                let incoming_edges = guard.take_incoming(node_id, incoming_data)?;

                // Using the unified helper for node / reference evaluation
                let outgoing_edges = guard.evaluate_node_or_reference(idx, |node| {
                    AnalysisEnergy::analyze(&mut **node, incoming_edges, config)
                })?;

                for (port, data) in outgoing_edges {
                    guard.set_outgoing_edge_data(idx, &port, data, &mut light_result);
                }
            }
        }

        Ok(light_result)
    }

    /// Returns the (optical) distance to a connected predecessor node: the distance of the
    /// connection that ends at the given input port, also when another connection from the same
    /// predecessor ends at another port of the node.
    ///
    /// # Errors
    ///
    /// Returns an [`OpossumError::Analysis`] if:
    /// - The target port is mapped externally, but its distance is not present in the external distances map.
    /// - The node with the given `node_id` does not exist in the graph.
    /// - No incoming connection ends at the specified `port_name`.
    pub fn distance_from_predecessor(&self, node_id: Uuid, port_name: &str) -> OpmResult<Length> {
        let portmap = if self.is_inverted() {
            &self.output_port_map
        } else {
            &self.input_port_map
        };

        if let Some(external_port_name) = portmap.external_port_name(node_id, port_name) {
            self.external_distances().get(&external_port_name).map_or_else(
                || {
                    Err(OpossumError::Analysis(format!(
                        "did not find distance from predecessor to target port '{port_name}' because it's not in the list of external distances"
                    )))
                },
                |length| Ok(*length),
            )
        } else {
            let idx = self.node_idx_by_uuid(node_id).ok_or_else(|| {
                OpossumError::Analysis(format!("node with id {node_id} not found in graph"))
            })?;

            self.g
                .edges_directed(idx, Direction::Incoming)
                .find(|edge| edge.weight().target_port() == port_name)
                .map(|edge| *edge.weight().distance())
                .ok_or_else(|| {
                    OpossumError::Analysis(format!(
                        "no connection ends at input port '{port_name}', so its distance from the predecessor is unknown"
                    ))
                })
        }
    }

    /// Sets the node isometry of this [`OpticGraph`].
    ///
    /// The node is placed from the first connected input port (in the ports' deterministic declared
    /// order) that carries axis data, turned about the axis by the up direction the axis ray carries.
    /// Every further connected port is only checked against that placement: an inconsistent one is
    /// reported as a warning (with a suggested fix), not an error, and the placement is kept. The
    /// connection into every port read is marked as one whose distance placed the node.
    ///
    /// # Errors
    ///
    /// Returns an [`OpossumError::Analysis`] if:
    /// - The node with the given `node_id` is not found in the graph.
    /// - Determining the distance from the predecessor node fails.
    /// - The incoming light data is not of type [`LightData::Geometric`].
    /// - The incoming ray bundle contains no rays.
    /// - Ray propagation across the distance fails.
    pub fn set_node_isometry(
        &mut self,
        incoming_edges: &LightResult,
        node_id: Uuid,
    ) -> OpmResult<()> {
        let idx = self.node_idx_by_uuid(node_id).ok_or_else(|| {
            OpossumError::Analysis(format!("node with id {node_id} not found in graph"))
        })?;
        // Tolerances that only absorb floating-point noise; any larger deviation is a real
        // inconsistency between two inputs and is reported.
        let angle_tolerance = radian!(1.0e-9);
        let position_tolerance = nanometer!(1.0);
        // The port that placed the node, for the "keeping the placement from ..." hint. `None` means
        // the node was already placed before this call (e.g. an absolute position).
        let mut primary_port: Option<String> = None;
        // Iterate the input ports in their (deterministic) declared order, not in the incoming
        // data's hash order, so the node is always placed from the same port.
        let input_ports = self.g[idx].ports().names(&PortType::Input);
        for port_name in input_ports {
            let Some(incoming) = incoming_edges.get(&port_name) else {
                continue;
            };
            let distance_from_predecessor = self.distance_from_predecessor(node_id, &port_name)?;
            self.mark_placed_by_distance(idx, &port_name);
            let node = &mut self.g[idx];

            if let Some(group) = node.as_any_mut().downcast_mut::<NodeGroup>() {
                group.add_input_port_distance(&port_name, distance_from_predecessor);
            }
            let arriving = self.axis_arriving_at(node_id, &port_name, incoming)?;
            let Some(ray) = arriving.iter().next() else {
                return Err(OpossumError::Analysis(
                    "no rays in this ray bundle. cannot position nodes".into(),
                ));
            };
            let world_frame = ray.to_isometry()?;
            let entrance_frame = self.axis_entrance_frame_of(node_id, &port_name)?;
            if let Some(placed_iso) = self.g[idx].positioning().effective_position().copied() {
                let expected_entrance = placed_iso.append(&entrance_frame);
                if let Some(mismatch) = expected_entrance.axis_mismatch(
                    &world_frame,
                    angle_tolerance,
                    position_tolerance,
                ) {
                    warn_inconsistent_axis(
                        self.g[idx].name(),
                        primary_port.as_deref(),
                        &port_name,
                        distance_from_predecessor,
                        &expected_entrance,
                        &mismatch,
                    );
                }
            } else {
                let node_iso = world_frame.append(&Isometry::new_from_transform(
                    entrance_frame.get_inv_transform(),
                ));
                self.g[idx].set_positioning(NodePositioning::Automatic(Some(node_iso)))?;
                primary_port = Some(port_name.clone());
            }
        }
        Ok(())
    }
    /// Returns the optical axis arriving at an input port of a node, carried from where its
    /// predecessor left it up to where the node sits.
    ///
    /// # Arguments
    ///
    /// * `node_id` - the node the axis arrives at.
    /// * `port_name` - the input port it arrives through.
    /// * `incoming` - the light on the edge into that port.
    ///
    /// # Returns
    ///
    /// The axis bundle with its valid rays propagated by the distance from the predecessor; the
    /// first of them is the axis itself.
    ///
    /// # Errors
    ///
    /// This function returns an error if the light is not geometric, if the distance from the
    /// predecessor cannot be determined or if a ray cannot be propagated.
    pub(crate) fn axis_arriving_at(
        &self,
        node_id: Uuid,
        port_name: &str,
        incoming: &LightData,
    ) -> OpmResult<Rays> {
        let LightData::Geometric(rays) = incoming else {
            return Err(OpossumError::Analysis(
                "expected LightData::Geometric at input port".into(),
            ));
        };
        let distance = self.distance_from_predecessor(node_id, port_name)?;
        let mut arriving = rays.clone();
        for ray in arriving.iter_mut().filter(|ray| ray.valid()) {
            ray.propagate(distance)?;
        }
        Ok(arriving)
    }
    /// Returns the axis entrance frame of input port `port_name` of the node `node_id`.
    ///
    /// This is the local frame from which the optical axis enters the port (see
    /// [`AnalysisRayTrace::axis_entrance_frame`]). It is the identity for ordinary single-input
    /// nodes. For a reference proxy the referenced target answers, since the proxy has no geometry
    /// of its own. Returns the identity if the node cannot be found.
    ///
    /// # Errors
    ///
    /// This function returns an error if the node cannot tell where the axis enters the port.
    pub(super) fn axis_entrance_frame_of(
        &mut self,
        node_id: Uuid,
        port_name: &str,
    ) -> OpmResult<Isometry> {
        let Some(idx) = self.node_idx_by_uuid(node_id) else {
            return Ok(Isometry::identity());
        };
        if let Some(target_uuid) = self.g[idx].referenced_node_id()
            && let Ok(target) = self.reference_target_mut(target_uuid)
        {
            return target.axis_entrance_frame(port_name);
        }
        self.g[idx].axis_entrance_frame(port_name)
    }
    /// Routes outgoing `data` from `port` of the node at `idx`.
    ///
    /// - If an internal outgoing edge starts at `port`, stores `data` on that edge and returns `None`.
    /// - Otherwise, if `port` is mapped to an external output port of this group (respecting graph
    ///   inversion), moves `data` into `group_output` under the external port name and returns `None`.
    /// - Otherwise returns `Some(data)` (an unconnected, unmapped output).
    pub fn set_outgoing_edge_data(
        &mut self,
        idx: NodeIndex,
        port: &str,
        data: LightData,
        group_output: &mut LightResult,
    ) -> Option<LightData> {
        let target_edge_idx = self
            .g
            .edges_directed(idx, Direction::Outgoing)
            .find(|edge| edge.weight().src_port() == port)
            .map(|edge| edge.id());

        if let Some(edge_idx) = target_edge_idx {
            if let Some(light) = self.g.edge_weight_mut(edge_idx) {
                light.set_data(Some(data));
            }
            return None;
        }

        let node_id = self.g[idx].uuid();
        let portmap = if self.is_inverted() {
            &self.input_port_map
        } else {
            &self.output_port_map
        };
        if let Some(ext_port) = portmap.external_port_name(node_id, port) {
            group_output.insert(ext_port, data);
            return None;
        }

        Some(data)
    }

    fn incoming_edges(&self, node_id: Uuid) -> LightResult {
        let node_idx = self.node_idx_by_uuid(node_id).unwrap();
        let edges = self.g.edges_directed(node_idx, Direction::Incoming);

        edges
            .into_iter()
            .filter(|e| e.weight().data().is_some())
            .map(|e| {
                (
                    e.weight().target_port().to_owned(),
                    e.weight().data().cloned().unwrap(),
                )
            })
            .collect::<LightResult>()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        coatings::SplittingConfigBuilder,
        core_optics::{OpticNode, OpticNodeExt, PortType},
        degree,
        light::spectrum_helper::create_he_ne_spec,
        millimeter,
        nodes::{BeamSplitter, Dummy, Lens, NodeReference, SourcePort},
        percent,
        utils::{geom_transformation::Isometry, test_helper::helper::check_logs},
    };
    use approx::assert_abs_diff_eq;
    use num_traits::Zero;

    /// A pass through a reference runs through its target the way the reference is passed,
    /// whatever way an inverted walk has passed the target itself, and leaves the pass through the
    /// target as it was. The target is never turned: its orientation stays as the user set it.
    #[test]
    fn a_reference_pass_runs_through_its_target_like_the_reference() -> OpmResult<()> {
        for (target_inverted, reference_inverted) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut graph = OpticGraph::default();
            let mut target = Dummy::default();
            target.set_inverted(target_inverted)?;
            let target = graph.add_node(target)?;
            let mut reference = NodeReference::from_node(&graph.node(target)?)?;
            reference.set_inverted(reference_inverted)?;
            let reference = graph.add_node(reference)?;
            let idx = graph
                .node_idx_by_uuid(reference)
                .ok_or_else(|| OpossumError::Other("reference not added".into()))?;
            let (passed, turned) = graph.evaluate_node_or_reference(idx, |node| {
                Ok((node.passes_inverted(), node.inverted()))
            })?;
            let case = format!("target {target_inverted}, reference {reference_inverted}");
            assert_eq!(passed, reference_inverted, "pass during the pass: {case}");
            assert_eq!(
                turned, target_inverted,
                "orientation during the pass: {case}"
            );
            let target = graph.node(target)?;
            assert_eq!(
                target.passes_inverted(),
                target_inverted,
                "pass after the pass: {case}"
            );
            assert_eq!(
                target.inverted(),
                target_inverted,
                "orientation after: {case}"
            );
        }
        Ok(())
    }

    /// An inverted walk reverses the pass through each node of a graph, a nested group walking
    /// its own graph the other way too, without turning any node; once the walk ends every node is
    /// passed as before.
    #[test]
    fn an_inverted_walk_reverses_the_passes_but_turns_no_node() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let forward = graph.add_node(Dummy::default())?;
        let mut turned = Dummy::default();
        turned.set_inverted(true)?;
        let turned = graph.add_node(turned)?;
        let group = graph.add_node(NodeGroup::default())?;
        let walks_inverted = |graph: &OpticGraph| -> OpmResult<bool> {
            graph
                .node(group)?
                .as_any()
                .downcast_ref::<NodeGroup>()
                .map(|group| group.graph().is_inverted())
                .ok_or_else(|| OpossumError::Other("not a group".into()))
        };
        let nodes = [(forward, false), (turned, true), (group, false)];
        {
            let walk = InvertGraphGuard::new(&mut graph, true);
            for (id, inverted) in nodes {
                assert_eq!(
                    walk.node(id)?.inverted(),
                    inverted,
                    "turned during the walk"
                );
                assert_eq!(
                    walk.node(id)?.passes_inverted(),
                    !inverted,
                    "passed during the walk"
                );
            }
            assert!(
                walks_inverted(&walk)?,
                "the nested group walks the other way"
            );
        }
        for (id, inverted) in nodes {
            assert_eq!(
                graph.node(id)?.inverted(),
                inverted,
                "turned after the walk"
            );
            assert_eq!(
                graph.node(id)?.passes_inverted(),
                inverted,
                "passed after the walk"
            );
        }
        assert!(
            !walks_inverted(&graph)?,
            "the nested group walks forward again"
        );
        Ok(())
    }

    /// An inverted walk leaves every node where it stands: it reverses the pass through a node,
    /// not its orientation, so the anchor the node is placed and aligned at stays the same.
    #[test]
    fn an_inverted_walk_moves_no_node() -> OpmResult<()> {
        let mut lens = Lens::default();
        lens.set_positioning(NodePositioning::Absolute(Isometry::new(
            millimeter!(1.0, 2.0, 3.0),
            degree!(4.0, 5.0, 6.0),
        )?))?;
        lens.set_alignment(millimeter!(0.5, 0.0, 0.0), degree!(1.0, 0.0, 0.0))?;
        let mut graph = OpticGraph::default();
        let lens = graph.add_node(lens)?;
        let placed = graph.node(lens)?.effective_node_iso()?;
        assert!(placed.is_some());
        let walk = InvertGraphGuard::new(&mut graph, true);
        assert_eq!(walk.node(lens)?.effective_node_iso()?, placed);
        Ok(())
    }

    /// Each input finds the distance of its own connection, also when two outputs of one node
    /// feed two inputs of the same node: here both arms of a beam splitter enter a second one.
    #[test]
    fn each_input_finds_the_distance_of_its_own_connection() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let splitter = graph.add_node(BeamSplitter::default())?;
        let combiner = graph.add_node(BeamSplitter::default())?;
        let (transmitted, reflected) = (millimeter!(30.0), millimeter!(70.0));
        graph.connect_nodes(
            splitter,
            "out1_trans1_refl2",
            combiner,
            "input_1",
            transmitted,
        )?;
        graph.connect_nodes(
            splitter,
            "out2_trans2_refl1",
            combiner,
            "input_2",
            reflected,
        )?;
        assert_eq!(
            graph.distance_from_predecessor(combiner, "input_1")?,
            transmitted
        );
        assert_eq!(
            graph.distance_from_predecessor(combiner, "input_2")?,
            reflected
        );
        Ok(())
    }
    #[test]
    fn analyze_empty() -> OpmResult<()> {
        let mut node = OpticGraph::default();
        let output = node.analyze_energy(&LightResult::default(), &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }

    #[test]
    fn analyze_subtree_warning() -> OpmResult<()> {
        let mut graph = OpticGraph::default();

        let mut dummy = Dummy::default();
        dummy.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let d1 = graph.add_node(dummy)?;

        let mut dummy = Dummy::default();
        dummy.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let d2 = graph.add_node(dummy)?;

        let mut dummy = Dummy::default();
        dummy.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let d3 = graph.add_node(dummy)?;

        let mut dummy = Dummy::default();
        dummy.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let d4 = graph.add_node(dummy)?;

        graph.connect_nodes(d1, "output_1", d2, "input_1", Length::zero())?;
        graph.connect_nodes(d3, "output_1", d4, "input_1", Length::zero())?;

        graph.map_port(d1, &PortType::Input, "input_1", "input_1")?;

        let input = LightResult::default();
        testing_logger::setup();
        graph.analyze_energy(&input, &EnergyConfig::default())?;

        check_logs(
            log::Level::Warn,
            vec!["group contains unconnected sub-trees. Analysis might not be complete."],
        );
        Ok(())
    }

    #[test]
    fn analyze_stale_node() -> OpmResult<()> {
        let mut graph = OpticGraph::default();

        let mut dummy = Dummy::default();
        dummy.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let d1 = graph.add_node(dummy)?;
        let _ = graph.add_node(Dummy::new("stale node"))?;

        graph.map_port(d1, &PortType::Input, "input_1", "input_1")?;

        let mut input = LightResult::default();
        input.insert("input_1".into(), LightData::Fourier);
        testing_logger::setup();

        assert!(
            graph
                .analyze_energy(&input, &EnergyConfig::default())
                .is_ok()
        );

        check_logs(
            log::Level::Warn,
            vec![
                "group contains unconnected sub-trees. Analysis might not be complete.",
                "graph contains stale (completely unconnected) node 'stale node' (dummy). Skipping.",
            ],
        );
        Ok(())
    }

    fn prepare_group() -> OpmResult<OpticGraph> {
        let mut graph = OpticGraph::default();
        let g1_n1 = graph.add_node(Dummy::default())?;
        let g1_n2 = graph.add_node(BeamSplitter::new(
            "test",
            &SplittingConfigBuilder::FixedRatio(percent!(60.0)),
        )?)?;

        graph.map_port(g1_n2, &PortType::Output, "out1_trans1_refl2", "output_1")?;
        graph.map_port(g1_n1, &PortType::Input, "input_1", "input_1")?;
        graph.connect_nodes(g1_n1, "output_1", g1_n2, "input_1", Length::zero())?;

        Ok(graph)
    }

    #[test]
    fn analyze_ok() -> OpmResult<()> {
        let mut graph = prepare_group()?;
        let mut input = LightResult::default();

        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("input_1".into(), input_light.clone());

        let output = graph.analyze_energy(&input, &EnergyConfig::default())?;

        assert!(output.contains_key("output_1"));
        let output = output.get("output_1").unwrap().clone();
        let energy = if let LightData::Energy(s) = output {
            s.total_energy()
        } else {
            panic!()
        };
        assert_abs_diff_eq!(energy, 0.6);

        Ok(())
    }

    #[test]
    fn analyze_wrong_input_data() -> OpmResult<()> {
        let mut graph = prepare_group()?;
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("wrong".into(), input_light.clone());

        let output = graph.analyze_energy(&input, &EnergyConfig::default())?;
        assert!(output.is_empty());

        Ok(())
    }

    #[test]
    fn analyze_inverse() -> OpmResult<()> {
        let mut graph = prepare_group()?;
        let mut input = LightResult::default();

        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        graph.set_is_inverted(true);
        input.insert("output_1".into(), input_light);

        let output = graph.analyze_energy(&input, &EnergyConfig::default());
        assert!(output.is_ok());
        let output = output.unwrap();
        assert!(output.contains_key("input_1"));
        let output = output.get("input_1").unwrap().clone();

        let energy = if let LightData::Energy(s) = output {
            s.total_energy()
        } else {
            panic!()
        };
        assert_abs_diff_eq!(energy, 0.6);

        Ok(())
    }

    #[test]
    fn analyze_inverse_with_src() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let g1_n1 = graph.add_node(SourcePort::default())?;
        let g1_n2 = graph.add_node(Dummy::default())?;

        graph.map_port(g1_n2, &PortType::Output, "output_1", "output_1")?;
        graph.connect_nodes(g1_n1, "output_1", g1_n2, "input_1", Length::zero())?;

        graph.set_is_inverted(true);
        let mut input = LightResult::default();

        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("output_1".into(), input_light);

        let output = graph.analyze_energy(&input, &EnergyConfig::default());
        assert!(output.is_ok());

        Ok(())
    }

    #[test]
    fn set_outgoing_edge_data_routes_edge_mapped_and_leftover() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let splitter = graph.add_node(BeamSplitter::default())?;
        let sink = graph.add_node(Dummy::default())?;
        graph.connect_nodes(splitter, "out1_trans1_refl2", sink, "input_1", Length::zero())?;
        graph.map_port(splitter, &PortType::Output, "out2_trans2_refl1", "ext_out")?;
        graph.map_port(splitter, &PortType::Input, "input_1", "ext_in")?;

        let splitter_idx = graph.node_idx_by_uuid(splitter).unwrap();
        let mut group_output = LightResult::default();

        // 1. Connected internal port -> stored on edge, returns None.
        let leftover = graph.set_outgoing_edge_data(
            splitter_idx,
            "out1_trans1_refl2",
            LightData::Fourier,
            &mut group_output,
        );
        assert!(leftover.is_none());
        assert!(group_output.is_empty());
        assert!(graph.incoming_edges(sink).contains_key("input_1"));

        // 2. Mapped external output port -> moved to group_output, returns None.
        let leftover = graph.set_outgoing_edge_data(
            splitter_idx,
            "out2_trans2_refl1",
            LightData::Fourier,
            &mut group_output,
        );
        assert!(leftover.is_none());
        assert!(group_output.contains_key("ext_out"));

        // 3. Unconnected and unmapped port -> returned as leftover.
        let sink_idx = graph.node_idx_by_uuid(sink).unwrap();
        let leftover =
            graph.set_outgoing_edge_data(sink_idx, "output_1", LightData::Fourier, &mut group_output);
        assert!(leftover.is_some());
        assert_eq!(group_output.len(), 1);

        // 4. Inverted graph routes mapped input ports into group_output.
        let mut inv_output = LightResult::default();
        graph.set_is_inverted(true);
        let mut guard = InvertGraphGuard::new(&mut graph, true);
        let leftover = guard.set_outgoing_edge_data(
            splitter_idx,
            "input_1",
            LightData::Fourier,
            &mut inv_output,
        );
        assert!(leftover.is_none());
        assert!(inv_output.contains_key("ext_in"));

        Ok(())
    }
}
