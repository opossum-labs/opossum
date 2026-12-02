#![warn(missing_docs)]
//! # Undo Dispatcher for Node Groups
//!
//! Provides reversal mechanisms for all mutations described by [`GraphDelta`]
//! across hierarchical [`NodeGroup`] setups.

use super::NodeGroup;
use crate::{
    core_optics::node_attr::HasNodeAttr,
    error::OpmResult,
    nodes::node_group::optic_graph::{
        OpticGraph,
        delta::{GraphDeletionDelta, GraphDelta},
    },
};
use uuid::Uuid;

impl NodeGroup {
    /// Executes a mutating closure on the [`OpticGraph`] of either this group (if `target_group_id` matches)
    /// or targets the corresponding nested subgroup recursively.
    fn with_target_group_graph_mut<R>(
        &mut self,
        target_group_id: Uuid,
        f: impl FnOnce(&mut OpticGraph) -> OpmResult<R>,
    ) -> OpmResult<R> {
        if self.node_attr().uuid() == target_group_id {
            f(&mut self.graph)
        } else {
            self.with_group_node_mut(target_group_id, |group| f(group.graph_mut()))?
        }
    }

    /// Central undo dispatcher: reverses any graph mutation described by a [`GraphDelta`].
    ///
    /// Handles single-node adjustments, connection lifecycles, port mapping changes,
    /// deep cascading deletions, and composite sequences recursively across group hierarchies. A changed
    /// port mapping reaches the references to its group at once, so that a later step can connect them;
    /// call this on the root, as only references below this group are reached.
    ///
    /// # Errors
    /// Returns an error if any restoration phase encounters an invalid node ID, port, or graph cycle.
    pub fn apply_undo(&mut self, delta: &GraphDelta) -> OpmResult<()> {
        match delta {
            GraphDelta::NodeAdded {
                group_id, node_id, ..
            } => {
                self.with_target_group_graph_mut(*group_id, |g| {
                    g.remove_node_no_cascade(*node_id)
                })?;
            }
            GraphDelta::NodeDeleted(deletion_delta) => {
                self.revert_deletion(deletion_delta)?;
            }
            GraphDelta::NodesConnected {
                group_id,
                connection,
                displaced_port_mappings,
            } => {
                self.with_target_group_graph_mut(*group_id, |g| {
                    g.disconnect_nodes(connection.src_id, &connection.src_port)
                })?;
                for mapping in displaced_port_mappings {
                    self.with_target_group_graph_mut(mapping.group_id, |g| {
                        g.map_port(
                            mapping.internal_node_id,
                            &mapping.port_type,
                            &mapping.internal_port_name,
                            &mapping.external_name,
                        )
                    })?;
                }
            }
            GraphDelta::NodesDisconnected {
                group_id,
                connection,
            } => {
                self.with_target_group_graph_mut(*group_id, |g| {
                    g.connect_nodes(
                        connection.src_id,
                        &connection.src_port,
                        connection.target_id,
                        &connection.target_port,
                        connection.distance,
                    )
                })?;
            }
            GraphDelta::ConnectionDistanceChanged {
                group_id,
                src_id,
                src_port,
                old_distance,
                ..
            } => {
                self.with_target_group_graph_mut(*group_id, |g| {
                    g.update_connection_distance(*src_id, src_port, *old_distance)
                })?;
            }
            GraphDelta::PortMapped(mapping) => {
                self.with_target_group_graph_mut(mapping.group_id, |g| {
                    g.remove_mapped_port(&mapping.external_name, mapping.port_type);
                    Ok(())
                })?;
                self.graph.refresh_reference_ports()?;
            }
            GraphDelta::PortUnmapped(mapping) => {
                self.with_target_group_graph_mut(mapping.group_id, |g| {
                    g.map_port(
                        mapping.internal_node_id,
                        &mapping.port_type,
                        &mapping.internal_port_name,
                        &mapping.external_name,
                    )
                })?;
                self.graph.refresh_reference_ports()?;
            }
            GraphDelta::Composite(deltas) => {
                for sub_delta in deltas.iter().rev() {
                    self.apply_undo(sub_delta)?;
                }
            }
        }
        Ok(())
    }

