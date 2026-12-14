use std::collections::HashMap;

use actix_web::{
    HttpRequest, HttpResponse, delete, get, patch, post,
    web::{self, Json},
};
use nalgebra::Point2;
use opossum_core::{
    core_optics::{NodeAttrExt, node_attr::HasNodeAttr},
    gain::PumpScenario,
    nodes::{GraphDelta, NodeReference, create_node_ref},
    opm_document::delta::{DeltaDirection, DocumentDelta, capture_old_node_request},
    prelude::{AnalyzerType, OpmDocument},
    types::api_types::{
        AnalyzerItemDto, ConnectInfo, DeleteNodeResponse, EncodedDocumentDelta, ErrorResponse,
        MutationResult, NewNode, NewRefNode, NodeInfo, NodePatchResponse, UpdateNodeRequest,
    },
};
use uuid::Uuid;

use crate::{
    analyzers::light_new_source,
    app_state::AppState,
    error::BackEndErrorResponse,
    helper_functions::{
        encode_delta, is_reference_target, resolve_reference_chain, rollback_if_unplaceable,
        ron_or_json_response,
    },
    sse_logger::capture_warnings,
    undo::{describe_delta, jump_target_for_delta},
};

/// Get all nodes of a group node
///
/// Return a list of all nodes of a group node specified by its UUID.
/// - **Note**: This function searches recursively for the UUID in the whole scenery.
#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the group node"),
    ),
    responses(
        (status = OK, description = "get all nodes of the group", content((Vec<NodeInfo> = "application/json"))),
        (status = BAD_REQUEST, description = "UUID not found or not a group node", content((ErrorResponse = "application/json")))
    )
)]
#[get("/{uuid}/children")]
pub async fn get_children(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
) -> Result<Json<Vec<NodeInfo>>, BackEndErrorResponse> {
    let document = data.document.lock();
    let scenery = document.scenery().clone();
    drop(document);
    let uuid = path.into_inner();

    let nodes_info = scenery.with_group_node(uuid, |g| {
        g.nodes()
            .iter()
            .map(|n| NodeInfo::from_analyzable(n.as_analyzable(), None))
            .collect::<Vec<NodeInfo>>()
    })?;
    Ok(Json(nodes_info))
}

/// Add a new node to a group node
///
/// This function adds a new optical node to a group node specified by its UUID.
/// - The node type as well as the coordinates of the corresponding GUI element must be given.
#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the optical node"),
    ),
    request_body(content = NewNode,
        description = "type and GUI position of node the optical node to be created",
        content_type = "application/json",
        example ="{\"node_type\": \"dummy\", \"gui_position\": [0.0,0.0]}"
    ),
    responses(
        (status = CREATED, body = MutationResult<NodeInfo>, description = "Node successfully created", content_type="application/json"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "Node of the given type not found, UUID not found, no group node", content_type="application/json")
    )
)]
#[post("/{uuid}/children")]
pub async fn post_children(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    node_type: web::Json<NewNode>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let new_node_info = node_type.into_inner();
    let mut new_node_ref = create_node_ref(new_node_info.node_type())?;
    new_node_ref
        .node_attr_mut()
        .set_gui_position(Some(Point2::new(
            new_node_info.gui_position().0,
            new_node_info.gui_position().1,
        )));

    let mut document = data.document.lock();
    let uuid = path.into_inner();
    let scenery = document.scenery_mut();

    // Use add_node_ref_with_delta to directly obtain GraphDelta::NodeAdded
    let (_, delta) = scenery
        .with_group_node_mut(uuid, |g| g.add_node_ref_with_delta(new_node_ref.clone()))??;

    let new_node_uuid = new_node_ref.node_attr().uuid();
    let analyzer_inverses = if document
        .scenery()
        .find_source_ports()?
        .contains(&new_node_uuid)
    {
        light_new_source(&mut document, new_node_uuid, None)
    } else {
        Vec::new()
    };
    drop(document);

    let mut batch = vec![DocumentDelta::Graph(Box::new(delta))];
    batch.extend(analyzer_inverses);
    let doc_delta =
        DocumentDelta::from_vec(batch).expect("batch always has at least Graph(NodeAdded)");
    let encoded = encode_delta(&doc_delta)?;

    let node_info = NodeInfo::from_analyzable(&*new_node_ref, None);
    Ok(HttpResponse::Created().json(MutationResult {
        data: node_info,
        delta: Some(encoded),
    }))
}

/// Get optical node properties
///
/// This function retrieves the properties of an optical node specified by its UUID. It also searches for the node recursively in the whole scenery.
/// Supports Content Negotiation: Use `Accept: application/ron` for RON format,
/// otherwise defaults to `application/json`.
#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the optical node"),
    ),
    responses(
        (status = OK, description = "get all node properties", content((NodeInfo = "application/json"),(NodeInfo ="application/ron"))),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found", content_type="application/json")
    )
)]
#[get("/{uuid}")]
#[allow(clippy::future_not_send)]
pub async fn get_node(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    req: HttpRequest,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let uuid = path.into_inner();
    let document = data.document.lock();
    // Retrieve the node info
    let node_ref = document.scenery().node_recursive(uuid)?.0;

    let mut node_info = NodeInfo::from_analyzable(&*node_ref, None);

    if let Ok(opossum_core::properties::Proptype::Uuid(referenced_node_id)) =
        node_ref.node_attr().get_property("reference id")
    {
        let referenced_node = document.scenery().node_recursive(*referenced_node_id)?.0;
        node_info.alignment = referenced_node.alignment();
        node_info.positioning = *referenced_node.positioning();
    }
    drop(document);
    ron_or_json_response(&req, &node_info)
}

// pub async fn get_node(
//     data: web::Data<AppState>,
//     path: web::Path<Uuid>,
//     req: HttpRequest,
// ) -> Result<HttpResponse, BackEndErrorResponse> {
//     let uuid = path.into_inner();
//     let document = data.document.lock();
//     // Retrieve the node info
//     let node_ref = document.scenery().node_recursive(uuid)?.0;
//     let node_info = NodeInfo::from_analyzable(&*node_ref, None);
//     drop(document);
//     ron_or_json_response(&req, &node_info)
// }

/// Propagates a name change on `uuid` to every reference node pointing at it, returning one
/// `Command::PatchNode` per reference. References store their own name copy (`ref (name)`, see
/// [`NodeReference`]), so without this the model (and saved `.opm`) would keep stale reference names
/// after a rename. Returns an empty `Vec` if `new` doesn't set a name, or `uuid` is the scenery root
/// (which has no references).
///
/// # Errors
///
/// Returns an error if resolving the scenery root, the set of referring nodes, or any individual
/// reference node's old value/parent group fails.
fn propagate_rename_to_references(
    document: &OpmDocument,
    uuid: Uuid,
    is_root: bool,
    new: &UpdateNodeRequest,
) -> Result<Vec<DocumentDelta>, BackEndErrorResponse> {
    let mut deltas = Vec::new();
    let Some(name) = &new.name else {
        return Ok(deltas);
    };
    if is_root {
        return Ok(deltas);
    }
    let ref_name = format!("ref ({name})");
    let root_uuid = document.scenery().node_attr().uuid();
    let referring = document
        .scenery()
        .graph()
        .find_all_nodes_referring_to_uuid(uuid, root_uuid)?;
    for ref_id in referring.values().flatten() {
        // `find_all_nodes_referring_to_uuid` reports the queried node as its own referrer - skip it.
        if *ref_id == uuid {
            continue;
        }
        let ref_new = UpdateNodeRequest {
            name: Some(ref_name.clone()),
            ..Default::default()
        };
        let ref_old = document.scenery().with_node_attr(*ref_id, |node_attr| {
            capture_old_node_request(node_attr, &ref_new)
        })?;
        let ref_parent = document.scenery().parent_group_id_or_self(*ref_id)?;
        deltas.push(DocumentDelta::PatchNode {
            uuid: *ref_id,
            parent_group_id: ref_parent,
            old: Box::new(ref_old),
            new: Box::new(ref_new),
        });
    }
    Ok(deltas)
}

/// Update optical node properties
///
/// Modifies the standard properties (name, inversion, isometries, GUI position) of an optical node
/// specified by its UUID. Only the fields provided in the request body will be updated. Inverting
/// moves the node's connections and port mappings along (see `NodeGroup::invert_node`) and is
/// applied first, as it may be rejected; the whole patch is one undo step. An inversion that leaves
/// a model that could be placed unplaceable, as an inverted reference reaching a group before the
/// group is placed, is undone and rejected (see `rollback_if_unplaceable`). The warnings
/// inverting logs, as the connections it cuts, are returned for the GUI. Patching the
/// scenery root itself is applied but not recorded as an undo step - the root is only ever patched
/// programmatically (see the comment in the handler).
#[utoipa::path(
    tag = "node",
    request_body = UpdateNodeRequest,
    responses(
        (status = OK, body = MutationResult<NodePatchResponse>, description = "Node properties updated; the changes for the canvas, the warnings the patch logged, and the optional undo delta"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found, invalid data, or an inversion that is rejected")
    )
)]
#[patch("/{uuid}")]
pub async fn patch_node(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    update: web::Json<UpdateNodeRequest>,
) -> Result<Json<MutationResult<NodePatchResponse>>, BackEndErrorResponse> {
    let uuid = path.into_inner();
    let mut new = update.into_inner();
    let mut document = data.document.lock();
    let reject_unplaceable = new.inverted.is_some() && document.unplaceable_reason().is_none();
    let (inversion, warnings) = match new.inverted.take() {
        Some(inverted) => {
            let group_id = document.scenery().parent_group_id_or_self(uuid)?;
            let (delta, warnings) = capture_warnings(|| {
                document
                    .scenery_mut()
                    .with_group_node_mut(group_id, |group| group.invert_node(uuid, inverted))
            });
            (Some(delta??), warnings)
        }
        None => (None, Vec::new()),
    };

    let old = document
        .scenery()
        .with_node_attr(uuid, |node_attr| capture_old_node_request(node_attr, &new))?;
    let parent_group_id = document.scenery().parent_group_id_or_self(uuid)?;
    // `parent_group_id_or_self` reports the scenery root as its own parent, so this equality holds
    // exactly for the root. A root patch is never a user edit - the GUI renames the root to mirror
    // the project's file name on new project/load/save, and there is no UI path for a user to
    // rename it - so recording it would leave a phantom undo step right after opening a new or
    // loaded project (and needlessly wipe the redo stack on save-under-a-new-name).
    let is_root = parent_group_id == uuid;

    let mut deltas = vec![DocumentDelta::PatchNode {
        uuid,
        parent_group_id,
        old: Box::new(old),
        new: Box::new(new.clone()),
    }];
    // Capturing reference renames as extra `PatchNode`s in the same batch makes the whole rename a
    // single undo step (previously the GUI fanned out one PATCH per reference = one undo step each).
    deltas.extend(propagate_rename_to_references(
        &document, uuid, is_root, &new,
    )?);

    // A single delta stays a single delta (no needless Batch wrapper); a rename with references
    // becomes one Batch = one undo step. `deltas` always has at least the node's own PatchNode, so
    // this can never collapse to `None`.
    let patch_delta = DocumentDelta::from_vec(deltas)
        .expect("deltas always has at least the node's own PatchNode");
    document.apply_delta(&patch_delta, DeltaDirection::Redo)?;
    let full_delta = match inversion {
        Some(inv) => DocumentDelta::Batch(vec![DocumentDelta::Graph(Box::new(inv)), patch_delta]),
        None => patch_delta,
    };
    let changes = describe_delta(&full_delta, DeltaDirection::Redo, &document);
    let jump = (!is_root)
        .then(|| {
            jump_target_for_delta(
                &full_delta,
                DeltaDirection::Redo,
                document.scenery().node_attr().uuid(),
            )
        })
        .flatten();
    if !is_root {
        rollback_if_unplaceable(&mut document, &full_delta, reject_unplaceable)?;
    }
    let delta = (!is_root).then(|| encode_delta(&full_delta)).transpose()?;
    drop(document);
    Ok(Json(MutationResult {
        data: NodePatchResponse {
            changes,
            warnings,
            jump,
        },
        delta,
    }))
}

