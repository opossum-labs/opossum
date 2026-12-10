#![warn(missing_docs)]
//! # Node groups
//!
//! A node group is a special type of optical node that can contain other optical nodes (including other groups) and connections between them. It allows to build up complex optical systems in a hierarchical way. The internal structure of a node group can be hidden or shown in the dot format by setting the `expand view` property of the group node. To use a node group from the outside, internal nodes / ports must be mapped to be visible (see [`map_input_port`](NodeGroup::map_input_port()) & [`map_output_port`](NodeGroup::map_output_port()) functions).

use opm_macros_lib::OpmNode;
use schemars::{JsonSchema, Schema, SchemaGenerator};
mod analysis_energy;
mod analysis_ghostfocus;
mod analysis_raytrace;
pub mod optic_graph;
pub mod port_map;
mod positioning_stop;
mod undo;

use crate::{
    analyzers::{
        AnalyzerKind, RayTraceConfig, propagation_strategy::PropagationStrategy,
        raytrace::AnalysisRayTrace,
    },
    core_optics::{
        NodeAttr, NodeAttrExt, OpticNode, OpticPorts, OpticRef, PortType, SurfacePorts,
        node_attr::HasNodeAttr, optic_ref::DeserializedNode,
    },
    error::{OpmResult, OpossumError},
    geometry::Geometry,
    light::{
        LightResult, Rays,
        lightdata::{LightData, light_data_builder::LightDataBuilder},
    },
    nodes::{
        NodeRegistration,
        node_group::optic_graph::delta::{GraphDeletionDelta, GraphDelta, RemovedPortMapping},
    },
    properties::{Properties, Proptype},
    reporting::{
        analysis_report::AnalysisReport,
        node_report::{NodeReport, NodeReportResult},
        report_note::{ReportLevel, ReportNote},
    },
    types::api_types::{NodeMark, PositioningMark},
    utils::geom_transformation::Isometry,
};
pub use optic_graph::{ConnectionInfo, OpticGraph};
pub use positioning_stop::PositioningStop;
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
};
use uom::si::f64::Length;
use uuid::Uuid;

inventory::submit! {
    NodeRegistration::new::<NodeGroup>("group", "group node containing other nodes or groups")
}

#[derive(OpmNode, Debug, Clone)]
#[opm_node("yellow")]
#[manual_analyzable]
/// The basic building block of an optical system. It represents a group of other optical
/// nodes ([`OpticNode`]s) arranged in a (sub)graph.
pub struct NodeGroup {
    node_attr: NodeAttr,
    graph: OpticGraph,
    input_port_distances: BTreeMap<String, Length>,
    accumulated_rays: Vec<HashMap<Uuid, Rays>>,
    ray_ends: Vec<Rays>,
    positioning_stops: Vec<PositioningStop>,
}

impl Analyzable for NodeGroup {
    fn clone_analyzable(&self) -> Box<dyn Analyzable> {
        Box::new(self.clone())
    }
}

impl Default for NodeGroup {
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("group");
        node_attr
            .create_property(
                "expand view",
                "show group fully expanded in dot diagram?",
                false.into(),
            )
            .unwrap();
        Self {
            graph: OpticGraph::default(),
            input_port_distances: BTreeMap::default(),
            node_attr,
            accumulated_rays: Vec::<HashMap<Uuid, Rays>>::new(),
            ray_ends: Vec::<Rays>::new(),
            positioning_stops: Vec::new(),
        }
    }
}

impl NodeGroup {
    /// Creates a new [`NodeGroup`].
    #[must_use]
    pub fn new(name: &str) -> Self {
        let mut group = Self::default();
        group.node_attr.set_name(name);
        group
    }

    /// Returns the expansion flag of this [`NodeGroup`].
    ///
    /// If true, the group expands and the internal nodes of this group are displayed in diagrams.
    /// If false, only the group node itself is displayed.
    ///
    /// # Errors
    /// Returns an error if the property "expand view" does not exist or fails to evaluate as boolean.
    pub fn expand_view(&self) -> OpmResult<bool> {
        self.node_attr.get_property_bool("expand view")
    }

    /// Defines whether a [`NodeGroup`] should be displayed expanded or collapsed in diagrams.
    ///
    /// # Errors
    /// Returns an error if setting the "expand view" property fails.
    pub fn set_expand_view(&mut self, expand_view: bool) -> OpmResult<()> {
        self.node_attr
            .set_property("expand view", expand_view.into())
    }

