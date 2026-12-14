use dioxus::html::geometry::euclid::default::Point2D;
use opossum_core::{
    core_optics::node_attr::NodePositioning,
    prelude::*,
    types::api_types::{
        AddPortMappingRequest, ConnectInfo, ConvertToGroupRequest, ConvertToGroupResponse,
        CutNodesResponse, DeleteNodeResponse, EncodedDocumentDelta, MoveNodesRequest,
        MoveNodesResponse, MutationResult, NewNode, NewRefNode, NodeInfo, NodePatchResponse,
        NodePortsResponse, NodePropertiesResponse, PasteNodesResponse, PortMappingsResponse,
        PortNamesResponse, PositioningRequest, RemovePortMapResponse, UpdateConnectionRequest,
        UpdateNodeRequest,
    },
};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::HTTP_API_CLIENT;

/// Get all child nodes of the current node group
///
/// # Errors
///
/// This function will return an error if
/// - the request fails (e.g. the node group with the given ID does not exist)
/// - the response cannot be deserialized into a vector of [`NodeInfo`] structs
pub async fn get_nodes(group_id: Uuid) -> Result<Vec<NodeInfo>, String> {
    HTTP_API_CLIENT()
        .get::<Vec<NodeInfo>>(&format!("/api/nodes/{group_id}/children"))
        .await
}
/// Get a list of all connections (edges) of the given node group.
///
/// # Errors
///
/// This function will return an error if
/// - the given `node_id` does not correspond to a group node.
pub async fn get_connections(group_id: Uuid) -> Result<Vec<ConnectInfo>, String> {
    HTTP_API_CLIENT()
        .get::<Vec<ConnectInfo>>(&format!("/api/nodes/{group_id}/connections"))
        .await
}
pub async fn get_port_maps_of_group(group_id: Uuid) -> Result<PortMappingsResponse, String> {
    HTTP_API_CLIENT()
        .get::<PortMappingsResponse>(&format!("/api/nodes/{group_id}/port_mappings"))
        .await
}

pub async fn get_ports_of_group(group_id: Uuid) -> Result<NodePortsResponse, String> {
    HTTP_API_CLIENT()
        .get::<NodePortsResponse>(&format!("/api/nodes/{group_id}/ports"))
        .await
}

/// Send a request to add a node to a node group.
///
/// # Errors
///
/// This function will return an error if
/// - the provided [`NewNode`] cannot be serialized
/// - the request fails (e.g. the node type is not valid)
/// - the `group_id` does not exist
/// - the response cannot be deserialized into the [`NodeInfo`] struct
pub async fn post_add_node(
    new_node_info: NewNode,
    group_id: Uuid,
) -> Result<MutationResult<NodeInfo>, String> {
    HTTP_API_CLIENT()
        .post::<NewNode, MutationResult<NodeInfo>>(
            &format!("/api/nodes/{group_id}/children"),
            new_node_info,
        )
        .await
}

/// Send a request to copy nodes.
///
/// # Errors
///
/// This function will return an error if
/// - the provided [`Uuid`] cannot be serialized
/// - the request fails (e.g. the node ide does not exist)
pub async fn post_copy_nodes(nodes: HashSet<Uuid>) -> Result<String, String> {
    HTTP_API_CLIENT()
        .post::<HashSet<Uuid>, String>("/api/operations/copy_nodes", nodes)
        .await
}

/// Duplicates the currently copied nodes into `group_id` at `pos`, minting a fresh uuid for each copy.
/// Moving nodes without duplicating them (a cut) is a separate call - see [`post_cut_nodes`].
///
/// # Errors
///
/// This function will return an error if the request fails (e.g. the target group does not exist)
/// or the response cannot be deserialized into a [`PasteNodesResponse`].
pub async fn post_paste_nodes(
    group_id: Uuid,
    pos: Point2D<f64>,
) -> Result<MutationResult<PasteNodesResponse>, String> {
    HTTP_API_CLIENT()
        .post::<(Uuid, (f64, f64)), MutationResult<PasteNodesResponse>>(
            "/api/operations/paste_nodes",
            (group_id, (pos.x, pos.y)),
        )
        .await
}

