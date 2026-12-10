use actix_web::{
    HttpResponse, delete, get, post,
    web::{self},
};
use opossum_core::{
    error::OpossumError,
    nodes::GraphDelta,
    opm_document::delta::DocumentDelta,
    prelude::{OpticNode, PortType},
    types::api_types::{
        AddPortMappingRequest, ErrorResponse, MutationResult, PortMappingsResponse,
        PortNamesResponse, RemovePortMapQuery, RemovePortMapResponse,
    },
};
use uuid::Uuid;

use crate::{
    app_state::AppState,
    error::BackEndErrorResponse,
    helper_functions::{encode_delta, remove_port_map_cascade},
};

/// Get the port mappings of a group node
#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "Uuid of a group whose portmaps should be sent"),
    ),
    responses(
        (status = OK, description = "Node portmaps successfully sent!", body = PortMappingsResponse, content_type = "application/json"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found", content_type = "application/json")
    )
)]
#[get("/{uuid}/port_mappings")]
pub async fn get_port_mappings(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let group_id = path.into_inner();
    let (inputs, outputs) =
        data.document
            .lock()
            .scenery_mut()
            .with_group_node_mut(group_id, |g| {
                (
                    g.graph().port_map(&PortType::Input).clone(),
                    g.graph().port_map(&PortType::Output).clone(),
                )
            })?;
    let response = PortMappingsResponse { inputs, outputs };
    Ok(HttpResponse::Ok().json(response))
}

/// Map a port of an internal node to a port of the group node.
///
/// References to the group take over the new port as well.
#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "Uuid of a group whose port should be mapped"),
    ),
    request_body = AddPortMappingRequest,
    responses(
        (status = CREATED, description = "Node port successfully mapped", body = PortNamesResponse, content_type = "application/json"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found", content_type = "application/json")
    )
)]
#[post("/{uuid}/port_mappings")]
pub async fn post_port_mapping(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    port_mapping_request: web::Json<AddPortMappingRequest>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let group_id = path.into_inner();
    let pmap_inf = port_mapping_request.into_inner();

    let mut document = data.document.lock();
    let (inputs, outputs, delta) =
        document.scenery_mut().with_group_node_mut(group_id, |g| {
            let delta = match pmap_inf.port_type {
                PortType::Input => g.map_input_port(
                    pmap_inf.internal_node_id,
                    &pmap_inf.internal_port_name,
                    &pmap_inf.external_port_name,
                )?,
                PortType::Output => g.map_output_port(
                    pmap_inf.internal_node_id,
                    &pmap_inf.internal_port_name,
                    &pmap_inf.external_port_name,
                )?,
            };
            let ports = g.ports();
            let inputs = ports.names(&PortType::Input);
            let outputs = ports.names(&PortType::Output);
            Ok::<(Vec<String>, Vec<String>, GraphDelta), OpossumError>((inputs, outputs, delta))
        })??;
    document
        .scenery_mut()
        .graph_mut()
        .refresh_reference_ports()?;
    drop(document);

    let doc_delta = DocumentDelta::Graph(Box::new(delta));
    let encoded = encode_delta(&doc_delta)?;

    let response = PortNamesResponse { inputs, outputs };
    Ok(HttpResponse::Created().json(MutationResult {
        data: response,
        delta: Some(encoded),
    }))
}

/// Remove a port mapping from a group
///
/// References to every group whose port is removed this way lose the port as well, and with it what is
/// connected to or mapped from it.
#[utoipa::path(
    tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "Uuid of a group whose port-map should be removed"),
        RemovePortMapQuery
    ),
    responses(
        (status = OK, description = "Node port successfully removed", body = RemovePortMapResponse, content_type = "application/json"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found", content_type = "application/json")
    )
)]
#[allow(clippy::significant_drop_tightening)]
#[delete("/{uuid}/port_mappings")]
pub async fn remove_port_map(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    query: web::Query<RemovePortMapQuery>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let group_id = path.into_inner();
    let RemovePortMapQuery {
        external_port_name,
        port_type,
    } = query.into_inner();
    let mut document = data.document.lock();
    let scenery = document.scenery_mut();

    let Some(cascade) = remove_port_map_cascade(scenery, group_id, &external_port_name, port_type)?
    else {
        let response = RemovePortMapResponse {
            port_removed: false,
            removed_port_mappings: Vec::new(),
            disconnected_connections: Vec::new(),
        };
        return Ok(HttpResponse::Ok().json(MutationResult {
            data: response,
            delta: None,
        }));
    };

    let doc_delta = DocumentDelta::Graph(Box::new(cascade.delta));
    let encoded = encode_delta(&doc_delta)?;

    let removed_port_mappings = cascade
        .levels
        .into_iter()
        .map(|level| {
            (
                level.group_id,
                level.internal_node_id,
                level.external_port_name,
                level.port_type,
            )
        })
        .collect();

    let response = RemovePortMapResponse {
        port_removed: true,
        removed_port_mappings,
        disconnected_connections: cascade.disconnected_connections,
    };
    Ok(HttpResponse::Ok().json(MutationResult {
        data: response,
        delta: Some(encoded),
    }))
}