    /// Add a given [`OpticNode`] to the (sub-)graph of this [`NodeGroup`].
    ///
    /// # Errors
    /// Returns an error if the group is set as inverted or the node already exists.
    pub fn add_node<T: Analyzable + Clone + 'static>(&mut self, node: T) -> OpmResult<Uuid> {
        self.add_node_with_delta(node).map(|(node_id, _)| node_id)
    }

    /// Add a given [`OpticNode`] to the (sub-)graph and return its [`Uuid`] along with
    /// a [`GraphDelta`] for transactional undo tracking.
    ///
    /// # Errors
    /// Returns an error if the group is set as inverted or the node already exists.
    pub fn add_node_with_delta<T: Analyzable + Clone + 'static>(
        &mut self,
        node: T,
    ) -> OpmResult<(Uuid, GraphDelta)> {
        let group_id = self.node_attr().uuid();
        let node_id = self.graph.add_node(node)?;
        self.store_node_uuid_in_rays_bundle(node_id)?;
        let node_ref = self.graph.node(node_id)?;

        let delta = GraphDelta::NodeAdded {
            group_id,
            node_id,
            node: node_ref,
        };
        Ok((node_id, delta))
    }

    /// Adds a node to the graph by reference.
    ///
    /// # Errors
    /// Returns an error if the group is set as inverted.
    pub fn add_node_ref(&mut self, node: OpticRef) -> OpmResult<Uuid> {
        self.add_node_ref_with_delta(node)
            .map(|(node_id, _)| node_id)
    }

    /// Adds a node to the graph by reference and returns its [`Uuid`] along with
    /// a [`GraphDelta`] for transactional undo tracking.
    ///
    /// # Errors
    /// Returns an error if the group is set as inverted.
    pub fn add_node_ref_with_delta(&mut self, node: OpticRef) -> OpmResult<(Uuid, GraphDelta)> {
        let group_id = self.node_attr().uuid();
        let uuid = node.uuid();
        self.graph.add_node_ref(node.clone())?;

        let delta = GraphDelta::NodeAdded {
            group_id,
            node_id: uuid,
            node,
        };
        Ok((uuid, delta))
    }

    /// Delete a node from the graph, along with the connections and port mappings left at ports that are
    /// lost with it.
    ///
    /// # Errors
    /// Returns an error if the node does not exist or the graph is inverted.
    pub fn delete_node(&mut self, node_id: Uuid) -> OpmResult<GraphDelta> {
        let group_id = self.node_attr().uuid();
        let mut deletion_delta = self.graph.delete_node_with_delta(node_id, group_id)?;
        self.graph
            .remove_links_at_lost_ports(group_id, &mut deletion_delta)?;
        Ok(GraphDelta::NodeDeleted(deletion_delta))
    }

    /// Removes the connections and port mappings left at ports that no longer exist, in this group and
    /// all nested ones.
    ///
    /// Whoever takes a port away from a group calls this on the root afterwards: the references to the
    /// group lose the port as well, wherever they are.
    ///
    /// # Returns
    /// The removed connections and port mappings, each mapping after those it depended on; no nodes.
    ///
    /// # Errors
    /// Returns an error if a reference cannot be brought up to date.
    pub fn remove_links_at_lost_ports(&mut self) -> OpmResult<GraphDeletionDelta> {
        let group_id = self.node_attr().uuid();
        let mut removed = GraphDeletionDelta::default();
        self.graph
            .remove_links_at_lost_ports(group_id, &mut removed)?;
        Ok(removed)
    }

    /// Remove a single node from the graph without cascading to reference nodes.
    ///
    /// # Errors
    /// Returns an error if the group is inverted or the node does not exist.
    pub fn remove_node_no_cascade(&mut self, node_id: Uuid) -> OpmResult<()> {
        self.graph.remove_node_no_cascade(node_id)
    }

    /// Recursively collects the UUIDs of all nodes contained in this graph.
    #[must_use]
    pub fn collect_all_contained_node_ids_recursive(&self) -> Vec<Uuid> {
        let mut result = Vec::new();
        for node_ref in self.nodes() {
            let uuid = node_ref.uuid();
            result.push(uuid);
            if let Some(group) = node_ref.as_any().downcast_ref::<Self>() {
                let mut sub_ids = group.collect_all_contained_node_ids_recursive();
                result.append(&mut sub_ids);
            }
        }
        result
    }

    /// Recursively collects all optical node references contained in this graph.
    #[must_use]
    pub fn collect_all_nodes_recursive(&self) -> Vec<OpticRef> {
        let mut result = Vec::new();
        for node_ref in self.nodes() {
            result.push(node_ref.clone());
            if let Some(group) = node_ref.as_any().downcast_ref::<Self>() {
                let mut sub_nodes = group.collect_all_nodes_recursive();
                result.append(&mut sub_nodes);
            }
        }
        result
    }

    /// Executes a closure on every optical node in this group and all nested subgroups recursively.
    pub fn for_each_node_mut(&mut self, f: &mut impl FnMut(&mut OpticRef)) {
        for node in self.graph.g.node_weights_mut() {
            f(node);
            if let Some(group) = node.as_any_mut().downcast_mut::<Self>() {
                group.for_each_node_mut(f);
            }
        }
    }

    /// Rebuild the surfaces of every node in this group and its subgroups from the node's current
    /// properties.
    ///
    /// A property can be changed without its node rebuilding its surfaces: the backend writes it
    /// into the node's attributes directly. An analysis that traces rays calls this first, so it
    /// traces each component as its properties state it now.
    ///
    /// # Errors
    ///
    /// This function returns an error if a node cannot build its surfaces.
    pub fn rebuild_surfaces(&mut self) -> OpmResult<()> {
        let mut result = Ok(());
        self.for_each_node_mut(&mut |node| {
            if result.is_ok() {
                result = node.update_surfaces();
            }
        });
        result
    }

    /// Returns the hierarchy of `node_id`: the node itself, then every group enclosing it, up to
    /// this group, each with its name.
    ///
    /// It only borrows the nodes it walks past, so checks that ask it about many nodes on every
    /// edit stay cheap.
    ///
    /// # Arguments
    ///
    /// * `node_id` - the uuid of the node whose hierarchy is wanted.
    ///
    /// # Returns
    ///
    /// The `(uuid, name)` pairs from `node_id` up to this group; only this group if `node_id` names it.
    ///
    /// # Errors
    ///
    /// Returns [`OpossumError::OpticScenery`] if `node_id` is neither this group nor a node inside it.
    pub fn get_node_hierarchy_bottom_up(&self, node_id: Uuid) -> OpmResult<Vec<(Uuid, String)>> {
        self.find_node_hierarchy(node_id).ok_or_else(|| {
            OpossumError::OpticScenery(format!(
                "node with id {node_id} is not part of group '{}'",
                self.node_attr().name()
            ))
        })
    }

    /// Recursive worker behind [`get_node_hierarchy_bottom_up`](Self::get_node_hierarchy_bottom_up):
    /// the same hierarchy, or `None` if `node_id` is not part of this group.
    fn find_node_hierarchy(&self, node_id: Uuid) -> Option<Vec<(Uuid, String)>> {
        let mut hierarchy = if self.node_attr().uuid() == node_id {
            Vec::new()
        } else {
            self.graph.nodes().into_iter().find_map(|node| {
                node.as_any().downcast_ref::<Self>().map_or_else(
                    || {
                        (node.uuid() == node_id)
                            .then(|| vec![(node_id, node.node_attr().name().to_string())])
                    },
                    |group| group.find_node_hierarchy(node_id),
                )
            })?
        };
        hierarchy.push((self.node_attr().uuid(), self.node_attr().name().to_string()));
        Some(hierarchy)
    }

    /// Returns the name of the node `node_id` behind the names of the groups around it, top-down
    /// and joined by ` / `, e.g. `Amps / Amp 3 / disk A`; the name of this group is left out.
    ///
    /// A report names a node this way, since nodes in different groups may share a name.
    ///
    /// # Arguments
    ///
    /// * `node_id` - the node: a node in this group, however deep.
    ///
    /// # Returns
    ///
    /// The path of the node; its bare name for a node of this group, empty for this group itself.
    ///
    /// # Errors
    ///
    /// Returns [`OpossumError::OpticScenery`] if neither this group nor a group in it holds the
    /// node.
    pub fn node_path(&self, node_id: Uuid) -> OpmResult<String> {
        let hierarchy = self.get_node_hierarchy_bottom_up(node_id)?;
        let names = hierarchy
            .iter()
            .rev()
            .skip(1)
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>();
        Ok(names.join(" / "))
    }

    /// Checks that a reference to `target_id` may live in the group `home_group_id`.
    ///
    /// A reference reaches only the nodes of its own group and of the groups nested in it, so the
    /// target must lie inside the home group; and the home group must not be the target or lie
    /// inside it, or the target would contain its own reference. Creating, moving and saving a
    /// reference all ask this one question, so the rule and its messages live here.
    ///
    /// # Arguments
    ///
    /// * `target_id` - the uuid of the node the reference refers to.
    /// * `home_group_id` - the uuid of the group that holds, or is to hold, the reference.
    ///
    /// # Errors
    ///
    /// Returns [`OpossumError::OpticGroup`] if the home group is the target or lies inside it, or if
    /// the target does not lie inside the home group; [`OpossumError::OpticScenery`] if either uuid
    /// is not part of this group.
    pub fn check_reference_placement(&self, target_id: Uuid, home_group_id: Uuid) -> OpmResult<()> {
        self.reference_placement_problem(target_id, home_group_id)?
            .map_or(Ok(()), |problem| Err(OpossumError::OpticGroup(problem)))
    }

    /// Worker behind [`check_reference_placement`](Self::check_reference_placement): what is wrong
    /// with a reference to `target_id` in `home_group_id`, as plain text, or `None` if nothing is.
    ///
    /// # Errors
    ///
    /// Returns [`OpossumError::OpticScenery`] if either uuid is not part of this group.
    fn reference_placement_problem(
        &self,
        target_id: Uuid,
        home_group_id: Uuid,
    ) -> OpmResult<Option<String>> {
        let home = self.get_node_hierarchy_bottom_up(home_group_id)?;
        let target = self.get_node_hierarchy_bottom_up(target_id)?;
        if home.iter().any(|(id, _)| *id == target_id) {
            return Ok(Some(format!(
                "a reference to '{}' cannot be placed in '{}', which is that node itself or lies inside it",
                hierarchy_path(&target),
                hierarchy_path(&home)
            )));
        }
        if !target.iter().any(|(id, _)| *id == home_group_id) {
            return Ok(Some(format!(
                "a reference in '{}' cannot reach '{}': a reference only reaches nodes in its own group and in the groups nested inside it",
                hierarchy_path(&home),
                hierarchy_path(&target)
            )));
        }
        Ok(None)
    }

    /// Returns every reference in this group's tree that cannot reach the node it refers to,
    /// together with what is wrong with it.
    ///
    /// A reference is listed if its target lies outside the group holding it, if that group lies
    /// inside its target (see [`check_reference_placement`](Self::check_reference_placement)), or if
    /// its target is not part of the model at all. The editor compares this list before and after
    /// an operation, so the operation can be refused if it adds to it.
    ///
    /// # Returns
    ///
    /// `(reference uuid, problem)` pairs, depth first in the order the nodes were added; empty if
    /// every reference can reach its target.
    #[must_use]
    pub fn unresolvable_references(&self) -> Vec<(Uuid, String)> {
        let mut unresolvable = Vec::new();
        self.collect_unresolvable_references(self, &mut unresolvable);
        unresolvable
    }

    /// Recursive worker behind [`unresolvable_references`](Self::unresolvable_references): checks
    /// the references directly in this group against the whole model `root`, then descends.
    fn collect_unresolvable_references(&self, root: &Self, unresolvable: &mut Vec<(Uuid, String)>) {
        let home_group_id = self.node_attr().uuid();
        for node in self.graph.nodes() {
            if let Some(target_id) = node.referenced_node_id() {
                let problem = root
                    .reference_placement_problem(target_id, home_group_id)
                    .unwrap_or_else(|_| {
                        Some(format!(
                            "the node it refers to (id {target_id}) is not part of the model"
                        ))
                    });
                if let Some(problem) = problem {
                    unresolvable.push((node.uuid(), format!("'{}': {problem}", node.name())));
                }
            }
            if let Some(group) = node.as_any().downcast_ref::<Self>() {
                group.collect_unresolvable_references(root, unresolvable);
            }
        }
    }

    /// Checks that every reference in this group's tree can reach the node it refers to.
    ///
    /// Saving a model and analyzing it call this, so a model with a reference that cannot be
    /// resolved is refused before it is written or placed, not halfway through an analysis.
    ///
    /// # Errors
    ///
    /// Returns [`OpossumError::OpticGroup`] naming every such reference and what is wrong with it
    /// (see [`unresolvable_references`](Self::unresolvable_references)).
    pub fn validate_references(&self) -> OpmResult<()> {
        let unresolvable = self.unresolvable_references();
        if unresolvable.is_empty() {
            return Ok(());
        }
        let list = unresolvable
            .iter()
            .map(|(_, problem)| problem.as_str())
            .collect::<Vec<_>>()
            .join("\n  - ");
        Err(OpossumError::OpticGroup(format!(
            "the model contains references that cannot reach the node they refer to:\n  - {list}"
        )))
    }

    fn store_node_uuid_in_rays_bundle(&mut self, node_id: Uuid) -> OpmResult<()> {
        let node_ref = self.graph.node_mut(node_id)?;
        let Ok(node_props) = node_ref.node_attr().get_property("light data") else {
            return Ok(());
        };
        let node_props = node_props.clone();
        if let Proptype::LightData(Some(LightData::Geometric(rays))) = node_props {
            let mut new_rays = rays;
            new_rays.set_node_origin_uuid(node_id);
            node_ref.node_attr_mut().set_property(
                "light data",
                LightDataBuilder::Geometric(new_rays.into()).into(),
            )?;
        }
        Ok(())
    }

    /// Return a reference to the optical node specified by its [`Uuid`].
    ///
    /// # Errors
    /// Returns [`OpossumError::OpticScenery`] if the node does not exist.
    pub fn node(&self, node_id: Uuid) -> OpmResult<OpticRef> {
        if node_id == self.node_attr.uuid() {
            Ok(OpticRef::new(Box::new(self.clone())))
        } else {
            self.graph.node(node_id)
        }
    }

    /// Return `true` if a node with the given [`Uuid`] exists in the graph.
    #[must_use]
    pub fn exists(&self, node_id: Uuid) -> bool {
        self.node_recursive(node_id).is_ok()
    }

    /// Return a reference to the node specified by `node_id` and the UUID of its parent group.
    ///
    /// # Errors
    /// Returns [`OpossumError::OpticScenery`] if the node does not exist.
    pub fn node_recursive(&self, node_id: Uuid) -> OpmResult<(OpticRef, Uuid)> {
        self.graph.node_recursive(node_id, self.node_attr().uuid())
    }

    /// Return the UUID of the group holding the node `node_id`, or `node_id` itself if it names this
    /// group: the root has no parent to report, so it stands in for its own.
    ///
    /// # Errors
    /// Returns [`OpossumError::OpticScenery`] if the node does not exist.
    pub fn parent_group_id_or_self(&self, node_id: Uuid) -> OpmResult<Uuid> {
        if node_id == self.node_attr().uuid() {
            Ok(node_id)
        } else {
            Ok(self.node_recursive(node_id)?.1)
        }
    }

    /// Execute a read-only operation on the `NodeGroup` identified by `node_id`.
    ///
    /// # Errors
    /// Returns an error if the node does not exist, cannot be downcast.
    pub fn with_group_node<R>(&self, node_id: Uuid, f: impl FnOnce(&Self) -> R) -> OpmResult<R> {
        if self.node_attr().uuid() == node_id {
            return Ok(f(self));
        }
        let (node_ref, _) = self.node_recursive(node_id)?;
        let Some(group) = node_ref.as_any().downcast_ref::<Self>() else {
            return Err(OpossumError::Other("could not cast to NodeGroup".into()));
        };
        Ok(f(group))
    }

    /// Execute a mutable operation on the `NodeGroup` identified by `node_id`.
    ///
    /// # Errors
    /// Returns an error if the node does not exist, cannot be downcast.
    pub fn with_group_node_mut<R>(
        &mut self,
        node_id: Uuid,
        f: impl FnOnce(&mut Self) -> R,
    ) -> OpmResult<R> {
        if self.node_attr().uuid() == node_id {
            return Ok(f(self));
        }
        let node_ref = self.graph.node_recursive_mut(node_id)?;
        let Some(group) = node_ref.as_any_mut().downcast_mut::<Self>() else {
            return Err(OpossumError::Other("could not cast to NodeGroup".into()));
        };
        Ok(f(group))
    }

    /// Execute a mutable operation on the optical node identified by `node_id`.
    ///
    /// # Errors
    /// Returns an error if the node cannot be found in the graph.
    pub fn with_node_mut<R>(
        &mut self,
        node_id: Uuid,
        f: impl FnOnce(&mut dyn Analyzable) -> R,
    ) -> OpmResult<R> {
        if self.node_attr().uuid() == node_id {
            return Ok(f(self));
        }
        let node_ref = self.graph.node_recursive_mut(node_id)?;
        Ok(f(&mut **node_ref))
    }

    /// Sets whether the node `node_id` is passed inverted, as the user's `Invert Node` does.
    ///
    /// A group cannot be inverted yet; a reference to it is inverted instead. Setting an inverted
    /// group from an older file back to forward stays allowed. The flag is set through
    /// [`OpticNode::set_inverted`], so a group also turns its graph back.
    ///
    /// # Errors
    /// Returns an error if `node_id` is unknown or if `inverted` is `true` for a group.
    pub fn invert_node(&mut self, node_id: Uuid, inverted: bool) -> OpmResult<()> {
        self.with_node_mut(node_id, |node| {
            if inverted && node.as_any().is::<Self>() {
                return Err(OpossumError::OpticGroup(format!(
                    "group '{}' cannot be inverted; invert a reference to it instead",
                    node.name()
                )));
            }
            node.set_inverted(inverted)
        })?
    }

    /// Execute a mutable operation on the `NodeAttr` of the node identified by `node_id`.
    ///
    /// # Errors
    /// Returns an error if the node cannot be found in the graph.
    pub fn with_node_attr_mut<R>(
        &mut self,
        node_id: Uuid,
        f: impl FnOnce(&mut NodeAttr) -> R,
    ) -> OpmResult<R> {
        if self.node_attr().uuid() == node_id {
            return Ok(f(self.node_attr_mut()));
        }
        let node_ref = self.graph.node_recursive_mut(node_id)?;
        Ok(f(node_ref.node_attr_mut()))
    }

    /// Execute a read-only operation with the `NodeAttr` of the node identified by `node_id`.
    ///
    /// # Errors
    /// Returns an error if the node cannot be found in the graph.
    pub fn with_node_attr<R>(&self, node_id: Uuid, f: impl FnOnce(&NodeAttr) -> R) -> OpmResult<R> {
        if self.node_attr().uuid() == node_id {
            return Ok(f(self.node_attr()));
        }
        let (node_ref, _) = self.node_recursive(node_id)?;
        Ok(f(node_ref.node_attr()))
    }

    /// Returns all nodes of this [`NodeGroup`].
    #[must_use]
    pub fn nodes(&self) -> Vec<&OpticRef> {
        self.graph.nodes()
    }

    /// Returns all node connections of this [`NodeGroup`].
    #[must_use]
    pub fn connections(&self) -> Vec<ConnectionInfo> {
        self.graph.connections()
    }

    /// Returns the number of nodes of this [`NodeGroup`].
    #[must_use]
    pub fn nr_of_nodes(&self) -> usize {
        self.graph.node_count()
    }

    /// Connect two optical nodes within this [`NodeGroup`].
    ///
    /// # Errors
    /// Returns an error if ports are already connected, mapped, or form a cycle.
    pub fn connect_nodes(
        &mut self,
        src_id: Uuid,
        src_port: &str,
        target_id: Uuid,
        target_port: &str,
        distance: Length,
    ) -> OpmResult<GraphDelta> {
        if !self
            .graph()
            .port_map(&PortType::Input)
            .assigned_ports_for_node(target_id)
            .is_empty()
        {
            return Err(OpossumError::OpticPort(format!(
                "Cannot connect node, as port '{target_port}' of node {} is already mapped!",
                target_id.as_simple()
            )));
        }
        if !self
            .graph()
            .port_map(&PortType::Output)
            .assigned_ports_for_node(src_id)
            .is_empty()
        {
            return Err(OpossumError::OpticPort(format!(
                "Cannot connect node, as port '{src_port}' of node {} is already mapped!",
                src_id.as_simple()
            )));
        }

        let group_id = self.node_attr().uuid();
        let mut displaced_port_mappings = Vec::new();

        if let Some(ext_name) = self
            .graph()
            .port_map(&PortType::Output)
            .external_port_name(src_id, src_port)
        {
            displaced_port_mappings.push(RemovedPortMapping {
                group_id,
                port_type: PortType::Output,
                external_name: ext_name,
                internal_node_id: src_id,
                internal_port_name: src_port.to_string(),
            });
        }
        if let Some(ext_name) = self
            .graph()
            .port_map(&PortType::Input)
            .external_port_name(target_id, target_port)
        {
            displaced_port_mappings.push(RemovedPortMapping {
                group_id,
                port_type: PortType::Input,
                external_name: ext_name,
                internal_node_id: target_id,
                internal_port_name: target_port.to_string(),
            });
        }

        self.graph
            .connect_nodes(src_id, src_port, target_id, target_port, distance)?;

        let connection = ConnectionInfo {
            src_id,
            src_port: src_port.to_string(),
            target_id,
            target_port: target_port.to_string(),
            distance,
        };

        Ok(GraphDelta::NodesConnected {
            group_id,
            connection,
            displaced_port_mappings,
        })
    }

    /// Disconnect two optical nodes within this [`NodeGroup`].
    ///
    /// # Errors
    /// Returns an error if the node or connection does not exist.
    pub fn disconnect_nodes(&mut self, src_id: Uuid, src_port: &str) -> OpmResult<GraphDelta> {
        let group_id = self.node_attr().uuid();
        let connection = self
            .graph
            .get_outgoing_connection_info_of_node(src_id)
            .into_iter()
            .find(|conn| conn.src_port == src_port)
            .ok_or_else(|| {
                OpossumError::OpticScenery(format!(
                    "source node {src_id} with port <{src_port}> is not connected"
                ))
            })?;

        self.graph.disconnect_nodes(src_id, src_port)?;

        Ok(GraphDelta::NodesDisconnected {
            group_id,
            connection,
        })
    }

    /// Update the distance of an already existing connection.
    ///
    /// # Errors
    /// Returns an error if the connection does not exist.
    pub fn update_connection_distance(
        &mut self,
        src_id: Uuid,
        src_port: &str,
        distance: Length,
    ) -> OpmResult<GraphDelta> {
        let group_id = self.node_attr().uuid();
        let connection = self
            .graph
            .get_outgoing_connection_info_of_node(src_id)
            .into_iter()
            .find(|conn| conn.src_port == src_port)
            .ok_or_else(|| {
                OpossumError::OpticScenery(format!(
                    "source node {src_id} with port <{src_port}> is not connected"
                ))
            })?;

        let old_distance = connection.distance;
        self.graph
            .update_connection_distance(src_id, src_port, distance)?;

        Ok(GraphDelta::ConnectionDistanceChanged {
            group_id,
            src_id,
            src_port: src_port.to_string(),
            old_distance,
            new_distance: distance,
        })
    }

    /// Map an input port of an internal node to an external port of the group.
    ///
    /// # Errors
    /// Returns an error if the external port is already assigned or internal port is invalid.
    pub fn map_input_port(
        &mut self,
        input_node: Uuid,
        internal_name: &str,
        external_name: &str,
    ) -> OpmResult<GraphDelta> {
        let group_id = self.node_attr().uuid();
        self.graph
            .map_port(input_node, &PortType::Input, internal_name, external_name)?;

        Ok(GraphDelta::PortMapped(RemovedPortMapping {
            group_id,
            port_type: PortType::Input,
            external_name: external_name.to_string(),
            internal_node_id: input_node,
            internal_port_name: internal_name.to_string(),
        }))
    }

    /// Map an output port of an internal node to an external port of the group.
    ///
    /// # Errors
    /// Returns an error if the external port is already assigned or internal port is invalid.
    pub fn map_output_port(
        &mut self,
        output_node: Uuid,
        internal_name: &str,
        external_name: &str,
    ) -> OpmResult<GraphDelta> {
        let group_id = self.node_attr().uuid();
        self.graph
            .map_port(output_node, &PortType::Output, internal_name, external_name)?;

        Ok(GraphDelta::PortMapped(RemovedPortMapping {
            group_id,
            port_type: PortType::Output,
            external_name: external_name.to_string(),
            internal_node_id: output_node,
            internal_port_name: internal_name.to_string(),
        }))
    }

    /// Remove a port mapping and return a [`GraphDelta`] for undo support.
    ///
    /// # Errors
    /// Returns an error if the port mapping does not exist.
    pub fn remove_mapped_port(
        &mut self,
        external_name: &str,
        port_type: PortType,
    ) -> OpmResult<GraphDelta> {
        let group_id = self.node_attr().uuid();
        let (target_id, target_port) = self
            .graph
            .port_map(&port_type)
            .get(external_name)
            .cloned()
            .ok_or_else(|| {
                OpossumError::OpticPort(format!(
                    "port mapping '{external_name}' not found for removal"
                ))
            })?;

        self.graph.remove_mapped_port(external_name, port_type);

        Ok(GraphDelta::PortUnmapped(RemovedPortMapping {
            group_id,
            port_type,
            external_name: external_name.to_string(),
            internal_node_id: target_id,
            internal_port_name: target_port,
        }))
    }

    /// Stores the predecessor distance for an external input port during positioning.
    pub fn add_input_port_distance(&mut self, port_name: &str, distance: Length) {
        self.input_port_distances
            .insert(port_name.to_string(), distance);
    }

    /// Returns a mutable reference to the underlying [`OpticGraph`].
    pub const fn graph_mut(&mut self) -> &mut OpticGraph {
        &mut self.graph
    }

    /// Returns a shared reference to the underlying [`OpticGraph`].
    #[must_use]
    pub const fn graph(&self) -> &OpticGraph {
        &self.graph
    }

    /// Generate an [`AnalysisReport`] for this group.
    ///
    /// # Errors
    /// Returns an error if topological sorting or sub-node reporting fails.
    pub fn toplevel_report(&self, analyzer: AnalyzerKind) -> OpmResult<AnalysisReport> {
        let mut analysis_report = AnalysisReport::default();
        analysis_report.set_scenery(self.clone());

        if !self.graph.is_single_tree() {
            analysis_report.add_note(ReportNote::new(
                ReportLevel::Warning,
                "The system contains unconnected sub-trees. Analysis might not be complete.",
            ));
        }
        let sorted = self.graph.topologically_sorted()?;
        for idx in sorted {
            let node_ref = self.graph.node_by_idx(idx)?;
            let uuid = node_ref.uuid();
            if self.graph.is_stale_node(uuid)? {
                analysis_report.add_note(ReportNote::new(
                    ReportLevel::Warning,
                    &format!(
                        "Node '{}' is unconnected and was skipped during analysis.",
                        node_ref.name()
                    ),
                ));
            } else {
                let uuid_str = uuid.as_simple().to_string();
                match node_ref.node_report(&uuid_str, analyzer)? {
                    NodeReportResult::Report(node_report) => {
                        analysis_report.add_node_report(node_report);
                    }
                    NodeReportResult::Incompatible(note) => {
                        analysis_report.add_note(note);
                    }
                    NodeReportResult::None => {}
                }
            }
        }
        Ok(analysis_report)
    }

    /// Returns the ray bundles that exited this group through unconnected, unmapped output ports.
    ///
    /// Bundles are only collected by walks
    /// ([`analyze`](crate::analyzers::raytrace::AnalysisRayTrace::analyze) or
    /// [`calc_node_positions`](crate::analyzers::raytrace::AnalysisRayTrace::calc_node_positions))
    /// run with [`RayTraceConfig::collect_ray_ends`](crate::analyzers::RayTraceConfig::collect_ray_ends)
    /// set; otherwise this list stays empty. Every such walk *appends*: a group that light passes
    /// twice in one run (e.g. via two references) keeps the ends of both passes. Set the flag only
    /// on a fresh copy of a model, e.g. one created from its file string — the list is never
    /// saved, so such a copy starts empty.
    ///
    /// The returned list contains this group's own ray ends first, followed by the ray ends of
    /// nested [`NodeGroup`] nodes in node-index order.  An inner group contributes its ends
    /// only when its output ports are **not** mapped to the parent's external output ports; a
    /// mapped port's data flows out through the parent chain and is **not** duplicated here.
    ///
    /// **Limitation**: light that enters a node with no output port at all is not recorded —
    /// the last propagation leg to that absorbing node is missing from this list.
    #[must_use]
    pub fn ray_ends(&self) -> Vec<&Rays> {
        let mut result: Vec<&Rays> = self.ray_ends.iter().collect();
        for node_ref in self.nodes() {
            if let Some(group) = node_ref.as_any().downcast_ref::<Self>() {
                result.extend(group.ray_ends());
            }
        }
        result
    }

    /// Takes the ray bundles collected at open output ports out of this group and the groups nested
    /// in it, leaving them empty, so a later walk on the same copy starts without them.
    ///
    /// # Returns
    ///
    /// The bundles in the order [`ray_ends`](NodeGroup::ray_ends) lists them.
    pub fn take_ray_ends(&mut self) -> Vec<Rays> {
        self.take_from_every_group(|group| &mut group.ray_ends)
    }

    /// Takes the stops the positioning runs of this group and of the groups nested in it noted
    /// (see [`OpticGraph::calc_node_positions`]) out of them, leaving them empty, so the
    /// positioning run of a copy can hand them out (see
    /// [`PositioningRun`](crate::opm_document::PositioningRun)).
    ///
    /// # Returns
    ///
    /// This group's stops first, followed by those of nested groups in node-index order.
    pub fn take_positioning_stops(&mut self) -> Vec<PositioningStop> {
        self.take_from_every_group(|group| &mut group.positioning_stops)
    }

    /// Takes what `list` names out of this group and the groups nested in it, leaving it empty:
    /// the walk [`take_ray_ends`](Self::take_ray_ends) and
    /// [`take_positioning_stops`](Self::take_positioning_stops) share.
    ///
    /// # Arguments
    ///
    /// - `list`: the list of a group to take out
    ///
    /// # Returns
    ///
    /// This group's entries first, followed by those of nested groups in node-index order.
    fn take_from_every_group<T>(&mut self, list: fn(&mut Self) -> &mut Vec<T>) -> Vec<T> {
        let mut result = std::mem::take(list(self));
        for node in self.graph.g.node_weights_mut() {
            if let Some(group) = node.as_any_mut().downcast_mut::<Self>() {
                result.extend(group.take_from_every_group(list));
            }
        }
        result
    }

    /// Returns the connections of this group and of the groups nested in it whose distance placed
    /// a node in the last positioning run (see
    /// [`OpticGraph::connections_placing_by_distance`]).
    ///
    /// # Returns
    ///
    /// This group's connections first, followed by those of nested groups in node-index order.
    #[must_use]
    pub fn connections_placing_by_distance(&self) -> Vec<ConnectionInfo> {
        let mut result = self.graph.connections_placing_by_distance();
        for node_ref in self.nodes() {
            if let Some(group) = node_ref.as_any().downcast_ref::<Self>() {
                result.extend(group.connections_placing_by_distance());
            }
        }
        result
    }

    /// Returns where each node of this group and of the groups nested in it is placed: its
    /// placement without its alignment - what an absolute position of the node states - or `None`
    /// if it is not placed. A positioning run hands them out (see
    /// [`PositioningRun::placements`](crate::opm_document::PositioningRun::placements)).
    ///
    /// # Returns
    ///
    /// One entry per node, in node-index order, the nodes of a nested group right after it.
    #[must_use]
    pub fn placements(&self) -> Vec<(Uuid, Option<Isometry>)> {
        let mut result = Vec::new();
        for node_ref in self.nodes() {
            result.push((
                node_ref.uuid(),
                node_ref.positioning().effective_position().copied(),
            ));
            if let Some(group) = node_ref.as_any().downcast_ref::<Self>() {
                result.extend(group.placements());
            }
        }
        result
    }

    /// Returns whether every node of this group and of the groups nested in it is placed (see
    /// [`NodeGroup::placements`]). A positioning run asks it of a group whose handling failed: if
    /// nothing in it is left unplaced, the run goes on.
    #[must_use]
    pub fn every_node_placed(&self) -> bool {
        self.placements()
            .iter()
            .all(|(_, placement)| placement.is_some())
    }

    /// Marks what the last positioning run left wrong in this group and the groups nested in it:
    /// a node a stop names as stopped, with the reason of that stop, a node the run did not place
    /// as unplaced, and a group with the worse of its own mark and those of the nodes it holds.
    /// A stopped group takes the reason of the first stop it holds rather than its own, which only
    /// wraps it. The editor highlights these marks (see
    /// [`PositioningRun::marks`](crate::opm_document::PositioningRun::marks)).
    ///
    /// # Arguments
    ///
    /// - `stops`: where the run lost the optical axis, see [`NodeGroup::take_positioning_stops`]
    /// - `marks`: receives one entry per marked node, the nodes of a nested group before it
    ///
    /// # Returns
    ///
    /// The worst mark of the nodes of this group with its reason, or `None` if the run left
    /// nothing wrong here.
    pub(crate) fn positioning_marks(
        &self,
        stops: &[PositioningStop],
        marks: &mut Vec<NodeMark>,
    ) -> Option<ReasonedMark> {
        let mut worst = None;
        for node_ref in self.nodes() {
            let uid = node_ref.uuid();
            let own = stops.iter().find(|stop| stop.node() == uid).map_or_else(
                || {
                    node_ref
                        .positioning()
                        .effective_position()
                        .is_none()
                        .then_some((PositioningMark::Unplaced, None))
                },
                |stop| Some((PositioningMark::Stopped, Some(stop.reason().to_string()))),
            );
            let held = node_ref
                .as_any()
                .downcast_ref::<Self>()
                .and_then(|group| group.positioning_marks(stops, marks));
            if let Some((mark, reason)) = worse(held, own) {
                marks.push(NodeMark {
                    uid,
                    mark,
                    reason: reason.clone(),
                });
                worst = worse(worst, Some((mark, reason)));
            }
        }
        worst
    }

    /// Returns a reference to the accumulated rays after ghost focus analysis.
    #[must_use]
    pub const fn accumulated_rays(&self) -> &Vec<HashMap<Uuid, Rays>> {
        &self.accumulated_rays
    }

    /// Adds a ray bundle to the accumulated rays at `bounce` level.
    pub fn add_to_accumulated_rays(&mut self, rays: &Rays, bounce: usize) {
        if self.accumulated_rays.len() <= bounce {
            let mut hashed_rays = HashMap::<Uuid, Rays>::new();
            hashed_rays.insert(rays.uuid(), rays.clone());
            self.accumulated_rays.push(hashed_rays);
        } else {
            self.accumulated_rays[bounce].insert(rays.uuid(), rays.clone());
        }
    }

    /// Clears the data stored on all edges in this graph.
    pub fn clear_edges(&mut self) {
        self.graph.clear_edges();
    }

    /// Sets the underlying [`OpticGraph`].
    pub fn set_graph(&mut self, graph: OpticGraph) {
        self.graph = graph;
    }

    /// Find all source ports in the graph recursively.
    ///
    /// # Errors
    /// Returns an error if querying subgraphs fails.
    pub fn find_source_ports(&self) -> OpmResult<Vec<Uuid>> {
        self.graph.find_source_ports()
    }
    /// Clears the cached runtime isometry on all automatically positioned nodes
    /// across this group and any nested sub-groups. The stops an earlier positioning run noted
    /// are forgotten with them.
    pub fn clear_cached_positions(&mut self) {
        self.node_attr_mut().clear_cached_position();
        self.positioning_stops.clear();
        self.graph.clear_cached_positions();
    }
    /// Positions this group anew along its optical axis: forgets where its automatic nodes were
    /// placed before, rebuilds their surfaces - an edit changes a node's position or properties
    /// without rebuilding them - and places every node from the source ports on.
    ///
    /// An analysis and a drawing both place the model through it, so both see the same placement.
    ///
    /// # Arguments
    ///
    /// - `config`: the configuration of the positioning run, see
    ///   [`OpmDocument::positioning_config`](crate::opm_document::OpmDocument::positioning_config)
    ///
    /// # Errors
    ///
    /// This function returns an error if a node cannot rebuild its surfaces or the optical axis
    /// cannot be traced through the group.
    pub fn reposition(&mut self, config: &RayTraceConfig) -> OpmResult<()> {
        self.clear_cached_positions();
        self.rebuild_surfaces()?;
        AnalysisRayTrace::calc_node_positions(self, LightResult::default(), config).map(|_| ())
    }
}

