use actix_web::{
    post,
    web::{self, Json},
};
use opossum_core::{
    error::{OpmResult, OpossumError},
    nodes::NodeGroup,
    opm_document::delta::{DocumentDelta, GroupConversion, ReroutedMapping},
    prelude::PortType,
    types::api_types::{
        ConnectInfo, ConvertToGroupRequest, ConvertToGroupResponse, ErrorResponse, MutationResult,
    },
};
use uuid::Uuid;

use crate::{
    app_state::AppState,
    document::with_references_kept_resolvable,
    error::BackEndErrorResponse,
    helper_functions::{
        collect_group_connections, collect_node_refs_and_pos, create_new_group_node_info,
        encode_delta, relocate_nodes_in_document, split_sort_connections,
    },
};

/// Reconstructs the pre-existing external mappings that [`post_convert_nodes_to_group`] rerouted through
/// the freshly created `new_group_id`, reading them straight back out of the resulting document state so
/// the `ExtractGroup` undo command can restore them - no intermediate `pending` value required.
///
/// Because `new_group_id` is created **empty** and nothing else touches it during the conversion, every
/// entry in `group_id`'s own port map that points at `new_group_id` is - by construction - exactly one of
/// these reroutes: `group_id.external_name -> (new_group_id, group_internal_name)` on the parent, with
/// `new_group_id.group_internal_name -> (member_id, member_port)` on the group's own side. Boundary-sibling
/// edges never produce such an entry (they become a live connection in `group_id`, not a port-map entry
/// pointing into `new_group_id`), so this enumeration captures the reroutes and only the reroutes.
///
/// # Errors
///
/// Returns an error if `group_id`/`new_group_id` don't resolve, or a `group_id`-side entry points at a
/// `new_group_id` external name with no matching internal mapping (impossible by the invariant above).
fn reconstruct_rerouted_mappings(
    scenery: &NodeGroup,
    group_id: Uuid,
    new_group_id: Uuid,
) -> OpmResult<Vec<ReroutedMapping>> {
    let mut rerouted_mappings = Vec::new();
    for port_type in [PortType::Input, PortType::Output] {
        let exposed = scenery.with_group_node(group_id, |g| {
            g.graph()
                .port_map(&port_type)
                .assigned_ports_for_node(new_group_id)
        })?;
        for (external_name, group_internal_name) in exposed {
            let (member_id, member_port) = scenery
                .with_group_node(new_group_id, |g| {
                    g.graph()
                        .port_map(&port_type)
                        .get(&group_internal_name)
                        .cloned()
                })?
                .ok_or_else(|| {
                    OpossumError::Other(
                        "rerouted mapping's group-internal name has no matching member port".into(),
                    )
                })?;
            rerouted_mappings.push(ReroutedMapping {
                external_name,
                port_type,
                member_id,
                member_port,
                group_internal_name,
            });
        }
    }
    Ok(rerouted_mappings)
}