#[cfg(test)]
mod test {
    use super::*;
    use actix_web::{App, dev::Service, http::StatusCode, test, web::Data};

    fn create_test_state() -> Data<AppState> {
        Data::new(AppState::default())
    }

    #[actix_web::test]
    async fn test_get_port_mappings_invalid_uuid() {
        let app_state = create_test_state();
        let app =
            test::init_service(App::new().app_data(app_state).service(get_port_mappings)).await;
        let req = test::TestRequest::get()
            .uri(&format!("/{}/port_mappings", Uuid::new_v4()))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[actix_web::test]
    async fn test_remove_port_map_invalid_uuid() {
        let app_state = create_test_state();
        let app = test::init_service(App::new().app_data(app_state).service(remove_port_map)).await;
        let req = test::TestRequest::delete()
            .uri(&format!(
                "/{}/port_mappings?external_port_name=out&port_type=Output",
                Uuid::new_v4()
            ))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    /// Regression test for issue #1375: a reference to a group kept the ports the group had when the
    /// reference was made. Builds `root { G { A, B }, ref -> G }` with only `A.output_1` mapped as
    /// `out_1`, maps `B.output_1` as `out_2` through the endpoint the GUI uses, and asserts that the
    /// reference's ports, read the way the GUI reads them afterwards, hold both.
    #[actix_web::test]
    async fn test_post_port_mapping_updates_the_ports_of_a_reference_to_the_group() {
        use crate::nodes::ports::get_ports;
        use opossum_core::{
            nodes::{Dummy, NodeGroup, NodeReference},
            types::api_types::NodePortsResponse,
        };
        use std::collections::BTreeSet;

        let app_state = create_test_state();
        let (group_id, b_id, ref_id) = {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            let mut group = NodeGroup::new("G");
            let a_id = group.add_node(Dummy::default()).unwrap();
            let b_id = group.add_node(Dummy::default()).unwrap();
            group.map_output_port(a_id, "output_1", "out_1").unwrap();
            let group_id = scenery.add_node(group).unwrap();
            let reference = NodeReference::from_node(&scenery.node(group_id).unwrap()).unwrap();
            let ref_id = scenery.add_node(reference).unwrap();
            drop(document);
            (group_id, b_id, ref_id)
        };
        let app = test::init_service(
            App::new()
                .app_data(app_state)
                .service(post_port_mapping)
                .service(get_ports),
        )
        .await;

        let req = test::TestRequest::post()
            .uri(&format!("/{group_id}/port_mappings"))
            .set_json(AddPortMappingRequest {
                internal_node_id: b_id,
                internal_port_name: "output_1".into(),
                external_port_name: "out_2".into(),
                port_type: PortType::Output,
            })
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::CREATED);

        let req = test::TestRequest::get()
            .uri(&format!("/{ref_id}/ports"))
            .to_request();
        let response: NodePortsResponse = test::read_body_json(app.call(req).await.unwrap()).await;
        assert_eq!(
            response.outputs,
            BTreeSet::from(["out_1".to_string(), "out_2".to_string()])
        );
    }

    /// Removing a port mapping of a group takes the port away from a reference to the group.
    #[actix_web::test]
    async fn test_remove_port_map_updates_the_ports_of_a_reference_to_the_group() {
        use crate::test_helpers::{add_group_with_reference, port_names};

        let app_state = create_test_state();
        let [g, _, _, r] = add_group_with_reference(&mut app_state.document.lock());
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(remove_port_map),
        )
        .await;

        let req = test::TestRequest::delete()
            .uri(&format!(
                "/{g}/port_mappings?external_port_name=out_2&port_type=Output"
            ))
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK);

