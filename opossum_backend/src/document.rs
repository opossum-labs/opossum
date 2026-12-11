//! Routes for managing the document
use crate::{
    app_state::AppState,
    drawn_light::{DigestedFile, DrawnLight},
    error::BackEndErrorResponse,
    helper_functions::{
        Ron, analyzer_mut_or_404, apply_and_push_undo, connect_infos, ron_or_json_response,
    },
    sse_logger::SENDER,
    undo::{
        Command, PatchAmbientMaterial, PatchNode, RepositionAnalyzer, SetViewport,
        capture_old_node_request,
    },
};
use actix_web::{
    Error, HttpRequest, HttpResponse, Responder, delete, get, patch, post, put,
    web::{self, Json},
};
use futures_util::StreamExt;
use log::{error, info, warn};
use opossum_core::{
    analyzers::RayTraceConfig,
    core_optics::node_attr::HasNodeAttr,
    error::{OpmResult, OpossumError},
    material::Material,
    opm_document::{OpmDocument, PositioningRun},
    types::api_types::{
        DocumentChange, ErrorResponse, JumpTarget, LoadDocumentResponse, NodePlacement,
        PositionUpdate, PositioningSummary, SceneAnalyzer, SceneManifest, UndoRedoResponse,
        UpdateNodeRequest, ViewportChangeRequest,
    },
};
use opossum_scene::{
    LineColors, SpectrumDrawing, axis_glb, digest, drawn_light_sources, glb_of_node, light_glb,
    manifest_of, scene_glb, source_wavelength_range,
};
use serde::Deserialize;
use std::{path::PathBuf, str::FromStr, sync::Arc};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use utoipa::IntoParams;
use utoipa_actix_web::service_config::ServiceConfig;
use uuid::Uuid;

const RON_MEDIA_TYPE: &str = "application/ron";
const GLB_MEDIA_TYPE: &str = "model/gltf-binary";

/// Which file of the optical axis a 3D view of the model should draw.
#[derive(Debug, Deserialize, IntoParams)]
struct AxisQuery {
    /// The digest `/scene/manifest` named the axis by. The file it built under that digest is
    /// served without positioning the model again.
    v: Option<String>,
}

/// How many rays of all sources together `/scene/rays.glb` draws unless asked for another number.
const DEFAULT_DISPLAY_RAYS: usize = 500;
/// The most rays of all sources together `/scene/rays.glb` draws, whatever is asked for: a
/// mistyped number must not keep the server tracing for minutes, nor the view drawing them.
const MAX_DISPLAY_RAYS: usize = 5000;

/// Which analyzer's light a 3D view of the model should draw, and how much of it.
#[derive(Debug, Deserialize, IntoParams)]
struct RaysQuery {
    /// Uuid of the analyzer to take the sources from, or none to follow the first analyzer whose
    /// light is rays, else the first. One the document no longer has is ignored.
    analyzer: Option<Uuid>,
    /// The most rays drawn, of all sources together (default 500, at most 5000).
    max_rays: Option<usize>,
    /// Whether each start point shines every wavelength of its source's spectrum, as in the
    /// analysis, rather than one (default false).
    full_spectrum: Option<bool>,
    /// The digest `/scene/manifest` named the rays by. The file it built under that digest is
    /// served without positioning the model or tracing its light again.
    v: Option<String>,
}

/// Which analyzer's light a 3D view of the model should draw, and which of its rays.
#[derive(Debug, Deserialize, IntoParams)]
struct ManifestQuery {
    /// Uuid of the analyzer to take the light from, or none to follow the first analyzer whose
    /// light is rays, else the first. One the document no longer has is ignored.
    analyzer: Option<Uuid>,
    /// The most rays drawn, as asked of `/scene/rays.glb`. Without it the manifest digests no
    /// rays, and nothing is traced for them.
    max_rays: Option<usize>,
    /// Whether each start point shines every wavelength, as asked of `/scene/rays.glb`.
    full_spectrum: Option<bool>,
}

/// How many rays a view asks to have drawn, and how, as `/scene/rays.glb` reads its parameters.
///
/// # Arguments
///
/// - `max_rays`: the most rays drawn, 500 if not given, at most 5000
/// - `full_spectrum`: whether each start point shines every wavelength rather than one
///
/// # Returns
///
/// The capped number of rays and how their spectrum is drawn.
fn drawn_rays(max_rays: Option<usize>, full_spectrum: Option<bool>) -> (usize, SpectrumDrawing) {
    let drawing = if full_spectrum.unwrap_or(false) {
        SpectrumDrawing::Full
    } else {
        SpectrumDrawing::Dealt
    };
    (
        max_rays
            .unwrap_or(DEFAULT_DISPLAY_RAYS)
            .min(MAX_DISPLAY_RAYS),
        drawing,
    )
}

/// Draw the light of a model's sources, off the request thread.
///
/// The trace is the long part, so it must hold neither the document nor the request thread: it
/// runs on the positioned copy, which shares nothing with the live document.
///
/// # Arguments
///
/// - `light`: the positioning run of the model (see
///   [`DocumentGuard::positioning_run`](crate::live_document::DocumentGuard::positioning_run))
///   with the sources whose light to draw, or `None` if the model has no light of its own
/// - `max_rays`, `full_spectrum`: what the view asks for, see [`drawn_rays`]
///
/// # Returns
///
/// The GLB bytes `/scene/rays.glb` serves for these parameters.
///
/// # Errors
///
/// This function returns an error if the positioning run stopped part way or the light cannot be
/// drawn.
async fn traced_light(
    light: Option<(Arc<PositioningRun>, RayTraceConfig)>,
    max_rays: Option<usize>,
    full_spectrum: Option<bool>,
) -> OpmResult<Vec<u8>> {
    let (max_rays, drawing) = drawn_rays(max_rays, full_spectrum);
    web::block(move || {
        let light = light
            .as_ref()
            .map(|(run, sources)| OpmResult::Ok((run.positioned_scenery()?, sources)));
        light_glb(light.transpose()?, max_rays, drawing)
    })
    .await
    .map_err(|e| OpossumError::Other(format!("the rays could not be traced: {e}")))?
}

/// Lists the drawable components of a model from its positioning run, with the digests of the
/// light served for it, as `/scene/manifest` answers.
///
/// # Arguments
///
/// - `run`: the positioning run of the model, or why it could not be positioned at all
/// - `sources`: the sources whose light is drawn, from [`drawn_light_sources`]
/// - `rays`: how many rays to draw and how (see [`drawn_rays`]), or `None` if no view shows them
///
/// # Returns
///
/// The manifest, without the analyzer it follows and the connections placing a node, and the
/// light files it names. A model whose positioning stopped part way is listed with the components
/// placed before the stop and the optical axis up to it, with a notice saying why; its light, which
/// needs the whole model placed, is digested by that reason. A model that cannot be positioned at
/// all is listed empty, with a notice saying why.
///
/// # Errors
///
/// This function returns an error if the wavelengths of the sources cannot be read or the
/// components cannot be listed.
fn listed_scene(
    run: &OpmResult<Arc<PositioningRun>>,
    sources: Option<&RayTraceConfig>,
    rays: Option<(usize, SpectrumDrawing)>,
) -> OpmResult<(SceneManifest, DrawnLight)> {
    let colors = LineColors::Wavelength(source_wavelength_range(sources)?);
    let run = match run.as_deref() {
        Ok(run) => run,
        Err(e) => {
            let manifest = SceneManifest {
                notice: Some(e.to_string()),
                ..SceneManifest::default()
            };
            return Ok((manifest, DrawnLight::default()));
        }
    };
    let axis = axis_glb(run);
    let rays = rays.map(|(max_rays, drawing)| {
        let light = sources
            .map(|sources| OpmResult::Ok((run.positioned_scenery()?, sources)))
            .transpose()?;
        light_glb(light, max_rays, drawing)
    });
    let manifest = SceneManifest {
        notice: run.positioned_scenery().err().map(|e| e.to_string()),
        spectrum: colors.legend(),
        axis: Some(digest_of(&axis)),
        rays: rays.as_ref().map(digest_of),
        ..manifest_of(run.scenery())?
    };
    let drawn = DrawnLight {
        axis: axis.ok().map(DigestedFile::new),
        rays: rays.and_then(Result::ok).map(DigestedFile::new),
    };
    Ok((manifest, drawn))
}

/// Digest what an endpoint of drawn light answers: its file, or why it has none.
///
/// A failure is digested by its reason, so a viewer still asks for the file and is told why it
/// failed - once, until the reason changes.
///
/// # Arguments
///
/// - `answer`: the file, or why it could not be drawn
///
/// # Returns
///
/// The digest, see [`digest`].
fn digest_of(answer: &OpmResult<Vec<u8>>) -> String {
    match answer {
        Ok(glb) => digest(glb),
        Err(e) => digest(e.to_string().as_bytes()),
    }
}

/// The analyzer whose light a 3D view asked to draw, if the document still has it.
///
/// A viewer holds on to its choice while the document changes underneath it: the analyzer may have
/// been deleted, undone, or belong to a document since loaded over it. A choice that is gone is
/// dropped, so the view draws the light of the default analyzer rather than fail.
///
/// # Arguments
///
/// - `document`: the live document
/// - `asked`: the analyzer the viewer asked for, if any
///
/// # Returns
///
/// `asked`, or `None` if the document has no such analyzer.
fn analyzer_still_there(document: &OpmDocument, asked: Option<Uuid>) -> Option<Uuid> {
    asked.filter(|id| document.drawing_analyzer(Some(*id)).is_ok())
}

/// Delete the current document and create new (empty) one
#[utoipa::path(responses((status = NO_CONTENT, description = "document deleted and new one sucessfully created")), tag="document")]
#[delete("")]
async fn delete_document(data: web::Data<AppState>) -> impl Responder {
    let mut document = data.document.lock();
    *document = OpmDocument::default();
    drop(document);
    data.clear_undo_history();
    HttpResponse::NoContent().finish()
}

#[utoipa::path(tag = "document",
    responses((status = 200, description = "Scenery Uuid"))
)]
/// Get the uuid of the root node of this model
///
/// This function returns the uuid of the root node (group) of the document.
#[get("/root_uuid")]
async fn get_root_uuid(data: web::Data<AppState>) -> impl Responder {
    let document = data.document.lock();
    web::Json(document.scenery().node_attr().uuid())
}

/// Get the medium the setup is aligned in
///
/// This function returns the material the model is placed in: the optical axis is sent through it,
/// whichever analysis examines the model. It is answered as RON if asked for, else as JSON.
#[utoipa::path(tag = "document",
    responses(
        (status = 200, description = "the ambient medium of the setup, as a material"),
        (status = 400, description = "the medium cannot be read", body = ErrorResponse)
    )
)]
#[get("/ambient_material")]
#[allow(clippy::future_not_send)]
async fn get_ambient_material(
    data: web::Data<AppState>,
    req: HttpRequest,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let material = data.document.lock().ambient_material()?.clone();
    ron_or_json_response(&req, &material)
}

/// Set the medium the setup is aligned in
///
/// This function replaces the material the model is placed in. It moves the setup wherever the
/// medium bends the optical axis differently, and it can be undone.
#[utoipa::path(tag = "document",
    request_body(content = String, description = "the new ambient medium, as a material in RON", content_type = "application/ron"),
    responses(
        (status = NO_CONTENT, description = "the medium was replaced"),
        (status = 400, description = "invalid RON, or the current medium cannot be read", body = ErrorResponse)
    )
)]
#[patch("/ambient_material")]
async fn patch_ambient_material(
    data: web::Data<AppState>,
    body: Ron<Material>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let document = data.document.lock();
    let old = document.ambient_material()?.clone();
    let command = Command::PatchAmbientMaterial(Box::new(PatchAmbientMaterial {
        old,
        new: body.into_inner(),
    }));
    apply_and_push_undo(&data, document, command, true)
}

/// Get the document as an (OPM file) string
///
/// This function returns the entire document as an OPM model file string.
#[utoipa::path(tag = "document", 
    responses((status = 200, description = "OPM file", body = String, content_type=RON_MEDIA_TYPE))
)]
#[get("")]
async fn get_document(data: web::Data<AppState>) -> Result<impl Responder, BackEndErrorResponse> {
    let document = data.document.lock();
    Ok(HttpResponse::Ok()
        .content_type(RON_MEDIA_TYPE)
        .body(document.to_opm_file_string()?))
}