/// Delete a node
///
/// This function deletes a node. It also deletes reference nodes which refer to this node.
/// Returns the UUIDs of the effectively deleted nodes, plus any external connections that had to be
/// disconnected as a side effect (e.g. because they depended on a port mapping of the deleted node).
#[utoipa::path(tag = "node",
responses(
    (status = OK, body = MutationResult<DeleteNodeResponse>, description = "UUIDs of the deleted nodes and any disconnected connections", content_type="application/json"),
    (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found", content_type="application/json")
))]
#[delete("/{uuid}")]
pub async fn delete_node(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
) -> Result<Json<MutationResult<DeleteNodeResponse>>, BackEndErrorResponse> {
    let uuid = path.into_inner();
    let mut document = data.document.lock();
    let (deltas, response) = delete_node_capturing(&mut document, uuid)?;
    drop(document);
    let delta = encode_delete_delta(deltas)?;
    Ok(web::Json(MutationResult {
        data: response,
        delta,
    }))
}

/// Delete a whole selection (nodes and/or analyzers) in one step
///
/// Deletes every id in the request body - the selection may freely mix scenery nodes and analyzers -
/// pushing a *single* undo entry so one undo restores the whole selection, unlike issuing one
/// `DELETE /{uuid}` per item (which would be one undo step each, so a mixed selection would take
/// several undos). Each id is classified against the live document: a scenery node is deleted like
/// [`delete_node`] (cascading to its reference nodes and tearing down its exposed-port chains); an
/// analyzer (which lives at document level, not in the scenery graph) is removed via
/// [`OpmDocument::remove_analyzer`]. A uuid already removed by a prior node's cascade - or that names
/// neither a node nor an analyzer - is skipped. Returns the merged [`DeleteNodeResponse`], with
/// deleted analyzers reported separately in `deleted_analyzers`.
#[utoipa::path(tag = "node",
    request_body(content = Vec<Uuid>, description = "UUIDs of the nodes and/or analyzers to delete together"),
    responses(
        (status = OK, body = MutationResult<DeleteNodeResponse>, description = "Merged deletion result", content_type="application/json"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "A UUID could not be deleted", content_type="application/json")
    )
)]
#[post("/delete")]
pub async fn delete_nodes(
    data: web::Data<AppState>,
    body: web::Json<Vec<Uuid>>,
) -> Result<Json<MutationResult<DeleteNodeResponse>>, BackEndErrorResponse> {
    let uuids = body.into_inner();
    let mut document = data.document.lock();

    let mut node_deltas: Vec<DocumentDelta> = Vec::new();
    let mut analyzer_deltas: Vec<DocumentDelta> = Vec::new();
    let mut merged = DeleteNodeResponse {
        deleted_nodes: Vec::new(),
        disconnected_connections: Vec::new(),
        removed_port_mappings: Vec::new(),
        deleted_analyzers: Vec::new(),
    };

    for uuid in uuids {
        if document.scenery().node_recursive(uuid).is_ok() {
            let (per_node_deltas, response) = delete_node_capturing(&mut document, uuid)?;
            // Forward chronological order: earlier-deleted nodes precede later-deleted ones
            // so undo (reverse order) restores later-deleted nodes first.
            node_deltas.extend(per_node_deltas);

            merged.deleted_nodes.extend(response.deleted_nodes);
            merged
                .disconnected_connections
                .extend(response.disconnected_connections);
            merged
                .removed_port_mappings
                .extend(response.removed_port_mappings);
        } else if let Ok(info) = document.analyzer(uuid) {
            document.remove_analyzer(uuid)?;
            analyzer_deltas.push(DocumentDelta::AnalyzerRemoved(Box::new(AnalyzerItemDto {
                id: uuid,
                info,
            })));
            merged.deleted_analyzers.push(uuid);
        }
    }

    let mut deltas = node_deltas;
    deltas.extend(analyzer_deltas);
    drop(document);
    let delta = encode_delete_delta(deltas)?;
    Ok(web::Json(MutationResult {
        data: merged,
        delta,
    }))
}

/// Encodes the forward deltas captured by [`delete_node_capturing`].
fn encode_delete_delta(
    deltas: Vec<DocumentDelta>,
) -> Result<Option<EncodedDocumentDelta>, BackEndErrorResponse> {
    if let Some(doc_delta) = DocumentDelta::from_vec(deltas) {
        let encoded = encode_delta(&doc_delta)?;
        Ok(Some(encoded))
    } else {
        Ok(None)
    }
}

/// Deletes `uuid` from `document` and returns `(forward_deltas, response)`. Does not push anything
/// onto the undo stack - the caller decides whether this is its own undo step ([`delete_node`]) or
/// part of a batch ([`delete_nodes`]).
///
/// # Errors
///
/// Returns an error if `uuid` doesn't resolve to a node, or a cascade/removal step fails.
fn delete_node_capturing(
    document: &mut OpmDocument,
    uuid: Uuid,
) -> Result<(Vec<DocumentDelta>, DeleteNodeResponse), BackEndErrorResponse> {
    // 1. Core executes deletion and records all cascades in GraphDelta
    let delta = document.scenery_mut().delete_node(uuid)?;
    let GraphDelta::NodeDeleted(ref deletion_delta) = delta else {
        return Err(BackEndErrorResponse::new(
            500,
            "Internal Error",
            "Expected GraphDelta::NodeDeleted from delete_node",
        ));
    };

    // 2. Collect unique deleted node UUIDs for document-level side effect cleanups
    let mut deleted_node_ids: Vec<Uuid> = deletion_delta
        .deleted_nodes
        .iter()
        .map(|record| record.node.uuid())
        .collect();
    deleted_node_ids.sort();
    deleted_node_ids.dedup();

    // 3. Document-level cleanups outside the scenery graph
    let analyzer_inverses = prune_analyzer_source_mappings(document, &deleted_node_ids);
    let scenario_inverses = prune_pump_scenario_entries(document);
    let amplifier_inverse = prune_amplifier_node_entries(document);

    // 4. Construct GUI response directly from the delta records
    let disconnected_connections = deletion_delta
        .removed_connections
        .iter()
        .map(|record| {
            let is_ref = is_reference_target(document.scenery(), record.connection.target_id);
            (
                record.parent_group_id,
                ConnectInfo::from_connection_info(&record.connection, is_ref),
            )
        })
        .collect();

    let removed_port_mappings = deletion_delta
        .removed_port_mappings
        .iter()
        .map(|mapping| {
            (
                mapping.group_id,
                mapping.internal_node_id,
                mapping.external_name.clone(),
                mapping.port_type,
            )
        })
        .collect();

    let response = DeleteNodeResponse {
        deleted_nodes: deleted_node_ids,
        disconnected_connections,
        removed_port_mappings,
        deleted_analyzers: Vec::new(),
    };

    // 5. Build forward deltas: document-level pruning precedes Graph(NodeDeleted) so that on
    // undo (reverse order), Graph(NodeDeleted) restores the nodes first before analyzers, scenarios,
    // and amplifier candidates are restored.
    let mut deltas = analyzer_inverses;
    deltas.extend(scenario_inverses);
    deltas.extend(amplifier_inverse);
    deltas.push(DocumentDelta::Graph(Box::new(delta)));
    Ok((deltas, response))
}

/// Get nodes that reference a certain node uuid
///
/// A list of UUIDs of the nodes that reference the passed uuid is returned.
#[utoipa::path(tag = "node",
responses(
    (status = OK, body= HashMap<Uuid, Vec<Uuid>>, description = "UUIDs of the reference nodes, sorted by the group in which they are contained", content_type="application/json"),
    (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found", content_type="application/json")
))]
#[get("/{uuid}/references")]
pub async fn get_reference_nodes(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
) -> Result<Json<HashMap<Uuid, Vec<Uuid>>>, BackEndErrorResponse> {
    let uuid = path.into_inner();
    let document = data.document.lock();
    let scenery = document.scenery();
    let references = scenery
        .graph()
        .find_all_nodes_referring_to_uuid(uuid, scenery.node_attr().uuid())?;
    drop(document);
    Ok(web::Json(references))
}