        assert_eq!(
            port_names(&app_state.document.lock(), r, PortType::Output),
            vec!["out_1"]
        );
    }

    /// Undoing the removal of a port mapping gives a reference to the group the port back, and redoing
    /// it takes the port away again.
    #[actix_web::test]
    async fn test_undo_redo_remove_port_map_updates_the_ports_of_a_reference_to_the_group() {
        use crate::{
            document::apply_document_delta,
            test_helpers::{add_group_with_reference, apply_delta_request, port_names},
        };
        use opossum_core::{
            opm_document::delta::DeltaDirection, types::api_types::ApplyDeltaResponse,
        };

        let app_state = create_test_state();
        let [g, _, _, r] = add_group_with_reference(&mut app_state.document.lock());
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(remove_port_map)
                .service(apply_document_delta),
        )
        .await;
        let req = test::TestRequest::delete()
            .uri(&format!(
                "/{g}/port_mappings?external_port_name=out_2&port_type=Output"
            ))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let removed: MutationResult<RemovePortMapResponse> = test::read_body_json(resp).await;
        let delta = removed.delta.expect("remove_port_map must return a delta");

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let undone: ApplyDeltaResponse = test::read_body_json(resp).await;
        assert_eq!(
            port_names(&app_state.document.lock(), r, PortType::Output),
            vec!["out_1", "out_2"]
        );

        let resp = app
            .call(apply_delta_request(
                undone.updated_delta,
                DeltaDirection::Redo,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            port_names(&app_state.document.lock(), r, PortType::Output),
            vec!["out_1"]
        );
    }

    /// Undoing and redoing the removal of a port mapping also refreshes the tab of a group that is
    /// neither the mapped group nor its parent, but holds a reference to it.
    #[actix_web::test]
    async fn test_undo_redo_remove_port_map_refreshes_the_graph_holding_a_reference() {
        use crate::{
            document::apply_document_delta,
            test_helpers::{
                add_group_holding_reference_to, add_group_with_reference, apply_delta_request,
                refreshed_graph_ids,
            },
        };
        use opossum_core::{
            opm_document::delta::DeltaDirection, types::api_types::ApplyDeltaResponse,
        };

        let app_state = create_test_state();
        let mut document = app_state.document.lock();
        let [g, ..] = add_group_with_reference(&mut document);
        let holder = add_group_holding_reference_to(&mut document, g);
        drop(document);
        let app = test::init_service(
            App::new()
                .app_data(app_state)
                .service(remove_port_map)
                .service(apply_document_delta),
        )
        .await;
        let req = test::TestRequest::delete()
            .uri(&format!(
                "/{g}/port_mappings?external_port_name=out_2&port_type=Output"
            ))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let removed: MutationResult<RemovePortMapResponse> = test::read_body_json(resp).await;
        let mut delta = removed.delta.expect("remove_port_map must return a delta");

        for direction in [DeltaDirection::Undo, DeltaDirection::Redo] {
            let response: ApplyDeltaResponse = test::read_body_json(
                app.call(apply_delta_request(delta, direction))
                    .await
                    .unwrap(),
            )
            .await;
            let refreshed = refreshed_graph_ids(&response.changes);
            assert!(refreshed.contains(&holder), "{direction:?}: {refreshed:?}");
            delta = response.updated_delta;
        }
    }

    /// Removing a port mapping also removes and reports what hangs on the port at a reference: here the
    /// mapping that exposes it on the group holding the reference, and the connection there. Undo and
    /// redo, which still focus the group the mapping was removed from, restore and remove it again.
    #[actix_web::test]
    async fn test_remove_port_map_removes_the_links_of_a_reference_to_the_group() {
        use crate::{
            document::apply_document_delta,
            test_helpers::{
                add_group_holding_reference_to, add_group_with_reference, apply_delta_request,
                connect_to_new_dummy,
            },
        };
        use opossum_core::{
            core_optics::node_attr::HasNodeAttr,
            opm_document::delta::DeltaDirection,
            types::api_types::{ApplyDeltaResponse, MutationResult, RemovePortMapResponse},
        };

        let app_state = create_test_state();
        let mut document = app_state.document.lock();
        let root_id = document.scenery().node_attr().uuid();
        let [g, _, b, _] = add_group_with_reference(&mut document);
        let holder = add_group_holding_reference_to(&mut document, g);
        let held_ref = document
            .scenery_mut()
            .with_group_node_mut(holder, |h| {
                let held_ref = h.nodes()[0].uuid();
                h.map_output_port(held_ref, "out_2", "h_out").unwrap();
                held_ref
            })
            .unwrap();
        let dummy = connect_to_new_dummy(&mut document, holder, "h_out");
        drop(document);
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(remove_port_map)
                .service(apply_document_delta),
        )
        .await;
        let nr_of_connections = || app_state.document.lock().scenery().connections().len();

        let req = test::TestRequest::delete()
            .uri(&format!(
                "/{g}/port_mappings?external_port_name=out_2&port_type=Output"
            ))
            .to_request();
        let response: MutationResult<RemovePortMapResponse> =
            test::read_body_json(app.call(req).await.unwrap()).await;
        let mut delta = response.delta.expect("remove_port_map must return a delta");
        let response = response.data;
        assert_eq!(
            response.removed_port_mappings,
            vec![
                (g, b, "out_2".to_string(), PortType::Output),
                (holder, held_ref, "h_out".to_string(), PortType::Output),
            ]
        );
        assert_eq!(response.disconnected_connections.len(), 1);
        let (group_id, edge) = &response.disconnected_connections[0];
        assert_eq!(
            (*group_id, edge.src_uuid(), edge.target_uuid()),
            (root_id, holder, dummy)
        );
        assert_eq!(nr_of_connections(), 0);

        for (direction, expected) in [(DeltaDirection::Undo, 1), (DeltaDirection::Redo, 0)] {
            let response: ApplyDeltaResponse = test::read_body_json(
                app.call(apply_delta_request(delta, direction))
                    .await
                    .unwrap(),
            )
            .await;
            assert_eq!(nr_of_connections(), expected, "{direction:?}");
            assert_eq!(
                response.jump.map(|jump| jump.graph_id),
                Some(g),
                "{direction:?}"
            );
            delta = response.updated_delta;
        }
    }
}