/// Cut the currently copied nodes into `group_id` at `pos` - a UUID-preserving *move* rather than a
/// duplicate. Each node keeps its uuid, so references, port maps and connections pointing at it stay
/// valid; a node already in `group_id` is only repositioned, one from another group is relocated into it.
/// The whole gesture is a single undo step. See the backend's `post_cut_nodes` doc comment.
///
/// # Errors
///
/// This function will return an error if the request fails (e.g. the target group does not exist) or the
/// response cannot be deserialized into a [`CutNodesResponse`].
pub async fn post_cut_nodes(
    group_id: Uuid,
    pos: Point2D<f64>,
) -> Result<MutationResult<CutNodesResponse>, String> {
    HTTP_API_CLIENT()
        .post::<(Uuid, (f64, f64)), MutationResult<CutNodesResponse>>(
            "/api/operations/cut_nodes",
            (group_id, (pos.x, pos.y)),
        )
        .await
}

/// Send a request to add a reference node to a node group.
///
/// # Errors
///
/// This function will return an error if
/// - the provided [`NewRefNode`] cannot be serialized
/// - the provided [`Uuid`] of the node to be referred to does not exist
/// - the `group_id` does not exist
/// - the response cannot be deserialized into the [`NodeInfo`] struct
pub async fn post_add_ref_node(
    new_ref_info: NewRefNode,
    group_id: Uuid,
) -> Result<MutationResult<NodeInfo>, String> {
    HTTP_API_CLIENT()
        .post::<NewRefNode, MutationResult<NodeInfo>>(
            &format!("/api/nodes/{group_id}/references"),
            new_ref_info,
        )
        .await
}
/// Delete a whole selection - optical nodes and/or analyzers - together in one request, so the client
/// records a single undo step for the whole selection (see the backend's `delete_nodes`, which
/// classifies each id itself). Returns the merged [`DeleteNodeResponse`], with any deleted analyzers
/// reported in its `deleted_analyzers` field.
///
/// # Errors
///
/// This function will return an error if the request fails or the response cannot be deserialized
/// into a [`DeleteNodeResponse`].
pub async fn delete_nodes(ids: Vec<Uuid>) -> Result<MutationResult<DeleteNodeResponse>, String> {
    HTTP_API_CLIENT()
        .post::<Vec<Uuid>, MutationResult<DeleteNodeResponse>>("/api/nodes/delete", ids)
        .await
}
/// Get the `NodeInfo` of an optical node.
///
/// # Errors
///
/// This function will return an error if
/// - the provided [`Uuid`] cannot be serialized or found
pub async fn get_node_info(uuid: Uuid) -> Result<NodeInfo, String> {
    HTTP_API_CLIENT()
        .get_ron::<NodeInfo>(&format!("/api/nodes/{uuid}"))
        .await
}

/// Get the properties of an optical node.
///
/// # Errors
///
/// This function will return an error if
/// - the provided [`Uuid`] cannot be serialized or found
/// - the properties cannot be deserialized into the [`NodeInfo`] struct
pub async fn get_node_properties(uuid: Uuid) -> Result<NodePropertiesResponse, String> {
    HTTP_API_CLIENT()
        .get_ron::<NodePropertiesResponse>(&format!("/api/nodes/{uuid}/properties"))
        .await
}

/// Connect two nodes.
///
/// # Errors
///
/// This function will return an error if the provided [`ConnectInfo`] cannot be serialized or if the request fails.
pub async fn post_add_connection(
    connection: ConnectInfo,
    group_id: Uuid,
) -> Result<MutationResult<ConnectInfo>, String> {
    HTTP_API_CLIENT()
        .post::<ConnectInfo, MutationResult<ConnectInfo>>(
            &format!("/api/nodes/{group_id}/connections"),
            connection,
        )
        .await
}
/// Delete a connection between two nodes.
///
/// # Errors
///
/// This function will return an error if the provided [`ConnectInfo`] does not refer to
/// an existing connection or the server connection fails.
pub async fn delete_connection(
    connection: ConnectInfo,
    group_id: Uuid,
) -> Result<Option<EncodedDocumentDelta>, String> {
    let source_id = connection.src_uuid();
    let source_port = connection.src_port();
    HTTP_API_CLIENT()
        .delete::<Option<EncodedDocumentDelta>>(&format!(
            "/api/nodes/{group_id}/connections?src_uuid={source_id}&src_port={source_port}"
        ))
        .await
}
/// Update the physical distance between two nodes.
///
/// # Errors
///
/// This function will return an error if the connection could not be found.
pub async fn update_distance(
    connection: UpdateConnectionRequest,
    group_id: Uuid,
) -> Result<Option<EncodedDocumentDelta>, String> {
    HTTP_API_CLIENT()
        .patch_receive_json::<UpdateConnectionRequest, Option<EncodedDocumentDelta>>(
            &format!("/api/nodes/{group_id}/connections"),
            connection,
        )
        .await
}
/// Update the name of the node with the given `node_id`.
///
/// # Errors
///
/// This function will return an error if the `node_id` was not found.
pub async fn update_node_name(
    node_id: Uuid,
    node_name: &str,
) -> Result<Option<EncodedDocumentDelta>, String> {
    let update_request = UpdateNodeRequest {
        name: Some(node_name.to_string()),
        ..Default::default()
    };
    HTTP_API_CLIENT()
        .patch_receive_json::<UpdateNodeRequest, MutationResult<NodePatchResponse>>(
            &format!("/api/nodes/{node_id}"),
            update_request,
        )
        .await
        .map(|r| r.delta)
}