/// Convert the given nodes into a new subgroup within an existing group.
///
/// The request body must contain the ID of the source group (`group_id`) and a
/// list of node UUIDs (`nodes_to_convert`) that will be removed from the source
/// group and wrapped into a newly created group node.
///
/// Conceptually this is "create a brand-new empty child group inside `group_id`, then move the
/// selected nodes into it" - so it's implemented as exactly that, delegating the move to the shared
/// `relocate_nodes_in_document` (the same core `post_move_nodes` uses). That reuse is also what fixes
/// a node's pre-existing external port mapping on `group_id` (no live edge at this level - whatever
/// ultimately consumes it, a live edge or nothing, may be found arbitrarily far further out, e.g. when
/// this endpoint is called again on a group produced by an earlier call to it - see
/// `find_pre_existing_mapping_consumer`) being silently lost: the old two-step build-then-insert
/// approach never inspected `group_id`'s own port map at all, so a mapped node's export vanished the
/// moment it was deleted from `group_id`, with nothing to recreate it on the new group. The "collapse"
/// case the relocation also handles (the connection's other endpoint already lives in the destination)
/// is structurally unreachable here - the new group is always empty at creation - so every pre-existing
/// mapping on `group_id` is unconditionally a "reroute," recovered afterward from the resulting state by
/// `reconstruct_rerouted_mappings` for undo.
#[utoipa::path(
    tag = "operations",
    request_body(
        content = ConvertToGroupRequest,
        description = "Information about the parent group and the nodes to convert",
        content_type = "application/json"
    ),
    responses(
        (status = OK, description = "Nodes successfully converted to group; body reports the new group plus any connections rerouted as a side effect and which groups' port maps changed", body = MutationResult<ConvertToGroupResponse>),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found", content_type="application/json")
    )
)]
#[post("/convert_to_group")]
pub async fn post_convert_nodes_to_group(
    data: web::Data<AppState>,
    request: web::Json<ConvertToGroupRequest>,
) -> Result<Json<MutationResult<ConvertToGroupResponse>>, BackEndErrorResponse> {
    // Unpack data from the request body
    let req = request.into_inner();
    let group_id = req.group_id;
    let nodes_to_convert = req.nodes_to_convert;
    let original_node_ids = nodes_to_convert.clone();

    // Only the new group's top-left position is needed here; the relocation below collects the node
    // refs it moves itself.
    let (_, pos) = collect_node_refs_and_pos(&data, &nodes_to_convert);

    // Undoing this conversion means extracting the new group's members back into `group_id` - see
    // `Command::ExtractGroup`'s docs for why capturing the group's own `OpticRef` is enough (its
    // internal members/connections are untouched, whether or not it's currently attached), and why it
    // separately needs `restore_connections` (every connection that touched a converted node before
    // grouping, in original member-uuid terms) rather than `external_connections` (which only makes
    // sense once the group itself exists again). Captured from the pre-move state, before the
    // relocation below rewires anything.
    let all_connections = collect_group_connections(&data, group_id)?;
    let split = split_sort_connections(&data, &all_connections, &nodes_to_convert);
    let restore_connections: Vec<ConnectInfo> = split
        .inside
        .into_iter()
        .chain(split.input)
        .chain(split.output)
        .collect();

    let mut document = data.document.lock();

    let (new_group_id, outcome) = with_references_kept_resolvable(&mut document, |document| {
        // Create the destination empty and attached first, before the move touches `group_id`'s port
        // map - this is what lets the relocation see (and preserve, by rerouting) a pre-existing mapping
        // on `group_id`, which requires a real destination to reroute into.
        let new_group_id = document
            .scenery_mut()
            .with_group_node_mut(group_id, |g| g.add_node(NodeGroup::new("new group")))??;

        // Convert-to-group *is* a move: relocate the selected nodes out of `group_id` into the freshly
        // created child, reusing the exact same machinery as `post_move_nodes` (boundary edges
        // rerouted, pre-existing external mappings preserved, references followed).
        let outcome =
            relocate_nodes_in_document(document, group_id, new_group_id, &original_node_ids)?;
        Ok((new_group_id, outcome))
    })?;

    // The undo command needs each pre-existing mapping the move rerouted through the new group. Since the
    // new group was just created empty, they're exactly `group_id`'s port-map entries now pointing at it -
    // read them back out of the resulting state instead of threading them out of the move itself.
    let rerouted_mappings =
        reconstruct_rerouted_mappings(document.scenery(), group_id, new_group_id)?;

    let mut port_map_groups_changed = outcome.preserved.port_map_groups_changed;
    port_map_groups_changed.push(new_group_id);
    port_map_groups_changed.sort();
    port_map_groups_changed.dedup();

    let group_ref = document.scenery().node_recursive(new_group_id)?.0;
    let doc_delta = DocumentDelta::InsertGroup(Box::new(GroupConversion {
        parent_group_id: group_id,
        group: group_ref,
        member_ids: original_node_ids,
        external_connections: outcome
            .preserved
            .new_connections
            .iter()
            .map(|(_, c)| c.clone())
            .collect(),
        restore_connections,
        rerouted_mappings,
        // Refresh every group a reroute touched (not just the parent) on undo/redo of this conversion.
        affected_groups: port_map_groups_changed.clone(),
    }));
    let encoded = encode_delta(&doc_delta)?;

    drop(document);

    // Create the nodeinfo struct for the GUI
    let new_group_node_info = create_new_group_node_info(&data, new_group_id, pos)?;

    Ok(Json(MutationResult {
        data: ConvertToGroupResponse {
            new_group: new_group_node_info,
            new_connections: outcome.preserved.new_connections,
            removed_connections: outcome.removed_connections,
            port_map_groups_changed,
            removed_port_mappings: outcome.preserved.removed_port_mappings,
        },
        delta: Some(encoded),
    }))
}

