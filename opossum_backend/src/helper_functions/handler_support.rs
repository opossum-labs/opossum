use actix_web::HttpResponse;
use opossum_core::{
    gain::PumpScenario,
    opm_document::{AnalyzerInfo, OpmDocument},
};
use uuid::Uuid;

use crate::{
    app_state::AppState, error::BackEndErrorResponse, live_document::DocumentGuard, undo::Command,
};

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

/// Pushes `inverse`, the undo of a change just made to `document`, onto the undo stack - unless
/// `reject_unplaceable` is set and the change left the model unplaceable (see
/// [`DocumentGuard::unplaceable_reason`]). Then the change is undone and rejected, so that an
/// editor operation never leads to a setup the positioning cannot place.
///
/// # Arguments
///
/// - `data`: the state holding the undo stack
/// - `document`: the document the change was made to
/// - `inverse`: the command undoing the change
/// - `reject_unplaceable`: whether to reject an unplaceable result; set it only where the model
///   could be placed before the change, so that a model loaded unplaceable stays editable
///
/// # Errors
///
/// Returns the reason the model cannot be placed, after undoing the change, or an error if the
/// change cannot be undone.
pub fn push_undo_unless_unplaceable(
    data: &AppState,
    document: &mut DocumentGuard<'_>,
    inverse: Command,
    reject_unplaceable: bool,
) -> Result<(), BackEndErrorResponse> {
    if reject_unplaceable && let Some(reason) = document.unplaceable_reason() {
        inverse.apply(document)?;
        return Err(reason.into());
    }
    data.push_undo(inverse);
    Ok(())
}

/// Applies `command` to `document`, pushes its inverse onto the undo stack (unless `record_undo` is
/// `false` - used only for edits that are deliberately excluded from history, e.g. patching the
/// scenery root), then drops `document`'s lock and returns the standard `204 No Content` response
/// shared by every field-patch endpoint.
///
/// # Errors
///
/// Returns an error if `command.apply` fails.
pub fn apply_and_push_undo(
    data: &AppState,
    mut document: DocumentGuard<'_>,
    command: Command,
    record_undo: bool,
) -> Result<HttpResponse, BackEndErrorResponse> {
    let inverse = command.apply(&mut document)?;
    if record_undo {
        data.push_undo(inverse);
    }
    drop(document);
    Ok(HttpResponse::NoContent().finish())
}
