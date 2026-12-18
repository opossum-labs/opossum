use crate::{
    app_state::AppState,
    error::BackEndErrorResponse,
    helper_functions::{apply_and_encode_delta, resolve_reference_chain, ron_or_json_response},
};
use actix_web::{HttpRequest, HttpResponse, get, patch, web};
use opossum_core::{
    opm_document::delta::DocumentDelta,
    prelude::Proptype,
    types::api_types::{ErrorResponse, NodePropertiesResponse},
};
use uuid::Uuid;

/// Get all custom properties of an optical node
///
/// Returns the properties map of the node specified by its UUID.
/// Supports Content Negotiation: Use `Accept: application/ron` for RON format (required for `NaN`/`Inf`),
/// otherwise defaults to `application/json`.
#[utoipa::path(
    tag = "node",
    params(("uuid" = Uuid, Path, description = "UUID of the optical node")),
    responses(
        (status = OK, description = "Get custom properties map", content(
            (NodePropertiesResponse = "application/json"),
            (NodePropertiesResponse = "application/ron")
        )),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID not found", content_type="application/json")
    )
)]
#[get("/{uuid}/properties")]
#[allow(clippy::future_not_send)]
pub async fn get_properties(
    data: web::Data<AppState>,
    path: web::Path<Uuid>,
    req: HttpRequest,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let uuid = path.into_inner();
    let document = data.document.lock();

    let (optic_ref, is_reference) = resolve_reference_chain(&document, uuid)?;
    let node_attr = optic_ref.node_attr().clone();

    let validators = node_attr
        .properties()
        .iter()
        .filter_map(|(name, property)| Some((name.clone(), property.validator()?.clone())))
        .collect();
    let response_data = NodePropertiesResponse {
        properties: node_attr.properties().clone(),
        validators,
        is_reference,
    };

    ron_or_json_response(&req, &response_data)
}