/// A positioning mark with the reason of the stop that gave it, if a stop did (see [`NodeMark`]).
pub(crate) type ReasonedMark = (PositioningMark, Option<String>);

/// Returns the worse of two marks, `first` on a tie: of several stops, the first one gives the
/// reason.
fn worse(first: Option<ReasonedMark>, other: Option<ReasonedMark>) -> Option<ReasonedMark> {
    match (first, other) {
        (Some(first), Some(other)) if other.0 > first.0 => Some(other),
        (first, other) => first.or(other),
    }
}

impl OpticNode for NodeGroup {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(None)
    }
    fn ports(&self) -> OpticPorts {
        let mut ports = OpticPorts::new();
        for p in self.graph.port_map(&PortType::Input).port_names() {
            ports.add(&PortType::Input, &p).unwrap();
        }
        for p in self.graph.port_map(&PortType::Output).port_names() {
            ports.add(&PortType::Output, &p).unwrap();
        }
        if self.graph.is_inverted() {
            ports.set_inverted(true);
        }
        ports
    }

    fn after_deserialization_hook(&mut self) -> OpmResult<()> {
        self.graph.set_is_inverted(self.node_attr.inverted());
        Ok(())
    }

    fn node_report(&self, uuid: &str, analyzer: AnalyzerKind) -> OpmResult<NodeReportResult> {
        let mut group_props = Properties::default();
        for node in self.graph.nodes() {
            let sub_uuid = node.uuid().as_simple().to_string();
            if let NodeReportResult::Report(node_report) = node.node_report(&sub_uuid, analyzer)? {
                let node_name = node.name();
                if !group_props.contains(node_name) {
                    group_props.create(node_name, "", node_report.into())?;
                }
            }
        }
        if group_props.is_empty() {
            Ok(NodeReportResult::None)
        } else {
            Ok(NodeReportResult::Report(NodeReport::new(
                self.node_type(),
                self.name(),
                uuid,
                group_props,
            )))
        }
    }

    fn set_inverted(&mut self, inverted: bool) -> OpmResult<()> {
        self.graph.set_is_inverted(inverted);
        self.node_attr_mut().set_inverted(inverted);
        Ok(())
    }

    /// A group passed the other way walks its graph the other way too.
    fn reverse_pass(&mut self) {
        self.node_attr_mut().reverse_pass();
        self.graph.set_is_inverted(self.node_attr.passes_inverted());
    }

    /// A group follows the ray tubes if one of its nodes does.
    fn needs_ray_tubes(&self) -> bool {
        self.graph
            .g
            .node_weights()
            .any(|node| node.needs_ray_tubes())
    }

    fn reset_data(&mut self) {
        for node in self.graph.g.node_weights_mut() {
            node.reset_data();
        }
        self.accumulated_rays = Vec::<HashMap<Uuid, Rays>>::new();
    }

    fn prepare_volume(&mut self, strategy: &dyn PropagationStrategy) -> OpmResult<()> {
        for node in self.graph.g.node_weights_mut() {
            node.prepare_volume(strategy)?;
        }
        Ok(())
    }

    /// The nodes inside a group have the surfaces; the group has none of its own.
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::NONE
    }
    fn update_surfaces(&mut self) -> OpmResult<()> {
        Ok(())
    }
}
impl Serialize for NodeGroup {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        crate::core_optics::optic_ref::serialize_node_flat(
            &self.node_attr,
            Some(&self.graph),
            serializer,
        )
    }
}