    /// Reverts a multi-entity deletion by re-inserting nodes, port mappings, and edges in phased order.
    fn revert_deletion(&mut self, delta: &GraphDeletionDelta) -> OpmResult<()> {
        // Phase 1: Re-insert all nodes into their original parent groups
        for record in &delta.deleted_nodes {
            self.with_target_group_graph_mut(record.parent_group_id, |g| {
                g.add_node_ref(record.node.clone()).map(|_| ())
            })?;
        }

        // Phase 2: Re-resolve references across all hierarchy levels
        self.graph.resolve_all_references()?;

        // Phase 3: Restore exposed port mappings; a later one may expose a port of a reference that an
        // earlier one brings back
        for mapping in &delta.removed_port_mappings {
            self.with_target_group_graph_mut(mapping.group_id, |g| {
                g.map_port(
                    mapping.internal_node_id,
                    &mapping.port_type,
                    &mapping.internal_port_name,
                    &mapping.external_name,
                )
            })?;
            self.graph.refresh_reference_ports()?;
        }

        // Phase 4: Reconnect edges
        for conn_rec in &delta.removed_connections {
            let conn = &conn_rec.connection;
            self.with_target_group_graph_mut(conn_rec.parent_group_id, |g| {
                g.connect_nodes(
                    conn.src_id,
                    &conn.src_port,
                    conn.target_id,
                    &conn.target_port,
                    conn.distance,
                )
            })?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        core_optics::PortType,
        meter,
        nodes::{Dummy, NodeReference},
    };

    /// Builds `root { G { A, B }, R -> G, X }` with `A.output_1` mapped as `out_1` and `B.output_1` as
    /// `out_2`, and `R.out_2` connected to `X`.
    ///
    /// # Returns
    ///
    /// The root and the uuids of `G`, `B` and `R`.
    fn group_with_connected_reference() -> OpmResult<(NodeGroup, [Uuid; 3])> {
        let mut root = NodeGroup::default();
        let mut group = NodeGroup::new("G");
        let a_id = group.add_node(Dummy::default())?;
        let b_id = group.add_node(Dummy::default())?;
        group.map_output_port(a_id, "output_1", "out_1")?;
        group.map_output_port(b_id, "output_1", "out_2")?;
        let group_id = root.add_node(group)?;
        let ref_id = root.add_node(NodeReference::from_node(&root.node(group_id)?)?)?;
        let x_id = root.add_node(Dummy::default())?;
        root.connect_nodes(ref_id, "out_2", x_id, "input_1", meter!(0.1))?;
        Ok((root, [group_id, b_id, ref_id]))
    }
    /// The names of the output ports of the node `id`, sorted.
    fn outputs(root: &NodeGroup, id: Uuid) -> OpmResult<Vec<String>> {
        let mut names = root.node(id)?.ports().names(&PortType::Output);
        names.sort();
        Ok(names)
    }

    /// Undoing the removal of a port mapping together with the connection of a reference at that port
    /// restores both in one step: the reference has the port again by the time it is connected.
    #[test]
    fn undo_restores_a_connection_of_a_reference_after_its_port() -> OpmResult<()> {
        let (mut root, [group_id, _, ref_id]) = group_with_connected_reference()?;
        let disconnected = root.disconnect_nodes(ref_id, "out_2")?;
        let unmapped = root.with_group_node_mut(group_id, |g| {
            g.remove_mapped_port("out_2", PortType::Output)
        })??;
        root.graph_mut().refresh_reference_ports()?;
        assert_eq!(outputs(&root, ref_id)?, vec!["out_1"]);

        root.apply_undo(&GraphDelta::Composite(vec![disconnected, unmapped]))?;

        assert_eq!(outputs(&root, ref_id)?, vec!["out_1", "out_2"]);
        assert_eq!(
            root.graph()
                .get_outgoing_connection_info_of_node(ref_id)
                .len(),
            1
        );
        Ok(())
    }

    /// Undoing the addition of a port mapping takes the port away from a reference as well.
    #[test]
    fn undo_of_a_port_mapping_takes_the_port_from_a_reference() -> OpmResult<()> {
        let (mut root, [group_id, b_id, ref_id]) = group_with_connected_reference()?;
        let mapped =
            root.with_group_node_mut(group_id, |g| g.map_input_port(b_id, "input_1", "in_1"))??;
        root.graph_mut().refresh_reference_ports()?;
        assert_eq!(
            root.node(ref_id)?.ports().names(&PortType::Input),
            vec!["in_1"]
        );

        root.apply_undo(&mapped)?;

        assert_eq!(root.node(ref_id)?.ports().names(&PortType::Input).len(), 0);
        Ok(())
    }

    /// Undoing the deletion of a mapped node gives a reference to its group the port back.
    #[test]
    fn undo_of_a_deletion_gives_a_reference_its_port_back() -> OpmResult<()> {
        let (mut root, [_, b_id, ref_id]) = group_with_connected_reference()?;
        let deleted = root.delete_node(b_id)?;
        root.graph_mut().refresh_reference_ports()?;
        assert_eq!(outputs(&root, ref_id)?, vec!["out_1"]);

        root.apply_undo(&deleted)?;

        assert_eq!(outputs(&root, ref_id)?, vec!["out_1", "out_2"]);
        Ok(())
    }
}
