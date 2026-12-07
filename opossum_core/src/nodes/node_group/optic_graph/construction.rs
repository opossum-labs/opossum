use super::graph::OpticGraph;
use crate::{
    analyzers::Analyzable,
    core_optics::{NodeAttrExt, OpticRef, node_attr::HasNodeAttr},
    error::{OpmResult, OpossumError},
    light::LightFlow,
    nodes::{
        ConnectionInfo, NodeGroup,
        node_group::optic_graph::delta::{
            DeletedNodeRecord, GraphDeletionDelta, RemovedConnectionRecord, RemovedPortMapping,
        },
    },
    prelude::PortType,
};
use petgraph::{
    Directed, Direction,
    algo::is_cyclic_directed,
    graph::{EdgeIndex, Edges, NodeIndex},
    visit::EdgeRef,
};
use std::collections::{HashMap, HashSet};
use uom::si::f64::Length;
use uuid::Uuid;

impl OpticGraph {
    /// Helper method to remove a node by index and keep `uuid_to_idx` in sync with petgraph's `swap_remove`.
    pub(crate) fn remove_node_internal(&mut self, node_idx: NodeIndex) -> Option<OpticRef> {
        let removed_uuid = self.g.node_weight(node_idx)?.uuid();
        self.uuid_to_idx.remove(&removed_uuid);

        let removed_node = self.g.remove_node(node_idx)?;

        // If petgraph swapped the last node into `node_idx`, update its mapping in `uuid_to_idx`
        if node_idx.index() < self.g.node_count() {
            let swapped_uuid = self.g[node_idx].uuid();
            self.uuid_to_idx.insert(swapped_uuid, node_idx);
        }

        Some(removed_node)
    }

    /// Add a new optical node to this [`OpticGraph`].
    ///
    /// This function returns a unique node index ([`Uuid`]) of the added node for later referencing (see `connect_nodes`).
    ///
    /// # Errors
    ///
    /// This function returns an error if:
    /// - The graph is set as `inverted`.
    /// - A node with the same [`Uuid`] already exists in the graph.
    pub fn add_node<T: Analyzable + 'static>(&mut self, node: T) -> OpmResult<Uuid> {
        if self.is_inverted() {
            return Err(OpossumError::OpticGroup(
                "cannot add nodes if group is set as inverted".into(),
            ));
        }
        let node_id = node.node_attr().uuid();

        // Ensure UUID does not already exist in the graph via O(1) lookup
        if self.uuid_to_idx.contains_key(&node_id) {
            return Err(OpossumError::OpticGroup(format!(
                "node with uuid {node_id} already exists"
            )));
        }