pub async fn get_node_references(node_id: Uuid) -> Result<HashMap<Uuid, Vec<Uuid>>, String> {
    HTTP_API_CLIENT()
        .get::<HashMap<Uuid, Vec<Uuid>>>(&format!("/api/nodes/{node_id}/references"))
        .await
}

/// Update the alignment of the node with the given `node_id`.
///
/// # Errors
/// This function will return an error if the `node_id` was not found or if the alignment cannot be serialized.
pub async fn update_node_alignment(
    node_id: Uuid,
    alignment: Isometry,
) -> Result<Option<EncodedDocumentDelta>, String> {
    let update_node_request = UpdateNodeRequest {
        alignment: Some(Some(alignment)),
        ..Default::default()
    };
    HTTP_API_CLIENT()
        .patch_receive_json::<UpdateNodeRequest, MutationResult<NodePatchResponse>>(
            &format!("/api/nodes/{node_id}"),
            update_node_request,
        )
        .await
        .map(|r| r.delta)
}

/// Get the hierarchy of the group with the given `group_id`.
///
/// # Errors
///
/// This function will return an error if the `group_id` was not found.
pub async fn get_group_hierarchy(group_id: Uuid) -> Result<Vec<(Uuid, String)>, String> {
    HTTP_API_CLIENT()
        .get::<Vec<(Uuid, String)>>(&format!("/api/nodes/{group_id}/hierarchy"))
        .await
}

/// Convert the given `nodes` into a subgroup of the specified `group_id`.
///
/// Returns information about the created group node and its connections.
///
/// # Errors
///
/// This function will return an error if the `group_id` was not found
/// or if any of the provided `nodes` are invalid.
pub async fn convert_nodes_to_group(
    nodes: Vec<Uuid>,
    group_id: Uuid,
) -> Result<MutationResult<ConvertToGroupResponse>, String> {
    let convert_to_group_request = ConvertToGroupRequest {
        group_id,
        nodes_to_convert: nodes,
    };
    HTTP_API_CLIENT()
        .post::<ConvertToGroupRequest, MutationResult<ConvertToGroupResponse>>(
            "/api/operations/convert_to_group",
            convert_to_group_request,
        )
        .await
}

/// Move the given `nodes` from `from_group_id` into `drop_group_id`.
///
/// # Errors
///
/// This function will return an error if either group was not found
/// or if any of the provided `nodes` are invalid.
pub async fn drop_nodes_into_group(
    nodes: Vec<Uuid>,
    from_group_id: Uuid,
    drop_group_id: Uuid,
) -> Result<MutationResult<MoveNodesResponse>, String> {
    let move_nodes_request = MoveNodesRequest {
        source_group_id: from_group_id,
        target_group_id: drop_group_id,
        nodes_to_move: nodes.clone(),
    };
    HTTP_API_CLIENT()
        .post::<MoveNodesRequest, MutationResult<MoveNodesResponse>>(
            "/api/operations/move_nodes",
            move_nodes_request,
        )
        .await
}

/// Update the property of the node with the given `node_id`.
///
/// # Errors
///
/// This function will return an error if the `node_id` was not found.
pub async fn update_node_property(
    node_id: Uuid,
    property_key_val: (String, Proptype),
) -> Result<Option<EncodedDocumentDelta>, String> {
    HTTP_API_CLIENT()
        .patch_ron_receive_json::<Proptype, Option<EncodedDocumentDelta>>(
            &format!("/api/nodes/{node_id}/properties/{}", property_key_val.0),
            property_key_val.1,
        )
        .await
}

