use super::{ConnectionInfo, OpticGraph};
use crate::{
    core_optics::{OpticRef, PortType},
    error::{OpmResult, OpossumError},
    nodes::NodeGroup,
};
use itertools::Itertools;
use petgraph::{Direction, algo::connected_components, graph::NodeIndex, visit::EdgeRef};
use uuid::Uuid;

impl OpticGraph {
    /// Return `true` if the node with the given [`Uuid`] is not connected to any other node.
    ///
    /// # Errors
    ///
    /// This function returns an error if the given `node_id` is not found.
    pub fn is_stale_node(&self, node_id: Uuid) -> OpmResult<bool> {
        let idx = self
            .node_idx_by_uuid(node_id)
            .ok_or_else(|| OpossumError::Analysis("uuid does not exist".into()))?;
        let neighbors = self.g.neighbors_undirected(idx);
        Ok(neighbors.count() == 0 && !self.input_port_map.contains_node(node_id))
    }

    /// Return `true` if the node with the given [`Uuid`] has no incoming connections.
    ///
    /// # Errors
    ///
    /// This function returns an error if the given `node_id` does not exist in the graph.
    pub fn has_no_incoming_connections(&self, node_id: Uuid) -> OpmResult<bool> {
        let idx = self
            .node_idx_by_uuid(node_id)
            .ok_or_else(|| OpossumError::Analysis("uuid does not exist".into()))?;
        let neighbors = self.g.neighbors_directed(idx, Direction::Incoming);
        Ok(neighbors.count() == 0 && !self.input_port_map.contains_node(node_id))
    }

    /// Return `true` if the node with the given [`Uuid`] has at least one incoming connection.
    ///
    /// # Errors
    ///
    /// This function returns an error if the given `node_id` does not exist in the graph.
    pub fn has_input_connections(&self, node_id: Uuid) -> OpmResult<bool> {
        self.has_no_incoming_connections(node_id).map(|res| !res)
    }

    /// Return `true` if the node with the given [`Uuid`] has at least one outgoing connection.
    ///
    /// # Errors
    ///
    /// This function will return an error if the given `node_id` is not found.
    pub fn has_output_connections(&self, node_id: Uuid) -> OpmResult<bool> {
        let idx = self
            .node_idx_by_uuid(node_id)
            .ok_or_else(|| OpossumError::Analysis("uuid does not exist".into()))?;
        let neighbors = self.g.neighbors_directed(idx, Direction::Outgoing);
        Ok(neighbors.count() != 0 || self.output_port_map.contains_node(node_id))
    }

    /// Returns `true` if this [`OpticGraph`] consists of a single connected tree.
    ///
    /// The graph is considered single-tree if all nodes are connected (ignoring edge directions).
    #[must_use]
    pub fn is_single_tree(&self) -> bool {
        if self.is_empty() {
            return true;
        }
        connected_components(&self.g) == 1
    }

    /// Returns the (optical) node with the given [`Uuid`].
    ///
    /// # Errors
    ///
    /// This function will return an error if the node with the given [`Uuid`] does not exist.
    pub fn node(&self, uuid: Uuid) -> OpmResult<OpticRef> {
        // Direct search without handling intermediate Results
        self.g
            .node_weights()
            .find(|node| node.uuid() == uuid)
            .cloned()
            .ok_or_else(|| OpossumError::OpticScenery("node with given uuid does not exist".into()))
    }

    /// Returns a mutable reference to the (optical) node with the given [`Uuid`].
    ///
    /// # Errors
    ///
    /// This function will return an error if the node with the given [`Uuid`] does not exist.
    pub fn node_mut(&mut self, uuid: Uuid) -> OpmResult<&mut OpticRef> {
        let idx = self.node_idx_by_uuid(uuid).ok_or_else(|| {
            OpossumError::OpticScenery("node with given uuid does not exist".into())
        })?;
        Ok(&mut self.g[idx])
    }

