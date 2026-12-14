use actix_web::{
    HttpResponse, delete, get, patch, post,
    web::{self, Json},
};
use opossum_core::{
    meter,
    nodes::NodeGroup,
    opm_document::delta::DocumentDelta,
    types::api_types::{
        ConnectInfo, EncodedDocumentDelta, ErrorResponse, MutationResult, UpdateConnectionRequest,
    },
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::{
    app_state::AppState,
    error::BackEndErrorResponse,
    helper_functions::{connect_infos, encode_delta, is_reference_target, rollback_if_unplaceable},
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct DeleteConnectionQuery {
    /// UUID of the source node
    pub src_uuid: Uuid,
    /// Name of the source port
    pub src_port: String,
}

#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the group node"),
    ),
    responses(
        (status = OK, description = "all connections of the group", body = Vec<ConnectInfo>, content_type = "application/json"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found or not a group node", content_type = "application/json")
    )
)]
#[allow(clippy::significant_drop_tightening)]
#[get("/{uuid}/connections")]
pub async fn get_connections(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
) -> Result<Json<Vec<ConnectInfo>>, BackEndErrorResponse> {
    let document = data.document.lock();
    let scenery = document.scenery();
    let uuid = path.into_inner();
    let connections = scenery.with_group_node(uuid, NodeGroup::connections)?;
    Ok(Json(connect_infos(scenery, &connections)))
}

/// Connect two nodes
///
/// Connect two optical nodes by the given connection info. A connection that leaves a model that
/// could be placed unplaceable, as one through which an inverted reference reaches a group before
/// the group is placed, is rejected (see `rollback_if_unplaceable`).
#[utoipa::path(tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the group node"),
    ),
    request_body = ConnectInfo,
    responses(
        (status = CREATED, description = "node connection created", body = ConnectInfo, content_type = "application/json"),
        (status = BAD_REQUEST, body = ErrorResponse, description = "group UUID not found, invalid connection, or a connection that leaves the model unplaceable", content_type = "application/json")
    )
)]
#[post("/{uuid}/connections")]
pub async fn post_connection(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    connect_info: Json<ConnectInfo>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let group_uuid = path.into_inner();
    let mut document = data.document.lock();
    let placeable_before = document.unplaceable_reason().is_none();

    // The core's connect_nodes returns GraphDelta::NodesConnected directly
    let delta = document
        .scenery_mut()
        .with_group_node_mut(group_uuid, |group| {
            group.connect_nodes(
                connect_info.src_uuid(),
                connect_info.src_port(),
                connect_info.target_uuid(),
                connect_info.target_port(),
                meter!(connect_info.distance()),
            )
        })??;

    let is_ref_node = is_reference_target(document.scenery(), connect_info.target_uuid());
    let mut connect_info = connect_info.into_inner();
    connect_info.set_is_reference(is_ref_node);

    let doc_delta = DocumentDelta::Graph(Box::new(delta));
    rollback_if_unplaceable(&mut document, &doc_delta, placeable_before)?;
    let encoded = encode_delta(&doc_delta)?;
    drop(document);

    Ok(HttpResponse::Created().json(MutationResult {
        data: connect_info,
        delta: Some(encoded),
    }))
}

/// Update a connection distance
///
/// Updates only the geometric distance of an existing connection identified by its source node and port.
#[utoipa::path(
    tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the group node"),
    ),
    request_body = UpdateConnectionRequest,
    responses(
        (status = OK, description = "Node connection successfully updated", body = Option<EncodedDocumentDelta>),
        (status = BAD_REQUEST, body = ErrorResponse, description = "Group UUID not found or connection invalid", content_type = "application/json")
    )
)]
#[patch("/{uuid}/connections")]
pub async fn update_connection(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    req_body: Json<UpdateConnectionRequest>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let group_uuid = path.into_inner();
    let update_req = req_body.into_inner();
    let mut document = data.document.lock();

    // Core captures old and new distance inside GraphDelta::ConnectionDistanceChanged
    let delta = document
        .scenery_mut()
        .with_group_node_mut(group_uuid, |group| {
            group.update_connection_distance(
                update_req.src_uuid,
                &update_req.src_port,
                meter!(update_req.distance),
            )
        })??;

    let doc_delta = DocumentDelta::Graph(Box::new(delta));
    let encoded = encode_delta(&doc_delta)?;
    drop(document);

    Ok(HttpResponse::Ok().json(Some(encoded)))
}