/// Updates the isometry (position and orientation) of a node.
///
/// # Parameters
/// - `node_id`: The unique identifier of the node whose isometry is to be updated.
/// - `positioning`: The new positioning of the node.
/// - `anchor_inverted`: The anchor an absolute position is stated at, as a positioning run gave
///   it (see [`NodePlacement`](opossum_core::types::api_types::NodePlacement)); `None` keeps the
///   node's anchor.
///
/// # Returns
/// A [`Result`] containing:
/// - `Ok(String)`: The server's response if the update is successful.
/// - `Err(String)`: An error message returned from the server or the HTTP client.
///
/// # Errors
/// This function returns an error if:
/// - The HTTP request fails to reach the server (e.g., network issues).
/// - The server responds with an error status code (e.g., 4xx or 5xx).
/// - Serialization of the [`Isometry`] payload fails before sending.
pub async fn update_node_isometry(
    node_id: Uuid,
    positioning: NodePositioning,
    anchor_inverted: Option<bool>,
) -> Result<Option<EncodedDocumentDelta>, String> {
    let positioning_req = match positioning {
        NodePositioning::Absolute(pos) => PositioningRequest::Absolute(pos),
        NodePositioning::Automatic(_) => PositioningRequest::Automatic,
    };
    let update_node_request = UpdateNodeRequest {
        positioning: Some(positioning_req),
        anchor_inverted,
        ..Default::default()
    };
    HTTP_API_CLIENT()
        .patch_receive_json::<UpdateNodeRequest, MutationResult<NodePatchResponse>>(
            &format!("/api/nodes/{node_id}"),
            update_node_request,
        )
        .await
        .map(|r| r.delta)
}

/// Inverts a node, or sets it back; the backend moves its connections along.
///
/// # Parameters
/// - `node_id`: The unique identifier of the node to invert.
/// - `inverted`: Whether the node should be inverted.
///
/// # Returns
/// The changes to mirror onto the canvas - the moved connections and the new flag - and the
/// warnings to show, as the connections inverting cut, plus the optional undo delta.
///
/// # Errors
/// This function returns an error if the request fails or the backend rejects the inversion,
/// for example for a group, for a node with several ports and a mapped port, or for a reference
/// that would have to place a group backwards.
pub async fn update_node_inversion(
    node_id: Uuid,
    inverted: bool,
) -> Result<MutationResult<NodePatchResponse>, String> {
    let update_node_request = UpdateNodeRequest {
        inverted: Some(inverted),
        ..Default::default()
    };
    HTTP_API_CLIENT()
        .patch_receive_json::<UpdateNodeRequest, MutationResult<NodePatchResponse>>(
            &format!("/api/nodes/{node_id}"),
            update_node_request,
        )
        .await
}

pub async fn add_port_map(
    port_type: PortType,
    group_port_name: String,
    internal_port_name: String,
    internal_node_id: Uuid,
    group_id: Uuid,
) -> Result<MutationResult<PortNamesResponse>, String> {
    let add_port_mapping_request = AddPortMappingRequest {
        external_port_name: group_port_name.clone(),
        internal_node_id,
        internal_port_name,
        port_type,
    };
    HTTP_API_CLIENT()
        .post::<AddPortMappingRequest, MutationResult<PortNamesResponse>>(
            &format!("/api/nodes/{group_id}/port_mappings"),
            add_port_mapping_request,
        )
        .await
}

/// Get the whole document's amplifier-candidate set (node uuids only - names are resolved
/// separately, per scenario, via `get_pump_scenario_amplifiers`).
///
/// # Errors
///
/// This function will return an error if the request fails or the response cannot be deserialized.
pub async fn get_amplifier_candidates() -> Result<Vec<Uuid>, String> {
    HTTP_API_CLIENT()
        .get::<Vec<Uuid>>("/api/nodes/amplifier_candidates")
        .await
}

/// Mark or unmark a node as an amplifier candidate - a hardware fact independent of any pump
/// scenario. Unmarking also strips the node from every scenario's gain-model map on the backend.
///
/// # Errors
///
/// This function will return an error if the request fails or the `node_id` was not found.
pub async fn put_node_is_amplifier(
    node_id: Uuid,
    is_amplifier: bool,
) -> Result<Option<EncodedDocumentDelta>, String> {
    HTTP_API_CLIENT()
        .put_receive_json(&format!("/api/nodes/{node_id}/is_amplifier"), is_amplifier)
        .await
}

pub async fn remove_port_map(
    group_port_name: String,
    group_id: Uuid,
    port_type: PortType,
) -> Result<MutationResult<RemovePortMapResponse>, String> {
    let port_type_str = match port_type {
        PortType::Input => "Input",
        PortType::Output => "Output",
    };
    HTTP_API_CLIENT()
        .delete::<MutationResult<RemovePortMapResponse>>(
            &format!("/api/nodes/{group_id}/port_mappings?external_port_name={group_port_name}&port_type={port_type_str}")
        )
        .await
}