/// Get the model as a 3D scene
///
/// This function returns every component of the current document that encloses a volume as a
/// binary glTF (GLB) file, ready to be opened in any glTF viewer.
///
/// The components of a model only have a place in space once its optical axis has been traced, so
/// that run happens here — on a copy, leaving the document itself untouched. The placement is the
/// setup's own, whichever analyzer examines it.
#[utoipa::path(tag = "document",
    responses(
        (status = 200, description = "glTF binary of the model", body = Vec<u8>,
            content_type = GLB_MEDIA_TYPE),
        (status = 400, description = "the model could not be drawn", body = ErrorResponse)
    )
)]
#[get("/scene.glb")]
async fn get_scene(data: web::Data<AppState>) -> Result<impl Responder, BackEndErrorResponse> {
    // Only the copy needs the live model. Meshing it is by far the longer half of the work, and
    // holding the document across that would block every other edit for as long as it takes.
    let run = data.document.lock().positioning_run()?;
    let glb = scene_glb(run.positioned_scenery()?)?;
    Ok(HttpResponse::Ok().content_type(GLB_MEDIA_TYPE).body(glb))
}

/// List the components of the model with their placement, without their geometry
///
/// This function returns one entry per component that encloses a volume, holding where the
/// component sits and a hash of what it looks like — but not the geometry itself, which is fetched
/// per component from `/scene/node/{uid}.glb`.
///
/// Splitting the two apart is what makes a live 3D view cheap. A viewer that already shows the
/// model compares this list against what it has: a component whose hash is unchanged only needs its
/// new placement applied, however far it moved, and only one that really changed shape is fetched
/// again.
///
/// As with `/scene.glb`, the components only have a place in space once the optical axis has been
/// traced, so that run happens here on a copy; the placement is the setup's own. The `analyzer`
/// parameter picks whose light is drawn when the model has more than one analyzer. The list names
/// the analyzer it followed, and the false colors `/scene/rays.glb` draws that analyzer's light in
/// if it holds several wavelengths.
///
/// The drawn light takes the same way: the list holds a digest of what `/scene/axis.glb` serves,
/// and, if `max_rays` is given, of what `/scene/rays.glb` serves for the same parameters. A viewer that names the digest in the address fetches the light again only when
/// it changed, so an edit that draws nothing new - another analyzer, an amplifier - redraws
/// nothing. The rays are traced for their digest only when asked for. The files digested are kept,
/// and fetched by their digest they are served as built here, without positioning the model again.
///
/// A model whose positioning stops part way is answered with the components placed before the
/// stop and a `notice` saying why; one that cannot be positioned at all, with an empty list and a
/// notice. That is a state of the model a viewer has to show, not a failed request.
#[utoipa::path(tag = "document",
    params(ManifestQuery),
    responses(
        (status = 200, description = "the drawable components of the model, or why there are none", body = SceneManifest),
        (status = 400, description = "the components could not be listed", body = ErrorResponse)
    )
)]
#[get("/scene/manifest")]
async fn get_scene_manifest(
    data: web::Data<AppState>,
    query: web::Query<ManifestQuery>,
) -> Result<impl Responder, BackEndErrorResponse> {
    // Only the positioning needs the live model: meshing and tracing its copy must not block every
    // other edit for as long as they take.
    let (run, analyzer, sources) = {
        let mut document = data.document.lock();
        let asked = analyzer_still_there(&document, query.analyzer);
        let analyzer = document
            .drawing_analyzer(asked)?
            .map(|(uid, info)| SceneAnalyzer {
                uid,
                name: info.display_name(),
            });
        let sources = drawn_light_sources(&document, asked)?;
        let run = document.positioning_run();
        drop(document);
        (run, analyzer, sources)
    };
    // The rays are only traced while a view asks for them.
    let rays = query
        .max_rays
        .map(|max_rays| drawn_rays(Some(max_rays), query.full_spectrum));
    let (manifest, drawn) = web::block(move || listed_scene(&run, sources.as_ref(), rays))
        .await
        .map_err(|e| OpossumError::Other(format!("the scene could not be listed: {e}")))??;
    *data.last_drawn_light.lock() = drawn;
    Ok(Json(SceneManifest {
        analyzer,
        ..manifest
    }))
}

/// Get what the positioning of the model found
///
/// This function answers what an editor shows of the placement without a 3D view: the
/// connections whose distance placed a node, why the positioning stopped part way, if it did, and
/// where it placed each node - what a node switched to an absolute position starts from. It is the
/// same positioning run the 3D view draws, made once per change of the model.
///
/// A distance into a node placed otherwise places nothing - into a reference taking the placement
/// of the node it refers to, into a node an earlier pass placed, or into one placed absolutely - so
/// an editor offers it only where the list names it or the node it leads into is unplaced. The
/// marks name the nodes the positioning lost the optical axis at, with the reason, the nodes it
/// left unplaced and every group holding one of them. The warnings are those the run logged, as why a source could
/// not be placed in front of what it feeds. A model without a source port cannot be positioned at
/// all; it lists no connections, no reason, no placements, no marks and no warnings: that is a
/// model still being built.
#[utoipa::path(tag = "document",
    responses(
        (status = 200, description = "what the positioning of the model found", body = PositioningSummary)
    )
)]
#[get("/positioning")]
async fn get_positioning(data: web::Data<AppState>) -> Json<PositioningSummary> {
    let mut document = data.document.lock();
    let Ok(run) = document.positioning_run() else {
        return Json(PositioningSummary::default());
    };
    let summary = PositioningSummary {
        connections_placing_by_distance: Some(connect_infos(
            document.scenery(),
            &run.connections_placing_by_distance(),
        )),
        stop_reason: run.positioned_scenery().err().map(|e| e.to_string()),
        placements: run
            .placements()
            .into_iter()
            .filter_map(|(uid, placement)| {
                placement.map(|placement| NodePlacement {
                    uid,
                    placement: placement.position,
                    anchor_inverted: placement.anchor_inverted,
                })
            })
            .collect(),
        marks: run.marks(),
        warnings: document.positioning_warnings(),
    };
    drop(document);
    Json(summary)
}

/// Get one component of the model as a 3D scene
///
/// This function returns a single component as a binary glTF (GLB) file, held at the coordinate
/// origin rather than where the setup puts it. Where it belongs is stated by `/scene/manifest`
/// instead, which is what lets a viewer move a component without fetching its geometry again.
///
/// No positioning run happens here: what a component looks like does not depend on where it ended
/// up. Its surfaces do have to be rebuilt first, though — see below.
#[utoipa::path(tag = "document",
    params(("uid" = Uuid, Path, description = "Uuid of the component to draw")),
    responses(
        (status = 200, description = "glTF binary of the component", body = Vec<u8>,
            content_type = GLB_MEDIA_TYPE),
        (status = 404, description = "no component of that uuid is drawn", body = ErrorResponse),
        (status = 400, description = "the component could not be drawn", body = ErrorResponse)
    )
)]
#[get("/scene/node/{uid}.glb")]
async fn get_scene_node(
    data: web::Data<AppState>,
    uid: web::Path<Uuid>,
) -> Result<impl Responder, BackEndErrorResponse> {
    // The lookup hands out a deep clone of the node, so the lock is gone again before the meshing
    // starts.
    let node = {
        let document = data.document.lock();
        document
            .scenery()
            .node_recursive(uid.into_inner())
            .map_err(|_| BackEndErrorResponse::not_found())?
            .0
    };
    let glb = glb_of_node(&*node)?.ok_or_else(BackEndErrorResponse::not_found)?;
    Ok(HttpResponse::Ok().content_type(GLB_MEDIA_TYPE).body(glb))
}

/// Get the optical axis of the model as a 3D scene
///
/// This function returns the path the optical axis takes through the model as lines in a binary
/// glTF (GLB) file, in the same world coordinates `/scene/manifest` places the components in. It is
/// the path the positioning run follows, one ray per source, so it shows how the setup is built up
/// and why each component sits where it does.
///
/// The axis is traced on a copy, leaving the document itself untouched; it is the setup's own,
/// whichever analyzer examines it. The axis is drawn up to every open output port it reaches and
/// up to every component the positioning lost it at; light that ends in a component without any
/// output port is not drawn into it. Asked for by the digest `/scene/manifest` named it by, the
/// axis that manifest built is served without positioning the model again.
#[utoipa::path(tag = "document",
    params(AxisQuery),
    responses(
        (status = 200, description = "glTF binary of the optical axis", body = Vec<u8>,
            content_type = GLB_MEDIA_TYPE),
        (status = 400, description = "the axis could not be traced", body = ErrorResponse)
    )
)]
#[get("/scene/axis.glb")]
async fn get_scene_axis(
    data: web::Data<AppState>,
    query: web::Query<AxisQuery>,
) -> Result<impl Responder, BackEndErrorResponse> {
    let built = data
        .last_drawn_light
        .lock()
        .axis
        .as_ref()
        .and_then(|axis| axis.named(query.v.as_deref()));
    let glb = if let Some(glb) = built {
        glb
    } else {
        // Bound first, so the document is unlocked before the axis is built.
        let run = data.document.lock().positioning_run()?;
        axis_glb(&run)?
    };
    Ok(HttpResponse::Ok().content_type(GLB_MEDIA_TYPE).body(glb))
}

/// Get the light of the model's sources as a 3D scene
///
/// This function traces the sources an analyzer defines through the model and returns the rays'
/// paths as lines in a binary glTF (GLB) file, in the same world coordinates `/scene/manifest`
/// places the components in. Light of a single wavelength is drawn in the color of that
/// wavelength; light of several in false colors from blue for the shortest to red for the longest,
/// which `/scene/manifest` names as its `spectrum`. Rays an aperture stops are drawn up to where
/// they stop.
///
/// The sources share `max_rays` rays, and each is coarsened to its share before the trace: its rays
/// are spread evenly over its cross section, and each shines one wavelength of its spectrum - or,
/// with `full_spectrum`, every wavelength, as in the analysis, from as many fewer start points. So a
/// source of millions of rays and many spectral samples costs no more than one of a few hundred,
/// while every wavelength of its spectrum is still drawn. Only the
/// primary path is traced; a ghost focus analyzer contributes its sources, not its reflections.
/// Without an analyzer whose light is rays - none at all, or an energy analysis - the file is
/// empty. The trace runs on a copy, off the request thread, and the `analyzer` parameter picks
/// which analyzer's sources to follow exactly as for `/scene/manifest`. Asked for by the digest
/// `/scene/manifest` named them by, the rays that manifest traced are served without positioning
/// the model or tracing its light again.
#[utoipa::path(tag = "document",
    params(RaysQuery),
    responses(
        (status = 200, description = "glTF binary of the traced rays", body = Vec<u8>,
            content_type = GLB_MEDIA_TYPE),
        (status = 400, description = "the rays could not be traced", body = ErrorResponse)
    )
)]
#[get("/scene/rays.glb")]
async fn get_scene_rays(
    data: web::Data<AppState>,
    query: web::Query<RaysQuery>,
) -> Result<impl Responder, BackEndErrorResponse> {
    let built = data
        .last_drawn_light
        .lock()
        .rays
        .as_ref()
        .and_then(|rays| rays.named(query.v.as_deref()));
    let glb = if let Some(glb) = built {
        glb
    } else {
        let light = {
            let mut document = data.document.lock();
            let analyzer = analyzer_still_there(&document, query.analyzer);
            // A model without light of its own is not positioned for it.
            let light = drawn_light_sources(&document, analyzer)?
                .map(|sources| OpmResult::Ok((document.positioning_run()?, sources)))
                .transpose()?;
            drop(document);
            light
        };
        traced_light(light, query.max_rays, query.full_spectrum).await?
    };
    Ok(HttpResponse::Ok().content_type(GLB_MEDIA_TYPE).body(glb))
}

#[utoipa::path(
    tag = "document",
    request_body(
        content = String,
        description = "OPM file as string",
        content_type = "text/plain",
    ),
    responses(
        (status = 200, description = "OPM file successfully parsed", body = LoadDocumentResponse),
        (status = 400, description = "Error parsing OPM file", body = ErrorResponse)
    )
)]
/// Load a document from an OPM file string
///
/// This function reads an OPM model from the given OPM file string and replaces the current
/// document.
#[put("")]
async fn put_document(
    data: web::Data<AppState>,
    opm_file_string: String,
) -> Result<Json<LoadDocumentResponse>, BackEndErrorResponse> {
    let mut document = data.document.lock();
    *document = OpmDocument::from_string(&opm_file_string)?;

    let name = document.scenery().node_attr().name().to_string();
    drop(document);
    data.clear_undo_history();
    Ok(Json(LoadDocumentResponse { name }))
}