    /// Returns a reference to the optical node specified by its [`Uuid`] and the Uuid of the group in which it is contained.
    ///
    /// This function is similar to [`OpticGraph::node`] but also checks recursively for
    /// the node in all sub-groups.
    ///
    /// # Errors
    ///
    /// This function will return an error if the node does not exist.
    pub fn node_recursive(&self, uuid: Uuid, group_id: Uuid) -> OpmResult<(OpticRef, Uuid)> {
        if let Ok(node) = self.node(uuid) {
            Ok((node, group_id))
        } else {
            for node_ref in self.g.node_weights() {
                if let Some(group) = node_ref.as_any().downcast_ref::<NodeGroup>()
                    && let Ok((node, group_id)) = group.node_recursive(uuid)
                {
                    return Ok((node, group_id));
                }
            }
            Err(OpossumError::OpticScenery(
                "node with given uuid does not exist".into(),
            ))
        }
    }

    /// Recursively search for a mutable reference to the node with the given `uuid` in this graph
    /// and all nested sub-groups.
    ///
    /// # Errors
    /// Returns [`OpossumError::OpticScenery`] if the node does not exist.
    pub fn node_recursive_mut(&mut self, uuid: Uuid) -> OpmResult<&mut OpticRef> {
        if let Some(idx) = self.node_idx_by_uuid(uuid) {
            return Ok(&mut self.g[idx]);
        }
        for node in self.g.node_weights_mut() {
            if let Some(group) = node.as_any_mut().downcast_mut::<NodeGroup>()
                && let Ok(target) = group.graph_mut().node_recursive_mut(uuid)
            {
                return Ok(target);
            }
        }
        Err(OpossumError::OpticScenery(
            "node with given uuid does not exist".into(),
        ))
    }

    /// Returns the node a reference in this graph refers to, found in this graph or in a group
    /// nested in it.
    ///
    /// # Arguments
    ///
    /// * `uuid` - the uuid of the referenced node.
    ///
    /// # Errors
    ///
    /// Returns an [`OpossumError::Analysis`] if the node is neither in this graph nor in a group
    /// nested in it.
    pub fn reference_target_mut(&mut self, uuid: Uuid) -> OpmResult<&mut OpticRef> {
        self.node_recursive_mut(uuid).map_err(|_| {
            OpossumError::Analysis(format!(
                "referenced node with id {uuid} is neither in this group nor in a group nested in it"
            ))
        })
    }

    /// Return a reference to the optical node specified by its node index.
    ///
    /// This function is mainly useful for setting up a reference node.
    ///
    /// # Errors
    ///
    /// This function will return [`OpossumError::OpticScenery`] if the node does not exist.
    pub fn node_by_idx(&self, node: NodeIndex) -> OpmResult<OpticRef> {
        let node = self
            .g
            .node_weight(node)
            .ok_or_else(|| OpossumError::OpticScenery("node index does not exist".into()))?;
        Ok(node.clone())
    }

    /// Return a mutable reference to the optical node specified by its node index.
    ///
    /// This function is mainly useful for setting up a reference node.
    ///
    /// # Errors
    ///
    /// This function will return [`OpossumError::OpticScenery`] if the node does not exist.
    pub fn node_by_idx_mut(&mut self, node: NodeIndex) -> OpmResult<&mut OpticRef> {
        let node = self
            .g
            .node_weight_mut(node)
            .ok_or_else(|| OpossumError::OpticScenery("node index does not exist".into()))?;
        Ok(node)
    }

    /// Return the (internal graph) [`NodeIndex`] of the node with the given [`Uuid`].
    ///
    /// `None` is returned if the node with the given [`Uuid`] does not exist.
    #[must_use]
    pub fn node_idx_by_uuid(&self, uuid: Uuid) -> Option<NodeIndex> {
        // Fast O(1) lookup using the internal map
        self.uuid_to_idx.get(&uuid).copied()
    }

    /// Returns all nodes of this [`OpticGraph`].
    #[must_use]
    pub fn nodes(&self) -> Vec<&OpticRef> {
        self.g.node_weights().collect()
    }