/// Add a new reference node to a group node
///
/// Adds a new reference node to the specified group node, identified by its UUID (provided in the path).
/// The reference node will refer to another node, specified by its UUID in the request body.
///
/// - The UUID of the node to be referenced, as well as the coordinates of the corresponding GUI element, must be provided.
/// - The function returns information about the newly created reference node.
///
/// # Parameters
/// - `uuid`: UUID of the group node to which the reference node will be added (provided in the path).
/// - `referring_node`: UUID of the node to be referenced (provided in the request body).
///
/// # Returns
/// - On success: Information about the newly created reference node.
/// - On error: An error response if the UUID is not found or the target is not a group
#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the group node"),
    ),
    request_body(content = NewRefNode,
        description = "UUID of the node to be referred to and GUI position of the optical node to be created",
        content_type = "application/json",
        example ="{\"referring_node\": \"3fa85f64-5717-4562-b3fc-2c963f66afa6\", \"gui_position\": [0.0,0.0]}"
    ),
    responses(
        (status = CREATED, body= NodeInfo, description = "Node successfully created", content_type="application/json"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found, no group node", content_type="application/json")
    )
)]
#[post("/{uuid}/references")]
pub async fn post_reference(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    ref_node_info: web::Json<NewRefNode>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let group_uuid = path.into_inner();
    let ref_node_info = ref_node_info.into_inner();

    let mut document = data.document.lock();
    let (referring_node, _) = resolve_reference_chain(&document, ref_node_info.referring_node())?;
    document
        .scenery()
        .check_reference_placement(referring_node.uuid(), group_uuid)?;
    let mut node_reference = NodeReference::from_node(&referring_node)?;

    node_reference
        .node_attr_mut()
        .set_gui_position(Some(Point2::new(
            ref_node_info.gui_position().0,
            ref_node_info.gui_position().1,
        )));

    let (_, delta) = document
        .scenery_mut()
        .with_group_node_mut(group_uuid, |g| {
            g.add_node_with_delta(node_reference.clone())
        })??;
    drop(document);
    let doc_delta = DocumentDelta::Graph(Box::new(delta));
    let encoded = encode_delta(&doc_delta)?;

    let node_info = NodeInfo::from_analyzable(&node_reference, None);
    Ok(HttpResponse::Created().json(MutationResult {
        data: node_info,
        delta: Some(encoded),
    }))
}

#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the node"),
    ),
    responses(
        (status = OK, description = "get the group hierarchy of a node", content(("application/json"))),
        (status = BAD_REQUEST, body = ErrorResponse, description = "node with UUID not found", content_type="application/json")
    )
)]
#[get("/{uuid}/hierarchy")]
pub async fn get_node_hierarchy(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
) -> Result<Json<Vec<(Uuid, String)>>, BackEndErrorResponse> {
    let node_id = path.into_inner();
    let document = data.document.lock();
    let scenery = document.scenery();
    let mut group_hierarchy = scenery.get_node_hierarchy_bottom_up(node_id)?;
    drop(document);
    group_hierarchy.reverse();

    Ok(Json(group_hierarchy))
}
/// Drops the entries of nodes that no longer exist from every [`PumpScenario`], returning the
/// `PatchPumpScenario` inverse commands that restore each scenario that actually changed.
///
/// A pump scenario names its amplifying nodes by uuid and lives beside the model rather than inside
/// it, so deleting a node has to be followed through here - otherwise the operating point keeps an
/// entry that belongs to nothing, and the next analysis run would look for a component that is gone.
/// Folding the inverses into the delete's undo batch is what keeps the deletion reversible.
///
/// Unlike the analyzer mappings this is not driven by the list of just-deleted uuids: the document
/// prunes against its own model, which after a deletion means exactly those uuids - and heals any
/// entry that an earlier code path might have left behind.
///
/// # Arguments
///
/// - `document`: the live document whose scenarios are pruned in place.
///
/// # Returns
///
/// One `Command::PatchPumpScenario` per scenario whose entries actually changed; empty if none did.
#[allow(clippy::needless_collect)]
fn prune_pump_scenario_entries(document: &mut OpmDocument) -> Vec<DocumentDelta> {
    let before: Vec<(Uuid, PumpScenario)> = document
        .pump_scenarios()
        .iter()
        .map(|(id, scenario)| (*id, scenario.clone()))
        .collect();
    document.prune_pump_scenarios();
    before
        .into_iter()
        .filter_map(|(id, old)| {
            let pruned = document.pump_scenario(id)?;
            (*pruned != old).then(|| DocumentDelta::PatchPumpScenario {
                id,
                old,
                new: pruned.clone(),
            })
        })
        .collect()
}
/// Drops the entries of nodes that no longer exist from the amplifier-candidate set, returning the
/// `PatchAmplifierNodes` delta if it actually changed.
fn prune_amplifier_node_entries(document: &mut OpmDocument) -> Option<DocumentDelta> {
    let before = document.amplifier_nodes().clone();
    document.prune_amplifier_nodes();
    let after = document.amplifier_nodes().clone();
    (after != before).then(|| DocumentDelta::PatchAmplifierNodes {
        old: before,
        new: after,
    })
}

