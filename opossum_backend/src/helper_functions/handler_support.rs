use actix_web::HttpResponse;
use opossum_core::{
    gain::PumpScenario,
    opm_document::{
        AnalyzerInfo, OpmDocument,
        delta::{DeltaDirection, DocumentDelta},
    },
    types::api_types::EncodedDocumentDelta,
};
use uuid::Uuid;

use crate::{error::BackEndErrorResponse, live_document::DocumentGuard};

/// Looks up the analyzer with the given `id` in `document`, mutably.
///
/// # Errors
///
/// Returns a 404 ([`BackEndErrorResponse::analyzer_not_found`]) if `id` doesn't resolve to an
/// analyzer.
pub fn analyzer_mut_or_404(
    document: &mut OpmDocument,
    id: Uuid,
) -> Result<&mut AnalyzerInfo, BackEndErrorResponse> {
    document
        .analyzer_mut(id)
        .ok_or_else(BackEndErrorResponse::analyzer_not_found)
}

/// Looks up the pump scenario with the given `id` in `document`, mutably.
///
/// # Errors
///
/// Returns a 404 ([`BackEndErrorResponse::pump_scenario_not_found`]) if `id` doesn't resolve to a
/// pump scenario.
pub fn pump_scenario_mut_or_404(
    document: &mut OpmDocument,
    id: Uuid,
) -> Result<&mut PumpScenario, BackEndErrorResponse> {
    document
        .pump_scenario_mut(id)
        .ok_or_else(BackEndErrorResponse::pump_scenario_not_found)
}

/// Serializes a [`DocumentDelta`] into an [`EncodedDocumentDelta`] (RON).
///
/// # Errors
///
/// Returns a 500 error if RON serialization fails.
pub fn encode_delta(delta: &DocumentDelta) -> Result<EncodedDocumentDelta, BackEndErrorResponse> {
    EncodedDocumentDelta::from_delta(delta)
        .map_err(|e| BackEndErrorResponse::new(500, "Serialization Error", &e.to_string()))
}

/// Applies `delta` forward (`DeltaDirection::Redo`) to `document`, then drops `document`'s lock
/// and returns `200 OK` with `Option<EncodedDocumentDelta>` (`Some` when `record_undo` is `true`,
/// `None` when deliberately excluded from history, e.g. patching the scenery root).
///
/// # Errors
///
/// Returns an error if `document.apply_delta` or RON encoding fails.
pub fn apply_and_encode_delta(
    mut document: DocumentGuard<'_>,
    delta: DocumentDelta,
    record_undo: bool,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let updated = document.apply_delta(&delta, DeltaDirection::Redo)?;
    drop(document);
    let encoded = if record_undo {
        Some(encode_delta(&updated)?)
    } else {
        None
    };
    Ok(HttpResponse::Ok().json(encoded))
}