/// Undo the last checkpointed document edit.
///
/// Pops the most recent entry off the undo history, reverses it, and pushes its own inverse onto
/// the redo history. Returns the concrete changes this made plus the resulting undo/redo availability.
#[utoipa::path(tag = "document",
    responses(
        (status = OK, description = "Undo applied", body = UndoRedoResponse),
        (status = 409, description = "Nothing to undo", body = ErrorResponse)
    )
)]
#[post("/undo")]
pub async fn undo_document(
    data: web::Data<AppState>,
) -> Result<Json<UndoRedoResponse>, BackEndErrorResponse> {
    let Some(command) = data.undo_stack.lock().pop_back() else {
        return Err(BackEndErrorResponse::new(409, "Opossum", "Nothing to undo"));
    };

    match apply_history_step(&data, command.clone()) {
        Ok((changes, jump, inverse)) => {
            data.redo_stack.lock().push_back(inverse);
            Ok(Json(UndoRedoResponse {
                changes,
                jump,
                can_undo: !data.undo_stack.lock().is_empty(),
                can_redo: true,
            }))
        }
        Err(err) => {
            data.undo_stack.lock().push_back(command);
            Err(err)
        }
    }
}
/// Clear the entire undo and redo history.
#[utoipa::path(tag = "document",
    responses((status = NO_CONTENT, description = "Undo history cleared successfully"))
)]
#[delete("/undo")]
async fn delete_undo_history(data: web::Data<AppState>) -> impl Responder {
    data.clear_undo_history();
    HttpResponse::NoContent().finish()
}
/// Runs one undo or redo step: describes `command` for the GUI and computes its [`JumpTarget`], then
/// applies it under a rollback guard, returning `(changes, jump, inverse)`. A step can map or unmap a
/// group's port, so the references keeping a copy of the ports are brought up to date afterwards.
fn apply_history_step(
    data: &AppState,
    command: Command,
) -> Result<(Vec<DocumentChange>, Option<JumpTarget>, Command), BackEndErrorResponse> {
    let mut document = data.document.lock();
    let changes = command.describe(&document)?;
    let jump = command.jump_target(document.scenery().node_attr().uuid());

    let inverse = if command.needs_rollback() {
        with_rollback(&mut document, |d| command.apply(d))?
    } else {
        command.apply(&mut document)?
    };
    document
        .scenery_mut()
        .graph_mut()
        .refresh_reference_ports()?;
    drop(document);
    Ok((changes, jump, inverse))
}

/// Redo the last undone document edit.
///
/// Symmetric to [`undo_document`]: pops from the redo history, applies it, and pushes its inverse
/// back onto the undo history.
#[utoipa::path(tag = "document",
    responses(
        (status = OK, description = "Redo applied", body = UndoRedoResponse),
        (status = 409, description = "Nothing to redo", body = ErrorResponse)
    )
)]
#[post("/redo")]
pub async fn redo_document(
    data: web::Data<AppState>,
) -> Result<Json<UndoRedoResponse>, BackEndErrorResponse> {
    let Some(command) = data.redo_stack.lock().pop_back() else {
        return Err(BackEndErrorResponse::new(409, "Opossum", "Nothing to redo"));
    };

    match apply_history_step(&data, command.clone()) {
        Ok((changes, jump, inverse)) => {
            data.undo_stack.lock().push_back(inverse);
            Ok(Json(UndoRedoResponse {
                changes,
                jump,
                can_undo: true,
                can_redo: !data.redo_stack.lock().is_empty(),
            }))
        }
        Err(err) => {
            data.redo_stack.lock().push_back(command);
            Err(err)
        }
    }
}

/// Record a canvas viewport change (pan/zoom of a tab) as its own undo step.
#[utoipa::path(tag = "document",
    request_body(content = ViewportChangeRequest, description = "The viewport before/after the gesture, whether it may coalesce, and whether it folds into the previous edit"),
    responses((status = NO_CONTENT, description = "Viewport change recorded"))
)]
#[post("/viewport_change")]
async fn post_viewport_change(
    data: web::Data<AppState>,
    body: web::Json<ViewportChangeRequest>,
) -> impl Responder {
    let ViewportChangeRequest {
        before,
        after,
        coalesce,
        merge_into_previous,
    } = body.into_inner();

    if before == after {
        return HttpResponse::NoContent().finish();
    }

    let before_graph_id = before.graph_id;
    let mut undo_stack = data.undo_stack.lock();
    if merge_into_previous && let Some(Command::Batch(commands)) = undo_stack.back_mut() {
        commands.push(Command::SetViewport(SetViewport {
            from: after,
            to: before,
            coalescing: coalesce,
        }));
        drop(undo_stack);
    } else if coalesce
        && let Some(Command::SetViewport(top)) = undo_stack.back_mut()
        && top.coalescing
        && top.to.graph_id == before_graph_id
    {
        top.from = after;
        drop(undo_stack);
        data.redo_stack.lock().clear();
    } else {
        drop(undo_stack);
        data.push_undo(Command::SetViewport(SetViewport {
            from: after,
            to: before,
            coalescing: coalesce,
        }));
    }
    HttpResponse::NoContent().finish()
}

/// Batch-update the GUI positions of several nodes/analyzers in one step.
#[utoipa::path(tag = "document",
    request_body(content = Vec<PositionUpdate>, description = "The nodes/analyzers to reposition"),
    responses((status = NO_CONTENT, description = "Positions updated"))
)]
#[patch("/positions")]
async fn patch_positions(
    data: web::Data<AppState>,
    body: web::Json<Vec<PositionUpdate>>,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let updates = body.into_inner();
    if updates.is_empty() {
        return Ok(HttpResponse::NoContent().finish());
    }

    let mut document = data.document.lock();
    let mut inverses = apply_position_updates(&mut document, updates)?;
    inverses.reverse();
    data.push_undo(Command::Batch(inverses));
    drop(document);

    Ok(HttpResponse::NoContent().finish())
}

/// Applies each position update to `document` in order, returning the inverse commands.
pub fn apply_position_updates(
    document: &mut OpmDocument,
    updates: Vec<PositionUpdate>,
) -> Result<Vec<Command>, BackEndErrorResponse> {
    let mut inverses = Vec::with_capacity(updates.len());
    for update in updates {
        match apply_one_position_update(document, &update) {
            Ok(inverse) => inverses.push(inverse),
            Err(err) => {
                for inverse in inverses.into_iter().rev() {
                    let _ = inverse.apply(document);
                }
                return Err(err);
            }
        }
    }
    Ok(inverses)
}

fn apply_one_position_update(
    document: &mut OpmDocument,
    update: &PositionUpdate,
) -> Result<Command, BackEndErrorResponse> {
    if update.is_optical {
        let new = UpdateNodeRequest {
            gui_position: Some(Some(update.gui_position)),
            ..Default::default()
        };
        let old = document
            .scenery()
            .with_node_attr(update.uuid, |node_attr| {
                capture_old_node_request(node_attr, &new)
            })?;
        let parent_group_id = document.scenery().parent_group_id_or_self(update.uuid)?;
        Command::PatchNode(Box::new(PatchNode {
            uuid: update.uuid,
            parent_group_id,
            old,
            new,
        }))
        .apply(document)
    } else {
        let old_pos = analyzer_mut_or_404(document, update.uuid)?
            .gui_position()
            .map_or((0., 0.), |p| (p.x, p.y));
        Command::RepositionAnalyzer(RepositionAnalyzer {
            id: update.uuid,
            old_pos,
            new_pos: update.gui_position,
        })
        .apply(document)
    }
}

/// Applies `mutate` to `document`, for a change that can fail halfway and must not be left half done.
///
/// # Returns
///
/// What `mutate` returns.
///
/// # Errors
///
/// Returns the error of `mutate`, after restoring the document as it was, or an error if the document
/// cannot be saved to or restored from a string.
pub fn with_rollback<T>(
    document: &mut OpmDocument,
    mutate: impl FnOnce(&mut OpmDocument) -> Result<T, BackEndErrorResponse>,
) -> Result<T, BackEndErrorResponse> {
    let backup = document.to_opm_file_string()?;
    match mutate(document) {
        Ok(value) => Ok(value),
        Err(err) => {
            *document = OpmDocument::from_string(&backup)?;
            Err(err)
        }
    }
}

/// Applies `mutate` to `document` like [`with_rollback`], and refuses the change, restoring the
/// document, if it leaves a reference unable to reach the node it refers to that could reach it
/// before (see [`NodeGroup::unresolvable_references`](opossum_core::nodes::NodeGroup::unresolvable_references)).
///
/// Every editor operation that adds nodes or moves them between groups runs through this, so no edit
/// can turn the model into one that cannot be analyzed. References that were broken already, as in an
/// old file, do not block an edit, so such a model can still be repaired. Undo and redo do not run
/// through this: they bring back a state the model already had.
///
/// # Returns
///
/// What `mutate` returns.
///
/// # Errors
///
/// Returns the error of `mutate`, or [`OpossumError::OpticGroup`] naming every reference the change
/// would leave unable to reach its target, after restoring the document as it was; or an error if
/// the document cannot be saved to or restored from a string.
pub fn with_references_kept_resolvable<T>(
    document: &mut OpmDocument,
    mutate: impl FnOnce(&mut OpmDocument) -> Result<T, BackEndErrorResponse>,
) -> Result<T, BackEndErrorResponse> {
    let unresolvable_before: Vec<Uuid> = document
        .scenery()
        .unresolvable_references()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    with_rollback(document, |document| {
        let value = mutate(document)?;
        let newly_unresolvable: Vec<String> = document
            .scenery()
            .unresolvable_references()
            .into_iter()
            .filter(|(id, _)| !unresolvable_before.contains(id))
            .map(|(_, problem)| problem)
            .collect();
        if newly_unresolvable.is_empty() {
            return Ok(value);
        }
        Err(OpossumError::OpticGroup(format!(
            "this change would leave references that cannot reach the node they refer to - move a reference together with its target:\n  - {}",
            newly_unresolvable.join("\n  - ")
        ))
        .into())
    })
}

#[utoipa::path(tag = "document", request_body(content = String,
    description = "Start a simulation run",
    content_type = "text/plain",
),
    responses((status = 200, description = "simulation sucessfully performed"))
)]
#[post("/simulate")]
async fn simulate(data: web::Data<AppState>, report_dir: String) -> impl Responder {
    let (tx, rx) = mpsc::channel(10);
    let mut document = data.document.lock().clone();

    web::block(move || {
        SENDER.with(|cell| {
            *cell.borrow_mut() = Some(tx);
        });
        match PathBuf::from_str(&report_dir) {
            Ok(report_dir) => {
                info!("Creating report directory: {}", report_dir.display());
                info!("Creating diagram files");
                opossum_reporter::create_scenery_svg(document.scenery(), &report_dir)
                    .unwrap_or_else(|e| warn!("{e}"));
                info!("Starting analysis");
                let analysis_reports = document.analyze();
                match analysis_reports {
                    Ok(reports) => {
                        info!("Generating report(s)");
                        for (report_nr, report) in reports.iter().enumerate() {
                            opossum_reporter::save_report(report, &report_dir, report_nr)
                                .unwrap_or_else(|e| warn!("{e}"));
                        }
                    }
                    Err(e) => {
                        error!("Error during analysis: {e}");
                    }
                }
            }
            Err(e) => {
                error!("Ill-formatted report directory: {e}");
            }
        }
        SENDER.with(|cell| {
            *cell.borrow_mut() = None;
        });
    })
    .await
    .ok();

    HttpResponse::Ok()
        .content_type("text/event-stream")
        .streaming(
            ReceiverStream::new(rx).map(|s| -> Result<actix_web::web::Bytes, Error> {
                Ok(actix_web::web::Bytes::from(format!("data: {s}\n\n")))
            }),
        )
}

