use actix_web::{
    post,
    web::{self, Json},
};
use opossum_core::{
    core_optics::node_attr::HasNodeAttr,
    error::{OpmResult, OpossumError},
    nodes::{NodeGroup, node_group::optic_graph::delta::GraphDeletionDelta},
    opm_document::delta::DocumentDelta,
    types::api_types::{ErrorResponse, MoveNodesRequest, MoveNodesResponse, MutationResult},
};
use uuid::Uuid;

use crate::{
    app_state::AppState,
    document::with_references_kept_resolvable,
    error::BackEndErrorResponse,
    helper_functions::{encode_delta, lowest_common_ancestor_group, relocate_nodes_in_document},
};

/// Rejects a move that cut off `lost_links` in `scenery`, naming them so the user can disconnect them
/// first.
///
/// # Errors
///
/// Returns an error if there are any such links.
fn reject_lost_links(scenery: &NodeGroup, lost_links: &GraphDeletionDelta) -> OpmResult<()> {
    let end = |id: Uuid, port: &str| {
        let name = scenery
            .with_node_attr(id, |attr| attr.name().to_string())
            .unwrap_or_default();
        format!("'{name}' ({port})")
    };
    let connections = lost_links.removed_connections.iter().map(|record| {
        let connection = &record.connection;
        let source = end(connection.src_id, &connection.src_port);
        let target = end(connection.target_id, &connection.target_port);
        format!("{source} -> {target}")
    });
    let mappings = lost_links.removed_port_mappings.iter().map(|mapping| {
        let mapped = end(mapping.internal_node_id, &mapping.internal_port_name);
        format!("{mapped} mapped as {}", mapping.external_name)
    });
    let links: Vec<String> = connections.chain(mappings).collect();
    if links.is_empty() {
        return Ok(());
    }
    Err(OpossumError::OpticPort(format!(
        "moving these nodes would take away ports that a reference still uses, disconnect them first: {}",
        links.join(", ")
    )))
}

/// Returns the line telling the user that the references to `group_id` in `scenery` now pass `moved_nodes`
/// as well, or `None` if there is no reference to the group.
///
/// # Errors
///
/// Returns an error if the references cannot be searched for or one of the nodes doesn't resolve.
fn note_on_following_references(
    scenery: &NodeGroup,
    group_id: Uuid,
    moved_nodes: &[Uuid],
) -> OpmResult<Option<String>> {
    let names = |ids: &[Uuid]| -> OpmResult<String> {
        let mut names = ids
            .iter()
            .map(|id| scenery.with_node_attr(*id, |attr| format!("'{}'", attr.name())))
            .collect::<OpmResult<Vec<String>>>()?;
        names.sort();
        Ok(names.join(", "))
    };
    let references: Vec<Uuid> = scenery
        .graph()
        .find_all_nodes_referring_to_uuid(group_id, scenery.node_attr().uuid())?
        .into_values()
        .flatten()
        .filter(|id| *id != group_id)
        .collect();
    if references.is_empty() {
        return Ok(None);
    }
    let (references, group, moved) = (
        names(&references)?,
        names(&[group_id])?,
        names(moved_nodes)?,
    );
    Ok(Some(format!(
        "{references} follows {group} and now also passes {moved}"
    )))
}

/// Move the given nodes from one group into another group.
///
/// All specified nodes will be removed from the source group and inserted into
/// the target group, including their internal connections. Any connection to a sibling left behind in
/// the source group (or an external connection depending on a port mapping of a moved node) can't be
/// preserved across the move - a direct edge requires both endpoints to share a graph - so it's
/// preserved instead - a fresh port mapping is created on the destination group and the connection is
/// rerouted through it (or, if the connection's other endpoint already lives in the destination - what
/// undoing a previous move looks like - reconnected directly). Port mappings created or removed this way
/// change the ports of their groups and of the references to them; a port handed on to a moved node keeps
/// its name, and a move that would cut off what hangs on a port of a reference is rejected, since undo
/// could not bring it back. What changed is returned so the GUI can reflect it immediately, with a note if
/// references now pass the moved nodes as well; undo is a plain reverse move, since re-running this same logic from the
/// document's live state is enough to correctly unwind whatever this call set up.
#[utoipa::path(
    tag = "operations",
    request_body(
        content = MoveNodesRequest,
        description = "Information about the source group, target group, and nodes to move",
        content_type = "application/json"
    ),
    responses(
        (status = OK, description = "Nodes successfully transferred to group; body reports any connections rerouted as a side effect and which groups' port maps changed", body = MutationResult<MoveNodesResponse>),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found, or the move would cut off what hangs on a reference", content_type="application/json")
    )
)]
#[post("/move_nodes")]
pub async fn post_move_nodes(
    data: web::Data<AppState>,
    request: web::Json<MoveNodesRequest>,
) -> Result<Json<MutationResult<MoveNodesResponse>>, BackEndErrorResponse> {
    // Unpack data from the request body
    let req = request.into_inner();
    let from_group_id = req.source_group_id;
    let drop_group_id = req.target_group_id;
    let original_node_ids = req.nodes_to_move;

    let mut document = data.document.lock();

    // Relocate the nodes into the drop group, preserving each node's uuid - the shared core also driven by
    // the cut operation and by move undo/redo (`apply_move_nodes`).
    let outcome = with_references_kept_resolvable(&mut document, |document| {
        let outcome =
            relocate_nodes_in_document(document, from_group_id, drop_group_id, &original_node_ids)?;
        let lost_links = document.scenery_mut().remove_links_at_lost_ports()?;
        reject_lost_links(document.scenery(), &lost_links)?;
        Ok(outcome)
    })?;

    let note = if outcome.group_handing_on_ports == Some(drop_group_id) {
        note_on_following_references(document.scenery(), drop_group_id, &original_node_ids)?
    } else {
        None
    };
    let mut port_map_groups_changed = outcome.preserved.port_map_groups_changed;
    port_map_groups_changed.push(drop_group_id);
    port_map_groups_changed.sort();
    port_map_groups_changed.dedup();

    // The tab undo/redo should focus: the drag's outer context (the lowest common ancestor of source and
    // target), so the view stays there instead of being pulled into the group - the change is visible in
    // the outer tab either direction. Same value for the move and its reverse (see `MoveNodes`).
    let focus_group_id =
        lowest_common_ancestor_group(document.scenery(), from_group_id, drop_group_id)?;

    // Carry the touched-group set into the undo command so undo/redo refreshes every affected tab, not
    // just source and target.
    let doc_delta = DocumentDelta::MoveNodes {
        request: MoveNodesRequest {
            source_group_id: from_group_id,
            target_group_id: drop_group_id,
            nodes_to_move: original_node_ids,
        },
        affected_groups: port_map_groups_changed.clone(),
        focus_group_id,
    };
    let encoded = encode_delta(&doc_delta)?;

    drop(document);
    Ok(Json(MutationResult {
        data: MoveNodesResponse {
            new_connections: outcome.preserved.new_connections,
            removed_connections: outcome.removed_connections,
            port_map_groups_changed,
            removed_port_mappings: outcome.preserved.removed_port_mappings,
            note,
        },
        delta: Some(encoded),
    }))
}

#[cfg(test)]
mod test {
    use actix_web::{App, dev::Service, http::StatusCode, test, web::Data};
    use opossum_core::{core_optics::node_attr::HasNodeAttr, meter, opm_document::OpmDocument};

