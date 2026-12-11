#![warn(missing_docs)]
//! # Inverting a Node of a Group
//!
//! The user's `Invert Node` swaps the inputs and outputs of a node. Its connections and port
//! mappings name those ports, so [`NodeGroup::invert_node`] takes them off the node, turns it and
//! puts them back on the swapped ports, as one undoable [`GraphDelta`].

use super::NodeGroup;
use crate::{
    core_optics::{PortType, node_attr::HasNodeAttr},
    error::{OpmResult, OpossumError},
    nodes::node_group::{ConnectionInfo, optic_graph::delta::GraphDelta},
};
use log::warn;
use uuid::Uuid;

/// What inverting a node depends on, read before anything changes.
struct NodeToInvert {
    /// Name of the node, for messages.
    name: String,
    /// Whether the node is a group, which cannot be inverted yet.
    is_group: bool,
    /// Whether the node is inverted now.
    inverted: bool,
    /// The direction of the pass that placed the node, which inverting drops.
    placing_pass_inverted: Option<bool>,
    /// Whether the node has exactly one input and one output, so its links can move along.
    single_pass: bool,
}

/// The connections and port mappings of a node in its group.
struct NodeLinks {
    /// The mappings of the node's ports to the group, as port type and external name.
    mappings: Vec<(PortType, String)>,
    /// The connections ending at the node.
    incoming: Vec<ConnectionInfo>,
    /// The connections starting at the node.
    outgoing: Vec<ConnectionInfo>,
}

impl NodeLinks {
    /// All connections of the node, incoming first.
    fn connections(&self) -> impl Iterator<Item = &ConnectionInfo> {
        self.incoming.iter().chain(&self.outgoing)
    }
}

impl NodeGroup {
    /// Sets whether the node `node_id` of this group is passed inverted, as the user's `Invert Node`
    /// does, and moves its connections and port mappings along, so that the graph, the 3D view and
    /// the saved file agree.
    ///
    /// A node with one input and one output keeps its links: the incoming connection ends at its new
    /// input, the outgoing one starts at its new output, each at its distance, and a mapping keeps
    /// its external name, so the ports of this group stay as they are. Any other node loses its
    /// connections, which are logged; with a mapped port it is not inverted at all.
    ///
    /// A group cannot be inverted yet; a reference to it is inverted instead. Setting an inverted
    /// group from an older file back to forward stays allowed. The flag is set through
    /// [`OpticNode::set_inverted`](crate::core_optics::OpticNode::set_inverted), so a group also
    /// turns its graph back.
    ///
    /// # Arguments
    /// - `node_id`: a node of this group, not of a nested one, or this group itself
    /// - `inverted`: the direction to set
    ///
    /// # Returns
    /// A [`GraphDelta::Composite`] of the unmapping, disconnecting, [`GraphDelta::NodeInverted`],
    /// reconnecting and remapping, in that order; empty if the node already has this direction.
    ///
    /// # Errors
    /// Returns an error, and changes nothing, if `node_id` is unknown, if `inverted` is `true` for a
    /// group, if a node with several inputs or outputs has a mapped port, or if a connection cannot
    /// be made again.
    pub fn invert_node(&mut self, node_id: Uuid, inverted: bool) -> OpmResult<GraphDelta> {
        let node = self.node_to_invert(node_id)?;
        if node.inverted == inverted {
            return Ok(GraphDelta::Composite(Vec::new()));
        }
        if inverted && node.is_group {
            return Err(OpossumError::OpticGroup(format!(
                "group '{}' cannot be inverted; invert a reference to it instead",
                node.name
            )));
        }
        let links = self.links_of(node_id);
        if !node.single_pass && !links.mappings.is_empty() {
            let externals: Vec<&str> = links.mappings.iter().map(|(_, e)| e.as_str()).collect();
            return Err(OpossumError::OpticPort(format!(
                "inverting '{}' would take its ports away from the group, as it has more than one \
                 input or output; unmap {} first",
                node.name,
                externals.join(", ")
            )));
        }
        let mut deltas = Vec::new();
        if let Err(error) = self.turn_node(node_id, inverted, &node, &links, &mut deltas) {
            self.apply_undo(&GraphDelta::Composite(deltas))?;
            return Err(error);
        }
        Ok(GraphDelta::Composite(deltas))
    }