/// Update a specific property of an optical node
///
/// This endpoint updates exactly one property. Since numeric values can contain `NaN` or `Infinity`,
/// the request body MUST be formatted as a RON string representing the `Proptype` enum
/// (e.g., `Length(1.5)` or `Bool(true)`).
#[utoipa::path(
    tag = "node",
    params(
        ("uuid" = Uuid, Path, description = "UUID of the optical node"),
        ("prop_name" = String, Path, description = "Name of the property to update (e.g., 'focal length')")
    ),
    request_body(
        content = String,
        description = "The new property value as a RON string (e.g., `Length(0.05)`)",
        content_type = "application/ron"
    ),
    responses(
        (status = OK, description = "Property successfully updated", body = Option<opossum_core::types::api_types::EncodedDocumentDelta>),
        (status = BAD_REQUEST, body = ErrorResponse, description = "UUID/Property not found or invalid RON format", content_type="application/json")
    )
)]
#[patch("/{uuid}/properties/{prop_name}")]
pub async fn patch_property(
    data: web::Data<AppState>,
    path: web::Path<(Uuid, String)>,
    body: String,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let (uuid, prop_name) = path.into_inner();

    let new_value: Proptype = ron::from_str(&body).map_err(|e| {
        BackEndErrorResponse::new(
            400,
            "Parse Error",
            &format!("Failed to parse RON value for property '{prop_name}': {e}"),
        )
    })?;

    let document = data.document.lock();
    let old_value = document.scenery().with_node_attr(uuid, |node_attr| {
        node_attr.properties().get(&prop_name).cloned()
    })??;
    let parent_group_id = document.scenery().parent_group_id_or_self(uuid)?;

    let delta = DocumentDelta::PatchProperty {
        uuid,
        parent_group_id,
        prop_name,
        old: Box::new(old_value),
        new: Box::new(new_value),
    };
    apply_and_encode_delta(document, &delta, true)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{document::apply_document_delta, test_helpers::apply_delta_request};
    use actix_web::{App, dev::Service, http::StatusCode, test, web::Data};
    use opossum_core::{
        J_per_cm2,
        coatings::SplittingConfigBuilder,
        core_optics::{SurfaceConfig, node_attr::HasNodeAttr},
        geometry::body::OPTIC_SHAPE,
        material::{MATERIAL, Material},
        nanometer,
        nodes::{
            BeamSplitter, Dummy, Lens, ParaxialSurface,
            ideal_filter::{EdgeFilter, EdgeFilterType, SpectralFilterBuilder},
        },
        opm_document::delta::DeltaDirection,
        percent,
        properties::{proptype::AssetRef, validator::Validator},
        refractive_index::{RefrIndexConst, RefractiveIndexType},
        types::api_types::{
            ApplyDeltaResponse, DocumentChange, EncodedDocumentDelta, NodeEditorPanel,
        },
    };

    fn create_test_state() -> Data<AppState> {
        Data::new(AppState::default())
    }

    /// Regression test: `DocumentChange::NodeDetailsChanged` for a property patch must carry the
    /// node's `graph_id` and tag `panel: NodeEditorPanel::Properties`, so the GUI's
    /// auto-select-and-open-panel feature can locate and reveal the right node/panel on undo/redo.
    #[actix_web::test]
    async fn test_patch_property_reports_graph_id_and_properties_panel() {
        let app_state = create_test_state();
        let (root_id, node_id) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let node_id = document.scenery_mut().add_node(Dummy::default()).unwrap();
            document
                .scenery_mut()
                .with_node_attr_mut(node_id, |attr| {
                    attr.create_property("test_prop", "test", Proptype::Bool(false))
                })
                .unwrap()
                .unwrap();
            (root_id, node_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_property)
                .service(apply_document_delta),
        )
        .await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{node_id}/properties/test_prop"))
            .set_payload("Bool(true)")
            .insert_header(("Content-Type", "application/ron"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let delta: Option<EncodedDocumentDelta> = test::read_body_json(resp).await;
        let delta = delta.expect("patch_property must return a delta");

        let resp = app
            .call(apply_delta_request(delta, DeltaDirection::Undo))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: ApplyDeltaResponse = test::read_body_json(resp).await;
        assert!(
            matches!(
                &body.changes[0],
                DocumentChange::NodeDetailsChanged { graph_id, .. } if *graph_id == root_id
            ),
            "a property patch must report a details refresh on the node's graph_id"
        );
        assert_eq!(
            body.jump.expect("an undo must carry a jump target").panel,
            Some(NodeEditorPanel::Properties),
            "a property patch must jump to the Properties panel"
        );
    }

    /// The material editor of the GUI patches a whole `Material`, not a bare refractive index.
    ///
    /// There is practically no test coverage in the GUI crate, so this pins down the contract its
    /// editor relies on: a `Proptype::Material` payload is accepted for the `material` property and
    /// arrives at the node. A payload of the old `Proptype::RefractiveIndex` shape must be rejected
    /// instead of silently landing somewhere, because `Property::set_value` refuses a value of a
    /// different `Proptype` variant.
    #[actix_web::test]
    async fn test_material_patch_reaches_the_node() {
        let app_state = create_test_state();
        let node_id = {
            let mut document = app_state.document.lock();
            document.scenery_mut().add_node(Lens::default()).unwrap()
        };
        let index_model =
            |value: f64| RefractiveIndexType::Const(RefrIndexConst::new(value).unwrap());
        let index_model_of_node = || {
            let property = app_state
                .document
                .lock()
                .scenery()
                .with_node_attr(node_id, |attr| attr.properties().get(MATERIAL).cloned())
                .unwrap()
                .unwrap();
            let Proptype::Material(AssetRef::Inline(material)) = property else {
                panic!("a lens must carry an embedded material property")
            };
            material.refractive_index_type().clone()
        };
        assert_eq!(
            index_model_of_node(),
            Material::n_bk7().refractive_index_type().clone()
        );

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_property),
        )
        .await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{node_id}/properties/{MATERIAL}"))
            .set_payload(ron::to_string(&Proptype::from(Material::from(index_model(2.0)))).unwrap())
            .insert_header(("Content-Type", "application/ron"))
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK);
        assert_eq!(index_model_of_node(), index_model(2.0));

        // The pre-rename payload shape must not be accepted for the material property.
        let req = test::TestRequest::patch()
            .uri(&format!("/{node_id}/properties/{MATERIAL}"))
            .set_payload(ron::to_string(&Proptype::RefractiveIndex(index_model(3.0))).unwrap())
            .insert_header(("Content-Type", "application/ron"))
            .to_request();
        assert_ne!(app.call(req).await.unwrap().status(), StatusCode::OK);
        assert_eq!(index_model_of_node(), index_model(2.0));
    }

    /// The coating editor of the GUI patches a whole `SurfaceConfig` as RON and reads the properties
    /// back as RON. A separator whose spectrum is defined by filter parameters must arrive at the
    /// node and come back with those parameters.
    #[actix_web::test]
    async fn test_a_separator_coating_reaches_the_node_and_reads_back() {
        let app_state = create_test_state();
        let node_id = {
            let mut document = app_state.document.lock();
            document
                .scenery_mut()
                .add_node(BeamSplitter::default())
                .unwrap()
        };
        let short_pass = SplittingConfigBuilder::Spectrum(SpectralFilterBuilder::EdgeFilter(
            EdgeFilter::new(
                EdgeFilterType::ShortPass,
                nanometer!(1000.0),
                percent!(0.0)..percent!(100.0),
                None,
                nanometer!(500.0)..nanometer!(1500.0),
                nanometer!(1.0),
            )
            .unwrap(),
        ));
        let surface =
            Proptype::from(SurfaceConfig::new(short_pass.into(), J_per_cm2!(2.0)).unwrap());
        let app = test::init_service(
            App::new()
                .app_data(app_state)
                .service(patch_property)
                .service(get_properties),
        )
        .await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{node_id}/properties/surface"))
            .set_payload(ron::to_string(&surface).unwrap())
            .insert_header(("Content-Type", "application/ron"))
            .to_request();
        assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK);

        let req = test::TestRequest::get()
            .uri(&format!("/{node_id}/properties"))
            .insert_header(("Accept", "application/ron"))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = test::read_body(resp).await;
        let response: NodePropertiesResponse =
            ron::from_str(std::str::from_utf8(&body).unwrap()).unwrap();
        assert_eq!(response.properties.get("surface").unwrap(), &surface);
    }

    /// The backend refuses a coating a surface does not take: a beam splitter's surface without a
    /// separator, and a separator that transmits more than everything. The surface keeps its
    /// coating.
    #[actix_web::test]
    async fn test_a_surface_refuses_a_coating_it_does_not_take() {
        let app_state = create_test_state();
        let node_id = {
            let mut document = app_state.document.lock();
            document
                .scenery_mut()
                .add_node(BeamSplitter::default())
                .unwrap()
        };
        let surface_of_node = || {
            app_state
                .document
                .lock()
                .scenery()
                .with_node_attr(node_id, |attr| attr.properties().get("surface").cloned())
                .unwrap()
                .unwrap()
        };
        let before = surface_of_node();
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_property),
        )
        .await;

        for payload in [
            "SurfaceConfig((coating: IdealAR))",
            "SurfaceConfig((coating: Separator(FixedRatio(1.5))))",
        ] {
            let req = test::TestRequest::patch()
                .uri(&format!("/{node_id}/properties/surface"))
                .set_payload(payload)
                .insert_header(("Content-Type", "application/ron"))
                .to_request();
            assert_eq!(
                app.call(req).await.unwrap().status(),
                StatusCode::BAD_REQUEST,
                "{payload}"
            );
            assert_eq!(surface_of_node(), before, "{payload}");
        }
    }

    /// The GUI offers only the optic shapes a node can take, and learns them from the property's
    /// validator: a lens must be bounded, a paraxial surface may also be open, neither takes a bore.
    #[actix_web::test]
    async fn test_get_properties_carries_the_validators() {
        let app_state = create_test_state();
        let (lens_id, paraxial_id) = {
            let mut document = app_state.document.lock();
            (
                document.scenery_mut().add_node(Lens::default()).unwrap(),
                document
                    .scenery_mut()
                    .add_node(ParaxialSurface::default())
                    .unwrap(),
            )
        };
        let app = test::init_service(App::new().app_data(app_state).service(get_properties)).await;
        for (node_id, may_be_open) in [(lens_id, false), (paraxial_id, true)] {
            let expected = Some(Validator::OpticShape {
                may_be_open,
                bored: false,
            });
            let req = test::TestRequest::get()
                .uri(&format!("/{node_id}/properties"))
                .insert_header(("Accept", "application/ron"))
                .to_request();
            let resp = app.call(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            let body = test::read_body(resp).await;
            let response: NodePropertiesResponse =
                ron::from_str(std::str::from_utf8(&body).unwrap()).unwrap();
            assert_eq!(response.validators.get(OPTIC_SHAPE), expected.as_ref());
        }
    }

    #[actix_web::test]
    async fn test_get_properties_invalid_uuid() {
        let app_state = create_test_state();
        let app = test::init_service(App::new().app_data(app_state).service(get_properties)).await;

        let req = test::TestRequest::get()
            .uri(&format!("/{}/properties", Uuid::new_v4()))
            .to_request();

        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[actix_web::test]
    async fn test_patch_property_invalid_ron() {
        let app_state = create_test_state();
        let app = test::init_service(App::new().app_data(app_state).service(patch_property)).await;

        let req = test::TestRequest::patch()
            .uri(&format!("/{}/properties/focal_length", Uuid::new_v4()))
            .set_payload("INVALID_RON")
            .insert_header(("Content-Type", "application/ron"))
            .to_request();

        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        let error_body: ErrorResponse = test::read_body_json(resp).await;
        assert_eq!(error_body.category, "Parse Error");
    }
}