pub fn config(cfg: &mut ServiceConfig<'_>) {
    cfg.service(get_document);
    cfg.service(put_document);
    cfg.service(delete_document);

    cfg.service(get_root_uuid);
    cfg.service(get_ambient_material);
    cfg.service(patch_ambient_material);
    cfg.service(get_positioning);
    cfg.service(get_scene);
    cfg.service(get_scene_manifest);
    cfg.service(get_scene_node);
    cfg.service(get_scene_axis);
    cfg.service(get_scene_rays);

    cfg.service(undo_document);
    cfg.service(delete_undo_history);
    cfg.service(redo_document);
    cfg.service(post_viewport_change);
    cfg.service(patch_positions);
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use crate::{app_state::AppState, undo::Command};
    use actix_web::{App, dev::Service, http::StatusCode, test, web::Data};
    use opossum_core::{
        meter,
        nodes::{ConnectionInfo, GraphDelta, create_node_ref},
        types::api_types::PositioningMark,
    };

    /// The medium of the setup is read and replaced through its endpoint, and the replacement is
    /// undone in one step that tells the GUI the medium changed.
    #[actix_web::test]
    async fn the_medium_of_the_setup_is_replaced_and_the_replacement_undone() {
        use opossum_core::refractive_index::RefrIndexConst;

        let app_state = Data::new(AppState::default());
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(get_ambient_material)
                .service(patch_ambient_material)
                .service(undo_document),
        )
        .await;
        let medium = async || -> Material {
            let req = test::TestRequest::get()
                .uri("/ambient_material")
                .to_request();
            test::read_body_json(app.call(req).await.unwrap()).await
        };
        assert_eq!(medium().await, Material::vacuum());

        let water = Material::new_draft(
            "water",
            None,
            None,
            RefrIndexConst::new(1.33).unwrap().into(),
        );
        let req = test::TestRequest::patch()
            .uri("/ambient_material")
            .insert_header((actix_web::http::header::CONTENT_TYPE, "application/ron"))
            .set_payload(ron::to_string(&water).unwrap())
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(medium().await, water);

        let req = test::TestRequest::post().uri("/undo").to_request();
        let undone: UndoRedoResponse = test::read_body_json(app.call(req).await.unwrap()).await;
        assert!(
            undone
                .changes
                .iter()
                .any(|change| matches!(change, DocumentChange::AmbientMaterialChanged))
        );
        assert_eq!(medium().await, Material::vacuum());
    }

    #[actix_web::test]
    async fn test_undo_redo_empty_stack_returns_409() {
        let app_state = Data::new(AppState::default());
        let app = test::init_service(
            App::new()
                .app_data(app_state)
                .service(undo_document)
                .service(redo_document),
        )
        .await;

        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);

        let req = test::TestRequest::post().uri("/redo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
    }

    /// Tests that adding a node, undoing (removing it), and redoing (restoring it)
    /// keeps the exact same UUID and emits matching DocumentChange events.
    #[actix_web::test]
    async fn test_undo_redo_restores_node_with_same_uuid() {
        let app_state = Data::new(AppState::default());

        let node_ref = create_node_ref("dummy").unwrap();
        let (node_uuid, delta) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let (uuid, delta) = document
                .scenery_mut()
                .with_group_node_mut(root_id, |g| g.add_node_ref_with_delta(node_ref))
                .unwrap()
                .unwrap();
            (uuid, delta)
        };
        app_state.push_undo(Command::UndoGraph(Box::new(delta)));
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(node_uuid)
                .is_ok()
        );

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(undo_document)
                .service(redo_document),
        )
        .await;

        // Undo removes the node.
        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;
        assert!(!body.can_undo);
        assert!(body.can_redo);
        assert_eq!(body.changes.len(), 1);
        assert!(matches!(
            &body.changes[0],
            opossum_core::types::api_types::DocumentChange::NodeRemoved { uuid, .. }
                if *uuid == node_uuid
        ));
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(node_uuid)
                .is_err()
        );

        // Redo restores it under the exact same uuid.
        let req = test::TestRequest::post().uri("/redo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;
        assert!(body.can_undo);
        assert!(!body.can_redo);
        assert!(
            app_state
                .document
                .lock()
                .scenery()
                .node_recursive(node_uuid)
                .is_ok()
        );
    }

    #[actix_web::test]
    async fn test_patch_positions_is_one_undo_step_for_multiple_nodes() {
        let app_state = Data::new(AppState::default());

        let (root_id, node_a, node_b) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();
            let a = scenery
                .with_group_node_mut(root_id, |g| {
                    g.add_node_ref(create_node_ref("dummy").unwrap())
                })
                .unwrap()
                .unwrap();
            let b = scenery
                .with_group_node_mut(root_id, |g| {
                    g.add_node_ref(create_node_ref("dummy").unwrap())
                })
                .unwrap()
                .unwrap();
            (root_id, a, b)
        };
        let _ = root_id;

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_positions)
                .service(undo_document),
        )
        .await;

        let updates = vec![
            opossum_core::types::api_types::PositionUpdate {
                uuid: node_a,
                is_optical: true,
                gui_position: (10.0, 20.0),
            },
            opossum_core::types::api_types::PositionUpdate {
                uuid: node_b,
                is_optical: true,
                gui_position: (30.0, 40.0),
            },
        ];
        let req = test::TestRequest::patch()
            .uri("/positions")
            .set_json(&updates)
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
        assert_eq!(app_state.undo_stack.lock().len(), 1);

        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;
        assert!(!body.can_undo);
        assert_eq!(body.changes.len(), 2);
    }

    #[actix_web::test]
    async fn test_patch_positions_rolls_back_on_partial_failure() {
        use opossum_core::{nodes::Dummy, types::api_types::PositionUpdate};
        use uuid::Uuid;

        let app_state = Data::new(AppState::default());
        let node_a = {
            let mut document = app_state.document.lock();
            document.scenery_mut().add_node(Dummy::default()).unwrap()
        };
        let original = app_state
            .document
            .lock()
            .scenery()
            .with_node_attr(node_a, |attr| attr.gui_position().map(|p| (p.x, p.y)))
            .unwrap();

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_positions),
        )
        .await;

        let updates = vec![
            PositionUpdate {
                uuid: node_a,
                is_optical: true,
                gui_position: (10.0, 20.0),
            },
            PositionUpdate {
                uuid: Uuid::new_v4(),
                is_optical: true,
                gui_position: (30.0, 40.0),
            },
        ];
        let req = test::TestRequest::patch()
            .uri("/positions")
            .set_json(&updates)
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert!(
            !resp.status().is_success(),
            "a batch with an unresolvable update must fail"
        );

        let after = app_state
            .document
            .lock()
            .scenery()
            .with_node_attr(node_a, |attr| attr.gui_position().map(|p| (p.x, p.y)))
            .unwrap();
        assert_eq!(
            after, original,
            "the already-applied first update must be unwound when the batch fails"
        );
        assert!(
            app_state.undo_stack.lock().is_empty(),
            "a failed position batch must push no undo entry"
        );
    }

    #[actix_web::test]
    async fn test_undo_group_conversion_restores_internal_and_boundary_connections() {
        use opossum_core::{
            meter, nodes::Dummy, nodes::NodeGroup, types::api_types::ConvertToGroupRequest,
        };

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
                .service(undo_document),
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
        assert_ne!(group_id, root_id, "node_a must now be inside a new group");

        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "undo of the group conversion must not error"
        );

        let document = app_state.document.lock();
        assert!(
            document.scenery().node_recursive(group_id).is_err(),
            "group node must be gone after undo"
        );
        assert!(document.scenery().node_recursive(node_a).is_ok());
        assert!(document.scenery().node_recursive(node_b).is_ok());
        assert!(document.scenery().node_recursive(node_c).is_ok());

        let connections = document
            .scenery()
            .with_group_node(root_id, NodeGroup::connections)
            .unwrap();
        assert_eq!(connections.len(), 2, "both connections must be restored");
        assert!(
            connections
                .iter()
                .any(|c| c.src_id == node_a && c.target_id == node_b),
            "the formerly-internal a->b connection must be restored"
        );
        assert!(
            connections
                .iter()
                .any(|c| c.src_id == node_b && c.target_id == node_c),
            "the formerly-boundary-crossing b->c connection must be restored"
        );
    }

    /// Regression test for rollback on multi-step undo failure using GraphDelta.
    #[actix_web::test]
    async fn test_failed_undo_rolls_back_partial_mutation() {
        use opossum_core::nodes::Dummy;
        use uuid::Uuid;

        let app_state = Data::new(AppState::default());
        let (root_id, node_x, node_y) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();
            let node_x = scenery.add_node(Dummy::default()).unwrap();
            let node_y = scenery.add_node(Dummy::default()).unwrap();
            (root_id, node_x, node_y)
        };

        let before = app_state.document.lock().to_opm_file_string().unwrap();

        // Step 1 succeeds (undoing NodesDisconnected connects the nodes); step 2 is guaranteed to
        // fail (undoing NodesConnected tries to disconnect a connection that doesn't exist).
        app_state.push_undo(Command::Batch(vec![
            Command::UndoGraph(Box::new(GraphDelta::NodesDisconnected {
                group_id: root_id,
                connection: ConnectionInfo {
                    src_id: node_x,
                    src_port: "output_1".to_string(),
                    target_id: node_y,
                    target_port: "input_1".to_string(),
                    distance: meter!(0.1),
                },
            })),
            Command::UndoGraph(Box::new(GraphDelta::NodesConnected {
                group_id: root_id,
                connection: ConnectionInfo {
                    src_id: Uuid::new_v4(),
                    src_port: "output_1".to_string(),
                    target_id: Uuid::new_v4(),
                    target_port: "input_1".to_string(),
                    distance: meter!(0.1),
                },
                displaced_port_mappings: Vec::new(),
            })),
        ]));

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(undo_document),
        )
        .await;
        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert!(
            !resp.status().is_success(),
            "the crafted second step must fail"
        );

        let after = app_state.document.lock().to_opm_file_string().unwrap();
        assert_eq!(
            before, after,
            "a failed undo must leave the document exactly as it was, including undoing the first \
             sub-command's already-applied effect"
        );
        assert_eq!(
            app_state.undo_stack.lock().len(),
            1,
            "a failed undo must keep its command on the undo stack, not silently drop it"
        );
        assert!(
            app_state.redo_stack.lock().is_empty(),
            "a failed undo must not push anything onto the redo stack"
        );
    }

    /// Companion to `test_failed_undo_rolls_back_partial_mutation` for the redo path:
    /// a redo whose command fails partway must roll the document back and keep its entry on the redo stack.
    #[actix_web::test]
    async fn test_failed_redo_restores_command_to_redo_stack() {
        use opossum_core::nodes::Dummy;
        use uuid::Uuid;

        let app_state = Data::new(AppState::default());
        let (root_id, node_x, node_y) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();
            let node_x = scenery.add_node(Dummy::default()).unwrap();
            let node_y = scenery.add_node(Dummy::default()).unwrap();
            (root_id, node_x, node_y)
        };

        let before = app_state.document.lock().to_opm_file_string().unwrap();

        // Step 1 succeeds (NodesConnected connects node_x and node_y); step 2 fails
        // (NodesDisconnected tries to disconnect a nonexistent node).
        app_state.redo_stack.lock().push_back(Command::Batch(vec![
            Command::RedoGraph(Box::new(GraphDelta::NodesConnected {
                group_id: root_id,
                connection: ConnectionInfo {
                    src_id: node_x,
                    src_port: "output_1".to_string(),
                    target_id: node_y,
                    target_port: "input_1".to_string(),
                    distance: meter!(0.1),
                },
                displaced_port_mappings: Vec::new(),
            })),
            Command::RedoGraph(Box::new(GraphDelta::NodesDisconnected {
                group_id: root_id,
                connection: ConnectionInfo {
                    src_id: Uuid::new_v4(),
                    src_port: "output_1".to_string(),
                    target_id: Uuid::new_v4(),
                    target_port: "input_1".to_string(),
                    distance: meter!(0.1),
                },
            })),
        ]));

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(redo_document),
        )
        .await;
        let req = test::TestRequest::post().uri("/redo").to_request();
        let resp = app.call(req).await.unwrap();
        assert!(
            !resp.status().is_success(),
            "the crafted second step must fail"
        );

        let after = app_state.document.lock().to_opm_file_string().unwrap();
        assert_eq!(
            before, after,
            "a failed redo must leave the document exactly as it was"
        );
        assert_eq!(
            app_state.redo_stack.lock().len(),
            1,
            "a failed redo must keep its command on the redo stack, not silently drop it"
        );
        assert!(
            app_state.undo_stack.lock().is_empty(),
            "a failed redo must not push anything onto the undo stack"
        );
    }

    #[actix_web::test]
    async fn test_undo_remove_port_map_refreshes_group_and_parent() {
        use opossum_core::{
            meter,
            nodes::{Dummy, NodeGroup},
        };

        let app_state = Data::new(AppState::default());
        let (root_id, group_id) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();

            let mut group = NodeGroup::new("inner group");
            let n1 = group.add_node(Dummy::default()).unwrap();
            group.map_input_port(n1, "input_1", "ext_in_1").unwrap();
            let group_id = scenery.add_node(group).unwrap();

            let ext_node_a = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(ext_node_a, "output_1", group_id, "ext_in_1", meter!(0.1))
                .unwrap();
            (root_id, group_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(crate::nodes::port_mappings::remove_port_map)
                .service(undo_document),
        )
        .await;

        let req = test::TestRequest::delete()
            .uri(&format!(
                "/{group_id}/port_mappings?external_port_name=ext_in_1&port_type=Input"
            ))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;
        assert!(
            body.changes.iter().any(|c| matches!(
                c,
                opossum_core::types::api_types::DocumentChange::GraphNeedsRefresh { graph_id, .. }
                    if *graph_id == root_id
            )),
            "expected a GraphNeedsRefresh targeting the parent (root) scenery, got: {:?}",
            body.changes
        );
        assert!(
            body.changes.iter().any(|c| matches!(
                c,
                opossum_core::types::api_types::DocumentChange::GraphNeedsRefresh { graph_id, .. }
                    if *graph_id == group_id
            )),
            "expected a GraphNeedsRefresh targeting the group's own tab too (mapped_ports lives there), got: {:?}",
            body.changes
        );
    }

    #[actix_web::test]
    async fn test_undo_remove_port_map_does_not_report_duplicate_tab_changes() {
        use opossum_core::{
            meter,
            nodes::{Dummy, NodeGroup},
            types::api_types::DocumentChange,
        };

        let app_state = Data::new(AppState::default());
        let (root_id, group_id) = {
            let mut document = app_state.document.lock();
            let root_id = document.scenery().node_attr().uuid();
            let scenery = document.scenery_mut();

            let mut group = NodeGroup::new("inner group");
            let n1 = group.add_node(Dummy::default()).unwrap();
            group.map_input_port(n1, "input_1", "ext_in_1").unwrap();
            let group_id = scenery.add_node(group).unwrap();

            let ext_node_a = scenery.add_node(Dummy::default()).unwrap();
            scenery
                .connect_nodes(ext_node_a, "output_1", group_id, "ext_in_1", meter!(0.1))
                .unwrap();
            (root_id, group_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(crate::nodes::port_mappings::remove_port_map)
                .service(undo_document),
        )
        .await;

        let req = test::TestRequest::delete()
            .uri(&format!(
                "/{group_id}/port_mappings?external_port_name=ext_in_1&port_type=Input"
            ))
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;

        let refresh_count = body
            .changes
            .iter()
            .filter(|c| matches!(c, DocumentChange::GraphNeedsRefresh { graph_id, .. } if *graph_id == root_id))
            .count();
        assert_eq!(
            refresh_count, 1,
            "expected exactly one GraphNeedsRefresh for the parent tab, got: {:?}",
            body.changes
        );
        assert!(
            !body.changes.iter().any(|c| matches!(
                c,
                DocumentChange::EdgeAdded { graph_id, .. }
                    | DocumentChange::EdgeRemoved { graph_id, .. }
                    | DocumentChange::EdgeUpdated { graph_id, .. }
                    | DocumentChange::NodeAdded { graph_id, .. }
                    | DocumentChange::NodeRemoved { graph_id, .. }
                    | DocumentChange::NodePatched { graph_id, .. }
                    if *graph_id == root_id
            )),
            "a change already covered by the GraphNeedsRefresh must not also appear separately, got: {:?}",
            body.changes
        );
    }

    #[actix_web::test]
    async fn test_viewport_change_undo_redo_round_trip() {
        use opossum_core::types::api_types::{DocumentChange, Viewport, ViewportChangeRequest};

        let app_state = Data::new(AppState::default());
        let graph_id = app_state.document.lock().scenery().node_attr().uuid();

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_viewport_change)
                .service(undo_document)
                .service(redo_document),
        )
        .await;

        let before = Viewport {
            graph_id,
            zoom: 1.0,
            shift: (0.0, 0.0),
        };
        let after = Viewport {
            graph_id,
            zoom: 2.0,
            shift: (50.0, -10.0),
        };

        let req = test::TestRequest::post()
            .uri("/viewport_change")
            .set_json(&ViewportChangeRequest {
                before,
                after,
                coalesce: false,
                merge_into_previous: false,
            })
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );

        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;
        assert!(
            matches!(
                body.changes.as_slice(),
                [DocumentChange::ViewportChanged { graph_id: g, zoom, shift }]
                    if *g == graph_id && (*zoom - 1.0).abs() < f64::EPSILON && *shift == (0.0, 0.0)
            ),
            "undo must move the camera back to `before`, got {:?}",
            body.changes
        );

        let req = test::TestRequest::post().uri("/redo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;
        assert!(
            matches!(
                body.changes.as_slice(),
                [DocumentChange::ViewportChanged { graph_id: g, zoom, shift }]
                    if *g == graph_id && (*zoom - 2.0).abs() < f64::EPSILON && *shift == (50.0, -10.0)
            ),
            "redo must move the camera forward to `after`, got {:?}",
            body.changes
        );
    }

    #[actix_web::test]
    async fn test_viewport_change_coalesces_consecutive_camera_moves() {
        use opossum_core::types::api_types::{DocumentChange, Viewport, ViewportChangeRequest};

        let app_state = Data::new(AppState::default());
        let graph_id = app_state.document.lock().scenery().node_attr().uuid();
        let vp = |zoom: f64| Viewport {
            graph_id,
            zoom,
            shift: (0.0, 0.0),
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_viewport_change)
                .service(undo_document),
        )
        .await;

        for (before, after) in [(vp(1.0), vp(1.5)), (vp(1.5), vp(2.0)), (vp(2.0), vp(2.5))] {
            let req = test::TestRequest::post()
                .uri("/viewport_change")
                .set_json(&ViewportChangeRequest {
                    before,
                    after,
                    coalesce: true,
                    merge_into_previous: false,
                })
                .to_request();
            assert_eq!(
                app.call(req).await.unwrap().status(),
                StatusCode::NO_CONTENT
            );
        }
        assert_eq!(
            app_state.undo_stack.lock().len(),
            1,
            "the whole burst must be a single undo step, not one per tick"
        );

        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;
        assert!(
            matches!(
                body.changes.as_slice(),
                [DocumentChange::ViewportChanged { zoom, .. }] if (*zoom - 1.0).abs() < f64::EPSILON
            ),
            "one undo must return to the pre-burst viewport, got {:?}",
            body.changes
        );
        assert!(
            !body.can_undo,
            "the burst was a single step, so nothing left to undo"
        );
    }

    #[actix_web::test]
    async fn test_viewport_change_does_not_coalesce_across_gesture_types() {
        use opossum_core::types::api_types::{Viewport, ViewportChangeRequest};

        let app_state = Data::new(AppState::default());
        let graph_id = app_state.document.lock().scenery().node_attr().uuid();
        let vp = |zoom: f64, x: f64| Viewport {
            graph_id,
            zoom,
            shift: (x, 0.0),
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_viewport_change),
        )
        .await;

        for (before, after, coalesce) in [
            (vp(1.0, 0.0), vp(2.0, 0.0), true),
            (vp(2.0, 0.0), vp(2.0, 100.0), false),
            (vp(2.0, 100.0), vp(2.0, 200.0), false),
        ] {
            let req = test::TestRequest::post()
                .uri("/viewport_change")
                .set_json(&ViewportChangeRequest {
                    before,
                    after,
                    coalesce,
                    merge_into_previous: false,
                })
                .to_request();
            assert_eq!(
                app.call(req).await.unwrap().status(),
                StatusCode::NO_CONTENT
            );
        }
        assert_eq!(
            app_state.undo_stack.lock().len(),
            3,
            "different gesture types (zoom, pan, pan) must each be their own undo step"
        );
    }

    #[actix_web::test]
    async fn test_viewport_change_merges_into_preceding_position_batch() {
        use opossum_core::{
            nodes::Dummy,
            types::api_types::{DocumentChange, PositionUpdate, Viewport, ViewportChangeRequest},
        };

        let app_state = Data::new(AppState::default());
        let (graph_id, node_id) = {
            let mut document = app_state.document.lock();
            let graph_id = document.scenery().node_attr().uuid();
            let node_id = document.scenery_mut().add_node(Dummy::default()).unwrap();
            (graph_id, node_id)
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(patch_positions)
                .service(post_viewport_change)
                .service(undo_document),
        )
        .await;

        let req = test::TestRequest::patch()
            .uri("/positions")
            .set_json(vec![PositionUpdate {
                uuid: node_id,
                is_optical: true,
                gui_position: (123.0, 456.0),
            }])
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );

        let req = test::TestRequest::post()
            .uri("/viewport_change")
            .set_json(&ViewportChangeRequest {
                before: Viewport {
                    graph_id,
                    zoom: 1.0,
                    shift: (0.0, 0.0),
                },
                after: Viewport {
                    graph_id,
                    zoom: 2.0,
                    shift: (10.0, 20.0),
                },
                coalesce: false,
                merge_into_previous: true,
            })
            .to_request();
        assert_eq!(
            app.call(req).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );

        assert_eq!(
            app_state.undo_stack.lock().len(),
            1,
            "the fit must fold into the position batch, not become a second undo step"
        );

        let req = test::TestRequest::post().uri("/undo").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: UndoRedoResponse = test::read_body_json(resp).await;
        assert!(
            body.changes
                .iter()
                .any(|c| matches!(c, DocumentChange::ViewportChanged { .. })),
            "undo must revert the fit, got {:?}",
            body.changes
        );
        assert!(
            body.changes
                .iter()
                .any(|c| matches!(c, DocumentChange::NodePatched { .. })),
            "undo must revert the reposition, got {:?}",
            body.changes
        );
        assert!(
            !body.can_undo,
            "both were one step, so nothing left to undo"
        );
    }

    #[actix_web::test]
    async fn test_get_root_uuid() {
        let app_state = Data::new(AppState::default());
        let expected_uuid = app_state.document.lock().scenery().node_attr().uuid();

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(get_root_uuid),
        )
        .await;

        let req = test::TestRequest::get().uri("/root_uuid").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let root_uuid: uuid::Uuid = test::read_body_json(resp).await;
        assert_eq!(root_uuid, expected_uuid);
    }

    /// A backend state holding a model with a single lens behind a source port, which a ray-trace
    /// analyzer defines — enough to draw. The lens is the model's first node.
    fn state_with_a_lens() -> Data<AppState> {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            light::lightdata::ray_data_builder::RayDataBuilder,
            millimeter,
            nodes::{Lens, NodeGroup, SourcePort},
        };

        let mut scenery = NodeGroup::default();
        let lens = scenery.add_node(Lens::default()).unwrap();
        let source = scenery.add_node(SourcePort::default()).unwrap();
        scenery
            .connect_nodes(source, "output_1", lens, "input_1", millimeter!(50.0))
            .unwrap();
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = document;
        app_state
    }

    /// Analyze the model of `app_state` two more ways, each of them defining its source port.
    ///
    /// # Returns
    ///
    /// The analyzer added last, a ray trace.
    fn analyze_two_more_ways(app_state: &Data<AppState>) -> Uuid {
        use opossum_core::{
            analyzers::{AnalyzerType, GhostFocusConfig, RayTraceConfig},
            light::lightdata::ray_data_builder::RayDataBuilder,
        };

        let mut document = app_state.document.lock();
        let source = document.scenery().find_source_ports().unwrap()[0];
        let mut ghost_focus = GhostFocusConfig::default();
        ghost_focus.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::GhostFocus(ghost_focus));
        let mut ray_trace = RayTraceConfig::default();
        ray_trace.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(ray_trace))
    }

    /// Ask a state for its 3D view.
    async fn request_scene(
        app_state: &Data<AppState>,
        query: &str,
    ) -> actix_web::dev::ServiceResponse {
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(get_scene)),
        )
        .await;
        let req = test::TestRequest::get()
            .uri(&format!("/document/scene.glb{query}"))
            .to_request();
        app.call(req).await.unwrap()
    }

    /// The 3D view of a model is a plain glTF binary, so that any viewer can open it.
    #[actix_web::test]
    async fn the_scene_of_a_model_is_a_gltf_binary() {
        let resp = request_scene(&state_with_a_lens(), "").await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(actix_web::http::header::CONTENT_TYPE)
                .unwrap(),
            GLB_MEDIA_TYPE
        );
        let body = test::read_body(resp).await;
        assert!(body.starts_with(b"glTF"));
    }

    /// A model with nothing in it has no source port to place it from, so it cannot be exported,
    /// and the answer says why.
    #[actix_web::test]
    async fn the_scene_of_an_empty_model_is_refused_with_the_reason() {
        let resp = request_scene(&Data::new(AppState::default()), "").await;

        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let error: ErrorResponse = test::read_body_json(resp).await;
        assert!(
            error.message.contains("no source port"),
            "{}",
            error.message
        );
    }

    /// Ask a state for the optical axis of its model.
    async fn request_axis(
        app_state: &Data<AppState>,
        query: &str,
    ) -> actix_web::dev::ServiceResponse {
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(get_scene_axis)),
        )
        .await;
        let req = test::TestRequest::get()
            .uri(&format!("/document/scene/axis.glb{query}"))
            .to_request();
        app.call(req).await.unwrap()
    }

    /// The axis runs from the source through the lens to its open output, drawn as lines.
    #[actix_web::test]
    async fn the_axis_of_a_model_is_drawn_as_lines() {
        let resp = request_axis(&state_with_a_lens(), "").await;

        assert_eq!(resp.status(), StatusCode::OK);
        let body = test::read_body(resp).await;
        assert!(body.starts_with(b"glTF"));
        assert!(
            body.windows(br#""mode":1"#.len())
                .any(|window| window == br#""mode":1"#),
            "the axis is drawn as LINES"
        );
    }

    /// Ask a state for the traced rays of its model.
    async fn request_rays(
        app_state: &Data<AppState>,
        query: &str,
    ) -> actix_web::dev::ServiceResponse {
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(get_scene_rays)),
        )
        .await;
        let req = test::TestRequest::get()
            .uri(&format!("/document/scene/rays.glb{query}"))
            .to_request();
        app.call(req).await.unwrap()
    }

    /// A source of 721 rays at 1000 nm in front of a lens, traced by a ray-trace analyzer.
    fn state_with_a_traced_source() -> Data<AppState> {
        use opossum_core::{joule, millimeter, nodes::round_collimated_ray_builder};

        state_tracing(round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 15).unwrap())
    }

    /// The given source in front of a lens, traced by a ray-trace analyzer.
    fn state_tracing(
        builder: opossum_core::light::lightdata::ray_data_builder::RayDataBuilder,
    ) -> Data<AppState> {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            millimeter,
            nodes::{Lens, NodeGroup, SourcePort},
        };

        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default()).unwrap();
        let lens = scenery.add_node(Lens::default()).unwrap();
        scenery
            .connect_nodes(source, "output_1", lens, "input_1", millimeter!(100.0))
            .unwrap();
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, builder);
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = document;
        app_state
    }

    /// A state whose model feeds a lens from a source, and a reference to the lens from a source
    /// with an automatic position 50 mm in front of it, traced by a ray trace analyzer.
    ///
    /// # Returns
    ///
    /// The state, the uuid of the model's root group and the pairs of source and target of the
    /// connections whose distance places a node: both.
    pub(crate) fn state_with_a_source_in_front_of_a_reference()
    -> (Data<AppState>, Uuid, Vec<(Uuid, Uuid)>) {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            core_optics::{OpticNode, node_attr::NodePositioning},
            light::lightdata::ray_data_builder::RayDataBuilder,
            millimeter,
            nodes::{Lens, NodeGroup, NodeReference, SourcePort},
        };

        let mut scenery = NodeGroup::default();
        let first = scenery.add_node(SourcePort::default()).unwrap();
        let lens = scenery.add_node(Lens::default()).unwrap();
        let reference = NodeReference::from_node(&scenery.node(lens).unwrap()).unwrap();
        let reference = scenery.add_node(reference).unwrap();
        let mut second = SourcePort::default();
        second
            .set_positioning(NodePositioning::Automatic(None))
            .unwrap();
        let second = scenery.add_node(second).unwrap();
        scenery
            .connect_nodes(first, "output_1", lens, "input_1", millimeter!(100.0))
            .unwrap();
        scenery
            .connect_nodes(second, "output_1", reference, "input_1", millimeter!(50.0))
            .unwrap();
        let root = scenery.node_attr().uuid();
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        for source in [first, second] {
            config.map_source(source, RayDataBuilder::default());
        }
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = document;
        (app_state, root, vec![(first, lens), (second, reference)])
    }

    /// A state whose model holds a source, a group of one dummy with its input and output mapped,
    /// a 0° mirror and a reference to the group, nothing connected, traced by a ray trace
    /// analyzer.
    ///
    /// # Arguments
    ///
    /// * `reference_inverted` - whether the reference passes the group backwards.
    ///
    /// # Returns
    ///
    /// The state, the uuid of the model's root group, and the uuids of the source, the group, the
    /// mirror and the reference.
    pub(crate) fn state_with_a_reference_to_a_group(
        reference_inverted: bool,
    ) -> (Data<AppState>, Uuid, [Uuid; 4]) {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            core_optics::OpticNode,
            light::lightdata::ray_data_builder::RayDataBuilder,
            nodes::{Dummy, NodeGroup, NodeReference, SourcePort, ThinMirror},
        };

        let mut group = NodeGroup::new("group");
        let inner = group.add_node(Dummy::default()).unwrap();
        group.map_input_port(inner, "input_1", "input_1").unwrap();
        group
            .map_output_port(inner, "output_1", "output_1")
            .unwrap();
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default()).unwrap();
        let group = scenery.add_node(group).unwrap();
        let mirror = scenery.add_node(ThinMirror::default()).unwrap();
        let mut reference = NodeReference::from_node(&scenery.node(group).unwrap()).unwrap();
        reference.set_inverted(reference_inverted).unwrap();
        let reference = scenery.add_node(reference).unwrap();
        let root = scenery.node_attr().uuid();
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = document;
        (app_state, root, [source, group, mirror, reference])
    }

    /// Ask a state what the positioning of its model found.
    async fn request_positioning(app_state: &Data<AppState>) -> PositioningSummary {
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(get_positioning)),
        )
        .await;
        let req = test::TestRequest::get()
            .uri("/document/positioning")
            .to_request();
        test::read_body_json(app.call(req).await.unwrap()).await
    }

    /// The source and target of every connection `summary` lists as placing a node.
    fn placing_pairs(summary: &PositioningSummary) -> Vec<(Uuid, Uuid)> {
        let mut pairs: Vec<(Uuid, Uuid)> = summary
            .connections_placing_by_distance
            .iter()
            .flatten()
            .map(|c| (c.src_uuid(), c.target_uuid()))
            .collect();
        pairs.sort();
        pairs
    }

    /// The positioning lists the connections whose distance placed a node, marked when they lead
    /// into a reference: here the one into the lens, and the one into the reference that the
    /// automatic source stands in front of. It did not stop.
    #[actix_web::test]
    async fn the_positioning_lists_the_connections_placing_a_node_by_distance() {
        let (app_state, _, mut expected) = state_with_a_source_in_front_of_a_reference();

        let summary = request_positioning(&app_state).await;

        expected.sort();
        assert_eq!(placing_pairs(&summary), expected);
        assert!(
            summary
                .connections_placing_by_distance
                .iter()
                .flatten()
                .any(opossum_core::types::api_types::ConnectInfo::targets_reference)
        );
        assert_eq!(summary.stop_reason, None);
    }

    /// A positioning that stops part way still lists the connections that placed a node before
    /// it stopped, next to the reason why: here the one into a forward reference, ahead of a
    /// component passed twice in a row, which no ray can follow.
    #[actix_web::test]
    async fn the_positioning_lists_the_connections_placed_before_a_stop() {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            light::lightdata::ray_data_builder::RayDataBuilder,
            millimeter,
            nodes::{Dummy, NodeGroup, NodeReference, SourcePort},
        };

        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default()).unwrap();
        let lens = scenery.add_node(Dummy::new("lens")).unwrap();
        let ahead = NodeReference::from_node(&scenery.node(lens).unwrap()).unwrap();
        let ahead = scenery.add_node(ahead).unwrap();
        let window = scenery.add_node(Dummy::new("window")).unwrap();
        let again = NodeReference::from_node(&scenery.node(window).unwrap()).unwrap();
        let again = scenery.add_node(again).unwrap();
        let screen = scenery.add_node(Dummy::new("screen")).unwrap();
        for (from, to, mm) in [
            (source, ahead, 100.0),
            (ahead, window, 50.0),
            (window, again, 10.0),
            (again, screen, 10.0),
        ] {
            scenery
                .connect_nodes(from, "output_1", to, "input_1", millimeter!(mm))
                .unwrap();
        }
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = document;

        let summary = request_positioning(&app_state).await;

        let reason = summary.stop_reason.clone().expect("the positioning stops");
        assert!(reason.contains("passed twice"), "{reason}");
        assert!(placing_pairs(&summary).contains(&(source, ahead)));
    }

    /// The positioning hands out the warnings it logged: here why an automatic source cannot stand
    /// in front of the absolutely placed group it feeds.
    #[actix_web::test]
    async fn the_positioning_tells_its_warnings() {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            core_optics::{OpticNode, node_attr::NodePositioning},
            light::lightdata::ray_data_builder::RayDataBuilder,
            millimeter,
            nodes::{Dummy, NodeGroup, SourcePort},
            utils::geom_transformation::Isometry,
        };
        crate::sse_logger::init_logger();
        let mut group = NodeGroup::new("group");
        let inner = group.add_node(Dummy::default()).unwrap();
        group.map_input_port(inner, "input_1", "input_1").unwrap();
        group
            .set_positioning(NodePositioning::Absolute(
                Isometry::new_along_z(millimeter!(100.0)).unwrap(),
            ))
            .unwrap();
        let mut source = SourcePort::default();
        source
            .set_positioning(NodePositioning::Automatic(None))
            .unwrap();
        let mut scenery = NodeGroup::default();
        let group = scenery.add_node(group).unwrap();
        let source = scenery.add_node(source).unwrap();
        scenery
            .connect_nodes(source, "output_1", group, "input_1", millimeter!(50.0))
            .unwrap();
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = document;

        let summary = request_positioning(&app_state).await;
        assert!(
            summary
                .warnings
                .iter()
                .any(|w| w.contains("no surface at port")),
            "{:?}",
            summary.warnings
        );
    }

    /// The positioning tells where it placed each node: here the lens, 100 mm along the axis of
    /// the source in the origin.
    #[actix_web::test]
    async fn the_positioning_tells_where_it_placed_each_node() {
        let (app_state, _, placing) = state_with_a_source_in_front_of_a_reference();
        let (_, lens) = placing[0];

        let summary = request_positioning(&app_state).await;

        let lens_at = summary
            .placements
            .iter()
            .find(|placed| placed.uid == lens)
            .expect("the lens is placed")
            .placement
            .translation();
        assert!((lens_at.z.value - 0.1).abs() < 1e-12, "{lens_at:?}");
    }

    /// A model that cannot be positioned at all, for lack of a source port, is still being built:
    /// it lists no connections, and no reason either.
    #[actix_web::test]
    async fn a_model_that_cannot_be_positioned_lists_nothing() {
        let (app_state, _, _) = state_with_a_source_in_front_of_a_reference();
        {
            let mut document = app_state.document.lock();
            for source in document.scenery().find_source_ports().unwrap() {
                document.scenery_mut().delete_node(source).unwrap();
            }
        }

        let summary = request_positioning(&app_state).await;

        assert_eq!(summary, PositioningSummary::default());
    }

    /// The nodes of a model whose source feeds a bench of a grating and a mirror, ahead of a
    /// screen.
    struct GratingBench {
        root: Uuid,
        bench: Uuid,
        grating: Uuid,
        mirror: Uuid,
        screen: Uuid,
    }

    /// A state whose source is aligned at `nanometers` into a bench of an untilted grating and a
    /// mirror, ahead of a screen: at 1000 nm the grating swallows the axis, at 500 nm it lets it
    /// through.
    fn state_with_a_grating_bench(nanometers: f64) -> (Data<AppState>, GratingBench) {
        use opossum_core::{
            millimeter, nanometer,
            nodes::{Dummy, NodeGroup, ReflectiveGrating, SourcePort, ThinMirror},
        };

        let mut bench = NodeGroup::new("bench");
        let grating = bench.add_node(ReflectiveGrating::default()).unwrap();
        let mirror = bench.add_node(ThinMirror::default()).unwrap();
        bench
            .connect_nodes(grating, "output_1", mirror, "input_1", millimeter!(50.0))
            .unwrap();
        bench.map_input_port(grating, "input_1", "input_1").unwrap();
        bench
            .map_output_port(mirror, "output_1", "output_1")
            .unwrap();
        let mut scenery = NodeGroup::default();
        let source = SourcePort::default()
            .with_alignment_wavelength(nanometer!(nanometers))
            .unwrap();
        let source = scenery.add_node(source).unwrap();
        let bench = scenery.add_node(bench).unwrap();
        let screen = scenery.add_node(Dummy::new("screen")).unwrap();
        for (from, to) in [(source, bench), (bench, screen)] {
            scenery
                .connect_nodes(from, "output_1", to, "input_1", millimeter!(50.0))
                .unwrap();
        }
        let root = scenery.node_attr().uuid();
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = OpmDocument::new(scenery);
        let nodes = GratingBench {
            root,
            bench,
            grating,
            mirror,
            screen,
        };
        (app_state, nodes)
    }

    /// The marks of `summary`, sorted by node.
    fn sorted_marks(summary: &PositioningSummary) -> Vec<(Uuid, PositioningMark)> {
        let mut marks: Vec<_> = summary.marks.iter().map(|m| (m.uid, m.mark)).collect();
        marks.sort();
        marks
    }

    /// A positioning that stops marks the node it stopped at and the nodes after it it left
    /// unplaced; every group holding them is marked with the worse, here the stop.
    #[actix_web::test]
    async fn a_stopped_positioning_marks_where_it_stopped_and_what_it_left_unplaced() {
        use PositioningMark::{Stopped, Unplaced};
        let (app_state, nodes) = state_with_a_grating_bench(1000.0);

        let summary = request_positioning(&app_state).await;

        let mut expected = vec![
            (nodes.root, Stopped),
            (nodes.bench, Stopped),
            (nodes.grating, Stopped),
            (nodes.mirror, Unplaced),
            (nodes.screen, Unplaced),
        ];
        expected.sort();
        assert_eq!(sorted_marks(&summary), expected);
    }

    /// A positioning that finishes marks nothing, groups included.
    #[actix_web::test]
    async fn a_finished_positioning_marks_nothing() {
        let (app_state, _) = state_with_a_grating_bench(500.0);

        let summary = request_positioning(&app_state).await;

        assert_eq!(summary.stop_reason, None);
        assert_eq!(sorted_marks(&summary), vec![]);
    }

    /// A node no axis reaches is marked unplaced, and so is every group holding it.
    #[actix_web::test]
    async fn a_node_no_axis_reaches_marks_the_groups_holding_it() {
        use opossum_core::nodes::Dummy;
        let (app_state, nodes) = state_with_a_grating_bench(500.0);
        let aside = app_state
            .document
            .lock()
            .scenery_mut()
            .with_group_node_mut(nodes.bench, |bench| bench.add_node(Dummy::new("aside")))
            .unwrap()
            .unwrap();

        let summary = request_positioning(&app_state).await;

        let mut expected = vec![
            (nodes.root, PositioningMark::Unplaced),
            (nodes.bench, PositioningMark::Unplaced),
            (aside, PositioningMark::Unplaced),
        ];
        expected.sort();
        assert_eq!(sorted_marks(&summary), expected);
    }

    /// The light files a manifest digested are served as it built them when asked for by their
    /// digest, without positioning the model again: an edit after the manifest leaves the files
    /// named by its digests as they were, while the files asked for without a digest follow it.
    #[actix_web::test]
    async fn the_light_named_by_the_manifest_is_served_as_it_built_it() {
        use opossum_core::millimeter;

        let app_state = state_with_a_traced_source();
        let manifest = manifest_drawing_rays(&app_state).await;
        let (axis, rays) = (manifest.axis.unwrap(), manifest.rays.unwrap());
        let source = app_state
            .document
            .lock()
            .scenery()
            .find_source_ports()
            .unwrap()[0];
        app_state
            .document
            .lock()
            .scenery_mut()
            .update_connection_distance(source, "output_1", millimeter!(150.0))
            .unwrap();

        let served = |resp| async { digest(&test::read_body(resp).await) };
        let axis_query = format!("?v={axis}");
        let rays_query = format!("?max_rays=50&v={rays}");
        assert_eq!(
            served(request_axis(&app_state, &axis_query).await).await,
            axis
        );
        assert_eq!(
            served(request_rays(&app_state, &rays_query).await).await,
            rays
        );
        assert_ne!(served(request_axis(&app_state, "").await).await, axis);
        assert_ne!(
            served(request_rays(&app_state, "?max_rays=50").await).await,
            rays
        );
    }

    /// Light of several wavelengths is drawn in false colors, which the manifest names for a
    /// legend; light of one wavelength keeps the color of its own and has none.
    #[actix_web::test]
    async fn the_manifest_names_the_false_colors_of_several_wavelengths() {
        use opossum_core::{
            distributions::spectral::LaserLines, joule, millimeter, nanometer,
            nodes::round_collimated_ray_builder,
        };

        let manifest: SceneManifest =
            test::read_body_json(request_manifest(&state_with_a_traced_source(), "").await).await;
        assert_eq!(manifest.spectrum, None, "a single laser line");

        let mut builder = round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 3).unwrap();
        let mut source = builder.source().clone();
        let lines = vec![(nanometer!(1000.0), 1.0), (nanometer!(1100.0), 1.0)];
        source.set_spectral_dist(LaserLines::new(lines).unwrap().into());
        builder.set_source(source);
        let app_state = state_tracing(builder);

        let manifest: SceneManifest =
            test::read_body_json(request_manifest(&app_state, "").await).await;
        let spectrum = manifest.spectrum.expect("two laser lines");
        assert!((spectrum.shortest_nm - 1000.0).abs() < 1e-9);
        assert!((spectrum.longest_nm - 1100.0).abs() < 1e-9);
        assert!(spectrum.colors.len() >= 2);
        let resp = request_rays(&app_state, "").await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(holds_lines(&test::read_body(resp).await));
    }

    /// Whether a GLB holds a line primitive.
    fn holds_lines(glb: &[u8]) -> bool {
        glb.windows(br#""mode":1"#.len())
            .any(|window| window == br#""mode":1"#)
    }

    /// An analyzer's source is traced through the model and drawn as lines, coarsened to the number
    /// asked for, with its spectrum dealt out or in full.
    #[actix_web::test]
    async fn the_rays_of_a_source_are_drawn_as_lines() {
        let app_state = state_with_a_traced_source();
        for query in [
            "",
            "?max_rays=50",
            "?max_rays=100000",
            "?full_spectrum=true",
            "?max_rays=50&full_spectrum=false",
        ] {
            let resp = request_rays(&app_state, query).await;

            assert_eq!(resp.status(), StatusCode::OK, "{query}");
            let body = test::read_body(resp).await;
            assert!(body.starts_with(b"glTF"), "{query}");
            assert!(holds_lines(&body), "{query}");
        }
    }

    /// Asked for the full spectrum, a source of two lines is drawn with both at every start point,
    /// which are other rays than one line dealt to each.
    #[actix_web::test]
    async fn the_full_spectrum_is_drawn_when_asked_for() {
        use opossum_core::{
            distributions::spectral::LaserLines, joule, millimeter, nanometer,
            nodes::round_collimated_ray_builder,
        };

        let mut builder = round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 3).unwrap();
        let mut source = builder.source().clone();
        let lines = vec![(nanometer!(1000.0), 1.0), (nanometer!(1100.0), 1.0)];
        source.set_spectral_dist(LaserLines::new(lines).unwrap().into());
        builder.set_source(source);
        let app_state = state_tracing(builder);

        let dealt = request_rays(&app_state, "?full_spectrum=false").await;
        assert_eq!(dealt.status(), StatusCode::OK);
        let full = request_rays(&app_state, "?full_spectrum=true").await;
        assert_eq!(full.status(), StatusCode::OK);
        assert_ne!(test::read_body(dealt).await, test::read_body(full).await);
    }

    /// Without an analyzer there is no light of the setup's own to draw: an empty file, not an
    /// error, so the view simply shows none.
    #[actix_web::test]
    async fn a_model_nobody_analyzes_has_no_rays_to_draw() {
        let app_state = state_with_a_lens();
        app_state.document.lock().analyzers_mut().clear();

        let resp = request_rays(&app_state, "").await;

        assert_eq!(resp.status(), StatusCode::OK);
        let body = test::read_body(resp).await;
        assert!(body.starts_with(b"glTF"));
        assert!(!holds_lines(&body));
    }

    /// The rays of a model analyzed several ways are those of its first analysis with rays: the ray
    /// trace here, not the ghost focus analysis added after it.
    #[actix_web::test]
    async fn the_rays_of_a_model_analyzed_several_ways_are_those_of_its_first_analysis_with_rays() {
        use opossum_core::analyzers::{AnalyzerType, GhostFocusConfig};

        let app_state = state_with_a_traced_source();
        app_state
            .document
            .lock()
            .add_analyzer(AnalyzerType::GhostFocus(GhostFocusConfig::default()));

        let resp = request_rays(&app_state, "").await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(holds_lines(&test::read_body(resp).await));
    }

    /// Ask a state for the list of its drawable components.
    async fn request_manifest(
        app_state: &Data<AppState>,
        query: &str,
    ) -> actix_web::dev::ServiceResponse {
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(get_scene_manifest)),
        )
        .await;
        let req = test::TestRequest::get()
            .uri(&format!("/document/scene/manifest{query}"))
            .to_request();
        app.call(req).await.unwrap()
    }

    /// The first analyzer of the model `app_state` holds: the one a view follows by default here.
    fn first_analyzer(app_state: &Data<AppState>) -> Uuid {
        *app_state.document.lock().analyzers().keys().next().unwrap()
    }

    /// The manifest names the analyzer whose light it draws, so a viewer can say which one it
    /// shows.
    #[actix_web::test]
    async fn the_manifest_names_the_analyzer_whose_light_it_draws() {
        let app_state = state_with_a_lens();
        let ray_trace = first_analyzer(&app_state);

        let manifest: SceneManifest =
            test::read_body_json(request_manifest(&app_state, "").await).await;

        let analyzer = manifest.analyzer.expect("the model is analyzed");
        assert_eq!(analyzer.uid, ray_trace);
        assert_eq!(analyzer.name, "RayTracing");
    }

    /// Named, an analyzer is the one whose light the manifest draws.
    #[actix_web::test]
    async fn the_manifest_draws_the_light_of_the_analyzer_named() {
        let app_state = state_with_a_lens();
        let named = analyze_two_more_ways(&app_state);

        let manifest: SceneManifest =
            test::read_body_json(request_manifest(&app_state, &format!("?analyzer={named}")).await)
                .await;

        assert_eq!(manifest.analyzer.map(|analyzer| analyzer.uid), Some(named));
    }

    /// A view may still ask for an analyzer that has gone since - deleted, undone, or part of a
    /// document loaded over it. The light of the default analyzer is drawn instead.
    #[actix_web::test]
    async fn an_analyzer_that_is_gone_falls_back_to_the_default() {
        let app_state = state_with_a_lens();
        let ray_trace = first_analyzer(&app_state);

        let resp = request_manifest(&app_state, &format!("?analyzer={}", Uuid::new_v4())).await;

        assert_eq!(resp.status(), StatusCode::OK);
        let manifest: SceneManifest = test::read_body_json(resp).await;
        assert!(manifest.notice.is_none(), "{:?}", manifest.notice);
        assert_eq!(
            manifest.analyzer.map(|analyzer| analyzer.uid),
            Some(ray_trace)
        );
    }

    /// The rays fall back the same way for an analyzer that has gone.
    #[actix_web::test]
    async fn the_rays_of_an_analyzer_that_is_gone_are_those_of_the_default() {
        let query = format!("?analyzer={}", Uuid::new_v4());
        let resp = request_rays(&state_with_a_traced_source(), &query).await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert!(holds_lines(&test::read_body(resp).await));
    }

    /// Ask a state for one component's geometry.
    async fn request_scene_node(
        app_state: &Data<AppState>,
        uid: Uuid,
    ) -> actix_web::dev::ServiceResponse {
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(get_scene_node)),
        )
        .await;
        let req = test::TestRequest::get()
            .uri(&format!("/document/scene/node/{uid}.glb"))
            .to_request();
        app.call(req).await.unwrap()
    }

    /// The manifest names every component that can be drawn, and names it by its node uuid - that
    /// is what lets a click in the 3D view point back at a node in the graph.
    #[actix_web::test]
    async fn the_manifest_lists_each_drawable_component_by_its_uuid() {
        let app_state = state_with_a_lens();
        let lens = app_state
            .document
            .lock()
            .scenery()
            .collect_all_nodes_recursive()[0]
            .node_attr()
            .uuid();

        let resp = request_manifest(&app_state, "").await;

        assert_eq!(resp.status(), StatusCode::OK);
        let manifest: SceneManifest = test::read_body_json(resp).await;
        assert_eq!(manifest.nodes.len(), 1);
        assert_eq!(manifest.nodes[0].uid, lens);
        assert!(!manifest.nodes[0].geometry.is_empty());
    }

    /// A model with nothing to draw still answers with a list, an empty one that says why.
    #[actix_web::test]
    async fn the_manifest_of_an_empty_model_is_empty_and_says_why() {
        let resp = request_manifest(&Data::new(AppState::default()), "").await;

        assert_eq!(resp.status(), StatusCode::OK);
        let manifest: SceneManifest = test::read_body_json(resp).await;
        assert!(manifest.nodes.is_empty());
        let notice = manifest
            .notice
            .expect("the manifest says why nothing is drawn");
        assert!(notice.contains("no source port"), "{notice}");
    }

    /// A state holding a source port, an untilted grating 50 mm along and a mirror 50 mm after it,
    /// analyzed by a ray trace: the grating swallows the optical axis at the alignment wavelength,
    /// so the positioning stops there and the mirror has no place.
    ///
    /// Returns the state and the grating.
    fn state_with_a_stopping_grating() -> (Data<AppState>, Uuid) {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            joule, millimeter,
            nodes::{
                NodeGroup, ReflectiveGrating, SourcePort, ThinMirror, round_collimated_ray_builder,
            },
        };

        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default()).unwrap();
        let grating = scenery.add_node(ReflectiveGrating::default()).unwrap();
        let mirror = scenery.add_node(ThinMirror::default()).unwrap();
        scenery
            .connect_nodes(source, "output_1", grating, "input_1", millimeter!(50.0))
            .unwrap();
        scenery
            .connect_nodes(grating, "output_1", mirror, "input_1", millimeter!(50.0))
            .unwrap();
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 0).unwrap(),
        );
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = document;
        (app_state, grating)
    }

    /// A model whose positioning stops part way is answered with what is placed up to the stop,
    /// and says why, not with a failed request: the untilted grating swallows the optical axis, so
    /// the mirror behind it has no place. The grating is listed and the axis drawn up to it; the
    /// mirror is left out without being reported as a component that cannot be drawn.
    #[actix_web::test]
    async fn the_manifest_of_a_stopped_positioning_lists_what_is_placed_and_says_why() {
        let (app_state, grating) = state_with_a_stopping_grating();

        let resp = request_manifest(&app_state, "?max_rays=50").await;

        assert_eq!(resp.status(), StatusCode::OK);
        let manifest: SceneManifest = test::read_body_json(resp).await;
        let listed: Vec<Uuid> = manifest.nodes.iter().map(|node| node.uid).collect();
        assert_eq!(listed, vec![grating]);
        assert!(manifest.skipped.is_empty(), "{:?}", manifest.skipped);
        assert!(manifest.analyzer.is_some());
        let notice = manifest
            .notice
            .expect("the manifest says why the positioning stops");
        assert!(notice.contains("evanescent"), "{notice}");
        let axis = manifest.axis.expect("the axis is drawn up to the grating");
        let resp = request_axis(&app_state, &format!("?v={axis}")).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(holds_lines(&test::read_body(resp).await));
    }

    /// The light of a model needs the whole model placed. For a positioning that stops, the
    /// manifest digests it by why the positioning stops, and asked for by that digest the rays
    /// fail with that reason, so a viewer is told once rather than shown light through half a
    /// setup.
    #[actix_web::test]
    async fn the_light_of_a_stopped_positioning_is_digested_by_why_it_stops() {
        let (app_state, _) = state_with_a_stopping_grating();

        let manifest = manifest_drawing_rays(&app_state).await;

        let reason = manifest.notice.expect("the positioning stops");
        let rays = manifest.rays.expect("the rays are asked for");
        assert_eq!(rays, digest(reason.as_bytes()));
        let resp = request_rays(&app_state, &format!("?max_rays=50&v={rays}")).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let error: ErrorResponse = test::read_body_json(resp).await;
        assert!(error.message.contains("evanescent"), "{}", error.message);
    }

    /// Light that cannot be drawn is digested by the reason, so another reason is another digest
    /// and none is mistaken for a file.
    #[actix_web::test]
    async fn a_failure_is_digested_by_its_reason() {
        let failed = |reason: &str| digest_of(&Err(OpossumError::Other(reason.to_owned())));

        assert_eq!(failed("no light"), failed("no light"));
        assert_ne!(failed("no light"), failed("no rays"));
        assert_ne!(failed(""), digest_of(&Ok(Vec::new())));
    }

    /// The manifest of `app_state` for a view that draws 50 rays.
    async fn manifest_drawing_rays(app_state: &Data<AppState>) -> SceneManifest {
        test::read_body_json(request_manifest(app_state, "?max_rays=50").await).await
    }

    /// The manifest digests exactly the files the axis and the rays are served as for the same
    /// parameters, which is what lets a viewer fetch them by their digest.
    #[actix_web::test]
    async fn the_manifest_digests_the_files_the_light_is_served_as() {
        let app_state = state_with_a_traced_source();
        let axis = test::read_body(request_axis(&app_state, "").await).await;
        for query in ["?max_rays=50", "?max_rays=50&full_spectrum=true"] {
            let manifest: SceneManifest =
                test::read_body_json(request_manifest(&app_state, query).await).await;
            let rays = test::read_body(request_rays(&app_state, query).await).await;

            assert_eq!(manifest.axis, Some(digest(&axis)), "{query}");
            assert_eq!(manifest.rays, Some(digest(&rays)), "{query}");
        }
    }

    /// Without a number of rays the manifest digests none: a view that shows no rays must not pay
    /// for a trace.
    #[actix_web::test]
    async fn the_manifest_digests_no_rays_unless_asked_for() {
        let manifest: SceneManifest =
            test::read_body_json(request_manifest(&state_with_a_traced_source(), "").await).await;

        assert!(manifest.axis.is_some());
        assert_eq!(manifest.rays, None);
    }

    /// Edits that draw nothing new leave the manifest as it was, digests included, so a 3D view
    /// redraws nothing: analyzers the view does not follow, an amplifier candidate, a pump
    /// scenario's gain. The axis and the rays used to be fetched again after every one of them.
    #[actix_web::test]
    async fn edits_that_draw_nothing_new_leave_the_manifest_as_it_was() {
        use opossum_core::gain::{ConstGain, GainModel};

        let app_state = state_with_a_traced_source();
        let before = manifest_drawing_rays(&app_state).await;
        assert!(before.axis.is_some() && before.rays.is_some());
        let lens = before.nodes[0].uid;

        analyze_two_more_ways(&app_state);
        {
            let mut document = app_state.document.lock();
            document.set_is_amplifier_node(lens, true);
            let scenario = document.add_pump_scenario("pumped");
            document
                .pump_scenario_mut(scenario)
                .unwrap()
                .set_gain_model(lens, GainModel::Const(ConstGain::new(2.0).unwrap()));
        }

        assert_eq!(manifest_drawing_rays(&app_state).await, before);
    }

    /// An edit that does change the light changes its digests: a new distance moves the axis and
    /// the rays, a narrower source changes the rays but not the axis.
    #[actix_web::test]
    async fn edits_that_change_the_light_change_its_digests() {
        use opossum_core::{
            analyzers::{AnalyzerType, RayTraceConfig},
            joule, millimeter,
            nodes::round_collimated_ray_builder,
        };

        let app_state = state_with_a_traced_source();
        let ray_trace = first_analyzer(&app_state);
        let first = manifest_drawing_rays(&app_state).await;

        let source = app_state
            .document
            .lock()
            .scenery()
            .find_source_ports()
            .unwrap()[0];
        app_state
            .document
            .lock()
            .scenery_mut()
            .update_connection_distance(source, "output_1", millimeter!(150.0))
            .unwrap();
        let moved = manifest_drawing_rays(&app_state).await;
        assert_ne!(moved.axis, first.axis, "the axis runs on to the moved lens");
        assert_ne!(moved.rays, first.rays, "and so do the rays");

        let mut config = RayTraceConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(2.0), joule!(1.0), 15).unwrap(),
        );
        app_state
            .document
            .lock()
            .analyzers_mut()
            .get_mut(&ray_trace)
            .unwrap()
            .set_analyzer_type(&AnalyzerType::RayTrace(config));
        let narrower = manifest_drawing_rays(&app_state).await;
        assert_ne!(
            narrower.rays, moved.rays,
            "a narrower source draws other rays"
        );
        assert_eq!(narrower.axis, moved.axis, "on the same axis");
    }

    /// Every component the manifest names has to be fetchable, or a viewer would be left asking for
    /// something that does not exist.
    #[actix_web::test]
    async fn a_component_named_by_the_manifest_is_served_as_a_gltf_binary() {
        let app_state = state_with_a_lens();
        let manifest: SceneManifest =
            test::read_body_json(request_manifest(&app_state, "").await).await;

        let resp = request_scene_node(&app_state, manifest.nodes[0].uid).await;

        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(actix_web::http::header::CONTENT_TYPE)
                .unwrap(),
            GLB_MEDIA_TYPE
        );
        let body = test::read_body(resp).await;
        assert!(body.starts_with(b"glTF"));
    }

    /// A uuid that is not in the model at all.
    #[actix_web::test]
    async fn an_unknown_component_is_not_found() {
        let resp = request_scene_node(&state_with_a_lens(), Uuid::new_v4()).await;

        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    /// A node that exists but is neither a volume nor a surface has no geometry to hand out - a
    /// source port is where light begins, not a shape. A detector, by contrast, *is* one surface and
    /// is served just like a mirror or a lens (see `scene_export`'s own tests for that path).
    #[actix_web::test]
    async fn a_component_with_no_shape_is_not_found() {
        let mut scenery = opossum_core::nodes::NodeGroup::default();
        let source = scenery
            .add_node(opossum_core::nodes::SourcePort::default())
            .unwrap();
        let app_state = Data::new(AppState::default());
        *app_state.document.lock() = OpmDocument::new(scenery);

        let resp = request_scene_node(&app_state, source).await;

        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[actix_web::test]
    async fn test_get_document_returns_ron_format() {
        let app_state = Data::new(AppState::default());
        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(get_document)),
        )
        .await;

        let req = test::TestRequest::get().uri("/document").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(actix_web::http::header::CONTENT_TYPE)
                .unwrap(),
            RON_MEDIA_TYPE
        );

        let body = test::read_body(resp).await;
        let body_str = std::str::from_utf8(&body).unwrap();
        assert!(OpmDocument::from_string(body_str).is_ok());
    }

    #[actix_web::test]
    async fn test_put_document_valid_and_invalid() {
        let app_state = Data::new(AppState::default());
        let valid_opm = app_state.document.lock().to_opm_file_string().unwrap();

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(put_document)),
        )
        .await;

        let req = test::TestRequest::put()
            .uri("/document")
            .insert_header((actix_web::http::header::CONTENT_TYPE, "text/plain"))
            .set_payload(valid_opm)
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: LoadDocumentResponse = test::read_body_json(resp).await;
        assert_eq!(body.name, "group");

        let req_invalid = test::TestRequest::put()
            .uri("/document")
            .insert_header((actix_web::http::header::CONTENT_TYPE, "text/plain"))
            .set_payload("invalid ron string content")
            .to_request();
        let resp_invalid = app.call(req_invalid).await.unwrap();
        assert_eq!(resp_invalid.status(), StatusCode::BAD_REQUEST);
    }

    #[actix_web::test]
    async fn test_delete_document_resets_document_and_undo() {
        let app_state = Data::new(AppState::default());
        app_state
            .undo_stack
            .lock()
            .push_back(Command::Batch(vec![]));
        assert!(!app_state.undo_stack.lock().is_empty());

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(web::scope("/document").service(delete_document)),
        )
        .await;

        let req = test::TestRequest::delete().uri("/document").to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);

        assert!(app_state.undo_stack.lock().is_empty());
        assert_eq!(
            app_state.document.lock().scenery().node_attr().name(),
            "group"
        );
    }

    #[actix_web::test]
    async fn test_viewport_change_no_op_when_identical() {
        use opossum_core::types::api_types::{Viewport, ViewportChangeRequest};

        let app_state = Data::new(AppState::default());
        let graph_id = app_state.document.lock().scenery().node_attr().uuid();
        let vp = Viewport {
            graph_id,
            zoom: 1.0,
            shift: (0.0, 0.0),
        };

        let app = test::init_service(
            App::new()
                .app_data(app_state.clone())
                .service(post_viewport_change),
        )
        .await;

        let req = test::TestRequest::post()
            .uri("/viewport_change")
            .set_json(&ViewportChangeRequest {
                before: vp.clone(),
                after: vp,
                coalesce: false,
                merge_into_previous: false,
            })
            .to_request();
        let resp = app.call(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
        assert!(app_state.undo_stack.lock().is_empty());
    }
}