    /// Reads what inverting the node `node_id` depends on.
    ///
    /// # Errors
    /// Returns an error if `node_id` is unknown.
    fn node_to_invert(&mut self, node_id: Uuid) -> OpmResult<NodeToInvert> {
        self.with_node_mut(node_id, |node| {
            let ports = node.ports();
            NodeToInvert {
                name: node.node_attr().name().to_string(),
                is_group: node.as_any().is::<Self>(),
                inverted: node.node_attr().inverted(),
                placing_pass_inverted: node.node_attr().placing_pass_inverted(),
                single_pass: ports.names(&PortType::Input).len() == 1
                    && ports.names(&PortType::Output).len() == 1,
            }
        })
    }

    /// Collects the connections of the node `node_id` in this group and the mappings of its ports
    /// to this group.
    fn links_of(&self, node_id: Uuid) -> NodeLinks {
        let mappings = [PortType::Input, PortType::Output]
            .into_iter()
            .flat_map(|port_type| {
                self.graph
                    .port_map(&port_type)
                    .assigned_ports_for_node(node_id)
                    .into_iter()
                    .map(move |(external, _)| (port_type, external))
            })
            .collect();
        NodeLinks {
            mappings,
            incoming: self.graph.get_incoming_connection_info_of_node(node_id),
            outgoing: self.graph.get_outgoing_connection_info_of_node(node_id),
        }
    }

    /// Takes `links` off the node `node_id`, turns it to `inverted` and puts the links back on its
    /// swapped ports, or logs them as lost if the node has more than one input or output. Every
    /// change is pushed to `deltas`, so that the caller can undo a partial run.
    ///
    /// # Errors
    /// Returns an error if a link cannot be taken off or put back, or the node cannot be turned.
    fn turn_node(
        &mut self,
        node_id: Uuid,
        inverted: bool,
        node: &NodeToInvert,
        links: &NodeLinks,
        deltas: &mut Vec<GraphDelta>,
    ) -> OpmResult<()> {
        for (port_type, external) in &links.mappings {
            deltas.push(self.remove_mapped_port(external, *port_type)?);
        }
        for connection in links.connections() {
            deltas.push(self.disconnect_nodes(connection.src_id, &connection.src_port)?);
        }
        // The user's own orientation outranks an anchor a reference handed over.
        self.with_node_mut(node_id, |node| {
            node.node_attr_mut().set_placing_pass_inverted(None);
            node.set_inverted(inverted)
        })??;
        deltas.push(GraphDelta::NodeInverted {
            group_id: self.node_attr().uuid(),
            node_id,
            inverted,
            placing_pass_inverted: node.placing_pass_inverted,
        });
        if node.single_pass {
            self.reattach_links(node_id, links, deltas)
        } else {
            self.log_lost_connections(&node.name, links)
        }
    }

    /// Puts `links` back on the node `node_id`, which has one input and one output: each
    /// connection at its distance on the node's current input or output, each mapping under its
    /// external name.
    ///
    /// # Errors
    /// Returns an error if the node lacks an input or an output, or a link cannot be made.
    fn reattach_links(
        &mut self,
        node_id: Uuid,
        links: &NodeLinks,
        deltas: &mut Vec<GraphDelta>,
    ) -> OpmResult<()> {
        let (input, output) = self.with_node_mut(node_id, |node| {
            let ports = node.ports();
            let first = |port_type| ports.names(&port_type).into_iter().next();
            (first(PortType::Input), first(PortType::Output))
        })?;
        let (Some(input), Some(output)) = (input, output) else {
            return Err(OpossumError::OpticPort(
                "an inverted node lacks an input or an output".into(),
            ));
        };
        for c in &links.incoming {
            deltas.push(self.connect_nodes(c.src_id, &c.src_port, node_id, &input, c.distance)?);
        }
        for c in &links.outgoing {
            deltas.push(self.connect_nodes(
                node_id,
                &output,
                c.target_id,
                &c.target_port,
                c.distance,
            )?);
        }
        for (port_type, external) in &links.mappings {
            deltas.push(match port_type {
                PortType::Input => self.map_input_port(node_id, &input, external)?,
                PortType::Output => self.map_output_port(node_id, &output, external)?,
            });
        }
        Ok(())
    }