    use super::*;
    use crate::{
        app_state::AppState, document::apply_document_delta, test_helpers::apply_delta_request,
    };
    use opossum_core::{
        opm_document::delta::DeltaDirection,
        types::api_types::{ApplyDeltaResponse, MutationResult},
    };

    #[actix_web::test]
    async fn test_move_node_preserves_connections_via_auto_mapping() {
        use opossum_core::{
            nodes::{Dummy, NodeGroup},
            prelude::PortType,
        };

        let app_state = Data::new(AppState::default());
        let (from_group_id, to_group_id, moved_node, sibling, s) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();

            let mut from_group = NodeGroup::new("from group");
            let moved_node = from_group.add_node(Dummy::default()).unwrap();
            let sibling = from_group.add_node(Dummy::default()).unwrap();
            from_group
                .connect_nodes(sibling, "output_1", moved_node, "input_1", meter!(0.1))
                .unwrap();
            from_group
                .map_output_port(moved_node, "output_1", "ext_out_1")
                .unwrap();
            let to_group_id = from_group.add_node(NodeGroup::new("to group")).unwrap();
            let from_group_id = scenery.add_node(from_group).unwrap();

            let s = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(from_group_id, "ext_out_1", s, "input_1", meter!(0.1))
                .unwrap();

            (from_group_id, to_group_id, moved_node, sibling, s)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes)
                .service(apply_document_delta),
        )
        .await;

        // Asserts the state matches "moved_node currently lives in to_group_id, with both connections
        // preserved through it" - used both right after the initial move and again after redo.
        let assert_moved_state = |app_state: &Data<AppState>| {
            let document = app_state.document.lock();
            assert!(
                document
                    .scenery()
                    .node_recursive(moved_node)
                    .is_ok_and(|(_, parent)| parent == to_group_id),
                "moved_node must live in to_group"
            );
            // Boundary connection: sibling -> moved_node must now be rerouted as sibling ->
            // to_group.<generated>, still live inside from_group's own graph, with to_group exposing a
            // fresh input mapping for moved_node.
            let from_connections = document
                .scenery()
                .with_group_node(from_group_id, NodeGroup::connections)
                .unwrap();
            assert!(
                !from_connections
                    .iter()
                    .any(|c| c.src_id == sibling && c.target_id == moved_node),
                "the old direct sibling -> moved_node connection must be gone"
            );
            assert!(
                from_connections
                    .iter()
                    .any(|c| c.src_id == sibling && c.target_id == to_group_id),
                "sibling must now connect to to_group instead"
            );
            let to_group_input_mapped = document
                .scenery()
                .with_group_node(to_group_id, |g| {
                    !g.graph()
                        .port_map(&PortType::Input)
                        .assigned_ports_for_node(moved_node)
                        .is_empty()
                })
                .unwrap();
            assert!(
                to_group_input_mapped,
                "to_group must expose a fresh mapping for moved_node's input port"
            );

            // Pre-existing mapping: from_group's own "ext_out_1" entry must now route through to_group
            // instead of directly at moved_node - the S connection itself is untouched throughout.
            let ext_out_target = document
                .scenery()
                .with_group_node(from_group_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .get("ext_out_1")
                        .cloned()
                })
                .unwrap();
            assert!(
                ext_out_target.is_some_and(|(id, _)| id == to_group_id),
                "from_group's ext_out_1 mapping must now route through to_group"
            );
            let to_group_output_mapped = document
                .scenery()
                .with_group_node(to_group_id, |g| {
                    !g.graph()
                        .port_map(&PortType::Output)
                        .assigned_ports_for_node(moved_node)
                        .is_empty()
                })
                .unwrap();
            assert!(
                to_group_output_mapped,
                "to_group must expose a fresh mapping for moved_node's output port"
            );
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == from_group_id && c.target_id == s),
                "the S connection to from_group's ext_out_1 must be completely untouched"
            );
        };

        // Asserts the pristine, pre-move state - used both for the original setup (implicitly) and after
        // each undo.
        let assert_pristine_state = |app_state: &Data<AppState>| {
            let document = app_state.document.lock();
            assert!(
                document
                    .scenery()
                    .node_recursive(moved_node)
                    .is_ok_and(|(_, parent)| parent == from_group_id),
                "moved_node must be back in from_group"
            );
            let from_connections = document
                .scenery()
                .with_group_node(from_group_id, NodeGroup::connections)
                .unwrap();
            assert!(
                from_connections
                    .iter()
                    .any(|c| c.src_id == sibling && c.target_id == moved_node),
                "the direct sibling -> moved_node connection must be restored"
            );
            let ext_out_target = document
                .scenery()
                .with_group_node(from_group_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .get("ext_out_1")
                        .cloned()
                })
                .unwrap();
            assert_eq!(
                ext_out_target,
                Some((moved_node, "output_1".to_string())),
                "from_group's ext_out_1 mapping must resolve directly to moved_node again"
            );
            let to_group_empty = document
                .scenery()
                .with_group_node(to_group_id, |g| {
                    g.graph().port_map(&PortType::Input).is_empty()
                        && g.graph().port_map(&PortType::Output).is_empty()
                })
                .unwrap();
            assert!(
                to_group_empty,
                "to_group must have no leftover mapping entries after undo"
            );
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == from_group_id && c.target_id == s),
                "the S connection to from_group's ext_out_1 must still be untouched"
            );
        };

        let move_req = || {
            test::TestRequest::post()
                .uri("/move_nodes")
                .set_json(&MoveNodesRequest {
                    source_group_id: from_group_id,
                    target_group_id: to_group_id,
                    nodes_to_move: vec![moved_node],
                })
                .to_request()
        };

        let resp = app.call(move_req()).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<MoveNodesResponse> = test::read_body_json(resp).await;
        let move_delta = response.delta.expect("move_nodes must return a delta");
        let response = response.data;
        assert_eq!(
            response.new_connections.len(),
            1,
            "only the boundary connection produces a new edge - the pre-existing mapping is retargeted \
             in place, with no edge change"
        );
        assert_eq!(response.removed_connections.len(), 1);
        assert!(
            response.removed_port_mappings.is_empty(),
            "nothing collapses on the initial move - both cases are fresh reroutes"
        );
        assert_moved_state(&app_state);

        let resp = app
            .call(apply_delta_request(move_delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "undo must not error");
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        assert_pristine_state(&app_state);

        let resp = app
            .call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "redo must not error");
        let redone: ApplyDeltaResponse = test::read_body_json(resp).await;
        assert_moved_state(&app_state);

        let resp = app
            .call(apply_delta_request(
                redone.updated_delta,
                DeltaDirection::Undo,
            ))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "the second undo must not error"
        );
        assert_pristine_state(&app_state);
    }

    /// Regression test for the bug where undoing/redoing a move whose selection contained a node *and* a
    /// reference to it errored with "node ... does not exist". The forward `post_move_nodes` deletes the
    /// moved nodes cascade-aware, but `apply_move_nodes` (the undo/redo path) used a plain per-id loop:
    /// deleting the node cascaded the reference away, then deleting the (now-gone) reference failed. Moves
    /// `{A, reference-to-A}` (both in the source group) into another group and asserts undo *and* redo
    /// both succeed and relocate both nodes.
    #[actix_web::test]
    async fn test_move_nodes_undo_redo_handles_internal_reference_cascade() {
        use opossum_core::nodes::{Dummy, NodeGroup, NodeReference};

        let app_state = Data::new(AppState::default());
        let (from_group_id, to_group_id, node_a, ref_r) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();

            let mut from_group = NodeGroup::new("from group");
            let node_a = from_group.add_node(Dummy::default()).unwrap();
            let node_a_ref = from_group.node_recursive(node_a).unwrap().0;
            let ref_r = from_group
                .add_node(NodeReference::from_node(&node_a_ref).unwrap())
                .unwrap();
            let to_group_id = from_group.add_node(NodeGroup::new("to group")).unwrap();
            let from_group_id = scenery.add_node(from_group).unwrap();
            (from_group_id, to_group_id, node_a, ref_r)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes)
                .service(apply_document_delta),
        )
        .await;

        // Forward move of {A, reference-to-A} together (the forward path is already cascade-aware).
        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: from_group_id,
                target_group_id: to_group_id,
                nodes_to_move: vec![node_a, ref_r],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let moved: MutationResult<MoveNodesResponse> = test::read_body_json(resp).await;
        let move_delta = moved.delta.expect("move_nodes must return a delta");

        // The regression: undo must not error on the internal cascade (delete A cascades R, then R must
        // not be deleted again), and must relocate both nodes back to the source group.
        let resp = app
            .call(apply_delta_request(move_delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "undo of a move containing a node and a reference to it must not error"
        );
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        {
            let document = app_state.document.lock();
            assert!(
                document
                    .scenery()
                    .node_recursive(node_a)
                    .is_ok_and(|(_, p)| p == from_group_id),
                "node A must be back in the source group after undo"
            );
            assert!(
                document
                    .scenery()
                    .node_recursive(ref_r)
                    .is_ok_and(|(_, p)| p == from_group_id),
                "the reference must be back in the source group after undo"
            );
        }

        // Redo must likewise not error and re-relocate both nodes to the target group.
        let resp = app
            .call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "redo of the same move must not error either"
        );
        {
            let document = app_state.document.lock();
            assert!(
                document
                    .scenery()
                    .node_recursive(node_a)
                    .is_ok_and(|(_, p)| p == to_group_id),
                "node A must be in the target group again after redo"
            );
            assert!(
                document
                    .scenery()
                    .node_recursive(ref_r)
                    .is_ok_and(|(_, p)| p == to_group_id),
                "the reference must be in the target group again after redo"
            );
        }
    }

    /// `lowest_common_ancestor_group` must return the outer/drag-origin tab for every move topology, so a
    /// move's jump target is direction-stable. Builds `root { G1 { A, G2 }, G3 }` and checks: an into-group
    /// move (`G1` <-> `G2`) resolves to the outer `G1`; a move between differently-nested branches
    /// (`G2` <-> `G3`) resolves to their shared root; and a move out of the root resolves to the root.
    #[actix_web::test]
    async fn test_lowest_common_ancestor_group_picks_the_outer_tab() {
        use opossum_core::nodes::{Dummy, NodeGroup};

        let app_state = Data::new(AppState::default());
        let mut document = app_state.document.lock();
        let scenery = document.scenery_mut();
        let root_id = scenery.node_attr().uuid();
        let mut g1 = NodeGroup::new("G1");
        let _a = g1.add_node(Dummy::default()).unwrap();
        let g2_id = g1.add_node(NodeGroup::new("G2")).unwrap();
        let g1_id = scenery.add_node(g1).unwrap();
        let g3_id = scenery.add_node(NodeGroup::new("G3")).unwrap();

        // Into-group and out-of-group both land on the outer group G1 (which contains G2).
        assert_eq!(
            lowest_common_ancestor_group(scenery, g1_id, g2_id).unwrap(),
            g1_id
        );
        assert_eq!(
            lowest_common_ancestor_group(scenery, g2_id, g1_id).unwrap(),
            g1_id
        );
        // G2 (under G1) and G3 (under root) share only the root.
        assert_eq!(
            lowest_common_ancestor_group(scenery, g2_id, g3_id).unwrap(),
            root_id
        );
        // A move that starts at the root stays at the root.
        assert_eq!(
            lowest_common_ancestor_group(scenery, root_id, g1_id).unwrap(),
            root_id
        );
    }

    /// Regression test for the bug where undo then redo of a move-into-group jumped *into* the group on
    /// redo. `MoveNodes::jump_target` used `target_group_id` - the destination of whichever direction is
    /// applied - which is the outer group on undo but the inner group on redo. It now uses a
    /// direction-stable `focus_group_id` (the lowest common ancestor). Moves a node from the root into a
    /// child group and asserts the pushed undo command *and* the re-inverted redo command report the same
    /// jump-target tab, equal to the outer root.
    #[actix_web::test]
    async fn test_move_into_group_undo_redo_focus_the_same_outer_tab() {
        use opossum_core::nodes::{Dummy, NodeGroup};

        let app_state = Data::new(AppState::default());
        let (root_id, node_a, inner_group_id) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();
            let node_a = scenery.add_node(Dummy::default()).unwrap();
            let inner_group_id = scenery.add_node(NodeGroup::new("inner")).unwrap();
            (root_id, node_a, inner_group_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: inner_group_id,
                nodes_to_move: vec![node_a],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let moved: MutationResult<MoveNodesResponse> = test::read_body_json(resp).await;
        let move_delta = moved.delta.expect("move_nodes must return a delta");

        // Undoing the move must focus the outer root tab, not the inner group.
        let resp = app
            .call(apply_delta_request(move_delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        assert_eq!(
            undone.jump.expect("undo must have jump target").graph_id,
            root_id,
            "undo of a move-into-group must focus the outer tab"
        );

        // Redoing the move must focus the *same* outer tab - not the inner group.
        let resp = app
            .call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let redone: ApplyDeltaResponse = test::read_body_json(resp).await;
        assert_eq!(
            redone.jump.expect("redo must have jump target").graph_id,
            root_id,
            "redo of the same move must focus the same outer tab, not jump into the group"
        );
    }

    /// Regression test for the bug where nothing stopped a reference to a group from being moved into
    /// that very group, where it can no longer reach its target, so no analysis can run. Builds `G` and
    /// a sibling `R = ref(G)` at the root, then asserts moving `R` into `G` is rejected and `R` stays put.
    #[actix_web::test]
    async fn test_move_reference_into_own_target_is_rejected() {
        use opossum_core::nodes::{NodeGroup, NodeReference};

        let app_state = Data::new(AppState::default());
        let (root_id, g_id, ref_id) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();
            let g_id = scenery.add_node(NodeGroup::new("G")).unwrap();
            let g_ref = scenery.node(g_id).unwrap();
            let node_reference = NodeReference::from_node(&g_ref).unwrap();
            let ref_id = scenery.add_node(node_reference).unwrap();
            (root_id, g_id, ref_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: g_id,
                nodes_to_move: vec![ref_id],
            })
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::BAD_REQUEST,
            "moving a reference into its own target group must be rejected"
        );
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(ref_id)
                .is_ok_and(|(_, parent)| parent == root_id),
            "the rejected reference must remain at its original location"
        );
    }

    /// Same hazard, one level deeper: `G1` contains `G2`; a reference to `G1` sitting at the root must
    /// also be rejected when moved into `G2`, since `G2` lives inside `G1`'s own subtree too.
    #[actix_web::test]
    async fn test_move_reference_into_nested_descendant_of_target_is_rejected() {
        use opossum_core::nodes::{Dummy, NodeGroup, NodeReference};

        let app_state = Data::new(AppState::default());
        let (root_id, g2_id, ref_id) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();
            let mut g2 = NodeGroup::new("G2");
            g2.add_node(Dummy::default()).unwrap();
            let mut g1 = NodeGroup::new("G1");
            let g2_id = g1.add_node(g2).unwrap();
            let g1_id = scenery.add_node(g1).unwrap();
            let g1_ref = scenery.node(g1_id).unwrap();
            let node_reference = NodeReference::from_node(&g1_ref).unwrap();
            let ref_id = scenery.add_node(node_reference).unwrap();
            (root_id, g2_id, ref_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: g2_id,
                nodes_to_move: vec![ref_id],
            })
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::BAD_REQUEST,
            "moving a reference into a nested descendant of its target must be rejected"
        );
    }

    /// A reference and its own target moved together, as siblings, into an unrelated destination group
    /// must still succeed - they keep the same (valid) relative structure either way, unlike the two
    /// rejected cases above.
    #[actix_web::test]
    async fn test_move_reference_and_target_together_as_siblings_is_allowed() {
        use opossum_core::nodes::{NodeGroup, NodeReference};

        let app_state = Data::new(AppState::default());
        let (root_id, g_id, ref_id, dest_id) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();
            let g_id = scenery.add_node(NodeGroup::new("G")).unwrap();
            let g_ref = scenery.node(g_id).unwrap();
            let node_reference = NodeReference::from_node(&g_ref).unwrap();
            let ref_id = scenery.add_node(node_reference).unwrap();
            let dest_id = scenery.add_node(NodeGroup::new("dest")).unwrap();
            (root_id, g_id, ref_id, dest_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: dest_id,
                nodes_to_move: vec![g_id, ref_id],
            })
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::OK,
            "moving a reference together with its own target as siblings must still be allowed"
        );
    }

    /// Builds `root { G { lens, ref(lens) }, H }` for the moves below, returning `(G, H, lens, ref)`.
    fn reference_beside_its_target(app_state: &Data<AppState>) -> (Uuid, Uuid, Uuid, Uuid) {
        use opossum_core::nodes::{Dummy, NodeGroup, NodeReference};
        let mut document = app_state.document.lock();
        let scenery = document.scenery_mut();
        let mut g = NodeGroup::new("G");
        let lens = g.add_node(Dummy::new("lens")).unwrap();
        let lens_ref = g.node(lens).unwrap();
        let reference = g
            .add_node(NodeReference::from_node(&lens_ref).unwrap())
            .unwrap();
        let g_id = scenery.add_node(g).unwrap();
        let h_id = scenery.add_node(NodeGroup::new("H")).unwrap();
        (g_id, h_id, lens, reference)
    }

    /// Moves `nodes` from `source` to `target`, returning the status and the body of the response.
    #[allow(clippy::future_not_send)]
    async fn request_move(
        app_state: &Data<AppState>,
        nodes: &[Uuid],
        [source, target]: [Uuid; 2],
    ) -> (StatusCode, String) {
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes),
        )
        .await;
        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: source,
                target_group_id: target,
                nodes_to_move: nodes.to_vec(),
            })
            .to_request();
        let response = app.call(req).await.unwrap();
        let status = response.status();
        let body = test::read_body(response).await;
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    /// The start of the editor's message for `'ref (lens)'` when it can no longer reach its target.
    const LENS_REFERENCE_CANNOT_REACH: &str = "'ref (lens)': a reference in";

    /// A reference moved out of the group of its target into a group beside it could no longer reach
    /// the target: the move is refused, naming the reference, and nothing changes.
    #[actix_web::test]
    async fn test_move_reference_away_from_its_target_is_rejected() {
        let app_state = Data::new(AppState::default());
        let (g_id, h_id, _, reference) = reference_beside_its_target(&app_state);
        assert_move_is_rejected(
            &app_state,
            &[reference],
            [g_id, h_id],
            LENS_REFERENCE_CANNOT_REACH,
        )
        .await;
    }

    /// Moving the target out of the group it shares with a reference strands the reference just the
    /// same: the move is refused and nothing changes.
    #[actix_web::test]
    async fn test_move_target_away_from_its_reference_is_rejected() {
        let app_state = Data::new(AppState::default());
        let (g_id, h_id, lens, _) = reference_beside_its_target(&app_state);
        assert_move_is_rejected(
            &app_state,
            &[lens],
            [g_id, h_id],
            LENS_REFERENCE_CANNOT_REACH,
        )
        .await;
    }

    /// Moving a group away from a reference that points at a node inside it strands the reference,
    /// although its target was not selected itself: the move is refused.
    #[actix_web::test]
    async fn test_move_group_away_from_a_reference_into_it_is_rejected() {
        use opossum_core::nodes::{Dummy, NodeGroup, NodeReference};
        let app_state = Data::new(AppState::default());
        let (g_id, h_id, k_id) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let mut h = NodeGroup::new("H");
            let lens = h.add_node(Dummy::new("lens")).unwrap();
            let lens_ref = h.node(lens).unwrap();
            let mut g = NodeGroup::new("G");
            let h_id = g.add_node(h).unwrap();
            g.add_node(NodeReference::from_node(&lens_ref).unwrap())
                .unwrap();
            let g_id = scenery.add_node(g).unwrap();
            let k_id = scenery.add_node(NodeGroup::new("K")).unwrap();
            (g_id, h_id, k_id)
        };

        assert_move_is_rejected(
            &app_state,
            &[h_id],
            [g_id, k_id],
            LENS_REFERENCE_CANNOT_REACH,
        )
        .await;
    }

    /// Undo brings back a state the model already had, even one with a reference that cannot reach its
    /// target: a move that repairs such a reference from an old file can be undone.
    #[actix_web::test]
    async fn test_undoing_a_repair_brings_the_broken_reference_back() {
        use opossum_core::nodes::{Dummy, NodeGroup, NodeReference};
        let app_state = Data::new(AppState::default());
        let (g_id, h_id, reference) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let mut g = NodeGroup::new("G");
            let lens = g.add_node(Dummy::new("lens")).unwrap();
            let lens_ref = g.node(lens).unwrap();
            let mut h = NodeGroup::new("H");
            let reference = h
                .add_node(NodeReference::from_node(&lens_ref).unwrap())
                .unwrap();
            let g_id = scenery.add_node(g).unwrap();
            let h_id = scenery.add_node(h).unwrap();
            (g_id, h_id, reference)
        };

        let (status, body) = request_move(&app_state, &[reference], [h_id, g_id]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let moved: MutationResult<MoveNodesResponse> = serde_json::from_str(&body).unwrap();
        let move_delta = moved.delta.expect("move_nodes must return a delta");
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(apply_document_delta),
        )
        .await;
        assert_eq!(
            app.call(apply_delta_request(move_delta, DeltaDirection::Undo))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(reference)
                .is_ok_and(|(_, parent)| parent == h_id),
            "undo must put the reference back where it was"
        );
    }

    /// A model that holds a reference which cannot reach its target already, as an old file may, can
    /// still be edited: a move that strands no further reference goes through.
    #[actix_web::test]
    async fn test_move_in_a_model_with_a_broken_reference_is_allowed() {
        use opossum_core::nodes::{Dummy, NodeReference};
        let app_state = Data::new(AppState::default());
        let (g_id, h_id, lens, _) = reference_beside_its_target(&app_state);
        let (root_id, other) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let lens_ref = scenery.node_recursive(lens).unwrap().0;
            scenery
                .with_group_node_mut(h_id, |h| {
                    h.add_node(NodeReference::from_node(&lens_ref).unwrap())
                })
                .unwrap()
                .unwrap();
            let other = scenery.add_node(Dummy::new("other")).unwrap();
            (scenery.node_attr().uuid(), other)
        };

        let (status, body) = request_move(&app_state, &[other], [root_id, g_id]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    /// Regression test: dragging the upstream neighbour of a group into that group must succeed
    /// and connect it directly to the group's internal chain, consuming the now-redundant input
    /// mapping. Previously the reconnect machinery had no guard for "the boundary edge's other
    /// endpoint is the destination group itself", which caused it to create a self-edge
    /// (`group -> group`) that the cycle check rejected *after* the node had already been
    /// partially moved — leaving the document in an inconsistent state.
    ///
    /// Setup (root):  n1 → [G: n2 → n3] → n4
    /// After move n1 into G:
    ///   root:  [G] → n4
    ///   G:     n1 → n2 → n3
    ///   G's old input mapping (to n2) is consumed and dropped.
    #[actix_web::test]
    async fn test_move_upstream_neighbour_into_group_absorbs_chain() {
        use opossum_core::{
            nodes::{Dummy, NodeGroup},
            prelude::PortType,
        };

        let app_state = Data::new(AppState::default());
        let (root_id, g_id, n1, n2, _n3, n4) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();

            // Build G = {n2 → n3} with exposed input (n2) and output (n3).
            let mut g = NodeGroup::new("G");
            let n2 = g.add_node(Dummy::default()).unwrap();
            let n3 = g.add_node(Dummy::default()).unwrap();
            g.connect_nodes(n2, "output_1", n3, "input_1", meter!(0.1))
                .unwrap();
            g.map_input_port(n2, "input_1", "ext_in_1").unwrap();
            g.map_output_port(n3, "output_1", "ext_out_1").unwrap();

            let g_id = scenery.add_node(g).unwrap();

            // n1 → G (upstream neighbour, the node to be dragged in)
            let n1 = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(n1, "output_1", g_id, "ext_in_1", meter!(0.25))
                .unwrap();

            // G → n4 (downstream neighbour, must stay untouched)
            let n4 = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(g_id, "ext_out_1", n4, "input_1", meter!(0.1))
                .unwrap();

            (root_id, g_id, n1, n2, n3, n4)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes)
                .service(apply_document_delta),
        )
        .await;

        // Move n1 (currently at the root) into G.
        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: g_id,
                nodes_to_move: vec![n1],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "dragging an upstream neighbour into the group must succeed, not return a loop error"
        );
        let response: MutationResult<MoveNodesResponse> = test::read_body_json(resp).await;
        let move_delta = response.delta.expect("move_nodes must return a delta");
        let response = response.data;

        // The response must carry the new internal edge (n1 → n2 inside G) and report
        // the dropped input mapping so the GUI can prune it.
        assert_eq!(
            response.new_connections.len(),
            1,
            "exactly one new connection must be reported (n1 → n2 inside G)"
        );
        assert_eq!(
            response.removed_port_mappings.len(),
            1,
            "the consumed input mapping on G must be reported as removed"
        );
        let (mapping_group, _mapping_node, mapping_name, mapping_type) =
            &response.removed_port_mappings[0];
        assert_eq!(*mapping_group, g_id, "removed mapping must be on G");
        assert_eq!(
            mapping_name, "ext_in_1",
            "the consumed mapping must be the original input mapping"
        );
        assert_eq!(
            *mapping_type,
            PortType::Input,
            "consumed mapping must be an input mapping"
        );

        {
            let document = app_state.document.lock();

            // n1 must now live inside G, not at the root.
            assert!(
                document
                    .scenery()
                    .node_recursive(n1)
                    .is_ok_and(|(_, parent)| parent == g_id),
                "n1 must be a member of G after the move"
            );

            // n1 → n2 must be an internal edge inside G at the original boundary distance (0.25 m).
            let g_connections = document
                .scenery()
                .with_group_node(g_id, NodeGroup::connections)
                .unwrap();
            let n1_to_n2 = g_connections
                .iter()
                .find(|c| c.src_id == n1 && c.target_id == n2);
            assert!(
                n1_to_n2.is_some(),
                "n1 → n2 must exist as an internal connection inside G"
            );

            // G's input mapping to n2 must be gone (n1 now drives n2 directly).
            let input_mapping_gone = document
                .scenery()
                .with_group_node(g_id, |g| {
                    g.graph()
                        .port_map(&PortType::Input)
                        .assigned_ports_for_node(n2)
                        .is_empty()
                })
                .unwrap();
            assert!(
                input_mapping_gone,
                "G's old input mapping to n2 must have been consumed and removed"
            );

            // G → n4 (the downstream link) must still exist at the root, untouched.
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == g_id && c.target_id == n4),
                "G → n4 must still exist at the root after the move"
            );
        }

        // Undo must restore n1 to the root and re-establish the original topology.
        let resp = app
            .call(apply_delta_request(move_delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "undo of the absorbing move must not error"
        );
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        {
            let document = app_state.document.lock();
            assert!(
                document
                    .scenery()
                    .node_recursive(n1)
                    .is_ok_and(|(_, parent)| parent == root_id),
                "n1 must be back at the root after undo"
            );
            // G's input mapping to n2 must be restored.
            let input_mapping_restored = document
                .scenery()
                .with_group_node(g_id, |g| {
                    !g.graph()
                        .port_map(&PortType::Input)
                        .assigned_ports_for_node(n2)
                        .is_empty()
                })
                .unwrap();
            assert!(
                input_mapping_restored,
                "G's input mapping to n2 must be restored after undo"
            );
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == n1 && c.target_id == g_id),
                "n1 → G must be restored after undo"
            );
        }

        // Redo must re-apply the absorbing move.
        assert_eq!(
            app.call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap()
            .status(),
            StatusCode::OK,
            "redo of the absorbing move must not error"
        );
        {
            let document = app_state.document.lock();
            assert!(
                document
                    .scenery()
                    .node_recursive(n1)
                    .is_ok_and(|(_, parent)| parent == g_id),
                "n1 must be back inside G after redo"
            );
        }
    }

    /// Symmetric regression: dragging the *downstream* neighbour of a group into that group
    /// must also succeed — absorbing it at the output end.
    ///
    /// Setup (root):  n1 → [G: n2 → n3] → n4
    /// After move n4 into G:
    ///   root:  n1 → [G]
    ///   G:     n2 → n3 → n4
    ///   G's old output mapping (to n3) is consumed and dropped.
    #[actix_web::test]
    async fn test_move_downstream_neighbour_into_group_absorbs_chain() {
        use opossum_core::{
            nodes::{Dummy, NodeGroup},
            prelude::PortType,
        };

        let app_state = Data::new(AppState::default());
        let (root_id, g_id, n1, _n2, n3, n4) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();

            let mut g = NodeGroup::new("G");
            let n2 = g.add_node(Dummy::default()).unwrap();
            let n3 = g.add_node(Dummy::default()).unwrap();
            g.connect_nodes(n2, "output_1", n3, "input_1", meter!(0.1))
                .unwrap();
            g.map_input_port(n2, "input_1", "ext_in_1").unwrap();
            g.map_output_port(n3, "output_1", "ext_out_1").unwrap();
            let g_id = scenery.add_node(g).unwrap();

            let n1 = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(n1, "output_1", g_id, "ext_in_1", meter!(0.1))
                .unwrap();

            // n4 is the downstream neighbour that will be dragged in.
            let n4 = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(g_id, "ext_out_1", n4, "input_1", meter!(0.3))
                .unwrap();

            (root_id, g_id, n1, n2, n3, n4)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: g_id,
                nodes_to_move: vec![n4],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "dragging a downstream neighbour into the group must succeed"
        );
        let response: MutationResult<MoveNodesResponse> = test::read_body_json(resp).await;
        let response = response.data;

        assert_eq!(
            response.removed_port_mappings.len(),
            1,
            "the consumed output mapping on G must be reported as removed"
        );
        let (mapping_group, _mapping_node, _mapping_name, mapping_type) =
            &response.removed_port_mappings[0];
        assert_eq!(*mapping_group, g_id, "removed mapping must be on G");
        assert_eq!(
            *mapping_type,
            PortType::Output,
            "consumed mapping must be an output mapping"
        );

        {
            let document = app_state.document.lock();

            assert!(
                document
                    .scenery()
                    .node_recursive(n4)
                    .is_ok_and(|(_, parent)| parent == g_id),
                "n4 must be inside G after the move"
            );

            let g_connections = document
                .scenery()
                .with_group_node(g_id, NodeGroup::connections)
                .unwrap();
            assert!(
                g_connections
                    .iter()
                    .any(|c| c.src_id == n3 && c.target_id == n4),
                "n3 → n4 must exist as an internal edge inside G"
            );

            // G's output mapping to n3 must be gone.
            let output_mapping_gone = document
                .scenery()
                .with_group_node(g_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .assigned_ports_for_node(n3)
                        .is_empty()
                })
                .unwrap();
            assert!(
                output_mapping_gone,
                "G's old output mapping to n3 must be consumed and removed"
            );

            // n1 → G must still exist at the root.
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == n1 && c.target_id == g_id),
                "n1 → G must still exist after the move"
            );
        }
    }

    /// Compound regression: n1 has BOTH a sibling (X) upstream of it AND is the direct upstream
    /// neighbour of G. After moving n1 into G both links must be preserved: the absorb (n1 → n2
    /// becomes internal) and the sibling-reroute (X → G via a fresh mapping) must compose without
    /// interfering with each other.
    ///
    /// Setup (root):  X → n1 → [G: n2 → n3] → n4
    /// After move n1 into G:
    ///   root:  X → [G] → n4
    ///   G:     n1 → n2 → n3  (with a fresh input mapping for n1's input, consumed by X → G)
    ///   G's old input mapping (ext_in_1 → n2) is consumed and dropped.
    #[actix_web::test]
    async fn test_move_upstream_neighbour_with_own_upstream_sibling_composes_correctly() {
        use opossum_core::{
            nodes::{Dummy, NodeGroup},
            prelude::PortType,
        };

        let app_state = Data::new(AppState::default());
        let (root_id, g_id, x, n1, n2, _n3, n4) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();

            let mut g = NodeGroup::new("G");
            let n2 = g.add_node(Dummy::default()).unwrap();
            let n3 = g.add_node(Dummy::default()).unwrap();
            g.connect_nodes(n2, "output_1", n3, "input_1", meter!(0.1))
                .unwrap();
            g.map_input_port(n2, "input_1", "ext_in_1").unwrap();
            g.map_output_port(n3, "output_1", "ext_out_1").unwrap();
            let g_id = scenery.add_node(g).unwrap();

            let x = scenery.add_node(Dummy::default()).unwrap();
            let n1 = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(x, "output_1", n1, "input_1", meter!(0.15))
                .unwrap();
            scenery
                .connect_nodes(n1, "output_1", g_id, "ext_in_1", meter!(0.25))
                .unwrap();

            let n4 = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(g_id, "ext_out_1", n4, "input_1", meter!(0.1))
                .unwrap();

            (root_id, g_id, x, n1, n2, n3, n4)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: g_id,
                nodes_to_move: vec![n1],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "moving n1 (with upstream sibling X) into G must succeed"
        );
        let response: MutationResult<MoveNodesResponse> = test::read_body_json(resp).await;
        let response = response.data;

        // Both the absorbed n1→n2 edge and the rerouted X→G edge must appear as new connections.
        assert_eq!(
            response.new_connections.len(),
            2,
            "two new connections expected: n1→n2 (absorb) and X→G (sibling reroute)"
        );

        {
            let document = app_state.document.lock();

            assert!(
                document
                    .scenery()
                    .node_recursive(n1)
                    .is_ok_and(|(_, parent)| parent == g_id),
                "n1 must be inside G"
            );

            // n1 → n2 internal edge.
            let g_connections = document
                .scenery()
                .with_group_node(g_id, NodeGroup::connections)
                .unwrap();
            assert!(
                g_connections
                    .iter()
                    .any(|c| c.src_id == n1 && c.target_id == n2),
                "n1 → n2 must exist as an internal edge inside G"
            );

            // G's old ext_in_1 mapping to n2 must be gone (n1 now drives n2 directly).
            let n2_old_mapping_gone = document
                .scenery()
                .with_group_node(g_id, |g| {
                    g.graph()
                        .port_map(&PortType::Input)
                        .assigned_ports_for_node(n2)
                        .is_empty()
                })
                .unwrap();
            assert!(
                n2_old_mapping_gone,
                "G's input mapping to n2 must be consumed and gone"
            );

            // A fresh input mapping for n1 must exist on G (for the X → G edge).
            let n1_mapped = document
                .scenery()
                .with_group_node(g_id, |g| {
                    !g.graph()
                        .port_map(&PortType::Input)
                        .assigned_ports_for_node(n1)
                        .is_empty()
                })
                .unwrap();
            assert!(
                n1_mapped,
                "G must expose a fresh input mapping for n1 so X can connect to it"
            );

            // X → G must exist at the root (the sibling link is preserved).
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == x && c.target_id == g_id),
                "X → G must exist at the root after the move"
            );

            // G → n4 must still exist at the root.
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == g_id && c.target_id == n4),
                "G → n4 must still exist at the root"
            );
        }
    }

    /// Moving a node into a group maps a new port on the group for the connection that now crosses the
    /// group's boundary, and a reference to the group takes over that port.
    #[actix_web::test]
    async fn test_move_node_into_group_updates_the_ports_of_a_reference_to_it() {
        use crate::test_helpers::{add_group_with_reference, port_names};
        use opossum_core::{core_optics::PortType, nodes::Dummy};

        let app_state = Data::new(AppState::default());
        let (root_id, g, r, d) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let [g, _, _, r] = add_group_with_reference(&mut document);
            let scenery = document.scenery_mut();
            let c = scenery.add_node(Dummy::default()).unwrap();
            let d = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(c, "output_1", d, "input_1", meter!(0.1))
                .unwrap();
            drop(document);
            (root_id, g, r, d)
        };
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: g,
                nodes_to_move: vec![d],
            })
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK);

        let document = app_state.document.lock();
        let group_inputs = port_names(&document, g, PortType::Input);
        let reference_inputs = port_names(&document, r, PortType::Input);
        drop(document);
        assert_eq!(group_inputs.len(), 1, "the move maps one input on G");
        assert_eq!(reference_inputs, group_inputs);
    }

    /// Asserts that moving `nodes` from `source` to `target` is rejected with a message containing
    /// `expected`, and that this leaves the document and the undo history as they were.
    #[allow(clippy::future_not_send)]
    async fn assert_move_is_rejected(
        app_state: &Data<AppState>,
        nodes: &[Uuid],
        [source, target]: [Uuid; 2],
        expected: &str,
    ) {
        let state = || {
            let document = app_state.document.lock();
            let parents: Vec<Uuid> = nodes
                .iter()
                .map(|node| document.scenery().node_recursive(*node).unwrap().1)
                .collect();
            let connections = format!("{:?}", document.scenery().connections());
            drop(document);
            (parents, connections)
        };
        let before = state();
        let (status, message) = request_move(app_state, nodes, [source, target]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{message}");
        assert!(message.contains(expected), "{message}");
        assert_eq!(state(), before);
    }

    /// Dragging a node into the group it is connected to takes the connection inside and the port away
    /// from the group, so it is rejected while a reference is connected at that port.
    #[actix_web::test]
    async fn test_move_into_group_is_rejected_if_it_cuts_off_a_reference() {
        use crate::test_helpers::{add_group_with_reference, connect_to_new_dummy, port_names};
        use opossum_core::core_optics::PortType;

        let app_state = Data::new(AppState::default());
        let mut document = app_state.document.lock();
        let root_id = document.scenery().node_attr().uuid();
        let [g, _, _, r] = add_group_with_reference(&mut document);
        let dragged = connect_to_new_dummy(&mut document, g, "out_2");
        connect_to_new_dummy(&mut document, r, "out_2");
        drop(document);

        assert_move_is_rejected(&app_state, &[dragged], [root_id, g], "'ref (G)' (out_2)").await;
        let document = app_state.document.lock();
        let ports = [g, r].map(|id| port_names(&document, id, PortType::Output));
        drop(document);
        assert_eq!(ports, [["out_1", "out_2"]; 2]);
    }

    /// Moving a mapped node out of its group takes the port away from the group, so it is rejected while
    /// a reference is connected at that port.
    #[actix_web::test]
    async fn test_move_out_of_group_is_rejected_if_it_cuts_off_a_reference() {
        use crate::test_helpers::{add_group_with_reference, connect_to_new_dummy, port_names};
        use opossum_core::core_optics::PortType;

        let app_state = Data::new(AppState::default());
        let mut document = app_state.document.lock();
        let root_id = document.scenery().node_attr().uuid();
        let [g, _, b, r] = add_group_with_reference(&mut document);
        connect_to_new_dummy(&mut document, r, "out_2");
        drop(document);

        assert_move_is_rejected(&app_state, &[b], [g, root_id], "'ref (G)' (out_2)").await;
        let document = app_state.document.lock();
        let ports = [g, r].map(|id| port_names(&document, id, PortType::Output));
        drop(document);
        assert_eq!(ports, [["out_1", "out_2"]; 2]);
    }

    /// A port of a reference that is only mapped outward is in use as well.
    #[actix_web::test]
    async fn test_move_into_group_is_rejected_if_it_cuts_off_a_mapping_of_a_reference() {
        use crate::test_helpers::{
            add_group_holding_reference_to, add_group_with_reference, connect_to_new_dummy,
        };

        let app_state = Data::new(AppState::default());
        let mut document = app_state.document.lock();
        let root_id = document.scenery().node_attr().uuid();
        let [g, ..] = add_group_with_reference(&mut document);
        let dragged = connect_to_new_dummy(&mut document, g, "out_2");
        let holder = add_group_holding_reference_to(&mut document, g);
        document
            .scenery_mut()
            .with_group_node_mut(holder, |h| {
                let held_ref = h.nodes()[0].uuid();
                h.map_output_port(held_ref, "out_2", "h_out").unwrap();
            })
            .unwrap();
        drop(document);

        assert_move_is_rejected(&app_state, &[dragged], [root_id, g], "'ref (G)' (out_2)").await;
    }

    /// Builds `G { B -> C } -> D -> E` and `R -> F` at the scenery root of `document`, where `G` maps
    /// `C.output_1` as `out` and `R` is a reference to `G`, left out with its connection if not
    /// `with_reference`.
    ///
    /// # Returns
    ///
    /// The uuids of `G`, `C` and `D`, and of `R` if there is one.
    fn add_chain(
        document: &mut OpmDocument,
        out: &str,
        with_reference: bool,
    ) -> ([Uuid; 3], Option<Uuid>) {
        use crate::test_helpers::connect_to_new_dummy;
        use opossum_core::nodes::{Dummy, NodeReference};

        let scenery = document.scenery_mut();
        let mut group = NodeGroup::new("G");
        let b_id = group.add_node(Dummy::new("B")).unwrap();
        let c_id = group.add_node(Dummy::new("C")).unwrap();
        group
            .connect_nodes(b_id, "output_1", c_id, "input_1", meter!(0.1))
            .unwrap();
        group.map_output_port(c_id, "output_1", out).unwrap();
        let group_id = scenery.add_node(group).unwrap();
        let d_id = scenery.add_node(Dummy::new("D")).unwrap();
        scenery
            .connect_nodes(group_id, out, d_id, "input_1", meter!(0.2))
            .unwrap();
        connect_to_new_dummy(document, d_id, "output_1");
        let reference = with_reference.then(|| {
            let scenery = document.scenery_mut();
            let reference = NodeReference::from_node(&scenery.node(group_id).unwrap()).unwrap();
            let ref_id = scenery.add_node(reference).unwrap();
            connect_to_new_dummy(document, ref_id, out);
            ref_id
        });
        ([group_id, c_id, d_id], reference)
    }

    /// Dragging the node behind a group into it hands the group's output on to that node: the port keeps
    /// its name, whatever it is, and with it the connections of a reference, which follows the group.
    /// Undo and redo hand it back and on again.
    #[actix_web::test]
    async fn test_move_into_group_hands_its_port_on_under_the_same_name() {
        use crate::test_helpers::port_names;
        use opossum_core::core_optics::PortType;

        for (out, with_reference) in [("output_1", true), ("out", true), ("out", false)] {
            let app_state = Data::new(AppState::default());
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let ([g, c, d], reference) = add_chain(&mut document, out, with_reference);
            drop(document);
            // The node behind the port, the name of the port at G and R, and the connections at the root
            let assert_state = |exposed: Uuid, nr_of_connections: usize| {
                let document = app_state.document.lock();
                let mapped = document
                    .scenery()
                    .with_group_node(g, |g| {
                        g.graph().port_map(&PortType::Output).get(out).cloned()
                    })
                    .unwrap();
                let mut ports = vec![port_names(&document, g, PortType::Output)];
                ports.extend(reference.map(|r| port_names(&document, r, PortType::Output)));
                let connections = document.scenery().connections();
                drop(document);
                assert_eq!(mapped, Some((exposed, "output_1".to_string())), "{out}");
                assert!(ports.iter().all(|names| names == &[out]), "{ports:?}");
                assert_eq!(connections.len(), nr_of_connections, "{out}");
                assert!(
                    connections
                        .iter()
                        .any(|c| c.src_id == g && c.src_port == out)
                );
            };
            let nr_of_links_at_reference = usize::from(with_reference);
            let app = test::init_service(
                App::new()
                    .app_data(app_state.clone())
                    .service(post_move_nodes)
                    .service(apply_document_delta),
            )
            .await;

            let req = test::TestRequest::post()
                .uri("/move_nodes")
                .set_json(&MoveNodesRequest {
                    source_group_id: root_id,
                    target_group_id: g,
                    nodes_to_move: vec![d],
                })
                .to_request();
            let response = app.call(req).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{out}");
            let response: MutationResult<MoveNodesResponse> = test::read_body_json(response).await;
            let mut delta = response.delta.expect("move_nodes must return a delta");
            let response = response.data;
            assert_state(d, 1 + nr_of_links_at_reference);
            assert!(
                response
                    .new_connections
                    .iter()
                    .any(|(group_id, c)| *group_id == root_id
                        && c.src_uuid() == g
                        && c.src_port() == out),
                "{:?}",
                response.new_connections
            );
            assert_eq!(response.removed_port_mappings, vec![], "{out}");
            assert_eq!(
                response.note,
                with_reference.then(|| "'ref (G)' follows 'G' and now also passes 'D'".to_string())
            );

            for (direction, exposed, nr) in
                [(DeltaDirection::Undo, c, 2), (DeltaDirection::Redo, d, 1)]
            {
                let resp = app
                    .call(apply_delta_request(delta, direction))
                    .await
                    .unwrap();
                assert_eq!(resp.status(), StatusCode::OK, "{out} {direction:?}");
                let body: ApplyDeltaResponse = test::read_body_json(resp).await;
                delta = body.updated_delta;
                assert_state(exposed, nr + nr_of_links_at_reference);
            }
        }
    }

    /// An input is handed on just like an output, and a port that the outer group maps further outward
    /// just like a connected one: `P { A -> B -> G { C } -> D }`, where `P` maps `D.output_1` as `p_out`.
    #[actix_web::test]
    async fn test_move_into_group_hands_on_an_input_and_an_outward_mapped_output() {
        use opossum_core::{core_optics::PortType, nodes::Dummy};

        let app_state = Data::new(AppState::default());
        let mut document = app_state.document.lock();
        let mut inner = NodeGroup::new("G");
        let c = inner.add_node(Dummy::new("C")).unwrap();
        inner.map_input_port(c, "input_1", "in").unwrap();
        inner.map_output_port(c, "output_1", "out").unwrap();
        let mut outer = NodeGroup::new("P");
        let [a, b, d] = ["A", "B", "D"].map(|name| outer.add_node(Dummy::new(name)).unwrap());
        let g = outer.add_node(inner).unwrap();
        for (src, src_port, target, target_port) in [
            (a, "output_1", b, "input_1"),
            (b, "output_1", g, "in"),
            (g, "out", d, "input_1"),
        ] {
            outer
                .connect_nodes(src, src_port, target, target_port, meter!(0.1))
                .unwrap();
        }
        outer.map_output_port(d, "output_1", "p_out").unwrap();
        let p = document.scenery_mut().add_node(outer).unwrap();
        drop(document);
        // The nodes behind G.in and G.out, the node behind P.p_out, and whether A feeds G.in
        let state = || {
            let document = app_state.document.lock();
            let scenery = document.scenery();
            let exposed = |group: Uuid, port_type: PortType, name: &str| {
                scenery
                    .with_group_node(group, |g| {
                        g.graph().port_map(&port_type).get(name).map(|(id, _)| *id)
                    })
                    .unwrap()
            };
            let connections = scenery.with_group_node(p, NodeGroup::connections).unwrap();
            let state = (
                exposed(g, PortType::Input, "in"),
                exposed(g, PortType::Output, "out"),
                exposed(p, PortType::Output, "p_out"),
                connections
                    .iter()
                    .any(|c| c.src_id == a && c.target_id == g && c.target_port == "in"),
            );
            drop(document);
            state
        };
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes)
                .service(apply_document_delta),
        )
        .await;

        let mut states = vec![state()];
        let mut undo_stack = Vec::new();
        for node in [b, d] {
            let req = test::TestRequest::post()
                .uri("/move_nodes")
                .set_json(&MoveNodesRequest {
                    source_group_id: p,
                    target_group_id: g,
                    nodes_to_move: vec![node],
                })
                .to_request();
            let resp = app.call(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            let moved: MutationResult<MoveNodesResponse> = test::read_body_json(resp).await;
            undo_stack.push(moved.delta.expect("move_nodes must return a delta"));
            states.push(state());
        }
        assert_eq!(
            states,
            vec![
                (Some(c), Some(c), Some(d), false),
                (Some(b), Some(c), Some(d), true),
                (Some(b), Some(d), Some(g), true),
            ]
        );
        let mut redo_stack = Vec::new();
        for expected in [1, 0] {
            let delta = undo_stack.pop().unwrap();
            let resp = app
                .call(apply_delta_request(delta, DeltaDirection::Undo))
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "undo to state {expected}");
            let body: ApplyDeltaResponse = test::read_body_json(resp).await;
            redo_stack.push(body.updated_delta);
            assert_eq!(state(), states[expected], "undo to state {expected}");
        }
        for expected in [1, 2] {
            let delta = redo_stack.pop().unwrap();
            let resp = app
                .call(apply_delta_request(delta, DeltaDirection::Redo))
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "redo to state {expected}");
            assert_eq!(state(), states[expected], "redo to state {expected}");
        }
    }

    /// Without a single successor, a lost port is not handed on, so the move is rejected while a
    /// reference uses the port.
    #[actix_web::test]
    async fn test_move_into_group_is_rejected_if_a_port_has_no_single_successor() {
        use crate::test_helpers::{add_group_with_reference, connect_to_new_dummy};

        let app_state = Data::new(AppState::default());
        let mut document = app_state.document.lock();
        let root_id = document.scenery().node_attr().uuid();
        let [g, _, _, r] = add_group_with_reference(&mut document);
        let dragged = ["out_1", "out_2"].map(|port| {
            let node = connect_to_new_dummy(&mut document, g, port);
            connect_to_new_dummy(&mut document, node, "output_1");
            node
        });
        connect_to_new_dummy(&mut document, r, "out_2");
        drop(document);

        assert_move_is_rejected(&app_state, &dragged, [root_id, g], "'ref (G)' (out_2)").await;
    }

    /// The same move goes through once nothing hangs on the port of the reference.
    #[actix_web::test]
    async fn test_move_into_group_takes_a_port_from_an_unconnected_reference() {
        use crate::test_helpers::{add_group_with_reference, connect_to_new_dummy, port_names};
        use opossum_core::core_optics::PortType;

        let app_state = Data::new(AppState::default());
        let mut document = app_state.document.lock();
        let root_id = document.scenery().node_attr().uuid();
        let [g, _, _, r] = add_group_with_reference(&mut document);
        let dragged = connect_to_new_dummy(&mut document, g, "out_2");
        drop(document);
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_move_nodes),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/move_nodes")
            .set_json(&MoveNodesRequest {
                source_group_id: root_id,
                target_group_id: g,
                nodes_to_move: vec![dragged],
            })
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK);
        let document = app_state.document.lock();
        let ports = [g, r].map(|id| port_names(&document, id, PortType::Output));
        drop(document);
        assert_eq!(ports, [["out_1"]; 2]);
    }
}