    /// Returns all node connections of this [`OpticGraph`].
    ///
    /// # Panics
    ///
    /// Panics theoretically, if the internal [`NodeIndex`]es were not found while looping over all edges.
    #[must_use]
    pub fn connections(&self) -> Vec<ConnectionInfo> {
        let mut connections = Vec::<ConnectionInfo>::new();
        for edge_ref in self.g.edge_references() {
            let src_id = self.g.node_weight(edge_ref.source()).unwrap().uuid();
            let target = self.g.node_weight(edge_ref.target()).unwrap();
            let target_id = target.uuid();
            let src_port = edge_ref.weight().src_port();
            let target_port = edge_ref.weight().target_port();
            let dist = edge_ref.weight().distance();
            let connection = ConnectionInfo {
                src_id,
                src_port: src_port.to_string(),
                target_id,
                target_port: target_port.to_string(),
                distance: *dist,
            };
            connections.push(connection);
        }
        connections
    }

    /// Returns the connections of this [`OpticGraph`] whose distance placed a node in the last
    /// positioning run (see [`LightFlow::placed_by_distance`](crate::light::LightFlow::placed_by_distance)).
    ///
    /// A distance into a node placed absolutely, or into a reference taking the placement of the
    /// node it refers to, places nothing: such a connection is not listed.
    #[must_use]
    pub fn connections_placing_by_distance(&self) -> Vec<ConnectionInfo> {
        // Both iterate the edges in the order of their index.
        self.connections()
            .into_iter()
            .zip(self.g.edge_weights())
            .filter(|(_, flow)| flow.placed_by_distance())
            .map(|(connection, _)| connection)
            .collect()
    }

    /// Returns all outgoing connections from the node with the given [`Uuid`].
    ///
    /// Each outgoing connection is represented as a [`ConnectionInfo`], including
    /// source and target IDs, port names, and distance.
    ///
    /// # Parameters
    /// - `node_id`: UUID of the source node whose outgoing connections are requested.
    ///
    /// # Returns
    /// A vector of [`ConnectionInfo`] representing all outgoing edges of the node.
    ///
    /// # Panics
    /// This function may panic if the internal graph contains edges referencing non-existent nodes.
    #[must_use]
    pub fn get_outgoing_connection_info_of_node(&self, node_id: Uuid) -> Vec<ConnectionInfo> {
        let mut connections = Vec::<ConnectionInfo>::new();
        for edge_ref in self.g.edge_references() {
            let src_id = self.g.node_weight(edge_ref.source()).unwrap().uuid();
            if node_id == src_id {
                let target_node = self.g.node_weight(edge_ref.target()).unwrap();
                let connection = ConnectionInfo {
                    src_id,
                    src_port: edge_ref.weight().src_port().to_string(),
                    target_id: target_node.uuid(),
                    target_port: edge_ref.weight().target_port().to_string(),
                    distance: *edge_ref.weight().distance(),
                };
                connections.push(connection);
            }
        }
        connections
    }

    /// Returns all connections from the node with the given [`Uuid`].
    ///
    /// Each connection is represented as a [`ConnectionInfo`], including
    /// source and target IDs, port names, and distance.
    ///
    /// # Parameters
    /// - `node_id`: UUID of the source node whose connections are requested.
    ///
    /// # Returns
    /// A vector of [`ConnectionInfo`] representing all edges of the node.
    ///
    /// # Panics
    /// This function may panic if the internal graph contains edges referencing non-existent nodes.
    #[must_use]
    pub fn get_connection_info_of_node(&self, node_id: Uuid) -> Vec<ConnectionInfo> {
        let mut connections = Vec::<ConnectionInfo>::new();
        for edge_ref in self.g.edge_references() {
            let src = self.g.node_weight(edge_ref.source()).unwrap();
            let target = self.g.node_weight(edge_ref.target()).unwrap();
            if node_id == src.uuid() || node_id == target.uuid() {
                let connection = ConnectionInfo {
                    src_id: src.uuid(),
                    src_port: edge_ref.weight().src_port().to_string(),
                    target_id: target.uuid(),
                    target_port: edge_ref.weight().target_port().to_string(),
                    distance: *edge_ref.weight().distance(),
                };
                connections.push(connection);
            }
        }
        connections
    }