    /// Logs each connection of `links` that inverting the node `name` cut.
    ///
    /// # Errors
    /// Returns an error if an end of a connection is unknown.
    fn log_lost_connections(&self, name: &str, links: &NodeLinks) -> OpmResult<()> {
        let end = |id, port| -> OpmResult<String> {
            let node = self.with_node_attr(id, |attr| attr.name().to_string())?;
            Ok(format!("'{node}' ({port})"))
        };
        for c in links.connections() {
            warn!(
                "inverting '{name}' disconnected {} -> {}",
                end(c.src_id, &c.src_port)?,
                end(c.target_id, &c.target_port)?
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::Analyzable,
        core_optics::{NodeAttr, OpticNode},
        millimeter,
        nodes::{BeamSplitter, Dummy, EnergyMeter, SourcePort},
    };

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

    /// Inverting a node drops an anchor a reference handed it: the node is then anchored by its
    /// own orientation.
    #[test]
    fn invert_node_drops_the_anchor_of_a_placing_reference() -> OpmResult<()> {
        let mut top = NodeGroup::default();
        let id = top.add_node(Dummy::default())?;
        top.with_node_attr_mut(id, |attr| attr.set_placing_pass_inverted(Some(false)))?;
        let delta = top.invert_node(id, true)?;
        assert_eq!(
            top.with_node_attr(id, NodeAttr::placing_pass_inverted)?,
            None
        );
        assert!(top.with_node_attr(id, NodeAttr::anchor_inverted)?);

        top.apply_undo(&delta)?;
        assert_eq!(
            top.with_node_attr(id, NodeAttr::placing_pass_inverted)?,
            Some(false),
            "undo gives the anchor back"
        );
        Ok(())
    }

    /// Builds `source -> node -> meter` with distances 0.1 m and 0.2 m, the node entered at
    /// `input_1` and left at `output`.
    ///
    /// # Returns
    ///
    /// The group and the uuids of the source, the node and the meter.
    fn chain_through<T: Analyzable + Clone + 'static>(
        node: T,
        output: &str,
    ) -> OpmResult<(NodeGroup, [Uuid; 3])> {
        let mut group = NodeGroup::default();
        let src = group.add_node(SourcePort::default())?;
        let node = group.add_node(node)?;
        let meter = group.add_node(EnergyMeter::default())?;
        group.connect_nodes(src, "output_1", node, "input_1", millimeter!(100.0))?;
        group.connect_nodes(node, output, meter, "input_1", millimeter!(200.0))?;
        Ok((group, [src, node, meter]))
    }
    /// Builds `source -> splitter -> meter`, the splitter passing on at its first output.
    fn chain_through_splitter() -> OpmResult<(NodeGroup, [Uuid; 3])> {
        chain_through(BeamSplitter::default(), "out1_trans1_refl2")
    }
    /// The connections of `group` as `(source port, target port, distance in m)`, sorted.
    fn wiring(group: &NodeGroup) -> Vec<(String, String, f64)> {
        let mut wiring: Vec<_> = group
            .connections()
            .into_iter()
            .map(|c| (c.src_port, c.target_port, c.distance.value))
            .collect();
        wiring.sort_by(|a, b| a.partial_cmp(b).unwrap());
        wiring
    }

    /// Inverting a node with one input and one output moves its connections along: the incoming
    /// one ends at its new input, the outgoing one starts at its new output, each at its distance.
    /// Undo restores the connections and the flag.
    #[test]
    fn invert_node_moves_the_connections_of_a_single_pass_node() -> OpmResult<()> {
        let (mut group, [_, node, _]) = chain_through(Dummy::default(), "output_1")?;
        let before = wiring(&group);

        let delta = group.invert_node(node, true)?;
        assert_eq!(
            wiring(&group),
            vec![
                ("input_1".into(), "input_1".into(), 0.2),
                ("output_1".into(), "output_1".into(), 0.1),
            ]
        );

        group.apply_undo(&delta)?;
        assert_eq!(wiring(&group), before);
        assert!(!group.with_node_attr(node, NodeAttr::inverted)?);
        Ok(())
    }

    /// A mapped port keeps its external name and points at the swapped internal port, so the ports
    /// of the group stay as they are.
    #[test]
    fn invert_node_keeps_the_external_name_of_a_mapped_port() -> OpmResult<()> {
        let mut group = NodeGroup::default();
        let node = group.add_node(Dummy::default())?;
        group.map_input_port(node, "input_1", "in")?;
        group.map_output_port(node, "output_1", "out")?;
        let port_names = |group: &NodeGroup| {
            let ports = group.ports();
            (
                ports.names(&PortType::Input),
                ports.names(&PortType::Output),
            )
        };
        let before = port_names(&group);

        group.invert_node(node, true)?;
        assert_eq!(
            group.graph().port_map(&PortType::Input).get("in"),
            Some(&(node, "output_1".to_string()))
        );
        assert_eq!(
            group.graph().port_map(&PortType::Output).get("out"),
            Some(&(node, "input_1".to_string()))
        );
        assert_eq!(port_names(&group), before);
        Ok(())
    }

    /// A node with more than one input or output loses its connections on inverting.
    #[test]
    fn invert_node_disconnects_a_node_with_several_ports() -> OpmResult<()> {
        let (mut group, [_, splitter, _]) = chain_through_splitter()?;
        group.invert_node(splitter, true)?;
        assert!(group.connections().is_empty());
        assert!(group.with_node_attr(splitter, NodeAttr::inverted)?);
        Ok(())
    }

    /// A node with more than one input or output and a mapped port is not inverted; nothing
    /// changes.
    #[test]
    fn invert_node_rejects_a_mapped_node_with_several_ports() -> OpmResult<()> {
        let (mut group, [_, splitter, _]) = chain_through_splitter()?;
        group.map_output_port(splitter, "out2_trans2_refl1", "out")?;
        let before = wiring(&group);

        let error = group.invert_node(splitter, true).unwrap_err();
        assert!(error.to_string().contains("unmap"));
        assert_eq!(wiring(&group), before);
        assert!(!group.with_node_attr(splitter, NodeAttr::inverted)?);
        Ok(())
    }

    /// A node behind a splitter whose other output is mapped can be inverted: the mapping belongs
    /// to the splitter's other port and stays, and the node keeps its connections.
    #[test]
    fn invert_node_behind_a_splitter_with_a_mapped_other_output() -> OpmResult<()> {
        let mut group = NodeGroup::default();
        let src = group.add_node(SourcePort::default())?;
        let splitter = group.add_node(BeamSplitter::default())?;
        let node = group.add_node(Dummy::default())?;
        let meter = group.add_node(EnergyMeter::default())?;
        group.connect_nodes(src, "output_1", splitter, "input_1", millimeter!(100.0))?;
        group.connect_nodes(
            splitter,
            "out1_trans1_refl2",
            node,
            "input_1",
            millimeter!(200.0),
        )?;
        group.connect_nodes(node, "output_1", meter, "input_1", millimeter!(300.0))?;
        group.map_output_port(splitter, "out2_trans2_refl1", "out")?;

        group.invert_node(node, true)?;
        assert_eq!(
            wiring(&group),
            vec![
                ("input_1".into(), "input_1".into(), 0.3),
                ("out1_trans1_refl2".into(), "output_1".into(), 0.2),
                ("output_1".into(), "input_1".into(), 0.1),
            ]
        );
        assert_eq!(
            group.graph().port_map(&PortType::Output).get("out"),
            Some(&(splitter, "out2_trans2_refl1".to_string()))
        );
        Ok(())
    }

    /// Setting a node to the direction it already has changes nothing and records nothing.
    #[test]
    fn invert_node_to_the_same_direction_is_empty() -> OpmResult<()> {
        let (mut group, [_, node, _]) = chain_through(Dummy::default(), "output_1")?;
        let delta = group.invert_node(node, false)?;
        assert!(matches!(delta, GraphDelta::Composite(ref d) if d.is_empty()));
        Ok(())
    }
}