impl<'de> Deserialize<'de> for NodeGroup {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = DeserializedNode::deserialize(deserializer)?;
        if raw.node_type != "group" {
            return Err(serde::de::Error::custom(format!(
                "expected node_type 'group', found '{}'",
                raw.node_type
            )));
        }
        let mut group = Self::default();
        let default_props = group.node_attr.properties().clone();
        let (attr, graph) = raw.into_node_attr(default_props);
        group.node_attr = attr;
        group.graph = graph;
        group
            .after_deserialization_hook()
            .map_err(|e| serde::de::Error::custom(e.to_string()))?;
        Ok(group)
    }
}
/// A group is written as the flat node every other node is written as, so it has the same schema.
impl JsonSchema for NodeGroup {
    fn schema_name() -> Cow<'static, str> {
        DeserializedNode::schema_name()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        DeserializedNode::json_schema(generator)
    }
}

/// Writes a hierarchy from [`NodeGroup::get_node_hierarchy_bottom_up`] as a path from the outermost
/// group down to the node, e.g. `scenery > telescope > lens 1`, so a message can say where a node sits.
fn hierarchy_path(hierarchy: &[(Uuid, String)]) -> String {
    hierarchy
        .iter()
        .rev()
        .map(|(_, name)| name.as_str())
        .collect::<Vec<_>>()
        .join(" > ")
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::{
            RayTraceConfig,
            energy::{AnalysisEnergy, EnergyConfig},
            raytrace::AnalysisRayTrace,
        },
        core_optics::VisualNode,
        core_optics::{OpticNode, OpticNodeExt, node_attr::NodePositioning},
        joule,
        light::{LightResult, Ray, Rays},
        millimeter, nanometer,
        nodes::{Dummy, EnergyMeter, NodeReference, SourcePort, test_helper::helper::*},
        prelude::RayDataSource,
        utils::geom_transformation::Isometry,
    };
    use num_traits::Zero;

    /// A group follows the ray tubes if a node in it does, however deep the node sits.
    #[test]
    fn a_group_follows_the_ray_tubes_of_a_node_inside_it() -> OpmResult<()> {
        let mut inner = NodeGroup::default();
        inner.add_node(crate::nodes::FluenceDetector::default())?;
        let mut outer = NodeGroup::default();
        outer.add_node(Dummy::default())?;
        assert!(!outer.needs_ray_tubes());
        outer.add_node(inner)?;
        assert!(outer.needs_ray_tubes());
        Ok(())
    }
    /// The hierarchy of a node is the node and every group around it, bottom-up to the root, found
    /// by uuid also behind a group holding a node of the same name; the root alone for the root.
    #[test]
    fn the_hierarchy_of_a_node_names_every_group_around_it() -> OpmResult<()> {
        let mut inner = NodeGroup::new("inner");
        let leaf = inner.add_node(Dummy::new("leaf"))?;
        let mut outer = NodeGroup::new("outer");
        let inner = outer.add_node(inner)?;
        let mut other = NodeGroup::new("other");
        other.add_node(Dummy::new("leaf"))?;
        let mut root = NodeGroup::new("root");
        let top = root.add_node(Dummy::new("top"))?;
        root.add_node(other)?;
        let outer = root.add_node(outer)?;
        let root_id = root.node_attr().uuid();
        let named = |hierarchy: &[(Uuid, &str)]| {
            hierarchy
                .iter()
                .map(|(uuid, name)| (*uuid, (*name).to_string()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            root.get_node_hierarchy_bottom_up(leaf)?,
            named(&[
                (leaf, "leaf"),
                (inner, "inner"),
                (outer, "outer"),
                (root_id, "root")
            ])
        );
        assert_eq!(
            root.get_node_hierarchy_bottom_up(top)?,
            named(&[(top, "top"), (root_id, "root")])
        );
        assert_eq!(
            root.get_node_hierarchy_bottom_up(root_id)?,
            named(&[(root_id, "root")])
        );
        assert!(root.get_node_hierarchy_bottom_up(Uuid::new_v4()).is_err());
        Ok(())
    }
    /// The schema of a group describes what a group writes: every field it writes is in the
    /// schema, and every field the schema requires is written.
    #[test]
    fn schema_describes_what_a_group_writes() -> OpmResult<()> {
        let mut group = NodeGroup::default();
        group.add_node(Dummy::default())?;
        let written = serde_json::to_value(&group).unwrap();
        let written = written.as_object().unwrap();
        let schema = schemars::schema_for!(NodeGroup);
        let properties = schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .unwrap();
        for field in written.keys() {
            assert!(
                properties.contains_key(field),
                "the schema lacks the written field `{field}`"
            );
        }
        for field in schema
            .get("required")
            .and_then(serde_json::Value::as_array)
            .unwrap()
        {
            let field = field.as_str().unwrap();
            assert!(
                written.contains_key(field),
                "the schema requires `{field}`, which a group never writes"
            );
        }
        Ok(())
    }
    #[test]
    fn default() -> OpmResult<()> {
        let node = NodeGroup::default();
        assert_eq!(node.name(), "group");
        assert_eq!(node.node_type(), "group");
        assert!(!node.node_attr().inverted());
        assert!(!node.expand_view()?);
        assert_eq!(node.node_color(), "yellow");
        assert_eq!(node.graph.edge_count(), 0);
        assert_eq!(node.graph.node_count(), 0);
        Ok(())
    }

    #[test]
    fn expand_view_property() -> OpmResult<()> {
        let mut node = NodeGroup::default();
        node.set_expand_view(true)?;
        assert!(node.expand_view()?);
        node.set_expand_view(false)?;
        assert!(!node.expand_view()?);
        Ok(())
    }

    #[test]
    fn new() {
        let node = NodeGroup::new("test");
        assert_eq!(node.name(), "test");
    }

    #[test]
    fn inverted() -> OpmResult<()> {
        test_inverted::<NodeGroup>()
    }

    #[test]
    fn ports() -> OpmResult<()> {
        let mut og = NodeGroup::default();
        let sn1_i = og.add_node(Dummy::default())?;
        let sn2_i = og.add_node(Dummy::default())?;
        og.connect_nodes(sn1_i, "output_1", sn2_i, "input_1", Length::zero())?;
        assert!(og.ports().names(&PortType::Input).is_empty());
        assert!(og.ports().names(&PortType::Output).is_empty());
        og.map_input_port(sn1_i, "input_1", "input_1")?;
        assert!(
            og.ports()
                .names(&PortType::Input)
                .contains(&("input_1".to_string()))
        );
        og.map_output_port(sn2_i, "output_1", "output_1")?;
        assert!(
            og.ports()
                .names(&PortType::Output)
                .contains(&("output_1".to_string()))
        );
        Ok(())
    }

    #[test]
    fn ports_inverted() -> OpmResult<()> {
        let mut og = NodeGroup::default();
        let sn1_i = og.add_node(Dummy::default())?;
        let sn2_i = og.add_node(Dummy::default())?;
        og.connect_nodes(sn1_i, "output_1", sn2_i, "input_1", Length::zero())?;
        og.map_input_port(sn1_i, "input_1", "input_1")?;
        og.map_output_port(sn2_i, "output_1", "output_1")?;
        og.set_inverted(true)?;
        assert!(
            og.ports()
                .names(&PortType::Output)
                .contains(&("input_1".to_string()))
        );
        assert!(
            og.ports()
                .names(&PortType::Input)
                .contains(&("output_1".to_string()))
        );
        Ok(())
    }

    #[test]
    fn report() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        scenery.add_node(Dummy::default())?;
        let report = scenery.toplevel_report(AnalyzerKind::Energy)?;
        assert!(
            ron::ser::to_string_pretty(&report, ron::ser::PrettyConfig::new().new_line("\n"))
                .is_ok()
        );
        Ok(())
    }

    #[test]
    fn report_empty() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        AnalysisEnergy::analyze(
            &mut scenery,
            LightResult::default(),
            &EnergyConfig::default(),
        )?;
        scenery.toplevel_report(AnalyzerKind::Energy)?;
        Ok(())
    }

    #[test]
    fn analyze_dummy() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let node1 = scenery.add_node(Dummy::default())?;
        let node2 = scenery.add_node(Dummy::default())?;
        scenery.connect_nodes(node1, "output_1", node2, "input_1", Length::zero())?;
        AnalysisEnergy::analyze(
            &mut scenery,
            LightResult::default(),
            &EnergyConfig::default(),
        )?;
        Ok(())
    }

    #[test]
    fn analyze_empty() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        AnalysisEnergy::analyze(
            &mut scenery,
            LightResult::default(),
            &EnergyConfig::default(),
        )?;
        Ok(())
    }

    #[test]
    fn analyze_energy_threshold() -> OpmResult<()> {
        let mut rays = Rays::from(Ray::new_collimated(
            millimeter!(0., 0., 0.),
            nanometer!(1053.0),
            joule!(1.0),
        )?);
        rays.add_ray(Ray::new_collimated(
            millimeter!(0., 0., 0.),
            nanometer!(1053.0),
            joule!(0.1),
        )?);
        let ray_data_builder = RayDataSource::Raw(rays);
        let mut scenery = NodeGroup::default();
        let i_s = scenery.add_node(SourcePort::default())?;

        let mut em = EnergyMeter::default();
        em.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let i_e = scenery.add_node(em)?;
        scenery.connect_nodes(i_s, "output_1", i_e, "input_1", Length::zero())?;
        let mut raytrace_config = RayTraceConfig::default();
        raytrace_config.set_min_energy_per_ray(joule!(0.5))?;
        raytrace_config.map_source(i_s, ray_data_builder.into());
        AnalysisRayTrace::analyze(&mut scenery, LightResult::default(), &raytrace_config)?;
        let uuid = scenery.node(i_e)?.uuid().as_simple().to_string();
        let NodeReportResult::Report(report) = scenery
            .node(i_e)?
            .node_report(&uuid, AnalyzerKind::RayTrace)?
        else {
            panic!("NodeReportResult should be `Report`");
        };
        if let Proptype::Energy(e) = report.properties().get("Energy")? {
            assert_eq!(e, &joule!(1.0));
        } else {
            panic!("could not get energy")
        }
        Ok(())
    }

    #[test]
    fn get_optic_surface_mut() {
        let mut scenery = NodeGroup::default();
        assert!(scenery.get_optic_surface_mut("input_1").is_none())
    }

    #[test]
    fn delete_mapped_node_cleans_up_outer_connections() -> OpmResult<()> {
        let mut outer_group = NodeGroup::new("outer_group");
        let outer_id = outer_group.node_attr().uuid();
        let mut inner_group = NodeGroup::new("inner_group");

        let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
        inner_group.map_output_port(n_inside, "output_1", "ext_out")?;

        let inner_id = outer_group.add_node(inner_group)?;
        let n_outside = outer_group.add_node(Dummy::new("outside_node"))?;
        outer_group.connect_nodes(inner_id, "ext_out", n_outside, "input_1", Length::zero())?;

        assert_eq!(outer_group.connections().len(), 1);

        let delta = outer_group.delete_node(n_inside)?;
        assert_eq!(outer_group.connections().len(), 0);

        let GraphDelta::NodeDeleted(deletion_delta) = &delta else {
            panic!("Expected GraphDelta::NodeDeleted variant from delete_node");
        };

        assert_eq!(deletion_delta.target_node_id, n_inside);
        assert_eq!(deletion_delta.deleted_nodes.len(), 1);
        assert_eq!(deletion_delta.deleted_nodes[0].node.uuid(), n_inside);
        assert_eq!(deletion_delta.deleted_nodes[0].parent_group_id, inner_id);

        assert_eq!(deletion_delta.removed_port_mappings.len(), 1);
        let port_mapping = &deletion_delta.removed_port_mappings[0];
        assert_eq!(port_mapping.group_id, inner_id);
        assert_eq!(port_mapping.port_type, PortType::Output);
        assert_eq!(port_mapping.external_name, "ext_out");
        assert_eq!(port_mapping.internal_node_id, n_inside);
        assert_eq!(port_mapping.internal_port_name, "output_1");

        assert_eq!(deletion_delta.removed_connections.len(), 1);
        let conn_record = &deletion_delta.removed_connections[0];
        assert_eq!(conn_record.parent_group_id, outer_id);
        assert_eq!(conn_record.connection.src_id, inner_id);
        assert_eq!(conn_record.connection.src_port, "ext_out");
        assert_eq!(conn_record.connection.target_id, n_outside);
        assert_eq!(conn_record.connection.target_port, "input_1");

        outer_group.apply_undo(&delta)?;

        assert!(outer_group.exists(n_inside));
        assert_eq!(outer_group.connections().len(), 1);
        let restored_conn = &outer_group.connections()[0];
        assert_eq!(restored_conn.src_id, inner_id);
        assert_eq!(restored_conn.src_port, "ext_out");
        assert_eq!(restored_conn.target_id, n_outside);
        assert_eq!(restored_conn.target_port, "input_1");

        Ok(())
    }

    /// Regression test for a deletion that orphans several connections at once: removing one moves
    /// the last one to its index, so the next one was missed.
    #[test]
    fn delete_mapped_node_cleans_up_all_outer_connections() -> OpmResult<()> {
        let mut outer_group = NodeGroup::new("outer_group");
        let mut inner_group = NodeGroup::new("inner_group");
        let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
        inner_group.map_input_port(n_inside, "input_1", "ext_in")?;
        inner_group.map_output_port(n_inside, "output_1", "ext_out")?;
        let inner_id = outer_group.add_node(inner_group)?;
        let n_before = outer_group.add_node(Dummy::new("before"))?;
        let n_after = outer_group.add_node(Dummy::new("after"))?;
        outer_group.connect_nodes(n_before, "output_1", inner_id, "ext_in", Length::zero())?;
        outer_group.connect_nodes(inner_id, "ext_out", n_after, "input_1", Length::zero())?;

        let delta = outer_group.delete_node(n_inside)?;
        assert_eq!(outer_group.connections().len(), 0);

        outer_group.apply_undo(&delta)?;
        assert_eq!(outer_group.connections().len(), 2);
        Ok(())
    }

    #[test]
    fn delete_mapped_node_cleans_up_nested_outer_connections() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let mut mid_group = NodeGroup::new("mid_group");
        let mut inner_group = NodeGroup::new("inner_group");

        let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
        inner_group.map_output_port(n_inside, "output_1", "ext_inner")?;

        let inner_id = mid_group.add_node(inner_group)?;
        mid_group.map_output_port(inner_id, "ext_inner", "ext_mid")?;

        let mid_id = top_group.add_node(mid_group)?;
        let n_outside = top_group.add_node(Dummy::new("outside_node"))?;
        top_group.connect_nodes(mid_id, "ext_mid", n_outside, "input_1", Length::zero())?;

        assert_eq!(top_group.connections().len(), 1);

        let delta = top_group.delete_node(n_inside)?;
        assert_eq!(top_group.connections().len(), 0);

        let GraphDelta::NodeDeleted(deletion_delta) = &delta else {
            panic!("Expected GraphDelta::NodeDeleted variant from delete_node");
        };

        assert_eq!(deletion_delta.deleted_nodes.len(), 1);
        assert_eq!(deletion_delta.removed_connections.len(), 1);
        assert_eq!(deletion_delta.removed_port_mappings.len(), 2);

        top_group.apply_undo(&delta)?;

        assert_eq!(top_group.connections().len(), 1);
        assert!(top_group.exists(n_inside));

        Ok(())
    }

    /// The root reports itself, every other node the group holding it however deep it sits, and an
    /// unknown uuid is an error.
    #[test]
    fn parent_group_id_or_self() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let top_id = top_group.node_attr().uuid();
        let mut inner_group = NodeGroup::new("inner_group");
        let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
        let inner_id = top_group.add_node(inner_group)?;
        let n_top = top_group.add_node(Dummy::new("top_node"))?;

        assert_eq!(top_group.parent_group_id_or_self(top_id)?, top_id);
        assert_eq!(top_group.parent_group_id_or_self(n_top)?, top_id);
        assert_eq!(top_group.parent_group_id_or_self(inner_id)?, top_id);
        assert_eq!(top_group.parent_group_id_or_self(n_inside)?, inner_id);
        assert!(top_group.parent_group_id_or_self(Uuid::new_v4()).is_err());
        Ok(())
    }

    /// A group cannot be inverted; the node keeps its direction.
    #[test]
    fn invert_node_rejects_inverting_a_group() -> OpmResult<()> {
        let mut top = NodeGroup::default();
        let inner_id = top.add_node(NodeGroup::new("inner"))?;
        assert!(top.invert_node(inner_id, true).is_err());
        assert!(!top.with_group_node(inner_id, |g| g.node_attr().inverted())?);
        Ok(())
    }

    /// An inverted group from an older file can be set back; its graph then runs forward again.
    #[test]
    fn invert_node_sets_an_inverted_group_back_to_forward() -> OpmResult<()> {
        let mut inner = NodeGroup::new("inner");
        inner.set_inverted(true)?;
        let mut top = NodeGroup::default();
        let inner_id = top.add_node(inner)?;
        top.invert_node(inner_id, false)?;
        top.with_group_node(inner_id, |g| {
            assert!(!g.node_attr().inverted());
            assert!(!g.graph().is_inverted());
        })?;
        Ok(())
    }

    /// Any node other than a group can be inverted and set back.
    #[test]
    fn invert_node_inverts_a_leaf_node() -> OpmResult<()> {
        let mut top = NodeGroup::default();
        let id = top.add_node(Dummy::default())?;
        top.invert_node(id, true)?;
        assert!(top.with_node_attr(id, NodeAttr::inverted)?);
        top.invert_node(id, false)?;
        assert!(!top.with_node_attr(id, NodeAttr::inverted)?);
        Ok(())
    }

    /// The hierarchy runs from the node itself up to the root, each entry with its name, however
    /// deep the node sits; the root reports only itself, and an unknown uuid is an error.
    #[test]
    fn get_node_hierarchy_bottom_up() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let top_id = top_group.node_attr().uuid();
        let mut deep_group = NodeGroup::new("deep_group");
        let n_deep = deep_group.add_node(Dummy::new("deep_node"))?;
        let mut inner_group = NodeGroup::new("inner_group");
        let deep_id = inner_group.add_node(deep_group)?;
        let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
        let inner_id = top_group.add_node(inner_group)?;
        let n_top = top_group.add_node(Dummy::new("top_node"))?;

        let entry = |id: Uuid, name: &str| (id, name.to_string());
        assert_eq!(
            top_group.get_node_hierarchy_bottom_up(n_deep)?,
            vec![
                entry(n_deep, "deep_node"),
                entry(deep_id, "deep_group"),
                entry(inner_id, "inner_group"),
                entry(top_id, "top_group"),
            ]
        );
        assert_eq!(
            top_group.get_node_hierarchy_bottom_up(n_inside)?,
            vec![
                entry(n_inside, "inside_node"),
                entry(inner_id, "inner_group"),
                entry(top_id, "top_group"),
            ]
        );
        assert_eq!(
            top_group.get_node_hierarchy_bottom_up(inner_id)?,
            vec![entry(inner_id, "inner_group"), entry(top_id, "top_group")]
        );
        assert_eq!(
            top_group.get_node_hierarchy_bottom_up(n_top)?,
            vec![entry(n_top, "top_node"), entry(top_id, "top_group")]
        );
        assert_eq!(
            top_group.get_node_hierarchy_bottom_up(top_id)?,
            vec![entry(top_id, "top_group")]
        );
        assert!(
            top_group
                .get_node_hierarchy_bottom_up(Uuid::new_v4())
                .is_err()
        );
        Ok(())
    }

    /// A reference may sit in the group of its target or in any group enclosing it, since the
    /// target lies inside its home group either way; a reference to a group may sit next to it.
    #[test]
    fn check_reference_placement_allows_a_target_inside_the_home_group() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let top_id = top_group.node_attr().uuid();
        let mut inner_group = NodeGroup::new("inner_group");
        let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
        let inner_id = top_group.add_node(inner_group)?;
        let n_top = top_group.add_node(Dummy::new("top_node"))?;

        top_group.check_reference_placement(n_top, top_id)?;
        top_group.check_reference_placement(n_inside, inner_id)?;
        top_group.check_reference_placement(n_inside, top_id)?;
        top_group.check_reference_placement(inner_id, top_id)?;
        Ok(())
    }

    /// A reference cannot reach a target in a sibling group, nor one in a group enclosing its own.
    #[test]
    fn check_reference_placement_rejects_a_target_outside_the_home_group() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let mut group_a = NodeGroup::new("group_a");
        let n_a = group_a.add_node(Dummy::new("node_a"))?;
        top_group.add_node(group_a)?;
        let b_id = top_group.add_node(NodeGroup::new("group_b"))?;
        let n_top = top_group.add_node(Dummy::new("top_node"))?;

        for target in [n_a, n_top] {
            let error = top_group
                .check_reference_placement(target, b_id)
                .unwrap_err();
            assert!(error.to_string().contains("cannot reach"), "{error}");
        }
        let error = top_group.check_reference_placement(n_a, b_id).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("'top_group > group_b' cannot reach 'top_group > group_a > node_a'"),
            "the message names both places from the outermost group down: {error}"
        );
        Ok(())
    }

    /// A reference to a group cannot sit in that group or in a group nested in it: the group would
    /// contain its own reference.
    #[test]
    fn check_reference_placement_rejects_a_home_inside_the_target() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let mut outer = NodeGroup::new("outer");
        let nested_id = outer.add_node(NodeGroup::new("nested"))?;
        let outer_id = top_group.add_node(outer)?;

        for home in [outer_id, nested_id] {
            let error = top_group
                .check_reference_placement(outer_id, home)
                .unwrap_err();
            assert!(
                error.to_string().contains("itself or lies inside it"),
                "{error}"
            );
        }
        Ok(())
    }

    /// A uuid that is not part of the group is an error, never a silent pass.
    #[test]
    fn check_reference_placement_rejects_unknown_nodes() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let top_id = top_group.node_attr().uuid();
        let n_top = top_group.add_node(Dummy::new("top_node"))?;

        assert!(
            top_group
                .check_reference_placement(Uuid::new_v4(), top_id)
                .is_err()
        );
        assert!(
            top_group
                .check_reference_placement(n_top, Uuid::new_v4())
                .is_err()
        );
        Ok(())
    }

    /// A reference to a node that was never added to the model.
    fn reference_to_nowhere() -> OpmResult<NodeReference> {
        NodeReference::from_node(&OpticRef::new(Box::new(Dummy::new("nowhere"))))
    }

    /// Every reference that cannot reach its target is listed, however deep it sits, in the order
    /// the nodes were added; a reference in its target's group or above it is not.
    #[test]
    fn unresolvable_references_lists_those_that_cannot_reach_their_target() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let n_top = top_group.add_node(Dummy::new("top_node"))?;
        let top_node = top_group.node(n_top)?;
        let mut group_a = NodeGroup::new("group_a");
        let n_a = group_a.add_node(Dummy::new("node_a"))?;
        let node_a = group_a.node(n_a)?;
        group_a.add_node(NodeReference::from_node(&node_a)?)?;
        let mut group_b = NodeGroup::new("group_b");
        let sideways = group_b.add_node(NodeReference::from_node(&node_a)?)?;
        let upward = group_b.add_node(NodeReference::from_node(&top_node)?)?;
        top_group.add_node(group_a)?;
        top_group.add_node(group_b)?;
        top_group.add_node(NodeReference::from_node(&node_a)?)?;
        let dangling = top_group.add_node(reference_to_nowhere()?)?;

        let listed: Vec<Uuid> = top_group
            .unresolvable_references()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(listed, vec![sideways, upward, dangling]);
        Ok(())
    }

    /// A model whose references all resolve passes; otherwise the error names each reference that
    /// cannot reach its target and says why.
    #[test]
    fn validate_references_names_every_reference_that_cannot_reach_its_target() -> OpmResult<()> {
        let mut top_group = NodeGroup::new("top_group");
        let mut group_a = NodeGroup::new("group_a");
        let n_a = group_a.add_node(Dummy::new("node_a"))?;
        let node_a = group_a.node(n_a)?;
        top_group.add_node(group_a)?;
        top_group.add_node(NodeReference::from_node(&node_a)?)?;
        top_group.validate_references()?;

        let mut group_b = NodeGroup::new("group_b");
        group_b.add_node(NodeReference::from_node(&node_a)?)?;
        top_group.add_node(group_b)?;
        top_group.add_node(reference_to_nowhere()?)?;
        let message = top_group.validate_references().unwrap_err().to_string();
        assert!(
            message.contains(
                "'ref (node_a)': a reference in 'top_group > group_b' cannot reach 'top_group > group_a > node_a'"
            ),
            "{message}"
        );
        assert!(
            message.contains("'ref (nowhere)': the node it refers to"),
            "{message}"
        );
        Ok(())
    }
}

#[cfg(test)]
mod group_port_mapping_tests {
    use super::*;
    use crate::{meter, nodes::Dummy};

    #[test]
    fn connecting_already_mapped_port() -> OpmResult<()> {
        let mut group = NodeGroup::new("g");
        let n1 = group.add_node(Dummy::new("n1"))?;
        group.map_input_port(n1, "input_1", "in")?;
        let n2 = group.add_node(Dummy::default())?;
        let result = group.connect_nodes(n2, "output_1", n1, "input_1", meter!(0.));
        assert!(result.is_err());
        Ok(())
    }
}