    /// Returns all incoming connections from the node with the given [`Uuid`].
    ///
    /// Each incoming connection is represented as a [`ConnectionInfo`], including
    /// source and target IDs, port names, and distance.
    ///
    /// # Parameters
    /// - `node_id`: UUID of the source node whose incoming connections are requested.
    ///
    /// # Returns
    /// A vector of [`ConnectionInfo`] representing all incoming edges of the node.
    ///
    /// # Panics
    /// This function may panic if the internal graph contains edges referencing non-existent nodes.
    #[must_use]
    pub fn get_incoming_connection_info_of_node(&self, node_id: Uuid) -> Vec<ConnectionInfo> {
        let mut connections = Vec::<ConnectionInfo>::new();
        for edge_ref in self.g.edge_references() {
            let target_id = self.g.node_weight(edge_ref.target()).unwrap().uuid();
            if node_id == target_id {
                let connection = ConnectionInfo {
                    src_id: self.g.node_weight(edge_ref.source()).unwrap().uuid(),
                    src_port: edge_ref.weight().src_port().to_string(),
                    target_id,
                    target_port: edge_ref.weight().target_port().to_string(),
                    distance: *edge_ref.weight().distance(),
                };
                connections.push(connection);
            }
        }
        connections
    }

    /// Returns the number of nodes in this [`OpticGraph`].
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.g.node_count()
    }

    /// Returns the number of connection (edges) in this [`OpticGraph`].
    #[must_use]
    pub fn edge_count(&self) -> usize {
        self.g.edge_count()
    }

    /// Returns `true` if the node is an input node.
    ///
    /// This function checks if a node with the given [`NodeIndex`] has an unconnected input port.
    ///
    /// # Errors
    ///
    /// This function returns an error if the given `node_id` is not found.
    pub fn is_incoming_node(&self, node_id: Uuid) -> OpmResult<bool> {
        let nr_of_input_ports = self.node(node_id)?.ports().ports(&PortType::Input).len();
        let idx = self
            .node_idx_by_uuid(node_id)
            .ok_or_else(|| OpossumError::OpticGroup("node_id does not exist".into()))?;
        let nr_of_incoming_edges = self.g.edges_directed(idx, Direction::Incoming).count();
        Ok(nr_of_incoming_edges < nr_of_input_ports)
    }

    /// Returns `true` if the node is an output node.
    ///
    /// This function checks if a node with the given [`NodeIndex`] has an unconnected output port.
    ///
    /// # Errors
    ///
    /// This function returns an error if the given `node_id` does not exist.
    pub fn is_output_node(&self, node_id: Uuid) -> OpmResult<bool> {
        let ports = self.node(node_id)?.ports();
        let nr_of_output_ports = ports.ports(&PortType::Output).len();
        let idx = self
            .node_idx_by_uuid(node_id)
            .ok_or_else(|| OpossumError::OpticGroup("node_id does not exist".into()))?;
        let nr_of_outgoing_edges = self.g.edges_directed(idx, Direction::Outgoing).count();
        debug_assert!(
            nr_of_outgoing_edges <= nr_of_output_ports,
            "# of outgoing edges > # of output ports ???"
        );
        Ok(nr_of_outgoing_edges < nr_of_output_ports)
    }

    /// Returns `true` if the given internal port of a node is mapped to one of this group's
    /// external output ports.
    ///
    /// Respects graph inversion: when the graph is inverted the input port map acts as the
    /// effective output map, as it does when a ray-trace run records a group's outputs.
    ///
    /// # Arguments
    ///
    /// * `node_id` - UUID of the internal node whose port is being checked.
    /// * `port` - Internal port name to look up.
    pub(crate) fn is_mapped_output_port(&self, node_id: Uuid, port: &str) -> bool {
        let portmap = if self.is_inverted() {
            self.port_map(&PortType::Input)
        } else {
            self.port_map(&PortType::Output)
        };
        portmap.contains_port_of_node(node_id, port)
    }

    /// Recursively finds all nodes of type "source port" and returns their UUIDs.
    ///
    /// # Errors
    ///
    /// This function returns an error if nested sub-ports cannot be retrieved.
    pub fn find_source_ports(&self) -> OpmResult<Vec<Uuid>> {
        let mut source_ports = Vec::new();
        for node_ref in self.nodes() {
            let node_id = node_ref.uuid();
            if node_ref.node_attr().node_type() == "source port" {
                source_ports.push(node_id);
            }
            if let Some(group) = node_ref.as_any().downcast_ref::<NodeGroup>() {
                let sub_ports = group.graph.find_source_ports()?;
                source_ports.extend(sub_ports);
            }
        }
        Ok(source_ports)
    }

    /// Returns the component a port of a node leads to: the node itself, or for a group the
    /// component inside it that the port is mapped to, through any number of nested groups.
    ///
    /// `None` is returned if the node does not exist or the port is not mapped.
    fn component_at_port(
        &self,
        node_id: Uuid,
        port: &str,
        port_type: PortType,
    ) -> Option<&OpticRef> {
        let node = &self.g[self.node_idx_by_uuid(node_id)?];
        let Some(group) = node.as_any().downcast_ref::<NodeGroup>() else {
            return Some(node);
        };
        let graph = group.graph();
        let (inner_id, inner_port) = graph.port_map(&port_type).get(port)?;
        graph.component_at_port(*inner_id, inner_port, port_type)
    }

    /// Returns the connections between the components of this graph and of all nested groups, as
    /// source and target. A connection to a group ends at the component behind its port.
    fn component_connections(&self) -> Vec<(&OpticRef, &OpticRef)> {
        let mut connections: Vec<(&OpticRef, &OpticRef)> = self
            .connections()
            .iter()
            .filter_map(|c| {
                Some((
                    self.component_at_port(c.src_id, &c.src_port, PortType::Output)?,
                    self.component_at_port(c.target_id, &c.target_port, PortType::Input)?,
                ))
            })
            .collect();
        for node in self.g.node_weights() {
            if let Some(group) = node.as_any().downcast_ref::<NodeGroup>() {
                connections.extend(group.graph().component_connections());
            }
        }
        connections
    }

    /// Returns the components the light of a component reaches along the connections, into and out
    /// of nested groups, whether or not they let it pass.
    ///
    /// Light passing a reference reaches the component it refers to, and goes on behind the
    /// reference. Light is not followed through an inverted group, nor inside a group it passes
    /// through a reference.
    ///
    /// # Arguments
    ///
    /// * `source_id` - the component that sends out the light, in this graph or a nested group.
    ///
    /// # Returns
    ///
    /// The components, the nearest first and each once. The one that sends out the light is among
    /// them only if its light comes back to it through a reference.
    #[must_use]
    pub fn components_fed_by(&self, source_id: Uuid) -> Vec<Uuid> {
        let connections = self.component_connections();
        let mut passed = vec![source_id];
        let mut components = Vec::new();
        let mut next = 0;
        while let Some(&current) = passed.get(next) {
            for (_, target) in connections.iter().filter(|(src, _)| src.uuid() == current) {
                let id = target.uuid();
                if !passed.contains(&id) {
                    passed.push(id);
                    components.push(target.referenced_node_id().unwrap_or(id));
                }
            }
            next += 1;
        }
        components.into_iter().unique().collect()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::nodes::{BeamSplitter, Dummy, NodeGroup, NodeReference};
    use num_traits::Zero;
    use uom::si::f64::Length;

    /// The light of `before` runs through two nested groups to `behind`: it reaches the components
    /// in them in the order of the light, not the groups themselves. `unmapped`, beside them in the
    /// inner group, and `other`, which feeds `behind` from elsewhere, are not reached, and against
    /// the light nothing is.
    #[test]
    fn components_fed_by_follows_the_light_through_nested_groups() -> OpmResult<()> {
        let mut inner = NodeGroup::new("inner");
        let first = inner.add_node(Dummy::default())?;
        let second = inner.add_node(Dummy::default())?;
        let unmapped = inner.add_node(Dummy::default())?;
        inner.connect_nodes(first, "output_1", second, "input_1", Length::zero())?;
        inner.map_input_port(first, "input_1", "in")?;
        inner.map_output_port(second, "output_1", "out")?;
        let mut outer = NodeGroup::new("outer");
        let inner_id = outer.add_node(inner)?;
        outer.map_input_port(inner_id, "in", "outer_in")?;
        outer.map_output_port(inner_id, "out", "outer_out")?;

        let mut scenery = NodeGroup::default();
        let before = scenery.add_node(Dummy::default())?;
        let outer_id = scenery.add_node(outer)?;
        let behind = scenery.add_node(BeamSplitter::default())?;
        let other = scenery.add_node(Dummy::default())?;
        scenery.connect_nodes(before, "output_1", outer_id, "outer_in", Length::zero())?;
        scenery.connect_nodes(outer_id, "outer_out", behind, "input_1", Length::zero())?;
        scenery.connect_nodes(other, "output_1", behind, "input_2", Length::zero())?;

        let graph = scenery.graph();
        assert_eq!(graph.components_fed_by(before), [first, second, behind]);
        assert_eq!(graph.components_fed_by(second), [behind]);
        assert_eq!(graph.components_fed_by(other), [behind]);
        for end in [behind, unmapped, Uuid::nil()] {
            assert!(graph.components_fed_by(end).is_empty());
        }
        Ok(())
    }

    /// A Mach-Zehnder interferometer: what stands behind both arms is reached over two paths, but
    /// listed once.
    #[test]
    fn components_fed_by_lists_what_two_paths_reach_once() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let first = scenery.add_node(BeamSplitter::default())?;
        let arm_1 = scenery.add_node(Dummy::default())?;
        let arm_2 = scenery.add_node(Dummy::default())?;
        let second = scenery.add_node(BeamSplitter::default())?;
        let behind = scenery.add_node(Dummy::default())?;
        for (src, src_port, target, target_port) in [
            (first, "out1_trans1_refl2", arm_1, "input_1"),
            (first, "out2_trans2_refl1", arm_2, "input_1"),
            (arm_1, "output_1", second, "input_1"),
            (arm_2, "output_1", second, "input_2"),
            (second, "out1_trans1_refl2", behind, "input_1"),
        ] {
            scenery.connect_nodes(src, src_port, target, target_port, Length::zero())?;
        }
        assert_eq!(
            scenery.graph().components_fed_by(first),
            [arm_1, arm_2, second, behind]
        );
        Ok(())
    }

    /// A double pass: the light of `before` passes `twice`, `between` and, through a reference,
    /// `twice` again, which is listed once. The light of `between` reaches `twice` through the
    /// reference alone; it goes on behind the reference, not behind the first pass, where `between`
    /// itself stands.
    #[test]
    fn components_fed_by_counts_a_reference_as_its_component() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let before = scenery.add_node(Dummy::default())?;
        let twice = scenery.add_node(Dummy::default())?;
        let between = scenery.add_node(Dummy::default())?;
        let back = scenery.add_node(NodeReference::from_node(&scenery.node(twice)?)?)?;
        let behind = scenery.add_node(Dummy::default())?;
        for (src, target) in [
            (before, twice),
            (twice, between),
            (between, back),
            (back, behind),
        ] {
            scenery.connect_nodes(src, "output_1", target, "input_1", Length::zero())?;
        }
        let graph = scenery.graph();
        assert_eq!(graph.components_fed_by(before), [twice, between, behind]);
        assert_eq!(graph.components_fed_by(between), [twice, behind]);
        Ok(())
    }

    #[test]
    fn node_by_uuid() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let n1 = graph.add_node(Dummy::default())?;
        assert!(graph.node(n1).is_ok());
        assert!(graph.node(Uuid::nil()).is_err());
        Ok(())
    }

    #[test]
    fn node_id() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let n1 = graph.add_node(Dummy::default())?;
        assert!(graph.node_idx_by_uuid(n1).is_some());
        assert!(graph.node_idx_by_uuid(Uuid::nil()).is_none());
        Ok(())
    }

    #[test]
    fn is_single_tree() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let n1 = graph.add_node(Dummy::default())?;
        let n2 = graph.add_node(Dummy::default())?;
        let n3 = graph.add_node(Dummy::default())?;
        let n4 = graph.add_node(Dummy::default())?;
        graph.connect_nodes(n1, "output_1", n2, "input_1", Length::zero())?;
        graph.connect_nodes(n3, "output_1", n4, "input_1", Length::zero())?;
        assert!(!graph.is_single_tree());
        graph.connect_nodes(n2, "output_1", n3, "input_1", Length::zero())?;
        assert!(graph.is_single_tree());
        Ok(())
    }

    #[test]
    fn has_input_connections_node_not_found() {
        let graph = OpticGraph::default();
        let result = graph.has_input_connections(Uuid::nil());
        assert!(result.is_err());
    }

    #[test]
    fn has_input_connections_no_edges() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let n1 = graph.add_node(Dummy::default())?;

        let result = graph.has_input_connections(n1)?;
        assert!(!result);
        Ok(())
    }

    #[test]
    fn has_input_connections_with_edge() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let n1 = graph.add_node(Dummy::default())?;
        let n2 = graph.add_node(Dummy::default())?;

        graph.connect_nodes(n1, "output_1", n2, "input_1", Length::zero())?;

        assert!(!graph.has_input_connections(n1)?);
        assert!(graph.has_input_connections(n2)?);
        Ok(())
    }

    #[test]
    fn has_input_connections_mapped_input_port() -> OpmResult<()> {
        let mut group = NodeGroup::default();
        let n1 = group.add_node(Dummy::default())?;
        group.map_input_port(n1, "input_1", "group_input")?;

        assert!(group.graph.has_input_connections(n1)?);
        Ok(())
    }

    #[test]
    fn has_output_connections_none() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let n1 = graph.add_node(Dummy::default())?;

        assert!(!graph.has_output_connections(n1)?);
        Ok(())
    }

    #[test]
    fn has_output_connections_with_edge() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let n1 = graph.add_node(Dummy::default())?;
        let n2 = graph.add_node(Dummy::default())?;

        graph.connect_nodes(n1, "output_1", n2, "input_1", Length::zero())?;

        assert!(graph.has_output_connections(n1)?);
        Ok(())
    }

    #[test]
    fn has_output_connections_only_incoming() -> OpmResult<()> {
        let mut graph = OpticGraph::default();
        let n1 = graph.add_node(Dummy::default())?;
        let n2 = graph.add_node(Dummy::default())?;

        graph.connect_nodes(n1, "output_1", n2, "input_1", Length::zero())?;

        assert!(!graph.has_output_connections(n2)?);
        Ok(())
    }

    #[test]
    fn has_output_connections_uuid_error() {
        let graph = OpticGraph::default();
        assert!(graph.has_output_connections(Uuid::nil()).is_err());
    }

    #[test]
    fn has_output_connections_when_output_mapped() -> OpmResult<()> {
        let mut group = NodeGroup::default();
        let n1 = group.add_node(Dummy::default())?;
        group.map_output_port(n1, "output_1", "output_1")?;

        assert!(group.graph.has_output_connections(n1)?);
        Ok(())
    }

    #[test]
    fn has_output_connections_already_assigned() -> OpmResult<()> {
        let mut group = NodeGroup::default();
        let n1 = group.add_node(Dummy::default())?;
        let n2 = group.add_node(Dummy::default())?;

        group.connect_nodes(n1, "output_1", n2, "input_1", Length::zero())?;

        assert!(group.map_output_port(n1, "output_1", "output_1").is_err());
        Ok(())
    }

    #[test]
    fn has_output_connections_no_edge_no_mapping() -> OpmResult<()> {
        let mut group = NodeGroup::default();
        let n1 = group.add_node(Dummy::default())?;

        assert!(!group.graph.has_output_connections(n1)?);
        Ok(())
    }
}