        let idx = self.g.add_node(OpticRef::new(Box::new(node)));
        self.uuid_to_idx.insert(node_id, idx);
        Ok(node_id)
    }

    /// Add a node to this [`OpticGraph`].
    ///
    /// This function is similar to [`OpticGraph::add_node`] but allows adding an existing `OpticRef` to the graph.
    ///
    /// # Errors
    ///
    /// This function will return an error if the graph is set as `inverted` and a node is added.
    pub fn add_node_ref(&mut self, node: OpticRef) -> OpmResult<NodeIndex> {
        if self.is_inverted() {
            return Err(OpossumError::OpticGroup(
                "cannot add nodes if group is set as inverted".into(),
            ));
        }
        let node_id = node.uuid();
        let idx = self.g.add_node(node);
        self.uuid_to_idx.insert(node_id, idx);
        Ok(idx)
    }

    /// Recursively cleans up connections (edges) and port mappings that refer to
    /// ports that no longer exist on their target or source nodes.
    fn cleanup_orphan_connections_and_mappings(
        &mut self,
        group_id: Uuid,
        delta: &mut GraphDeletionDelta,
    ) -> OpmResult<()> {
        // 1. Recursively clean up sub-groups first so their ports() are up-to-date
        for node_ref in self.g.node_weights_mut() {
            if let Some(group) = node_ref.as_any_mut().downcast_mut::<NodeGroup>() {
                let sub_group_id = group.node_attr_mut().uuid();
                group
                    .graph_mut()
                    .cleanup_orphan_connections_and_mappings(sub_group_id, delta)?;
            }
        }

        // 2. Clean up input port mappings
        let mut input_mappings_to_remove = Vec::new();
        for (ext_name, (target_id, target_port)) in &self.input_port_map {
            if let Ok(target_ref) = self.node(*target_id) {
                let valid_ports = target_ref.ports().names(&PortType::Input);
                if !valid_ports.contains(target_port) {
                    input_mappings_to_remove.push((
                        ext_name.clone(),
                        *target_id,
                        target_port.clone(),
                    ));
                }
            } else {
                input_mappings_to_remove.push((ext_name.clone(), *target_id, target_port.clone()));
            }
        }
        for (key, target_id, target_port) in input_mappings_to_remove {
            self.input_port_map.remove_key(&key);
            delta.removed_port_mappings.push(RemovedPortMapping {
                group_id,
                port_type: PortType::Input,
                external_name: key,
                internal_node_id: target_id,
                internal_port_name: target_port,
            });
        }

        // 3. Clean up output port mappings
        let mut output_mappings_to_remove = Vec::new();
        for (ext_name, (src_id, src_port)) in &self.output_port_map {
            if let Ok(src_ref) = self.node(*src_id) {
                let valid_ports = src_ref.ports().names(&PortType::Output);
                if !valid_ports.contains(src_port) {
                    output_mappings_to_remove.push((ext_name.clone(), *src_id, src_port.clone()));
                }
            } else {
                output_mappings_to_remove.push((ext_name.clone(), *src_id, src_port.clone()));
            }
        }
        for (key, src_id, src_port) in output_mappings_to_remove {
            self.output_port_map.remove_key(&key);
            delta.removed_port_mappings.push(RemovedPortMapping {
                group_id,
                port_type: PortType::Output,
                external_name: key,
                internal_node_id: src_id,
                internal_port_name: src_port,
            });
        }

        // 4. Clean up invalid edges in this graph
        let mut edges_to_remove = Vec::new();
        for edge_ref in self.g.edge_references() {
            let src_node_ref = &self.g[edge_ref.source()];
            let target_node_ref = &self.g[edge_ref.target()];
            let src_port = edge_ref.weight().src_port();
            let target_port = edge_ref.weight().target_port();
            let src_valid = src_node_ref
                .ports()
                .names(&PortType::Output)
                .iter()
                .any(|p| p == src_port);
            let target_valid = target_node_ref
                .ports()
                .names(&PortType::Input)
                .iter()
                .any(|p| p == target_port);

            if !src_valid || !target_valid {
                edges_to_remove.push((
                    edge_ref.id(),
                    ConnectionInfo {
                        src_id: src_node_ref.uuid(),
                        src_port: src_port.to_string(),
                        target_id: target_node_ref.uuid(),
                        target_port: target_port.to_string(),
                        distance: *edge_ref.weight().distance(),
                    },
                ));
            }
        }
        // Highest index first: removing an edge moves the last one to its index
        for (edge_idx, conn_info) in edges_to_remove.into_iter().rev() {
            self.g.remove_edge(edge_idx);
            delta.removed_connections.push(RemovedConnectionRecord {
                parent_group_id: group_id,
                connection: conn_info,
            });
        }

        Ok(())
    }

    /// Removes the connections and port mappings left at ports that no longer exist, in this graph and
    /// all nested groups, after a change that took ports away from a group.
    ///
    /// A reference loses the ports its target loses. A removed mapping takes a port away from its group
    /// in turn, and from the references to it, so this repeats until no further mapping goes.
    ///
    /// # Arguments
    ///
    /// * `group_id` - the uuid of the group this graph belongs to.
    /// * `delta` - takes up what is removed; a port mapping comes after those it depended on.
    ///
    /// # Errors
    ///
    /// This function returns an error if a reference cannot be brought up to date.
    pub(in crate::nodes::node_group) fn remove_links_at_lost_ports(
        &mut self,
        group_id: Uuid,
        delta: &mut GraphDeletionDelta,
    ) -> OpmResult<()> {
        loop {
            self.refresh_reference_ports()?;
            let nr_of_removed_mappings = delta.removed_port_mappings.len();
            self.cleanup_orphan_connections_and_mappings(group_id, delta)?;
            if delta.removed_port_mappings.len() == nr_of_removed_mappings {
                return Ok(());
            }
        }
    }

    /// Delete a node from this [`OpticGraph`].
    ///
    /// Deletes a node with the given [`Uuid`] from the graph. All edges connected to this node will be removed as well.
    /// This function also deletes all nodes (and sub-nodes) that reference the given node. What is left at
    /// the ports lost this way is up to the caller (see `remove_links_at_lost_ports`).
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the node with the given [`Uuid`] does not exist.
    /// - the graph is set as `inverted`.
    pub fn delete_node_with_delta(
        &mut self,
        node_id: Uuid,
        current_group_id: Uuid,
    ) -> OpmResult<GraphDeletionDelta> {
        if self.is_inverted() {
            return Err(OpossumError::OpticGroup(
                "cannot delete nodes if group is set as inverted".into(),
            ));
        }

        let mut delta = GraphDeletionDelta {
            target_node_id: node_id,
            ..Default::default()
        };

        let mut deletion_queue = vec![node_id];
        let mut processed_uuids = HashSet::new();

        while let Some(current_id_to_check) = deletion_queue.pop() {
            if !processed_uuids.insert(current_id_to_check) {
                continue;
            }

            while let Some(node_idx) = self.find_first_node_with_uuid(current_id_to_check) {
                let node_ref = self.node_by_idx(node_idx)?;
                let actual_node_id = node_ref.uuid();

                // If deleting a group, cascade reference search to its internal nodes
                if let Some(group) = node_ref.as_any().downcast_ref::<NodeGroup>()
                    && let sub_ids = group.collect_all_contained_node_ids_recursive()
                {
                    for id in sub_ids {
                        deletion_queue.push(id);
                    }
                }

                // 1. Snapshot all incident connections before removing the node
                for conn in self.get_connection_info_of_node(actual_node_id) {
                    delta.removed_connections.push(RemovedConnectionRecord {
                        parent_group_id: current_group_id,
                        connection: conn,
                    });
                }

                // 2. Snapshot all active port mappings for this node
                for (ext_port, int_port) in
                    self.input_port_map.assigned_ports_for_node(actual_node_id)
                {
                    delta.removed_port_mappings.push(RemovedPortMapping {
                        group_id: current_group_id,
                        port_type: PortType::Input,
                        external_name: ext_port,
                        internal_node_id: actual_node_id,
                        internal_port_name: int_port,
                    });
                }
                for (ext_port, int_port) in
                    self.output_port_map.assigned_ports_for_node(actual_node_id)
                {
                    delta.removed_port_mappings.push(RemovedPortMapping {
                        group_id: current_group_id,
                        port_type: PortType::Output,
                        external_name: ext_port,
                        internal_node_id: actual_node_id,
                        internal_port_name: int_port,
                    });
                }

                // 3. Remove node from graph (updating uuid_to_idx for swapped nodes) and port maps
                self.remove_node_internal(node_idx);
                self.input_port_map.remove_all_from_uuid(actual_node_id);
                self.output_port_map.remove_all_from_uuid(actual_node_id);

                // 4. Save node snapshot
                delta.deleted_nodes.push(DeletedNodeRecord {
                    parent_group_id: current_group_id,
                    node: node_ref,
                });
                deletion_queue.push(actual_node_id);
            }
        }

        // Recurse into nested sub-groups
        for node_ref in self.g.node_weights_mut() {
            if let Some(group) = node_ref.as_any_mut().downcast_mut::<NodeGroup>() {
                let sub_group_id = group.node_attr().uuid();
                if let Ok(sub_delta) = group
                    .graph_mut()
                    .delete_node_with_delta(node_id, sub_group_id)
                {
                    delta.merge(sub_delta);
                }
            }
        }

        if delta.deleted_nodes.is_empty() {
            return Err(OpossumError::OpticScenery(
                "node with given uuid does not exist".into(),
            ));
        }

        Ok(delta)
    }

    /// Remove a single node from this [`OpticGraph`] **without** cascading to reference nodes.
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the graph is set as `inverted`.
    /// - no node with exactly `node_id` exists in this graph.
    pub fn remove_node_no_cascade(&mut self, node_id: Uuid) -> OpmResult<()> {
        if self.is_inverted() {
            return Err(OpossumError::OpticGroup(
                "cannot delete nodes if group is set as inverted".into(),
            ));
        }
        let node_idx = self.node_idx_by_uuid(node_id).ok_or_else(|| {
            OpossumError::OpticScenery("node with given uuid does not exist".into())
        })?;

        // Safely remove node and keep lookup table synchronized with swap_remove
        self.remove_node_internal(node_idx);

        // Drop any port mapping that exposed one of this node's ports
        self.input_port_map.remove_all_from_uuid(node_id);
        self.output_port_map.remove_all_from_uuid(node_id);
        Ok(())
    }

    /// Return the first [`NodeIndex`] with the given [`Uuid`] in this [`OpticGraph`].
    fn find_first_node_with_uuid(&self, node_id: Uuid) -> Option<NodeIndex> {
        for node_idx in self.g.node_indices() {
            let node_ref = self.node_by_idx(node_idx).ok()?;
            if node_ref.uuid() == node_id {
                return Some(node_idx);
            }
            if node_ref.node_type() == "reference"
                && let Some(ref_id) = node_ref.referenced_node_id()
                && ref_id == node_id
            {
                return Some(node_idx);
            }
        }
        None
    }

    /// Return a map of [`Uuid`]s of nodes that reference a certain node with the given [`Uuid`].
    ///
    /// # Arguments
    ///
    /// * `node_id` - The UUID of the target node to find references to.
    /// * `group_id` - The UUID of the current group context.
    ///
    /// # Errors
    ///
    /// Returns an [`OpmResult::Err`] if:
    /// - Accessing a node by index fails
    /// - Any recursive group traversal fails
    pub fn find_all_nodes_referring_to_uuid(
        &self,
        node_id: Uuid,
        group_id: Uuid,
    ) -> OpmResult<HashMap<Uuid, Vec<Uuid>>> {
        let mut nodes_indices = HashMap::<Uuid, Vec<Uuid>>::new();
        for node_idx in self.g.node_indices() {
            let node_ref = self.node_by_idx(node_idx)?;
            if node_ref.uuid() == node_id {
                nodes_indices.entry(group_id).or_default().push(node_id);
            }
            if let Some(group) = node_ref.as_any().downcast_ref::<NodeGroup>() {
                let ref_nodes_map = group
                    .graph()
                    .find_all_nodes_referring_to_uuid(node_id, group.node_attr.uuid())?;
                for (gid, ref_nodes) in ref_nodes_map {
                    nodes_indices.entry(gid).or_default().extend(ref_nodes);
                }
            }
            if node_ref.node_type() == "reference"
                && let Some(ref_id) = node_ref.referenced_node_id()
                && ref_id == node_id
            {
                nodes_indices
                    .entry(group_id)
                    .or_default()
                    .push(node_ref.uuid());
            }
        }
        Ok(nodes_indices)
    }

    /// Delete all edges connected to a node identified by `node_index`.
    pub fn delete_edges_of_node(&mut self, node_index: NodeIndex) {
        self.delete_edges_of_node_with_direction(node_index, Direction::Incoming);
        self.delete_edges_of_node_with_direction(node_index, Direction::Outgoing);
    }

    /// Delete all edges connected to `node_index` in the specified [`Direction`].
    pub fn delete_edges_of_node_with_direction(&mut self, node_index: NodeIndex, dir: Direction) {
        let edge_indices: Vec<EdgeIndex> = self
            .g
            .edges_directed(node_index, dir)
            .map(|edge| edge.id())
            .collect();
        for edge_idx in edge_indices {
            self.g.remove_edge(edge_idx);
        }
    }

    /// Connect two optical nodes within this [`OpticGraph`].
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the graph is set as `inverted`.
    /// - the source or target node/port does not exist.
    /// - ports are already connected.
    /// - the connection would form a cycle in the graph.
    pub fn connect_nodes(
        &mut self,
        src_id: Uuid,
        src_port: &str,
        target_id: Uuid,
        target_port: &str,
        distance: Length,
    ) -> OpmResult<()> {
        if self.is_inverted() {
            return Err(OpossumError::OpticGroup(
                "cannot connect nodes if group is set as inverted".into(),
            ));
        }
        let src_node = self.node_idx_by_uuid(src_id).ok_or_else(|| {
            OpossumError::OpticScenery("source node with given id does not exist".into())
        })?;
        let source = self.g.node_weight(src_node).ok_or_else(|| {
            OpossumError::OpticScenery("source node with given id does not exist".into())
        })?;
        if !source
            .ports()
            .names(&PortType::Output)
            .contains(&src_port.into())
        {
            let src_ports = source.ports().names(&PortType::Output).join(", ");
            return Err(OpossumError::OpticScenery(format!(
                "source node {source} does not have an output port {src_port}. Possible values are: {src_ports}"
            )));
        }

        let target_node = self.node_idx_by_uuid(target_id).ok_or_else(|| {
            OpossumError::OpticScenery("target node with given id does not exist".into())
        })?;
        let target = self.g.node_weight(target_node).ok_or_else(|| {
            OpossumError::OpticScenery("target node with given id does not exist".into())
        })?;
        if !target
            .ports()
            .names(&PortType::Input)
            .contains(&target_port.into())
        {
            let target_ports = target.ports().names(&PortType::Input).join(", ");
            return Err(OpossumError::OpticScenery(format!(
                "target node {target} does not have an input port {target_port}. Possible values are: {target_ports}"
            )));
        }

        if self.src_node_port_exists(src_node, src_port) {
            return Err(OpossumError::OpticScenery(format!(
                "src node <{source}> with port <{src_port}> is already connected"
            )));
        }
        if self.target_node_port_exists(target_node, target_port) {
            return Err(OpossumError::OpticScenery(format!(
                "target node {target} with port <{target_port}> is already connected",
            )));
        }

        let src_name = source.name().to_string();
        let target_name = target.name().to_string();
        let light = LightFlow::new(src_port, target_port, distance)?;
        let edge_index = self.g.add_edge(src_node, target_node, light);
        if is_cyclic_directed(&self.g) {
            self.g.remove_edge(edge_index);
            return Err(OpossumError::OpticScenery(format!(
                "connecting nodes <{src_name}> -> <{target_name}> would form a loop"
            )));
        }

        // Remove port mappings if they are no longer valid
        self.input_port_map.remove(target_id, target_port);
        self.output_port_map.remove(src_id, src_port);
        Ok(())
    }

    /// Disconnect two optical nodes within this [`OpticGraph`].
    ///
    /// # Errors
    ///
    /// This function will return an error if
    /// - the graph is set as `inverted`.
    /// - the source node does not exist.
    /// - the connection does not exist.
    pub fn disconnect_nodes(&mut self, src_id: Uuid, src_port: &str) -> OpmResult<()> {
        if self.is_inverted() {
            return Err(OpossumError::OpticGroup(
                "cannot disconnect nodes if group is set as inverted".into(),
            ));
        }
        let src_idx = self.node_idx_by_uuid(src_id).ok_or_else(|| {
            OpossumError::OpticScenery("node with given index does not exist".into())
        })?;
        let edges = self.g.edges_directed(src_idx, Direction::Outgoing);
        let edge_ref = edges
            .into_iter()
            .filter(|idx| idx.weight().src_port() == src_port)
            .last();

        if let Some(edge_ref) = edge_ref {
            self.g.remove_edge(edge_ref.id());
            Ok(())
        } else {
            let node_ref = self.node(src_id)?;
            Err(OpossumError::OpticScenery(format!(
                "source node {node_ref} with port <{src_port}> is not connected"
            )))
        }
    }

    /// Update the distance of an already existing connection.
    ///
    /// # Errors
    ///
    /// This function will return an error if the connection does not exist.
    pub fn update_connection_distance(
        &mut self,
        src_id: Uuid,
        src_port: &str,
        distance: Length,
    ) -> OpmResult<()> {
        let src_idx = self.node_idx_by_uuid(src_id).ok_or_else(|| {
            OpossumError::OpticScenery("node with given index does not exist".into())
        })?;
        let edges = self.g.edges_directed(src_idx, Direction::Outgoing);
        let edge_ref = edges
            .into_iter()
            .filter(|idx| idx.weight().src_port() == src_port)
            .last();

        if let Some(edge_ref) = edge_ref {
            let edge_id = edge_ref.id();
            if let Some(edge) = self.g.edge_weight_mut(edge_id) {
                edge.set_distance(distance)?;
            }
            Ok(())
        } else {
            let node_ref = self.node(src_id)?;
            Err(OpossumError::OpticScenery(format!(
                "source node {node_ref} with port <{src_port}> is not connected"
            )))
        }
    }

    /// Update the connections of a single inverted node.
    ///
    /// # Errors
    ///
    /// This function will return an error if the node with the given [`Uuid`] does not exist.
    pub fn update_connections_of_single_inverted_node(&mut self, node_id: Uuid) -> OpmResult<()> {
        let node_index = self.node_idx_by_uuid(node_id).ok_or_else(|| {
            OpossumError::OpticScenery("node with given index does not exist".into())
        })?;
        let outgoing_edges: Vec<(EdgeIndex, NodeIndex, NodeIndex, LightFlow)> = self
            .g
            .edges_directed(node_index, Direction::Outgoing)
            .map(|e| (e.id(), e.target(), e.source(), e.weight().clone()))
            .collect();
        let incoming_edges: Vec<(EdgeIndex, NodeIndex, NodeIndex, LightFlow)> = self
            .g
            .edges_directed(node_index, Direction::Incoming)
            .map(|e| (e.id(), e.target(), e.source(), e.weight().clone()))
            .collect();

        self.delete_edges_of_node(node_index);

        if !self.input_port_map.contains_node(node_id)
            && !self.output_port_map.contains_node(node_id)
        {
            if let Some(changed_node) = self.g.node_weight(node_index).cloned() {
                let ports = changed_node.ports();
                let input_ports = ports.ports(&PortType::Input).clone();
                let output_ports = ports.ports(&PortType::Output).clone();
                if output_ports.len() == 1 && input_ports.len() == 1 {
                    if let Some(outgoing_edge) = outgoing_edges.first()
                        && outgoing_edges.len() == 1
                        && let (Some(output_port), Some(target_node)) =
                            (output_ports.first(), self.g.node_weight(outgoing_edge.1))
                    {
                        self.connect_nodes(
                            node_id,
                            output_port,
                            target_node.uuid(),
                            outgoing_edge.3.target_port(),
                            *outgoing_edge.3.distance(),
                        )?;
                    }
                    if let Some(incoming_edge) = incoming_edges.first()
                        && incoming_edges.len() == 1
                        && let (Some(input_port), Some(src_node)) =
                            (input_ports.first(), self.g.node_weight(incoming_edge.2))
                    {
                        self.connect_nodes(
                            src_node.uuid(),
                            incoming_edge.3.src_port(),
                            node_id,
                            input_port,
                            *incoming_edge.3.distance(),
                        )?;
                    }
                }
            }
        } else {
            self.input_port_map.remove_all_from_uuid(node_id);
            self.output_port_map.remove_all_from_uuid(node_id);
        }
        Ok(())
    }

    /// Inverts the [`OpticGraph`].
    ///
    /// # Errors
    ///
    /// This function will return an error if trying to invert a graph containing a non-invertible node.
    pub fn invert_graph(&mut self) -> OpmResult<()> {
        for node in self.g.node_weights_mut() {
            let node_to_be_inverted = !node.inverted();
            node.set_inverted(node_to_be_inverted).map_err(|_| {
                OpossumError::OpticGroup(
                    "group cannot be inverted because it contains a non-invertable node".into(),
                )
            })?;
        }
        for edge in self.g.edge_weights_mut() {
            edge.inverse();
        }
        self.g.reverse();
        Ok(())
    }

    fn external_nodes(&self, port_type: PortType) -> Vec<NodeIndex> {
        let edge_direction = match port_type {
            PortType::Input => Direction::Incoming,
            PortType::Output => Direction::Outgoing,
        };
        let mut nodes: Vec<NodeIndex> = Vec::default();
        for node_idx in self.g.node_indices() {
            let edges = self.edges_directed(node_idx, edge_direction).count();
            let ports = self
                .node_by_idx(node_idx)
                .unwrap()
                .ports()
                .names(&port_type)
                .len();
            if ports != edges {
                nodes.push(node_idx);
            }
        }
        nodes
    }

    /// Remove a port mapping. Returns `true` if successful.
    pub fn remove_mapped_port(&mut self, external_name: &str, port_type: PortType) -> bool {
        match port_type {
            PortType::Input => self.input_port_map.remove_key(external_name),
            PortType::Output => self.output_port_map.remove_key(external_name),
        }
    }

    /// Map a port of an internal node to an external port of the group.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - An external port name has already been assigned.
    /// - The `node_id` or `internal_name` does not exist.
    /// - The node is not an external node of the group.
    /// - The port is already internally connected.
    pub fn map_port(
        &mut self,
        node_id: Uuid,
        port_type: &PortType,
        internal_name: &str,
        external_name: &str,
    ) -> OpmResult<()> {
        let name_type = match port_type {
            PortType::Input => "input_1",
            PortType::Output => "output_1",
        };
        let port_map = match port_type {
            PortType::Input => &self.input_port_map,
            PortType::Output => &self.output_port_map,
        };
        if port_map.contains_external_name(external_name) {
            return Err(OpossumError::OpticGroup(format!(
                "external {name_type} port name already assigned"
            )));
        }
        let Some(node_idx) = self.node_idx_by_uuid(node_id) else {
            return Err(OpossumError::OpticGroup(format!(
                "node with id {node_id} not found"
            )));
        };
        if !self.external_nodes(*port_type).contains(&node_idx) {
            return Err(OpossumError::OpticGroup(format!(
                "node to be mapped is not an {name_type} node of the group"
            )));
        }
        let Some(node) = self.g.node_weight(node_idx) else {
            return Err(OpossumError::OpticGroup(format!(
                "node with id {node_id} not found"
            )));
        };
        if !node
            .ports()
            .names(port_type)
            .contains(&(internal_name.to_string()))
        {
            return Err(OpossumError::OpticGroup(format!(
                "internal {name_type} port name not found"
            )));
        }
        let edge_direction = match port_type {
            PortType::Input => Direction::Incoming,
            PortType::Output => Direction::Outgoing,
        };
        let edge_connected = match port_type {
            PortType::Input => self
                .g
                .edges_directed(node_idx, edge_direction)
                .map(|e| e.weight().target_port())
                .any(|p| p == internal_name),
            PortType::Output => self
                .g
                .edges_directed(node_idx, edge_direction)
                .map(|e| e.weight().src_port())
                .any(|p| p == internal_name),
        };
        if edge_connected {
            return Err(OpossumError::OpticGroup(format!(
                "port of {name_type} node is already internally connected"
            )));
        }
        match port_type {
            PortType::Input => self
                .input_port_map
                .add(external_name, node_id, internal_name)?,
            PortType::Output => self
                .output_port_map
                .add(external_name, node_id, internal_name)?,
        }
        Ok(())
    }

    fn src_node_port_exists(&self, src_node: NodeIndex, src_port: &str) -> bool {
        self.g
            .edges_directed(src_node, petgraph::Direction::Outgoing)
            .any(|e| e.weight().src_port() == src_port)
    }

    fn target_node_port_exists(&self, target_node: NodeIndex, target_port: &str) -> bool {
        self.g
            .edges_directed(target_node, petgraph::Direction::Incoming)
            .any(|e| e.weight().target_port() == target_port)
    }

    fn edges_directed(&self, idx: NodeIndex, dir: Direction) -> Edges<'_, LightFlow, Directed> {
        self.g.edges_directed(idx, dir)
    }
}