/// Removes the source mappings of every just-deleted node from all analyzers, returning one
/// `PatchAnalyzer` delta per analyzer whose config actually changed.
fn prune_analyzer_source_mappings(
    document: &mut OpmDocument,
    deleted_nodes: &[Uuid],
) -> Vec<DocumentDelta> {
    // Snapshot each analyzer's config *before* pruning (indexed by id for lookup afterward), so undo can
    // restore whatever the prune below removes.
    let old_analyzer_types: HashMap<Uuid, AnalyzerType> = document
        .analyzers()
        .iter()
        .map(|(id, info)| (*id, info.analyzer_type().clone()))
        .collect();

    for deleted_uuid in deleted_nodes {
        let analyzer_keys: Vec<Uuid> = document.analyzers().keys().copied().collect();
        for az_uuid in analyzer_keys {
            if let Some(analyzer_info) = document.analyzer_mut(az_uuid) {
                let mut a_type = analyzer_info.analyzer_type().clone();
                match &mut a_type {
                    AnalyzerType::Energy(cfg) => {
                        let _ = cfg.remove_source(deleted_uuid);
                    }
                    AnalyzerType::RayTrace(cfg) => {
                        let _ = cfg.remove_source(deleted_uuid);
                    }
                    AnalyzerType::GhostFocus(cfg) => {
                        let _ = cfg.remove_source(deleted_uuid);
                    }
                }
                analyzer_info.set_analyzer_type(&a_type);
            }
        }
    }

    let mut deltas = Vec::new();
    for (az_uuid, old_type) in old_analyzer_types {
        if let Ok(info) = document.analyzer(az_uuid) {
            let new_type = info.analyzer_type().clone();
            if new_type != old_type {
                deltas.push(DocumentDelta::PatchAnalyzer {
                    id: az_uuid,
                    old: Box::new(old_type),
                    new: Box::new(new_type),
                });
            }
        }
    }
    deltas
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{document::apply_document_delta, test_helpers::apply_delta_request};
    use actix_web::{App, dev::Service, http::StatusCode, test, web::Data};
    use opossum_core::{
        millimeter,
        nodes::{Dummy, NodeGroup},
        opm_document::delta::DeltaDirection,
        types::api_types::{
            ApplyDeltaResponse, DocumentChange, NodeEditorPanel, NodePatchResponse,
            PositioningRequest,
        },
        utils::geom_transformation::Isometry,
    };

    /// A tilted and decentered lens that an inverted reference placed, switched to an absolute
    /// position with the placement and anchor a positioning run gives, stands where it stood; an
    /// undo makes it automatic again and drops the anchor.
    #[actix_web::test]
    async fn switching_a_lens_placed_by_an_inverted_reference_to_absolute_keeps_it_in_place() {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            core_optics::{Alignable, OpticNode, OpticNodeExt},
            degree,
            light::lightdata::ray_data_builder::RayDataBuilder,
            nodes::{Lens, NodeReference, SourcePort},
        };
        let app_state = Data::new(AppState::default());
        let lens = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let source = scenery.add_node(SourcePort::default()).unwrap();
            let lens = Lens::default()
                .with_decenter(millimeter!(0.0, 1.0, 0.0))
                .unwrap()
                .with_tilt(degree!(2.0, -1.0, 0.0))
                .unwrap();
            let lens = scenery.add_node(lens).unwrap();
            let mut reference = NodeReference::from_node(&scenery.node(lens).unwrap()).unwrap();
            reference.set_inverted(true).unwrap();
            let reference = scenery.add_node(reference).unwrap();
            scenery
                .connect_nodes(
                    source,
                    "output_1",
                    reference,
                    "output_1",
                    millimeter!(100.0),
                )
                .unwrap();
            let mut config = RayTraceConfig::default();
            config.map_source(source, RayDataBuilder::default());
            document.add_analyzer(AnalyzerType::RayTrace(config));
            lens
        };
        let run = app_state.document.lock().run_positioning().unwrap();
        let placed = run.scenery().node(lens).unwrap();
        let placement = placed.node_attr().placement().unwrap();
        let standing = placed.effective_node_iso().unwrap();
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_node)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{lens}"))
            .set_json(UpdateNodeRequest {
                positioning: Some(PositioningRequest::Absolute(placement.position)),
                anchor_inverted: Some(placement.anchor_inverted),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let patched: MutationResult<NodePatchResponse> = test::read_body_json(resp).await;
        let delta = patched.delta.expect("patch_node must return delta");
        let absolute = app_state.document.lock().scenery().node(lens).unwrap();
        assert!(absolute.positioning().is_absolute());
        assert_eq!(absolute.effective_node_iso().unwrap(), standing);

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let undone = app_state.document.lock().scenery().node(lens).unwrap();
        assert!(undone.positioning().is_automatic());
        assert_eq!(undone.node_attr().placing_pass_inverted(), None);
    }

    /// Regression test for the bug where undoing an alignment change didn't restore the old value.
    /// `UpdateNodeRequest::alignment` used to be a single `Option`, which can express "set to X" but
    /// not "clear back to unset" - so capturing the old value as `None` (the node's alignment was
    /// unset before the edit) silently did nothing on undo. Covers both the previously-broken
    /// unset-to-set case and the already-working set-to-different-set case.
    #[actix_web::test]
    async fn test_undo_alignment_change_restores_old_value() {
        let app_state = Data::new(AppState::default());
        let node_id = {
            let mut document = app_state.document.lock();
            document.scenery_mut().add_node(Dummy::default()).unwrap()
        };
        // Confirm the node starts with no alignment set - the case that was silently broken.
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .with_node_attr(node_id, |attr| attr.alignment().is_none())
                .unwrap()
        );

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_node)
                .service(apply_document_delta),
        )
        .await;

        let iso_a = Isometry::new_along_z(millimeter!(10.0)).unwrap();
        let req = test::TestRequest::patch()
            .uri(&format!("/{node_id}"))
            .set_json(&UpdateNodeRequest {
                alignment: Some(Some(iso_a)),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let resp_a: MutationResult<NodePatchResponse> = test::read_body_json(resp).await;
        let delta_a = resp_a.delta.expect("patch_node must return delta");

        let iso_b = Isometry::new_along_z(millimeter!(20.0)).unwrap();
        let req = test::TestRequest::patch()
            .uri(&format!("/{node_id}"))
            .set_json(&UpdateNodeRequest {
                alignment: Some(Some(iso_b)),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let resp_b: MutationResult<NodePatchResponse> = test::read_body_json(resp).await;
        let delta_b = resp_b.delta.expect("patch_node must return delta");

        // First undo: alignment must go from iso_b back to iso_a (the already-working case).
        let resp = app
            .call(apply_delta_request(delta_b, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            app_state
                .document
                .lock()
                .scenery()
                .with_node_attr(node_id, |attr| *attr.alignment())
                .unwrap(),
            Some(iso_a),
            "undo must restore the previous concrete alignment value"
        );

        // Second undo: alignment must go from iso_a back to unset (the case that was broken).
        let resp = app
            .call(apply_delta_request(delta_a, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            app_state
                .document
                .lock()
                .scenery()
                .with_node_attr(node_id, |attr| *attr.alignment())
                .unwrap(),
            None,
            "undo must clear the alignment back to unset, not leave it at iso_a"
        );
    }

    /// Regression test for `panel_for_update`'s panel-attribution priority, which drives the GUI's
    /// auto-select-and-open-panel feature on undo/redo: `DocumentChange::NodePatched.panel` must name
    /// the correct node-editor sidebar panel (or `None`) for every field combination `PATCH
    /// /api/nodes/{uuid}` can send.
    #[actix_web::test]
    async fn test_patch_node_reports_correct_panel() {
        let app_state = Data::new(AppState::default());
        let node_id = {
            let mut document = app_state.document.lock();
            document.scenery_mut().add_node(Dummy::default()).unwrap()
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_node)
                .service(apply_document_delta),
        )
        .await;

        macro_rules! patch_and_undo {
            ($request:expr) => {{
                let req = test::TestRequest::patch()
                    .uri(&format!("/{node_id}"))
                    .set_json(&$request)
                    .to_request();
                let resp = app.call(req).await.unwrap();
                assert_eq!(resp.status(), StatusCode::OK);
                let patched: MutationResult<NodePatchResponse> = test::read_body_json(resp).await;
                let delta = patched.delta.expect("patch_node must return delta");
                let resp = app
                    .call(apply_delta_request(delta, DeltaDirection::Undo))
                    .await
                    .unwrap();
                assert_eq!(resp.status(), StatusCode::OK);
                let body: ApplyDeltaResponse = test::read_body_json(resp).await;
                body
            }};
        }

        let iso = Isometry::new_along_z(millimeter!(10.0)).unwrap();

        let jump_panel =
            |body: ApplyDeltaResponse| body.jump.expect("an undo must carry a jump target").panel;

        let body = patch_and_undo!(UpdateNodeRequest {
            name: Some("renamed".to_string()),
            ..Default::default()
        });
        assert_eq!(
            jump_panel(body),
            Some(NodeEditorPanel::General),
            "a name-only patch must jump to the General panel"
        );

        let body = patch_and_undo!(UpdateNodeRequest {
            positioning: Some(PositioningRequest::Absolute(iso)),
            ..Default::default()
        });
        assert_eq!(
            jump_panel(body),
            Some(NodeEditorPanel::Positioning),
            "an isometry-only patch must jump to the Positioning panel"
        );

        let body = patch_and_undo!(UpdateNodeRequest {
            alignment: Some(Some(iso)),
            ..Default::default()
        });
        assert_eq!(
            jump_panel(body),
            Some(NodeEditorPanel::Alignment),
            "an alignment-only patch must jump to the Alignment panel"
        );

        let body = patch_and_undo!(UpdateNodeRequest {
            positioning: Some(PositioningRequest::Absolute(iso)),
            alignment: Some(Some(iso)),
            ..Default::default()
        });
        assert_eq!(
            jump_panel(body),
            Some(NodeEditorPanel::Alignment),
            "when both isometry and alignment are set, alignment must win the tie-break"
        );

        let body = patch_and_undo!(UpdateNodeRequest {
            gui_position: Some(Some((1.0, 2.0))),
            ..Default::default()
        });
        assert_eq!(
            jump_panel(body),
            None,
            "a gui_position-only patch (a canvas drag) must jump with no panel"
        );
    }

    /// Inverting a group is rejected with 400: neither the flag nor a field patched alongside it
    /// changes, and no undo step is recorded.
    #[actix_web::test]
    async fn patching_a_group_inverted_is_rejected() {
        let app_state = Data::new(AppState::default());
        let group_id = {
            let mut document = app_state.document.lock();
            document
                .scenery_mut()
                .add_node(NodeGroup::new("inner"))
                .unwrap()
        };
        let app =
            test::init_service(App::new().app_data(app_state.clone()).service(patch_node)).await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{group_id}"))
            .set_json(UpdateNodeRequest {
                name: Some("renamed".to_string()),
                inverted: Some(true),
                ..Default::default()
            })
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        let (name, inverted) = app_state
            .document
            .lock()
            .scenery()
            .with_node_attr(group_id, |attr| (attr.name().to_string(), attr.inverted()))
            .unwrap();
        assert_eq!(name, "inner");
        assert!(!inverted);
    }

    /// Inverting a beam splitter cuts its connections; the response names each cut one as a
    /// warning, for the GUI, which sees no log of the backend.
    #[actix_web::test]
    async fn patching_a_splitter_inverted_returns_the_cut_connections_as_warnings() {
        crate::sse_logger::init_logger();
        let app_state = Data::new(AppState::default());
        let splitter = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let src = scenery.add_node(Dummy::new("before")).unwrap();
            let splitter = scenery
                .add_node(opossum_core::nodes::BeamSplitter::default())
                .unwrap();
            let dst = scenery.add_node(Dummy::new("after")).unwrap();
            scenery
                .connect_nodes(src, "output_1", splitter, "input_1", millimeter!(10.0))
                .unwrap();
            scenery
                .connect_nodes(
                    splitter,
                    "out1_trans1_refl2",
                    dst,
                    "input_1",
                    millimeter!(10.0),
                )
                .unwrap();
            splitter
        };
        let app =
            test::init_service(App::new().app_data(app_state.clone()).service(patch_node)).await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{splitter}"))
            .set_json(UpdateNodeRequest {
                inverted: Some(true),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let MutationResult {
            data: NodePatchResponse { warnings, .. },
            ..
        } = test::read_body_json(resp).await;
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            warnings.iter().any(|w| w.contains("'before'")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("'after'")),
            "{warnings:?}"
        );
    }

    /// Inverting a reference the light reaches before the group it refers to is rejected, as the
    /// reference would then have to place the group backwards: the reference stays forward with
    /// its connection, and no undo step is recorded.
    #[actix_web::test]
    async fn inverting_a_reference_that_would_place_a_group_backwards_is_rejected() {
        let (app_state, _, [source, _, _, reference]) =
            crate::document::test::state_with_a_reference_to_a_group(false);
        app_state
            .document
            .lock()
            .scenery_mut()
            .connect_nodes(source, "output_1", reference, "input_1", millimeter!(100.0))
            .unwrap();
        let forward = wiring(&app_state);
        let app =
            test::init_service(App::new().app_data(app_state.clone()).service(patch_node)).await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{reference}"))
            .set_json(UpdateNodeRequest {
                inverted: Some(true),
                ..Default::default()
            })
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        let inverted = app_state
            .document
            .lock()
            .scenery()
            .with_node_attr(reference, opossum_core::core_optics::NodeAttr::inverted)
            .unwrap();
        assert!(!inverted);
        assert_eq!(wiring(&app_state), forward);
    }

    /// The connections of the root of `app_state` as `(source port, target port)`, sorted.
    fn wiring(app_state: &AppState) -> Vec<(String, String)> {
        let mut wiring: Vec<_> = app_state
            .document
            .lock()
            .scenery()
            .connections()
            .into_iter()
            .map(|c| (c.src_port, c.target_port))
            .collect();
        wiring.sort();
        wiring
    }

    /// Patching a connected node inverted, and renamed alongside, reports the moved connections and
    /// the new flag, and jumps to the node's General panel; it is one undo step that jumps there as
    /// well, and undo and redo restore either state.
    #[actix_web::test]
    async fn patching_a_connected_node_inverted_moves_its_connections_as_one_undo_step() {
        let app_state = Data::new(AppState::default());
        let node_id = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let src = scenery.add_node(Dummy::default()).unwrap();
            let node = scenery.add_node(Dummy::default()).unwrap();
            let dst = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(src, "output_1", node, "input_1", millimeter!(10.0))
                .unwrap();
            scenery
                .connect_nodes(node, "output_1", dst, "input_1", millimeter!(10.0))
                .unwrap();
            node
        };
        let forward = wiring(&app_state);
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_node)
                .service(apply_document_delta),
        )
        .await;
        let name = |app_state: &AppState| {
            app_state
                .document
                .lock()
                .scenery()
                .with_node_attr(node_id, |attr| attr.name().to_string())
                .unwrap()
        };
        let forward_name = name(&app_state);

        let req = test::TestRequest::patch()
            .uri(&format!("/{node_id}"))
            .set_json(UpdateNodeRequest {
                name: Some("renamed".to_string()),
                inverted: Some(true),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let MutationResult {
            data:
                NodePatchResponse {
                    changes,
                    warnings,
                    jump,
                },
            delta,
        } = test::read_body_json(resp).await;
        assert!(warnings.is_empty(), "{warnings:?}");
        let jump = jump.expect("an inversion must carry a jump target");
        assert_eq!(jump.node, Some(node_id));
        assert_eq!(jump.panel, Some(NodeEditorPanel::General));
        let count = |f: fn(&DocumentChange) -> bool| changes.iter().filter(|c| f(c)).count();
        assert_eq!(
            count(|c| matches!(c, DocumentChange::EdgeRemoved { .. })),
            2
        );
        assert_eq!(count(|c| matches!(c, DocumentChange::EdgeAdded { .. })), 2);
        assert!(changes.iter().any(|c| matches!(
            c,
            DocumentChange::NodePatched { uuid, inverted: Some(true), .. } if *uuid == node_id
        )));
        let inverted = wiring(&app_state);
        assert_ne!(inverted, forward);
        let delta = delta.expect("an inversion must return an undo delta");

        let body: ApplyDeltaResponse = test::read_body_json(
            app.call(apply_delta_request(delta, DeltaDirection::Undo))
                .await
                .unwrap(),
        )
        .await;
        let jump = body.jump.expect("an undo must carry a jump target");
        assert_eq!(jump.node, Some(node_id));
        assert_eq!(jump.panel, Some(NodeEditorPanel::General));
        assert_eq!(wiring(&app_state), forward);
        assert_eq!(name(&app_state), forward_name);

        let resp = app
            .call(apply_delta_request(
                body.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(wiring(&app_state), inverted);
        assert_eq!(name(&app_state), "renamed");
        let is_inverted = app_state
            .document
            .lock()
            .scenery()
            .with_node_attr(node_id, opossum_core::core_optics::NodeAttr::inverted)
            .unwrap();
        assert!(is_inverted);
    }

    /// Regression test for the bug where `PATCH /api/nodes/{uuid}` always 400ed when `uuid` named the
    /// scenery root itself. Root cause: the handler derived `parent_group_id` via
    /// `NodeGroup::node_recursive`, which only ever searches a group's *children* for a matching uuid -
    /// so it could never succeed for the root's own uuid, since the root is never a child of itself.
    /// This fired on every GUI startup, since the GUI renames the root scenery tab to match the
    /// project's file name right after mounting. Fixed via `NodeGroup::parent_group_id_or_self`,
    /// which reports the root's own uuid as its "parent" - the same
    /// self-as-parent sentinel `remove_port_map_cascade` already uses for the same reason. Patches the
    /// scenery root's own name and asserts success (204), not the previous 400.
    #[actix_web::test]
    async fn test_patch_node_on_scenery_root_succeeds() {
        let app_state = Data::new(AppState::default());
        let root_id = app_state.document.lock().scenery().node_attr().uuid();

        let app =
            test::init_service(App::new().app_data(app_state.clone()).service(patch_node)).await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{root_id}"))
            .set_json(&UpdateNodeRequest {
                name: Some("renamed".to_string()),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "patching the scenery root itself must succeed, not 400"
        );
        assert_eq!(
            app_state.document.lock().scenery().node_attr().name(),
            "renamed"
        );
    }

    /// Regression test for the bug where Undo was available right after creating a new (empty)
    /// project: the GUI renames the scenery root to the project's file name (or "unsaved")
    /// directly after `DELETE /api/document` cleared the undo history, and `patch_node`
    /// unconditionally pushed an undo entry for that programmatic rename - so Ctrl+Z on a fresh
    /// project would "undo" internal bookkeeping. A root patch must apply without becoming an
    /// undo step, while a patch of an ordinary node must still be undoable.
    #[actix_web::test]
    async fn test_patch_scenery_root_is_not_undoable() {
        let app_state = Data::new(AppState::default());
        let (root_id, node_id) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let node_id = document.scenery_mut().add_node(Dummy::default()).unwrap();
            (root_id, node_id)
        };

        let app =
            test::init_service(App::new().app_data(app_state.clone()).service(patch_node)).await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{root_id}"))
            .set_json(&UpdateNodeRequest {
                name: Some("unsaved".to_string()),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let root_res: MutationResult<NodePatchResponse> = test::read_body_json(resp).await;
        let root_delta = root_res.delta;
        assert_eq!(
            app_state.document.lock().scenery().node_attr().name(),
            "unsaved",
            "the root rename must still be applied"
        );
        assert!(
            root_delta.is_none(),
            "renaming the scenery root is programmatic bookkeeping and must not return an undo delta"
        );

        // Guard against over-suppression: patching an ordinary node must still return a delta.
        let req = test::TestRequest::patch()
            .uri(&format!("/{node_id}"))
            .set_json(&UpdateNodeRequest {
                name: Some("user renamed".to_string()),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let node_res: MutationResult<NodePatchResponse> = test::read_body_json(resp).await;
        assert!(
            node_res.delta.is_some(),
            "a normal node rename must remain undoable"
        );
    }

    /// Regression test for the bug where undoing the deletion of a *connected* node only restored the
    /// node itself, not its connections in the parent graph - `delete_node` never captured them before
    /// calling `scenery.delete_node`, unlike the copy/paste flow's `capture_node_connections` use (see
    /// `helper_functions.rs`). Not group-specific - any deleted node with parent-graph connections lost
    /// them on undo - but most visible for groups, which typically have more external wiring, so this
    /// Deleting a node has to follow through into every pump scenario naming it, and undoing the
    /// deletion has to bring its entry back. A scenario refers to nodes by uuid from outside the
    /// model, so without this a deleted amplifier would linger in the operating point - and an undo
    /// would silently drop the gain the user had configured.
    #[actix_web::test]
    async fn test_delete_node_prunes_pump_scenarios_and_undo_restores_them() {
        use opossum_core::{
            gain::{ConstGain, GainModel},
            nodes::Lens,
        };

        let app_state = Data::new(AppState::default());
        let gain = GainModel::Const(ConstGain::new(2.0).unwrap());
        let (lens_id, scenario_id) = {
            let mut document = app_state.document.lock();
            let lens_id = document.scenery_mut().add_node(Lens::default()).unwrap();
            let scenario_id = document.add_pump_scenario("full power");
            document
                .pump_scenario_mut(scenario_id)
                .unwrap()
                .set_gain_model(lens_id, gain);
            (lens_id, scenario_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(delete_node)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::delete()
            .uri(&format!("/{lens_id}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let deleted: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = deleted.delta.expect("delete_node must return a delta");
        assert_eq!(
            app_state
                .document
                .lock()
                .pump_scenario(scenario_id)
                .unwrap()
                .gain_model(lens_id),
            GainModel::None,
            "the deleted node must be gone from the operating point"
        );

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            app_state
                .document
                .lock()
                .pump_scenario(scenario_id)
                .unwrap()
                .gain_model(lens_id),
            gain,
            "undoing the deletion must restore the node's entry in the operating point"
        );
    }

    /// Mirrors `test_delete_node_prunes_pump_scenarios_and_undo_restores_them` for the amplifier-
    /// candidate set: deleting a candidate node must drop it from `amplifier_nodes`, and undoing the
    /// deletion must restore its candidacy.
    #[actix_web::test]
    async fn test_delete_node_prunes_amplifier_candidacy_and_undo_restores_it() {
        use opossum_core::nodes::Lens;

        let app_state = Data::new(AppState::default());
        let lens_id = {
            let mut document = app_state.document.lock();
            let lens_id = document.scenery_mut().add_node(Lens::default()).unwrap();
            document.set_is_amplifier_node(lens_id, true);
            lens_id
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(delete_node)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::delete()
            .uri(&format!("/{lens_id}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let deleted: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = deleted.delta.expect("delete_node must return a delta");
        assert!(
            !app_state.document.lock().is_amplifier_node(lens_id),
            "the deleted node must be gone from the candidate set"
        );

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(
            app_state.document.lock().is_amplifier_node(lens_id),
            "undoing the deletion must restore the node's candidacy"
        );
    }

    /// mirrors `test_undo_group_conversion_restores_internal_and_boundary_connections` in
    /// `document.rs`: converts `{node_a, node_b}` into a group connected to `node_c`, deletes the group
    /// node, undoes the deletion, and asserts both the group and its external connection to `node_c` are
    /// restored.
    #[actix_web::test]
    async fn test_undo_delete_group_node_restores_external_connection() {
        use opossum_core::{meter, nodes::NodeGroup, types::api_types::ConvertToGroupRequest};

        let app_state = Data::new(AppState::default());
        let (root_id, node_a, node_b, node_c) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();
            let node_a = scenery.add_node(Dummy::default()).unwrap();
            let node_b = scenery.add_node(Dummy::default()).unwrap();
            let node_c = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(node_a, "output_1", node_b, "input_1", meter!(0.1))
                .unwrap();
            scenery
                .connect_nodes(node_b, "output_1", node_c, "input_1", meter!(0.2))
                .unwrap();
            (root_id, node_a, node_b, node_c)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(crate::operations::post_convert_nodes_to_group)
                .service(delete_node)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: root_id,
                nodes_to_convert: vec![node_a, node_b],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let group_id = app_state
            .document
            .lock()
            .scenery()
            .node_recursive(node_a)
            .unwrap()
            .1;

        let req = test::TestRequest::delete()
            .uri(&format!("/{group_id}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let deleted: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = deleted.delta.expect("delete_node must return a delta");
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(group_id)
                .is_err(),
            "group node must be gone after delete"
        );

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "undo of the delete must not error"
        );

        let document = app_state.document.lock();
        assert!(
            document.scenery().node_recursive(group_id).is_ok(),
            "group node must be restored after undo"
        );
        assert!(document.scenery().node_recursive(node_c).is_ok());

        let connections = document
            .scenery()
            .with_group_node(root_id, NodeGroup::connections)
            .unwrap();
        assert!(
            connections
                .iter()
                .any(|c| c.src_id == group_id && c.target_id == node_c),
            "the group node's external connection to node_c must be restored"
        );
    }

    /// Regression test for the bug where deleting a node whose port was externally mapped left a
    /// dangling connection behind: `OpticGraph::delete_node` correctly prunes the port-map *entry*
    /// pointing at the deleted node, but the *external connection* that used that mapping - a separate
    /// edge one level up, in the mapping group's own parent graph - was never touched. Builds a group
    /// `G` containing node `A`, maps `A`'s input to `G`'s external port `ext_in_1`, connects a sibling
    /// `S` (in the root, `G`'s parent) to `G:ext_in_1`, deletes `A`, and asserts the `S -> G` connection
    /// is gone. One undo must restore `A`, the port mapping, and the `S -> G` connection together.
    ///
    /// Also covers the follow-up bug where `G`'s own displayed port handle (as seen from `G`'s
    /// parent) stayed visible after the deletion: the response's `removed_port_mappings` used to
    /// carry only `(group_id, node_id)`, not enough for the GUI to call the handler that shrinks a
    /// group's own port handles (`remove_group_port`, which needs the external port name + type) -
    /// asserts the response now carries that name and type too.
    #[actix_web::test]
    async fn test_undo_delete_mapped_node_restores_port_map_and_external_connection() {
        use opossum_core::{
            meter,
            nodes::{Dummy, NodeGroup},
            prelude::PortType,
        };

        let app_state = Data::new(AppState::default());
        let (root_id, group_id, node_a, sibling_s) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();

            let mut group = NodeGroup::new("inner group");
            let node_a = group.add_node(Dummy::default()).unwrap();
            group.map_input_port(node_a, "input_1", "ext_in_1").unwrap();
            let group_id = scenery.add_node(group).unwrap();

            let sibling_s = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(sibling_s, "output_1", group_id, "ext_in_1", meter!(0.1))
                .unwrap();

            (root_id, group_id, node_a, sibling_s)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(delete_node)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::delete()
            .uri(&format!("/{node_a}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = response.delta.expect("delete_node must return a delta");
        let response = response.data;
        assert!(
            response
                .disconnected_connections
                .iter()
                .any(|(group_id_, c)| *group_id_ == root_id
                    && c.src_uuid() == sibling_s
                    && c.target_uuid() == group_id),
            "the response must report the disconnected S -> G connection"
        );
        assert_eq!(
            response.removed_port_mappings,
            vec![(group_id, node_a, "ext_in_1".to_string(), PortType::Input)],
            "the response must carry the external port name and type, so the GUI can shrink \
             G's own displayed port handle instead of leaving it stale"
        );

        {
            let document = app_state.document.lock();
            let connections = document
                .scenery()
                .with_group_node(root_id, NodeGroup::connections)
                .unwrap();
            assert!(
                !connections
                    .iter()
                    .any(|c| c.src_id == sibling_s && c.target_id == group_id),
                "the dangling S -> G connection must be gone once A (and its mapping) is deleted"
            );
        }

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "undo must not error");

        let document = app_state.document.lock();
        assert!(
            document.scenery().node_recursive(node_a).is_ok(),
            "node A must be restored"
        );
        let restored_mapping = document
            .scenery()
            .with_group_node(group_id, |g| {
                g.graph()
                    .port_map(&PortType::Input)
                    .get("ext_in_1")
                    .cloned()
            })
            .unwrap();
        assert_eq!(
            restored_mapping,
            Some((node_a, "input_1".to_string())),
            "the port mapping must be restored"
        );
        let connections = document
            .scenery()
            .with_group_node(root_id, NodeGroup::connections)
            .unwrap();
        assert!(
            connections.iter().any(|c| c.src_id == sibling_s
                && c.target_id == group_id
                && c.target_port == "ext_in_1"),
            "the S -> G external connection must be restored"
        );
    }

    /// Regression test for the multi-delete-needs-N-undos bug: selecting several connected nodes and
    /// deleting them in one gesture used to fire one `DELETE /{uuid}` per node, so each became its own
    /// undo step. `POST /delete` deletes the whole selection as a single undo step: one undo must
    /// restore every node *and* the connection between them.
    #[actix_web::test]
    async fn test_delete_nodes_batch_is_one_undo_step() {
        use opossum_core::{
            meter,
            nodes::{Dummy, NodeGroup},
        };

        let app_state = Data::new(AppState::default());
        let (root_id, node_b, node_c) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();
            let node_b = scenery.add_node(Dummy::default()).unwrap();
            let node_c = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(node_b, "output_1", node_c, "input_1", meter!(0.1))
                .unwrap();
            (root_id, node_b, node_c)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(delete_nodes)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/delete")
            .set_json(vec![node_b, node_c])
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = response.delta.expect("delete_nodes must return a delta");
        let response = response.data;
        assert!(
            response.deleted_nodes.contains(&node_b) && response.deleted_nodes.contains(&node_c),
            "both nodes must be reported deleted, got {:?}",
            response.deleted_nodes
        );

        // One undo restores both nodes and the connection between them.
        assert_eq!(
            app.call(apply_delta_request(delta, DeltaDirection::Undo))
                .await
                .unwrap()
                .status(),
            StatusCode::OK,
            "a single undo must restore the whole selection"
        );
        let document = app_state.document.lock();
        assert!(
            document.scenery().node_recursive(node_b).is_ok()
                && document.scenery().node_recursive(node_c).is_ok(),
            "both nodes must be restored by one undo"
        );
        let connections = document
            .scenery()
            .with_group_node(root_id, NodeGroup::connections)
            .unwrap();
        assert!(
            connections
                .iter()
                .any(|c| c.src_id == node_b && c.target_id == node_c),
            "the connection between the two deleted nodes must be restored too"
        );
    }

    /// Regression test for the mixed-selection undo bug: selecting a normal node *and* an analyzer and
    /// deleting them in one gesture used to batch the node but delete the analyzer through its own
    /// single endpoint, so it became a *second* undo step (undone first, before the node). `POST
    /// /delete` now deletes the whole mixed selection as a single undo step: one undo must restore
    /// both the node and the analyzer at once.
    #[actix_web::test]
    async fn test_delete_mixed_node_and_analyzer_is_one_undo_step() {
        use opossum_core::{
            nodes::Dummy,
            prelude::{AnalyzerType, EnergyConfig},
        };

        let app_state = Data::new(AppState::default());
        let (node_id, analyzer_id) = {
            let mut document = app_state.document.lock();
            let node_id = document.scenery_mut().add_node(Dummy::default()).unwrap();
            let analyzer_id = document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));
            (node_id, analyzer_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(delete_nodes)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/delete")
            .set_json(vec![node_id, analyzer_id])
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = response.delta.expect("delete_nodes must return a delta");
        let response = response.data;
        assert!(
            response.deleted_nodes.contains(&node_id),
            "the node must be reported deleted, got {:?}",
            response.deleted_nodes
        );
        assert!(
            response.deleted_analyzers.contains(&analyzer_id),
            "the analyzer must be reported deleted, got {:?}",
            response.deleted_analyzers
        );

        // One undo restores both the node and the analyzer.
        assert_eq!(
            app.call(apply_delta_request(delta, DeltaDirection::Undo))
                .await
                .unwrap()
                .status(),
            StatusCode::OK,
            "a single undo must restore the whole mixed selection"
        );
        let document = app_state.document.lock();
        assert!(
            document.scenery().node_recursive(node_id).is_ok(),
            "the node must be restored by one undo"
        );
        assert!(
            document.analyzer(analyzer_id).is_ok(),
            "the analyzer must be restored by the same undo"
        );
    }

    /// Regression test for the serious bug where deleting a node inside a *doubly*-nested group did
    /// not cascade its port-map teardown outward: `root -> G1 -> G2 -> B`, where B's input is exposed
    /// on G2, re-exposed on G1, and finally consumed by a live connection `S -> G1` at the root.
    /// The old single-hop teardown only looked one level up from G2 (at G1), found no live connection
    /// there (G1 re-exposes rather than consuming), and gave up - leaving G1's mapping and the root
    /// connection dangling. Deleting B must now remove *both* mapping levels and the root connection,
    /// report both levels, and undo must restore the node, both mappings, and the connection.
    #[actix_web::test]
    async fn test_undo_delete_doubly_nested_mapped_node_cascades_outward() {
        use opossum_core::{
            meter,
            nodes::{Dummy, NodeGroup},
            prelude::PortType,
        };

        let app_state = Data::new(AppState::default());
        let (root_id, g1_id, g2_id, node_b, sibling_s) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();

            // Innermost group G2 exposes B's input as "g2_in".
            let mut g2 = NodeGroup::new("G2");
            let node_b = g2.add_node(Dummy::default()).unwrap();
            g2.map_input_port(node_b, "input_1", "g2_in").unwrap();

            // G1 contains G2 and re-exposes "g2_in" as its own "g1_in".
            let mut g1 = NodeGroup::new("G1");
            let g2_id = g1.add_node(g2).unwrap();
            g1.map_input_port(g2_id, "g2_in", "g1_in").unwrap();

            // Root contains G1 and a sibling S wired into G1's "g1_in".
            let g1_id = scenery.add_node(g1).unwrap();
            let sibling_s = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(sibling_s, "output_1", g1_id, "g1_in", meter!(0.1))
                .unwrap();

            (root_id, g1_id, g2_id, node_b, sibling_s)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(delete_node)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::delete()
            .uri(&format!("/{node_b}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = response.delta.expect("delete_node must return a delta");
        let response = response.data;

        // Both cascade levels must be reported (innermost G2 first, then G1).
        assert!(
            response.removed_port_mappings.contains(&(
                g2_id,
                node_b,
                "g2_in".to_string(),
                PortType::Input
            )),
            "G2's own mapping of B must be reported removed, got {:?}",
            response.removed_port_mappings
        );
        assert!(
            response.removed_port_mappings.contains(&(
                g1_id,
                g2_id,
                "g1_in".to_string(),
                PortType::Input
            )),
            "G1's re-exposed mapping must be reported removed too, got {:?}",
            response.removed_port_mappings
        );
        assert!(
            response
                .disconnected_connections
                .iter()
                .any(|(gid, c)| *gid == root_id
                    && c.src_uuid() == sibling_s
                    && c.target_uuid() == g1_id),
            "the terminal S -> G1 connection must be reported disconnected, got {:?}",
            response.disconnected_connections
        );

        // Live state: both mappings gone, root connection gone.
        {
            let document = app_state.document.lock();
            let g1_mapping = document
                .scenery()
                .with_group_node(g1_id, |g| {
                    g.graph().port_map(&PortType::Input).get("g1_in").cloned()
                })
                .unwrap();
            assert!(
                g1_mapping.is_none(),
                "G1's mapping must be gone once B (deep inside) is deleted - this is the bug"
            );
            let connections = document
                .scenery()
                .with_group_node(root_id, NodeGroup::connections)
                .unwrap();
            assert!(
                !connections
                    .iter()
                    .any(|c| c.src_id == sibling_s && c.target_id == g1_id),
                "the dangling S -> G1 connection must be gone"
            );
        }

        // Undo restores the node, both mapping levels, and the root connection.
        assert_eq!(
            app.call(apply_delta_request(delta, DeltaDirection::Undo))
                .await
                .unwrap()
                .status(),
            StatusCode::OK,
            "undo must not error"
        );
        let document = app_state.document.lock();
        assert!(
            document.scenery().node_recursive(node_b).is_ok(),
            "node B must be restored"
        );
        let g2_mapping = document
            .scenery()
            .with_group_node(g2_id, |g| {
                g.graph().port_map(&PortType::Input).get("g2_in").cloned()
            })
            .unwrap();
        assert_eq!(
            g2_mapping,
            Some((node_b, "input_1".to_string())),
            "G2's mapping of B must be restored"
        );
        let g1_mapping = document
            .scenery()
            .with_group_node(g1_id, |g| {
                g.graph().port_map(&PortType::Input).get("g1_in").cloned()
            })
            .unwrap();
        assert_eq!(
            g1_mapping,
            Some((g2_id, "g2_in".to_string())),
            "G1's re-exposed mapping must be restored"
        );
        let connections = document
            .scenery()
            .with_group_node(root_id, NodeGroup::connections)
            .unwrap();
        assert!(
            connections
                .iter()
                .any(|c| c.src_id == sibling_s && c.target_id == g1_id && c.target_port == "g1_in"),
            "the S -> G1 external connection must be restored"
        );
    }

    /// Regression test for the bug where renaming a node that has a reference took TWO undos: the GUI
    /// fanned the rename out into one PATCH per node (original + each reference), each its own undo
    /// step. The backend now propagates the rename to reference nodes itself and records it as a
    /// single `Command::Batch`, so one undo restores both names.
    #[actix_web::test]
    async fn test_rename_with_reference_is_one_undo_step() {
        let app_state = Data::new(AppState::default());
        let (root_id, node_a, original_name) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let node_a = document.scenery_mut().add_node(Dummy::default()).unwrap();
            let original_name = document
                .scenery()
                .with_node_attr(node_a, |a| a.name().to_string())
                .unwrap();
            (root_id, node_a, original_name)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_reference)
                .service(patch_node)
                .service(apply_document_delta),
        )
        .await;

        // Add a reference to A - its name is `ref (<A's name>)`.
        let req = test::TestRequest::post()
            .uri(&format!("/{root_id}/references"))
            .set_json(NewRefNode::new(node_a, (10.0, 20.0)))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let ref_info: MutationResult<NodeInfo> = test::read_body_json(resp).await;
        let ref_id = ref_info.data.uuid();

        // Rename A - this must propagate to the reference in a single delta.
        let req = test::TestRequest::patch()
            .uri(&format!("/{node_a}"))
            .set_json(&UpdateNodeRequest {
                name: Some("renamed".to_string()),
                ..Default::default()
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let rename_res: MutationResult<NodePatchResponse> = test::read_body_json(resp).await;
        let rename_delta = rename_res.delta.expect("rename must return a delta");

        let read_name = |id| {
            app_state
                .document
                .lock()
                .scenery()
                .with_node_attr(id, |a| a.name().to_string())
                .unwrap()
        };
        assert_eq!(read_name(node_a), "renamed");
        assert_eq!(
            read_name(ref_id),
            "ref (renamed)",
            "the rename must propagate to the reference node"
        );

        // One undo restores both names.
        assert_eq!(
            app.call(apply_delta_request(rename_delta, DeltaDirection::Undo))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        assert_eq!(read_name(node_a), original_name);
        assert_eq!(
            read_name(ref_id),
            format!("ref ({original_name})"),
            "one undo must restore the reference's name too"
        );
    }

    /// Regression test for the gap where creating a reference node (`POST /{uuid}/references`) pushed
    /// no undo command at all - so a freshly added reference node could not be removed via undo, even
    /// though *deleting* one is already covered by `delete_node`'s `AddNode`. Adds a reference node
    /// pointing at a dummy, undoes the creation (node must be gone), and redoes it (node must reappear
    /// under the same uuid).
    #[actix_web::test]
    async fn test_undo_redo_add_reference_node() {
        let app_state = Data::new(AppState::default());
        let (root_id, target_id) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let target_id = document.scenery_mut().add_node(Dummy::default()).unwrap();
            (root_id, target_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_reference)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/{root_id}/references"))
            .set_json(NewRefNode::new(target_id, (10.0, 20.0)))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let ref_info: MutationResult<NodeInfo> = test::read_body_json(resp).await;
        let ref_uuid = ref_info.data.uuid();
        let delta = ref_info.delta.expect("post_reference must return a delta");
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(ref_uuid)
                .is_ok(),
            "the reference node must exist right after creation"
        );

        // Undo removes the just-created reference node.
        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(ref_uuid)
                .is_err(),
            "undo must remove the reference node"
        );

        // Redo restores it under the same uuid.
        let resp = app
            .call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(ref_uuid)
                .is_ok(),
            "redo must restore the reference node under the same uuid"
        );
    }

    /// Regression test for the bug where a reference could be created directly inside its own target
    /// group, where it can no longer reach its target, so no analysis can run. Asserts `post_reference`
    /// rejects placing a reference to `G` inside `G` itself.
    #[actix_web::test]
    async fn test_post_reference_rejects_reference_into_own_target() {
        use opossum_core::nodes::NodeGroup;

        let app_state = Data::new(AppState::default());
        let group_id = {
            let mut document = app_state.document.lock();
            document
                .scenery_mut()
                .add_node(NodeGroup::new("G"))
                .unwrap()
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_reference),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/{group_id}/references"))
            .set_json(NewRefNode::new(group_id, (0.0, 0.0)))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "creating a reference to a group inside that very group must be rejected"
        );
    }

    /// Same hazard, one level deeper: `G1` contains `G2`; a reference to `G1` must also be rejected when
    /// placed inside `G2`, since `G2` lives inside `G1`'s own subtree too.
    #[actix_web::test]
    async fn test_post_reference_rejects_reference_into_nested_descendant_of_target() {
        use opossum_core::nodes::NodeGroup;

        let app_state = Data::new(AppState::default());
        let (g1_id, g2_id) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let mut g2 = NodeGroup::new("G2");
            g2.add_node(Dummy::default()).unwrap();
            let mut g1 = NodeGroup::new("G1");
            let g2_id = g1.add_node(g2).unwrap();
            let g1_id = scenery.add_node(g1).unwrap();
            (g1_id, g2_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_reference),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/{g2_id}/references"))
            .set_json(NewRefNode::new(g1_id, (0.0, 0.0)))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "creating a reference to G1 inside G1's own nested descendant G2 must be rejected"
        );
    }

    /// A reference to a group placed as a *sibling* (not nested inside it) must still succeed - this is
    /// the sanctioned resonator/double-pass pattern (see `NodeReference`'s own doc comment), not the
    /// hazardous nested case the two tests above guard against.
    #[actix_web::test]
    async fn test_post_reference_allows_reference_to_unrelated_group() {
        use opossum_core::nodes::NodeGroup;

        let app_state = Data::new(AppState::default());
        let (root_id, g1_id) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let mut g1 = NodeGroup::new("G1");
            g1.add_node(Dummy::default()).unwrap();
            let g1_id = document.scenery_mut().add_node(g1).unwrap();
            (root_id, g1_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_reference),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/{root_id}/references"))
            .set_json(NewRefNode::new(g1_id, (0.0, 0.0)))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::CREATED,
            "a reference to a group placed as its sibling must still be allowed"
        );
    }

    /// A reference created in a group that does not hold its target, here a group beside the target's,
    /// could not reach the target: the request is refused, naming both places, and nothing is created.
    #[actix_web::test]
    async fn test_post_reference_rejects_reference_beside_its_target() {
        use opossum_core::nodes::NodeGroup;

        let app_state = Data::new(AppState::default());
        let (lens, h_id) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let mut g = NodeGroup::new("G");
            let lens = g.add_node(Dummy::new("lens")).unwrap();
            scenery.add_node(g).unwrap();
            let h_id = scenery.add_node(NodeGroup::new("H")).unwrap();
            (lens, h_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_reference),
        )
        .await;
        let req = test::TestRequest::post()
            .uri(&format!("/{h_id}/references"))
            .set_json(NewRefNode::new(lens, (0.0, 0.0)))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body = test::read_body(resp).await;
        let body = String::from_utf8_lossy(&body);
        assert!(
            body.contains("> H' cannot reach '") && body.contains("> G > lens'"),
            "{body}"
        );
        assert_eq!(
            app_state
                .document
                .lock()
                .scenery()
                .with_group_node(h_id, NodeGroup::nr_of_nodes)
                .unwrap(),
            0,
            "nothing may be created"
        );
    }

    /// Regression test for the bug where deleting a node cascade-deleted the reference nodes pointing at
    /// it but dropped *their* own incident edges: `delete_node_capturing` captured connections only for
    /// the target, so a delete->undo round-trip restored the reference node disconnected. Builds target
    /// `T`, sibling `S`, and a reference `R -> T` wired `R.output_1 -> S.input_1`; deletes `T` (which
    /// cascades `R` away, dropping the edge); undoes; and asserts both `R` and its `R -> S` edge return.
    #[actix_web::test]
    async fn test_undo_delete_restores_cascaded_reference_nodes_connections() {
        use opossum_core::nodes::{Dummy, NodeGroup, NodeReference};

        let app_state = Data::new(AppState::default());
        let (root_id, target_t, sibling_s, ref_r) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();
            let target_t = scenery.add_node(Dummy::default()).unwrap();
            let sibling_s = scenery.add_node(Dummy::default()).unwrap();
            let target_ref = scenery.node_recursive(target_t).unwrap().0;
            let ref_r = scenery
                .add_node(NodeReference::from_node(&target_ref).unwrap())
                .unwrap();
            // The reference node's own edge to a sibling in its group - exactly what used to be lost.
            scenery
                .connect_nodes(ref_r, "output_1", sibling_s, "input_1", millimeter!(100.0))
                .unwrap();
            (root_id, target_t, sibling_s, ref_r)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(delete_node)
                .service(apply_document_delta),
        )
        .await;

        // Delete the target; this cascades the reference node away and drops its R -> S edge.
        let req = test::TestRequest::delete()
            .uri(&format!("/{target_t}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let deleted: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = deleted.delta.expect("delete_node must return a delta");
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(ref_r)
                .is_err(),
            "the reference node must be cascaded away by deleting its target"
        );

        // Undo must restore the reference node *and* its own connection.
        assert_eq!(
            app.call(apply_delta_request(delta, DeltaDirection::Undo))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );

        let document = app_state.document.lock();
        assert!(
            document.scenery().node_recursive(target_t).is_ok(),
            "undo must restore the deleted target node"
        );
        assert!(
            document.scenery().node_recursive(ref_r).is_ok(),
            "undo must restore the cascaded reference node"
        );
        let connections = document
            .scenery()
            .with_group_node(root_id, NodeGroup::connections)
            .unwrap();
        assert!(
            connections
                .iter()
                .any(|c| c.src_id == ref_r && c.target_id == sibling_s),
            "the reference node's own R -> S edge must be restored on undo, got {connections:?}"
        );
    }

    /// Regression test for the cascade gap where *adding* a `"source port"` node injected a default
    /// mapping into every analyzer, but the undo (a bare `RemoveNode`) only removed the node - leaving a
    /// dangling mapping to a nonexistent uuid behind. Sets up an (empty) Energy analyzer, adds a source
    /// port via `post_children` (which injects the mapping), and asserts a single undo removes both the
    /// node and the injected analyzer mapping.
    #[actix_web::test]
    async fn test_undo_add_source_port_removes_injected_analyzer_mapping() {
        use opossum_core::prelude::{AnalyzerType, EnergyConfig};

        let app_state = Data::new(AppState::default());
        let (root_id, analyzer_id, empty_type) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let analyzer_id = document
                .add_analyzer_with_position(AnalyzerType::Energy(EnergyConfig::default()), None);
            let empty_type = document
                .analyzer(analyzer_id)
                .unwrap()
                .analyzer_type()
                .clone();
            (root_id, analyzer_id, empty_type)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_children)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/{root_id}/children"))
            .set_json(NewNode::new("source port".to_string(), (0.0, 0.0)))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let src_info: MutationResult<NodeInfo> = test::read_body_json(resp).await;
        let src_uuid = src_info.data.uuid();
        let delta = src_info.delta.expect("post_children must return a delta");

        assert_ne!(
            *app_state
                .document
                .lock()
                .analyzer(analyzer_id)
                .unwrap()
                .analyzer_type(),
            empty_type,
            "adding the source port must have injected a mapping into the analyzer"
        );

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        {
            let document = app_state.document.lock();
            assert!(
                document.scenery().node_recursive(src_uuid).is_err(),
                "undo must remove the source-port node"
            );
            assert_eq!(
                *document.analyzer(analyzer_id).unwrap().analyzer_type(),
                empty_type,
                "undo must also strip the analyzer mapping the add injected, not leave it dangling"
            );
        }
    }

    /// Regression test for the sharper direction of the same gap: *deleting* a mapped `"source port"`
    /// node stripped its mapping from every analyzer, but the undo (an `AddNode`) restored only the
    /// node, silently losing the analyzer's source mapping. Builds a source port already mapped in an
    /// Energy analyzer, deletes it (mapping must be gone), and asserts one undo restores BOTH the node
    /// and the analyzer mapping.
    #[actix_web::test]
    async fn test_undo_delete_source_port_restores_analyzer_mapping() {
        use opossum_core::{
            light::lightdata::energy_data_builder::EnergyDataBuilder,
            nodes::create_node_ref,
            prelude::{AnalyzerType, EnergyConfig},
        };

        let app_state = Data::new(AppState::default());
        let (src_uuid, analyzer_id, mapped_type) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();

            let src_ref = create_node_ref("source port").unwrap();
            let src_uuid = src_ref.uuid();
            document
                .scenery_mut()
                .with_group_node_mut(root_id, |g| g.add_node_ref(src_ref))
                .unwrap()
                .unwrap();

            let mut cfg = EnergyConfig::default();
            cfg.map_source(src_uuid, EnergyDataBuilder::default());
            let analyzer_id = document.add_analyzer_with_position(AnalyzerType::Energy(cfg), None);
            let mapped_type = document
                .analyzer(analyzer_id)
                .unwrap()
                .analyzer_type()
                .clone();
            (src_uuid, analyzer_id, mapped_type)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(delete_node)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::delete()
            .uri(&format!("/{src_uuid}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let deleted: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = deleted.delta.expect("delete_node must return a delta");
        assert_ne!(
            *app_state
                .document
                .lock()
                .analyzer(analyzer_id)
                .unwrap()
                .analyzer_type(),
            mapped_type,
            "deleting the source port must have removed its analyzer mapping"
        );

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "undo must not error");
        {
            let document = app_state.document.lock();
            assert!(
                document.scenery().node_recursive(src_uuid).is_ok(),
                "undo must restore the source-port node"
            );
            assert_eq!(
                *document.analyzer(analyzer_id).unwrap().analyzer_type(),
                mapped_type,
                "undo must also restore the analyzer source mapping, not just the node"
            );
        }
    }

    /// Regression test for the live-QA crash: analyzer present, create a `"source port"`, delete it,
    /// undo - the analyzer editor then listed the source port *twice* and crashed Dioxus with a
    /// duplicate-key panic. The editor's list is fed by `get_available_sources` (a scenery walk), so a
    /// duplicate there means the scenery holds two nodes with the same source-port uuid after undo.
    /// Mirrors the exact flow (`post_children` source port, `delete_node`, `/undo`) and asserts exactly
    /// one source port is visible afterwards.
    #[actix_web::test]
    async fn test_undo_delete_source_port_yields_exactly_one_source() {
        use crate::analyzers::get_available_sources;
        use opossum_core::{
            prelude::{AnalyzerType, EnergyConfig},
            types::api_types::SourcePortDto,
        };

        let app_state = Data::new(AppState::default());
        let root_id = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            // An analyzer exists first, matching the user's flow.
            document
                .add_analyzer_with_position(AnalyzerType::Energy(EnergyConfig::default()), None);
            root_id
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_children)
                .service(delete_node)
                .service(apply_document_delta)
                .service(get_available_sources),
        )
        .await;

        // Create the source port (post_children injects it into the analyzer).
        let req = test::TestRequest::post()
            .uri(&format!("/{root_id}/children"))
            .set_json(NewNode::new("source port".to_string(), (0.0, 0.0)))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let src: MutationResult<NodeInfo> = test::read_body_json(resp).await;
        let src_uuid = src.data.uuid();

        let count_sources = |state: &Data<AppState>| -> usize {
            let document = state.document.lock();
            let root = document.scenery().node_attr().uuid();
            document
                .scenery()
                .with_group_node(root, |g| {
                    g.nodes()
                        .iter()
                        .filter(|n| n.node_attr().node_type() == "source port")
                        .count()
                })
                .unwrap()
        };
        assert_eq!(count_sources(&app_state), 1, "one source after create");

        // Delete it.
        let req = test::TestRequest::delete()
            .uri(&format!("/{src_uuid}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let deleted: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let delta = deleted.delta.expect("delete_node must return a delta");
        assert_eq!(count_sources(&app_state), 0, "zero sources after delete");

        // Undo the delete.
        assert_eq!(
            app.call(apply_delta_request(delta, DeltaDirection::Undo))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        assert_eq!(count_sources(&app_state), 1, "one source after undo");

        // Exactly one source port must be visible - not two.
        let req = test::TestRequest::get()
            .uri("/available_sources")
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let sources: Vec<SourcePortDto> = test::read_body_json(resp).await;
        assert_eq!(
            sources.len(),
            1,
            "after delete+undo there must be exactly one source port, got {sources:?}"
        );
        assert_eq!(sources[0].uuid, src_uuid);
    }

    /// Deleting a node whose port its group maps takes that port away from a reference to the group.
    #[actix_web::test]
    async fn test_delete_mapped_node_updates_the_ports_of_a_reference_to_its_group() {
        use crate::test_helpers::{add_group_with_reference, port_names};
        use opossum_core::core_optics::PortType;

        let app_state = Data::new(AppState::default());
        let [_, _, b, r] = add_group_with_reference(&mut app_state.document.lock());
        let app =
            test::init_service(App::new().app_data(app_state.clone()).service(delete_node)).await;

        let req = test::TestRequest::delete()
            .uri(&format!("/{b}"))
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK);

        assert_eq!(
            port_names(&app_state.document.lock(), r, PortType::Output),
            vec!["out_1"]
        );
    }

    /// Undoing and redoing the deletion of a node whose port its group maps changes the group's ports,
    /// so both refresh the tab the group stands in and the tab of a group holding a reference to it.
    #[actix_web::test]
    async fn test_undo_redo_delete_mapped_node_refreshes_the_graphs_showing_the_groups_ports() {
        use crate::test_helpers::{
            add_group_holding_reference_to, add_group_with_reference, refreshed_graph_ids,
        };

        let app_state = Data::new(AppState::default());
        let mut document = app_state.document.lock();
        let root_id = document.scenery().node_attr().uuid();
        let [g, _, b, _] = add_group_with_reference(&mut document);
        let holder = add_group_holding_reference_to(&mut document, g);
        drop(document);
        let app = test::init_service(
            App::new()
                .app_data(app_state)
                .service(delete_node)
                .service(apply_document_delta),
        )
        .await;
        let req = test::TestRequest::delete()
            .uri(&format!("/{b}"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let deleted: MutationResult<DeleteNodeResponse> = test::read_body_json(resp).await;
        let mut delta = deleted.delta.expect("delete_node must return a delta");

        for direction in [DeltaDirection::Undo, DeltaDirection::Redo] {
            let response: ApplyDeltaResponse = test::read_body_json(
                app.call(apply_delta_request(delta, direction))
                    .await
                    .unwrap(),
            )
            .await;
            let refreshed = refreshed_graph_ids(&response.changes);
            assert!(refreshed.contains(&root_id), "{direction:?}: {refreshed:?}");
            assert!(refreshed.contains(&holder), "{direction:?}: {refreshed:?}");
            delta = response.updated_delta;
        }
    }
}