/// Disconnect two nodes
///
/// Removes the connection originating from the specified source node and port.
#[utoipa::path(
    tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the group containing the connection"),
        DeleteConnectionQuery
    ),
    responses(
        (status = OK, description = "node connection successfully deleted", body = Option<EncodedDocumentDelta>),
        (status = BAD_REQUEST, body = ErrorResponse, description = "group UUID not found or disconnection failed", content_type = "application/json")
    )
)]
#[delete("/{uuid}/connections")]
pub async fn delete_connection(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    query: web::Query<DeleteConnectionQuery>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let group_uuid = path.into_inner();
    let query = query.into_inner();
    let mut document = data.document.lock();

    // Core captures connection details inside GraphDelta::NodesDisconnected
    let delta = document
        .scenery_mut()
        .with_group_node_mut(group_uuid, |group| {
            group.disconnect_nodes(query.src_uuid, &query.src_port)
        })??;

    let doc_delta = DocumentDelta::Graph(Box::new(delta));
    let encoded = encode_delta(&doc_delta)?;
    drop(document);

    Ok(HttpResponse::Ok().json(Some(encoded)))
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::document::test::{
        state_with_a_reference_to_a_group, state_with_a_source_in_front_of_a_reference,
    };
    use actix_web::{App, dev::Service, http::StatusCode, test, web::Data};
    use opossum_core::millimeter;

    /// Post the connection `src`:`src_port` -> `target`:`target_port`, 100 mm long, to the group
    /// `root` of `app_state`.
    ///
    /// # Returns
    ///
    /// The status of the response.
    async fn post(
        app_state: &Data<AppState>,
        root: Uuid,
        (src, src_port): (Uuid, &str),
        (target, target_port): (Uuid, &str),
    ) -> StatusCode {
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_connection),
        )
        .await;
        let req = test::TestRequest::post()
            .uri(&format!("/{root}/connections"))
            .set_json(ConnectInfo::new(
                src,
                src_port.into(),
                target,
                target_port.into(),
                0.1,
                false,
            ))
            .to_request();
        app.call(req).await.unwrap().status()
    }

    /// A connection through which an inverted reference reaches a group before the group is
    /// placed is rejected: the model is left as it was, and no undo step is recorded.
    #[actix_web::test]
    async fn a_connection_making_an_inverted_reference_place_a_group_is_rejected() {
        let (app_state, root, [source, _, _, reference]) = state_with_a_reference_to_a_group(true);
        let status = post(
            &app_state,
            root,
            (source, "output_1"),
            (reference, "output_1"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(app_state.document.lock().scenery().connections().is_empty());
    }

    /// The return pass of a double pass, through an inverted reference to a group its forward
    /// pass placed, is connected.
    #[actix_web::test]
    async fn a_connection_passing_a_placed_group_back_is_accepted() {
        let (app_state, root, [source, group, mirror, reference]) =
            state_with_a_reference_to_a_group(true);
        {
            let mut document = app_state.document.lock();
            let scenery = document.scenery_mut();
            scenery
                .connect_nodes(source, "output_1", group, "input_1", millimeter!(100.0))
                .unwrap();
            scenery
                .connect_nodes(group, "output_1", mirror, "input_1", millimeter!(100.0))
                .unwrap();
        }
        let status = post(
            &app_state,
            root,
            (mirror, "output_1"),
            (reference, "output_1"),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    fn create_test_state() -> Data<AppState> {
        Data::new(AppState::default())
    }

    #[actix_web::test]
    async fn test_get_connections_invalid_uuid() {
        let app_state = create_test_state();
        let app = test::init_service(App::new().app_data(app_state).service(get_connections)).await;
        let req = test::TestRequest::get()
            .uri(&format!("/{}/connections", Uuid::new_v4()))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    /// Every connection of a group is listed with its distance in meters, marked when it leads
    /// into a reference.
    #[actix_web::test]
    async fn the_connections_of_a_group_are_listed() {
        let (app_state, root, _) = state_with_a_source_in_front_of_a_reference();
        let app = test::init_service(App::new().app_data(app_state).service(get_connections)).await;
        let req = test::TestRequest::get()
            .uri(&format!("/{root}/connections"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let listed: Vec<ConnectInfo> = test::read_body_json(resp).await;
        let mut seen: Vec<(bool, f64)> = listed
            .iter()
            .map(|c| (c.targets_reference(), c.distance()))
            .collect();
        seen.sort_by_key(|(into_reference, _)| *into_reference);
        assert_eq!(seen.len(), 2);
        assert!(!seen[0].0 && (seen[0].1 - 0.1).abs() < 1e-12, "{seen:?}");
        assert!(seen[1].0 && (seen[1].1 - 0.05).abs() < 1e-12, "{seen:?}");
    }

    #[actix_web::test]
    async fn test_delete_connection_invalid_uuid() {
        let app_state = create_test_state();
        let app =
            test::init_service(App::new().app_data(app_state).service(delete_connection)).await;
        let req = test::TestRequest::delete()
            .uri(&format!(
                "/{}/connections?src_uuid={}&src_port=out",
                Uuid::new_v4(),
                Uuid::new_v4()
            ))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
    #[actix_web::test]
    async fn test_update_connection_status_codes() {
        let (app_state, root, _) = state_with_a_source_in_front_of_a_reference();
        let app = test::init_service(
            App::new()
                .app_data(app_state)
                .service(get_connections)
                .service(update_connection),
        )
        .await;

        // Fetch an existing connection from the test scenery
        let get_req = test::TestRequest::get()
            .uri(&format!("/{root}/connections"))
            .to_request();
        let get_resp = app.call(get_req).await.unwrap();
        assert_eq!(get_resp.status(), StatusCode::OK);
        let listed: Vec<ConnectInfo> = test::read_body_json(get_resp).await;
        let existing = &listed[0];
        let original_distance = existing.distance();

        // 1. Negative distance must be rejected with 400 Bad Request
        let invalid_req = UpdateConnectionRequest {
            src_uuid: existing.src_uuid(),
            src_port: existing.src_port().to_string(),
            distance: -0.1,
        };
        let patch_invalid = test::TestRequest::patch()
            .uri(&format!("/{root}/connections"))
            .set_json(&invalid_req)
            .to_request();
        let resp_invalid = app.call(patch_invalid).await.unwrap();
        assert_eq!(resp_invalid.status(), StatusCode::BAD_REQUEST);

        // Verify that the stored distance remained unchanged
        let verify_req = test::TestRequest::get()
            .uri(&format!("/{root}/connections"))
            .to_request();
        let verify_resp = app.call(verify_req).await.unwrap();
        let after_invalid: Vec<ConnectInfo> = test::read_body_json(verify_resp).await;
        let current = after_invalid
            .iter()
            .find(|c| c.src_uuid() == existing.src_uuid() && c.src_port() == existing.src_port())
            .unwrap();
        assert!((current.distance() - original_distance).abs() < 1e-12);

        // 2. Non-negative distance must succeed with 204 No Content
        let valid_req = UpdateConnectionRequest {
            src_uuid: existing.src_uuid(),
            src_port: existing.src_port().to_string(),
            distance: 0.25,
        };
        let patch_valid = test::TestRequest::patch()
            .uri(&format!("/{root}/connections"))
            .set_json(&valid_req)
            .to_request();
        let resp_valid = app.call(patch_valid).await.unwrap();
        assert_eq!(resp_valid.status(), StatusCode::OK);
    }

    #[actix_web::test]
    async fn test_post_connection_status_codes() {
        let (app_state, root, _) = state_with_a_source_in_front_of_a_reference();
        let app = test::init_service(
            App::new()
                .app_data(app_state)
                .service(get_connections)
                .service(post_connection)
                .service(delete_connection),
        )
        .await;

        // Fetch an existing connection and remove it so its ports can be reconnected
        let get_req = test::TestRequest::get()
            .uri(&format!("/{root}/connections"))
            .to_request();
        let get_resp = app.call(get_req).await.unwrap();
        let listed: Vec<ConnectInfo> = test::read_body_json(get_resp).await;
        let mut conn_info = listed[0].clone();

        let del_req = test::TestRequest::delete()
            .uri(&format!(
                "/{root}/connections?src_uuid={}&src_port={}",
                conn_info.src_uuid(),
                conn_info.src_port()
            ))
            .to_request();
        let del_resp = app.call(del_req).await.unwrap();
        assert_eq!(del_resp.status(), StatusCode::OK);

        // 1. Creating a connection with a negative distance must return 400 Bad Request
        conn_info.set_distance(-0.05);
        let post_invalid = test::TestRequest::post()
            .uri(&format!("/{root}/connections"))
            .set_json(&conn_info)
            .to_request();
        let resp_invalid = app.call(post_invalid).await.unwrap();
        assert_eq!(resp_invalid.status(), StatusCode::BAD_REQUEST);

        // 2. Creating a connection with a valid non-negative distance must return 201 Created
        conn_info.set_distance(0.15);
        let post_valid = test::TestRequest::post()
            .uri(&format!("/{root}/connections"))
            .set_json(&conn_info)
            .to_request();
        let resp_valid = app.call(post_valid).await.unwrap();
        assert_eq!(resp_valid.status(), StatusCode::CREATED);
    }
}
