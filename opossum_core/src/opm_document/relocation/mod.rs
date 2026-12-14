//! Pure domain helpers for relocating nodes between [`NodeGroup`]s, preserving or severing
//! boundary connections, and cascading port-map removals.

use std::collections::HashSet;

use uuid::Uuid;

use crate::{
    error::OpmResult,
    meter,
    nodes::{ConnectionInfo, NodeGroup},
    opm_document::OpmDocument,
    prelude::PortType,
    types::api_types::ConnectInfo,
};

mod connection_preservation;
mod nodes;
mod port_map_cascade;

pub use connection_preservation::PreservedConnections;
pub use nodes::{
    CutRelocationOutcome, RelocationOutcome, SeveredLinksOutcome, relocate_nodes_in_document,
    relocate_nodes_severing_external_links, remove_relocated_nodes, sever_external_links,
};
pub use port_map_cascade::{
    PortMapCascadeRemoval, RemovedPortMapLevel, disconnect_exposed_port_cascades_for_node,
    remove_port_map_cascade, split_cascades_for_response,
};

/// Returns `true` if `node_id` in `scenery` is a [`NodeReference`](crate::nodes::NodeReference).
#[must_use]
pub fn is_reference_target(scenery: &NodeGroup, node_id: Uuid) -> bool {
    scenery
        .with_node_attr(node_id, |attr| {
            attr.properties().get("reference id").is_ok()
        })
        .unwrap_or(false)
}

/// Maps `node_id`'s `internal_name` port on `g` to `external_name`, dispatching on `port_type`.
///
/// # Errors
///
/// Returns an error under the same conditions as [`NodeGroup::map_input_port`] /
/// [`NodeGroup::map_output_port`].
pub fn map_port(
    g: &mut NodeGroup,
    port_type: PortType,
    node_id: Uuid,
    internal_name: &str,
    external_name: &str,
) -> OpmResult<()> {
    match port_type {
        PortType::Input => g.map_input_port(node_id, internal_name, external_name)?,
        PortType::Output => g.map_output_port(node_id, internal_name, external_name)?,
    };
    Ok(())
}

/// Builds a [`ConnectInfo`] from raw connection endpoints, enriching it with whether the target
/// node is a reference node (see [`is_reference_target`]).
#[must_use]
pub fn build_connect_info(
    scenery: &NodeGroup,
    src_id: Uuid,
    src_port: &str,
    target_id: Uuid,
    target_port: &str,
    distance: f64,
) -> ConnectInfo {
    let is_reference = is_reference_target(scenery, target_id);
    ConnectInfo::new(
        src_id,
        src_port.to_string(),
        target_id,
        target_port.to_string(),
        distance,
        is_reference,
    )
}

/// Categorized split of connections relative to a node subset.
pub struct ConnectionSplit {
    /// Connections where both source and target nodes are inside the set.
    pub inside: Vec<ConnectInfo>,
    /// Connections entering the set (target inside, source outside).
    pub input: Vec<ConnectInfo>,
    /// Connections leaving the set (source inside, target outside).
    pub output: Vec<ConnectInfo>,
}

/// Splits and classifies `connections` relative to `nodes` in `document`.
#[must_use]
pub fn split_sort_connections_from_document(
    document: &OpmDocument,
    connections: &[ConnectionInfo],
    nodes: &[Uuid],
) -> ConnectionSplit {
    let node_set: HashSet<Uuid> = nodes.iter().copied().collect();

    let mut split = ConnectionSplit {
        inside: Vec::new(),
        input: Vec::new(),
        output: Vec::new(),
    };

    let scenery = document.scenery();
    for c in connections {
        let is_reference = is_reference_target(scenery, c.target_id);
        let c_info = ConnectInfo::from_connection_info(c, is_reference);

        let src_inside = node_set.contains(&c_info.src_uuid());
        let tgt_inside = node_set.contains(&c_info.target_uuid());

        match (src_inside, tgt_inside) {
            (true, true) => split.inside.push(c_info),
            (true, false) => split.output.push(c_info),
            (false, true) => split.input.push(c_info),
            _ => {}
        }
    }

    split
}

/// Connects two nodes within `group` based on `conn`.
///
/// # Errors
///
/// Returns an error if the connection cannot be created.
pub fn connect_from_info(group: &mut NodeGroup, conn: &ConnectInfo) -> OpmResult<()> {
    group.connect_nodes(
        conn.src_uuid(),
        conn.src_port(),
        conn.target_uuid(),
        conn.target_port(),
        meter!(conn.distance()),
    )?;
    Ok(())
}

/// Reconnects every [`ConnectInfo`] in `connections` inside `group_id`'s graph.
///
/// # Errors
///
/// Returns an error if `group_id` doesn't resolve to a group, or a connection can't be re-created.
pub fn reconnect_all(
    document: &mut OpmDocument,
    group_id: Uuid,
    connections: &[ConnectInfo],
) -> OpmResult<()> {
    for conn in connections {
        document
            .scenery_mut()
            .with_group_node_mut(group_id, |g| connect_from_info(g, conn))??;
    }
    Ok(())
}