#[cfg(test)]
mod test {
    use actix_web::{App, dev::Service, http::StatusCode, test, web::Data};
    use nalgebra::Point2;
    use opossum_core::{core_optics::node_attr::HasNodeAttr, meter};

    use super::*;
    use crate::{
        app_state::AppState, document::apply_document_delta, test_helpers::apply_delta_request,
    };
    use opossum_core::{
        opm_document::delta::DeltaDirection,
        types::api_types::{ApplyDeltaResponse, MutationResult},
    };

    /// Regression test for the bug where converting nodes to a group *deleted* an external reference node
    /// pointing at one of them. Grouping is a relocation - the grouped node keeps its uuid and the
    /// reference's `Weak` stays valid - but the removal step used the cascading `delete_node`, which swept
    /// the referrer away (and nothing captured it for undo, so undo couldn't restore it either). Builds
    /// `root { A, B, ref -> A }`, converts `{A, B}` into a new group, and asserts the reference survives
    /// *and still resolves to A* (its mirrored ports are non-empty) across the convert, its undo, and its
    /// redo.
    #[actix_web::test]
    async fn test_convert_nodes_to_group_keeps_external_reference_alive() {
        use opossum_core::nodes::{Dummy, NodeReference};

        let app_state = Data::new(AppState::default());
        let (root_id, node_a, node_b, ref_r) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();
            let node_a = scenery.add_node(Dummy::default()).unwrap();
            let node_b = scenery.add_node(Dummy::default()).unwrap();
            let node_a_ref = scenery.node_recursive(node_a).unwrap().0;
            let ref_r = scenery
                .add_node(NodeReference::from_node(&node_a_ref).unwrap())
                .unwrap();
            (root_id, node_a, node_b, ref_r)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_convert_nodes_to_group)
                .service(apply_document_delta),
        )
        .await;

        // The reference must still exist at the root and still resolve to A - a live `NodeReference` mirrors
        // its target's ports, so a Dummy target gives it a non-empty output port set; a dropped reference
        // would be gone entirely.
        let assert_reference_resolves = |app_state: &Data<AppState>| {
            let document = app_state.document.lock();
            let (ref_node, parent) = document
                .scenery()
                .node_recursive(ref_r)
                .expect("the reference node must still exist");
            assert_eq!(parent, root_id, "the reference must stay at the root");
            let ports = ref_node.ports();
            assert!(
                !ports.names(&PortType::Output).is_empty(),
                "the reference must still resolve to A (non-empty mirrored ports)"
            );
        };

        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: root_id,
                nodes_to_convert: vec![node_a, node_b],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: serde_json::Value = test::read_body_json(resp).await;
        let delta: opossum_core::types::api_types::EncodedDocumentDelta =
            serde_json::from_value(body["delta"].clone()).unwrap();
        assert_reference_resolves(&app_state);

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "undo must not error");
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        assert_reference_resolves(&app_state);

        let resp = app
            .call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "redo must not error");
        assert_reference_resolves(&app_state);
    }

    /// Regression test for the bug where converting nodes that already have an external port
    /// mapping into a new group silently lost that mapping - a genuine backend data bug, not just
    /// a display gap: `post_convert_nodes_to_group` never inspected the source group's own port
    /// map for the nodes being converted, and its node-deletion step unconditionally stripped any
    /// such mapping with nothing recreating it. Fixed by restructuring the endpoint to reuse
    /// `disconnect_moved_node_connections`/`reconnect_moved_node_connections` - the same reroute
    /// logic already proven correct for drag-and-drop moves (see
    /// `test_move_node_preserves_connections_via_auto_mapping`, which this mirrors). Builds
    /// `root { P { A, B } }` where `A`'s output is mapped to `P`'s external port `ext_out_1`,
    /// connected to a sibling `S` at root level (`P -> S`), converts `{A, B}` into a new group `Q`
    /// nested inside `P`, and asserts: both `Q` and `P` are reported as needing a port-handle
    /// refresh; `P`'s `ext_out_1` mapping now resolves through `Q` instead of directly to `A`; the
    /// root-level `P -> S` edge is completely untouched; a single undo restores `P`'s direct
    /// mapping to `A`; a following redo re-establishes the routed-through-`Q` state.
    #[actix_web::test]
    async fn test_convert_nodes_to_group_preserves_pre_existing_port_mapping() {
        use opossum_core::nodes::{Dummy, NodeGroup};

        let app_state = Data::new(AppState::default());
        let (p_id, node_a, node_b, sibling_s) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();

            let mut p = NodeGroup::new("P");
            let node_a = p.add_node(Dummy::default()).unwrap();
            let node_b = p.add_node(Dummy::default()).unwrap();
            p.with_node_attr_mut(node_a, |attr| {
                attr.set_gui_position(Some(Point2::new(0.0, 0.0)));
            })
            .unwrap();
            p.with_node_attr_mut(node_b, |attr| {
                attr.set_gui_position(Some(Point2::new(50.0, 0.0)));
            })
            .unwrap();
            p.map_output_port(node_a, "output_1", "ext_out_1").unwrap();
            let p_id = scenery.add_node(p).unwrap();

            let sibling_s = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(p_id, "ext_out_1", sibling_s, "input_1", meter!(0.1))
                .unwrap();

            (p_id, node_a, node_b, sibling_s)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_convert_nodes_to_group)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: p_id,
                nodes_to_convert: vec![node_a, node_b],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<ConvertToGroupResponse> = test::read_body_json(resp).await;
        let delta = response
            .delta
            .expect("convert_to_group must return a delta");
        let response = response.data;
        let new_group_id = response.new_group.uuid();

        assert!(
            response.port_map_groups_changed.contains(&new_group_id)
                && response.port_map_groups_changed.contains(&p_id),
            "both the new group and P must be reported as needing a port-handle refresh"
        );

        let assert_routed_through_new_group = |app_state: &Data<AppState>| {
            let document = app_state.document.lock();
            let mapping = document
                .scenery()
                .with_group_node(p_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .get("ext_out_1")
                        .cloned()
                })
                .unwrap()
                .expect("P's ext_out_1 mapping must still exist");
            assert_eq!(
                mapping.0, new_group_id,
                "P's ext_out_1 mapping must resolve through the new group, not directly to A"
            );
            let inner_name = document
                .scenery()
                .with_group_node(new_group_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .external_port_of_mapped_port(node_a, "output_1")
                })
                .unwrap();
            assert!(
                inner_name.is_some(),
                "the new group must expose A's output under some external name"
            );
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == p_id && c.target_id == sibling_s),
                "the root-level P -> S connection must be completely untouched"
            );
        };
        assert_routed_through_new_group(&app_state);

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "undo must not error");
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        {
            let document = app_state.document.lock();
            assert!(
                document.scenery().node_recursive(new_group_id).is_err(),
                "the new group must be gone after undo"
            );
            let mapping = document
                .scenery()
                .with_group_node(p_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .get("ext_out_1")
                        .cloned()
                })
                .unwrap();
            assert_eq!(
                mapping,
                Some((node_a, "output_1".to_string())),
                "undo must restore P's mapping directly to A"
            );
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == p_id && c.target_id == sibling_s),
                "the root-level P -> S connection must still be untouched after undo"
            );
        }

        let resp = app
            .call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "redo must not error");
        assert_routed_through_new_group(&app_state);
    }

    /// Regression test for the bug where converting a group's own mapped members into a new subgroup
    /// silently dropped the mapping instead of rerouting it, specifically when nothing is currently
    /// plugged into the group's exposed port. Root cause:
    /// `disconnect_moved_node_connections`'s handling of `find_pre_existing_mapping_consumer`'s
    /// `Orphaned` result unconditionally treated "nothing outward currently consumes this export" as
    /// "safe to drop" - correct for a real cross-group move (the member leaves for good, nothing is
    /// left for the old mapping to point at), but wrong for convert-to-group, where the source group
    /// never disappears - the member just relocates one level deeper inside it, so the source group's
    /// own export stays just as meaningful regardless of whether anything happens to be connected to
    /// it right now (this is exactly the state a freshly pasted/cut group is in, before being rewired
    /// to a neighbor). Same `root { P { A, B } }` setup as
    /// `test_convert_nodes_to_group_preserves_pre_existing_port_mapping`, but deliberately *without*
    /// the live `P -> S` connection that test wires up - so `P`'s `ext_out_1` mapping has no live
    /// consumer anywhere outward at all. Asserts the mapping still survives, rerouted through the new
    /// group, exactly as it does in the live-connected case.
    #[actix_web::test]
    async fn test_convert_nodes_to_group_preserves_unconnected_pre_existing_port_mapping() {
        use opossum_core::nodes::{Dummy, NodeGroup};

        let app_state = Data::new(AppState::default());
        let (p_id, node_a, node_b) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();

            let mut p = NodeGroup::new("P");
            let node_a = p.add_node(Dummy::default()).unwrap();
            let node_b = p.add_node(Dummy::default()).unwrap();
            p.with_node_attr_mut(node_a, |attr| {
                attr.set_gui_position(Some(Point2::new(0.0, 0.0)));
            })
            .unwrap();
            p.with_node_attr_mut(node_b, |attr| {
                attr.set_gui_position(Some(Point2::new(50.0, 0.0)));
            })
            .unwrap();
            p.map_output_port(node_a, "output_1", "ext_out_1").unwrap();
            let p_id = scenery.add_node(p).unwrap();

            (p_id, node_a, node_b)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_convert_nodes_to_group),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: p_id,
                nodes_to_convert: vec![node_a, node_b],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<ConvertToGroupResponse> = test::read_body_json(resp).await;
        let response = response.data;
        let new_group_id = response.new_group.uuid();

        let document = app_state.document.lock();
        let mapping = document
            .scenery()
            .with_group_node(p_id, |g| {
                g.graph()
                    .port_map(&PortType::Output)
                    .get("ext_out_1")
                    .cloned()
            })
            .unwrap()
            .expect(
                "P's ext_out_1 mapping must still exist even though nothing was plugged into it",
            );
        assert_eq!(
            mapping.0, new_group_id,
            "P's ext_out_1 mapping must resolve through the new group, not directly to A"
        );
        let inner_name = document
            .scenery()
            .with_group_node(new_group_id, |g| {
                g.graph()
                    .port_map(&PortType::Output)
                    .external_port_of_mapped_port(node_a, "output_1")
            })
            .unwrap();
        assert!(
            inner_name.is_some(),
            "the new group must expose A's output under some external name"
        );
    }

    /// Regression test for the bug where a *second*, deeper convert-to-group call lost a
    /// pre-existing mapping instead of rerouting it, because `disconnect_moved_node_connections`'s
    /// discovery of "what consumes this export" only ever checked exactly one hop up - correct for
    /// a first conversion (whose only possible consumer is a live edge or nothing, one hop out), but
    /// wrong once a prior conversion has already chained the mapping through an intermediate group.
    /// Builds `root { P { A, B } }` exactly as in
    /// `test_convert_nodes_to_group_preserves_pre_existing_port_mapping`, converts `{A, B}` into `Q`
    /// (so `P`'s `ext_out_1` now resolves through `Q`, not directly to `A` - the already-tested
    /// single-hop case), then goes one level deeper and converts `{A}` alone into a brand-new group
    /// `R` nested inside `Q`. Asserts: `R` exposes `A`'s output; `Q`'s own mapping now resolves
    /// through `R` instead of directly to `A`; `P`'s mapping and the root-level `P -> S` connection
    /// are byte-for-byte unchanged; `port_map_groups_changed` contains `Q` and `R` but explicitly not
    /// `P` (the concrete, checkable expression of "`P` is untouched"); undo restores `Q`'s direct
    /// mapping to `A` and removes `R` without disturbing `P` or the root connection; redo
    /// re-establishes the routed-through-`R` state.
    #[actix_web::test]
    async fn test_convert_nodes_to_group_reroutes_mapping_chained_through_two_levels() {
        use opossum_core::nodes::{Dummy, NodeGroup};

        let app_state = Data::new(AppState::default());
        let (p_id, node_a, node_b, sibling_s) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();

            let mut p = NodeGroup::new("P");
            let node_a = p.add_node(Dummy::default()).unwrap();
            let node_b = p.add_node(Dummy::default()).unwrap();
            p.with_node_attr_mut(node_a, |attr| {
                attr.set_gui_position(Some(Point2::new(0.0, 0.0)));
            })
            .unwrap();
            p.with_node_attr_mut(node_b, |attr| {
                attr.set_gui_position(Some(Point2::new(50.0, 0.0)));
            })
            .unwrap();
            p.map_output_port(node_a, "output_1", "ext_out_1").unwrap();
            let p_id = scenery.add_node(p).unwrap();

            let sibling_s = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(p_id, "ext_out_1", sibling_s, "input_1", meter!(0.1))
                .unwrap();

            (p_id, node_a, node_b, sibling_s)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_convert_nodes_to_group)
                .service(apply_document_delta),
        )
        .await;

        // First conversion: {A, B} -> Q, nested inside P. Already covered on its own by
        // `test_convert_nodes_to_group_preserves_pre_existing_port_mapping`; repeated here only to
        // set up the mapping chain the second conversion needs to reroute through.
        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: p_id,
                nodes_to_convert: vec![node_a, node_b],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<ConvertToGroupResponse> = test::read_body_json(resp).await;
        let response = response.data;
        let q_id = response.new_group.uuid();

        let q_inner_name = {
            let document = app_state.document.lock();
            document
                .scenery()
                .with_group_node(q_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .external_port_of_mapped_port(node_a, "output_1")
                })
                .unwrap()
                .expect("Q must expose A's output under some external name")
        };

        // Second conversion, one level deeper: convert {A} alone - now living directly in Q, with
        // Q's own mapping (not a live edge) the thing consuming its export - into a brand-new group
        // R nested inside Q.
        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: q_id,
                nodes_to_convert: vec![node_a],
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let response: MutationResult<ConvertToGroupResponse> = test::read_body_json(resp).await;
        let second_delta = response
            .delta
            .expect("second convert_to_group must return a delta");
        let response = response.data;
        let r_id = response.new_group.uuid();

        assert!(
            response.port_map_groups_changed.contains(&q_id)
                && response.port_map_groups_changed.contains(&r_id),
            "both Q and the new group R must be reported as needing a port-handle refresh"
        );
        assert!(
            !response.port_map_groups_changed.contains(&p_id),
            "P's own mapping must be completely untouched by a conversion two levels below it"
        );

        let assert_routed_through_r = |app_state: &Data<AppState>| {
            let document = app_state.document.lock();

            let q_mapping = document
                .scenery()
                .with_group_node(q_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .get(&q_inner_name)
                        .cloned()
                })
                .unwrap()
                .expect("Q's own mapping entry must still exist");
            assert_eq!(
                q_mapping.0, r_id,
                "Q's mapping must resolve through the new group R, not directly to A"
            );

            let r_inner_name = document
                .scenery()
                .with_group_node(r_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .external_port_of_mapped_port(node_a, "output_1")
                })
                .unwrap();
            assert!(
                r_inner_name.is_some(),
                "R must expose A's output under some external name"
            );

            let p_mapping = document
                .scenery()
                .with_group_node(p_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .get("ext_out_1")
                        .cloned()
                })
                .unwrap();
            assert_eq!(
                p_mapping,
                Some((q_id, q_inner_name.clone())),
                "P's own mapping must be completely unchanged - still resolving through Q exactly \
                 as the first conversion left it"
            );

            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == p_id && c.target_id == sibling_s),
                "the root-level P -> S connection must remain completely untouched"
            );
        };
        assert_routed_through_r(&app_state);

        let resp = app
            .call(apply_delta_request(second_delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "undo must not error");
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        {
            let document = app_state.document.lock();
            assert!(
                document.scenery().node_recursive(r_id).is_err(),
                "R must be gone after undo"
            );
            let q_mapping = document
                .scenery()
                .with_group_node(q_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .get(&q_inner_name)
                        .cloned()
                })
                .unwrap();
            assert_eq!(
                q_mapping,
                Some((node_a, "output_1".to_string())),
                "undo must restore Q's mapping directly to A"
            );
            let p_mapping = document
                .scenery()
                .with_group_node(p_id, |g| {
                    g.graph()
                        .port_map(&PortType::Output)
                        .get("ext_out_1")
                        .cloned()
                })
                .unwrap();
            assert_eq!(
                p_mapping,
                Some((q_id, q_inner_name.clone())),
                "P's mapping must still be untouched after undoing the second conversion"
            );
            let root_connections = document.scenery().graph().connections();
            assert!(
                root_connections
                    .iter()
                    .any(|c| c.src_id == p_id && c.target_id == sibling_s),
                "the root-level P -> S connection must still be untouched after undo"
            );
        }

        let resp = app
            .call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "redo must not error");
        assert_routed_through_r(&app_state);
    }

    /// Positions a copy of `scenery` along the axis of `source` and returns where each of the nodes
    /// `placed` was put, wherever it sits in the model.
    fn placements(
        scenery: &NodeGroup,
        source: Uuid,
        placed: &[Uuid],
    ) -> Vec<opossum_core::utils::geom_transformation::Isometry> {
        use opossum_core::{
            analyzers::{RayTraceConfig, raytrace::AnalysisRayTrace},
            joule,
            light::LightResult,
            millimeter,
            nodes::round_collimated_ray_builder,
        };
        let mut scenery = scenery.clone();
        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1).unwrap(),
        );
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightResult::default(),
            &config.for_positioning(),
        )
        .unwrap();
        placed
            .iter()
            .map(|id| {
                *scenery
                    .node_recursive(*id)
                    .unwrap()
                    .0
                    .effective_position()
                    .expect("every component of the row is placed")
            })
            .collect()
    }

    /// Regression test for grouping changing the alignment: the positioning walk restarted the up
    /// direction in every group and only passed the group's last turn of the axis back out. Builds a
    /// source followed by the bridge of `workshop_09_phelix` (a mirror sending the axis up, one
    /// sending it aside, a lens), then a mirror folding the axis in the plane given by the up
    /// direction it arrives with, and a screen. Converting the bridge into a group must leave every
    /// component exactly where, and turned exactly as, it was before.
    #[actix_web::test]
    async fn test_convert_nodes_to_group_keeps_placements() {
        use opossum_core::{
            core_optics::Alignable,
            degree, millimeter,
            nodes::{Dummy, ParaxialSurface, SourcePort, ThinMirror},
        };

        let app_state = Data::new(AppState::default());
        let (root_id, source, row) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();
            let source = scenery.add_node(SourcePort::default()).unwrap();
            let mirror = |name: &str, tilt| ThinMirror::new(name).with_tilt(tilt).unwrap();
            let row = [
                scenery
                    .add_node(mirror("up", degree!(45.0, 0.0, 0.0)))
                    .unwrap(),
                scenery
                    .add_node(mirror("aside", degree!(0.0, 45.0, 0.0)))
                    .unwrap(),
                scenery
                    .add_node(ParaxialSurface::new("lens", millimeter!(1000.0)).unwrap())
                    .unwrap(),
                scenery
                    .add_node(mirror("fold", degree!(0.0, 45.0, 0.0)))
                    .unwrap(),
                scenery.add_node(Dummy::new("screen")).unwrap(),
            ];
            let mut upstream = source;
            for node in row {
                scenery
                    .connect_nodes(upstream, "output_1", node, "input_1", millimeter!(100.0))
                    .unwrap();
                upstream = node;
            }
            (root_id, source, row)
        };
        let before = placements(app_state.document.lock().scenery(), source, &row);

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_convert_nodes_to_group),
        )
        .await;
        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: root_id,
                nodes_to_convert: row[..3].to_vec(),
            })
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK);

        let after = placements(app_state.document.lock().scenery(), source, &row);
        for (before, after) in before.iter().zip(&after) {
            let deviation = (before.get_transform().to_homogeneous()
                - after.get_transform().to_homogeneous())
            .amax();
            assert!(
                deviation < 1e-9,
                "grouping moved or turned a component by {deviation}"
            );
        }
    }

    /// Ray traces a copy of `scenery` with `source` emitting a few collimated rays, and returns
    /// where the rays the meter `meter` recorded ended up.
    fn metered_ray_positions(
        scenery: &NodeGroup,
        source: Uuid,
        meter: Uuid,
    ) -> Vec<nalgebra::Point3<f64>> {
        use opossum_core::{
            analyzers::{Analyzer, RayTraceConfig, raytrace::RayTracingAnalyzer},
            joule,
            light::LightData,
            millimeter,
            nodes::{EnergyMeter, round_collimated_ray_builder},
        };
        let mut scenery = scenery.clone();
        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 3).unwrap(),
        );
        scenery
            .reposition(&RayTraceConfig::default().for_positioning())
            .expect("the model is placed");
        RayTracingAnalyzer::new(config)
            .analyze(&mut scenery)
            .expect("the ray trace runs through");
        let (meter, _) = scenery.node_recursive(meter).unwrap();
        let Some(LightData::Geometric(rays)) = meter
            .as_any()
            .downcast_ref::<EnergyMeter>()
            .and_then(EnergyMeter::light_data)
        else {
            panic!("the meter recorded no rays");
        };
        rays.iter()
            .map(|ray| ray.position().map(|coordinate| coordinate.value))
            .collect()
    }

    /// Regression test for the analysis failing once the target of a reference is grouped: the
    /// analysis looked for a reference's target only in the graph of the reference itself. Builds
    /// a double pass - a lens, a mirror sending the light back through it, an inverted reference
    /// on the lens for the way back and a meter - converts the lens into a group, as when the
    /// optics before the main amplifiers of `workshop_09_phelix` are grouped, and asserts that the
    /// ray trace still runs and the meter records the same rays as before.
    #[actix_web::test]
    async fn test_convert_nodes_to_group_keeps_references_working() {
        use opossum_core::{
            core_optics::{Alignable, OpticNode},
            degree, millimeter,
            nodes::{EnergyMeter, NodeReference, ParaxialSurface, SourcePort, ThinMirror},
        };

        let app_state = Data::new(AppState::default());
        let (root_id, source, lens, meter) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let root_id = scenery.node_attr().uuid();
            let source = scenery.add_node(SourcePort::default()).unwrap();
            let lens = scenery
                .add_node(ParaxialSurface::new("lens", millimeter!(500.0)).unwrap())
                .unwrap();
            let mirror = scenery
                .add_node(
                    ThinMirror::new("mirror")
                        .with_tilt(degree!(1.0, 0.0, 0.0))
                        .unwrap(),
                )
                .unwrap();
            let mut back = NodeReference::from_node(&scenery.node(lens).unwrap()).unwrap();
            back.set_inverted(true).unwrap();
            let back = scenery.add_node(back).unwrap();
            let meter = scenery.add_node(EnergyMeter::default()).unwrap();
            for (src, src_port, target, target_port) in [
                (source, "output_1", lens, "input_1"),
                (lens, "output_1", mirror, "input_1"),
                (mirror, "output_1", back, "output_1"),
                (back, "input_1", meter, "input_1"),
            ] {
                scenery
                    .connect_nodes(src, src_port, target, target_port, millimeter!(100.0))
                    .unwrap();
            }
            (root_id, source, lens, meter)
        };
        let before = metered_ray_positions(app_state.document.lock().scenery(), source, meter);

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_convert_nodes_to_group),
        )
        .await;
        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: root_id,
                nodes_to_convert: vec![lens],
            })
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK);

        let after = metered_ray_positions(app_state.document.lock().scenery(), source, meter);
        assert_eq!(before.len(), after.len());
        for (before, after) in before.iter().zip(&after) {
            assert!(
                (before - after).amax() < 1e-12,
                "grouping moved a recorded ray from {before} to {after}"
            );
        }
    }

    /// Wrapping a reference into a new group without its target would leave the reference unable to
    /// reach the target: the conversion is refused, and no group is left behind.
    #[actix_web::test]
    async fn test_convert_reference_without_its_target_is_rejected() {
        use opossum_core::nodes::{Dummy, NodeReference};

        let app_state = Data::new(AppState::default());
        let (root_id, reference) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let lens = scenery.add_node(Dummy::new("lens")).unwrap();
            let lens_ref = scenery.node(lens).unwrap();
            let reference = scenery
                .add_node(NodeReference::from_node(&lens_ref).unwrap())
                .unwrap();
            (scenery.node_attr().uuid(), reference)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_convert_nodes_to_group),
        )
        .await;
        let req = test::TestRequest::post()
            .uri("/convert_to_group")
            .set_json(&ConvertToGroupRequest {
                group_id: root_id,
                nodes_to_convert: vec![reference],
            })
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        let document = app_state.document.lock();
        assert_eq!(
            document.scenery().nr_of_nodes(),
            2,
            "no new group may be left behind"
        );
        assert!(
            document
                .scenery()
                .node_recursive(reference)
                .is_ok_and(|(_, parent)| parent == root_id),
            "the reference must stay where it was"
        );
    }
}
