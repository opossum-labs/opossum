//! Pump scenario api calls.

use crate::HTTP_API_CLIENT;
use opossum_core::{
    gain::{GainModel, InversionSummary, PumpScenario, PumpSource},
    types::api_types::{
        EncodedDocumentDelta, MutationResult, NewPumpScenario, PumpScenarioItemDto,
        ScenarioAmplifierDto, SetScenarioGainModel, SetScenarioPumpSource,
    },
};
use uuid::Uuid;

/// Get all pump scenarios of the document.
///
/// # Errors
///
/// This function will return an error if the request fails or the response cannot be deserialized.
pub async fn get_pump_scenarios() -> Result<Vec<PumpScenarioItemDto>, String> {
    HTTP_API_CLIENT()
        .get::<Vec<PumpScenarioItemDto>>("/api/pump_scenarios")
        .await
}

/// Get a single pump scenario by its UUID.
///
/// # Errors
///
/// This function will return an error if the request fails, the UUID is not found, or the
/// response cannot be deserialized.
pub async fn get_pump_scenario(uuid: Uuid) -> Result<PumpScenario, String> {
    HTTP_API_CLIENT()
        .get::<PumpScenario>(&format!("/api/pump_scenarios/{uuid}"))
        .await
}

/// Get every amplifier candidate, with its gain model in the given pump scenario and names
/// resolved. Every candidate appears here - configured in this scenario or not - not just the ones
/// actively amplifying; see the endpoint's own doc comment.
///
/// # Errors
///
/// This function will return an error if the request fails, the UUID is not found, or the
/// response cannot be deserialized.
pub async fn get_pump_scenario_amplifiers(uuid: Uuid) -> Result<Vec<ScenarioAmplifierDto>, String> {
    HTTP_API_CLIENT()
        .get::<Vec<ScenarioAmplifierDto>>(&format!("/api/pump_scenarios/{uuid}/amplifiers"))
        .await
}

/// Get what the inversion of a node's medium amounts to in a pump scenario, or `None` if its gain
/// model knows no absolute population.
///
/// # Errors
///
/// This function will return an error if the request fails, a UUID is not found, the gain model
/// cannot build its inversion, or the response cannot be deserialized.
pub async fn get_amplifier_inversion_summary(
    scenario_id: Uuid,
    node_id: Uuid,
) -> Result<Option<InversionSummary>, String> {
    HTTP_API_CLIENT()
        .get::<Option<InversionSummary>>(&format!(
            "/api/pump_scenarios/{scenario_id}/amplifiers/{node_id}/inversion_summary"
        ))
        .await
}

/// Add a new, empty pump scenario with the given name.
///
/// # Errors
///
/// This function will return an error if the request fails or the response cannot be deserialized.
pub async fn post_pump_scenario(name: &str) -> Result<MutationResult<Uuid>, String> {
    HTTP_API_CLIENT()
        .post::<NewPumpScenario, MutationResult<Uuid>>(
            "/api/pump_scenarios",
            NewPumpScenario { name: name.into() },
        )
        .await
}

/// Duplicate a pump scenario, returning the new scenario's UUID.
///
/// Creates a copy with " (copy)" appended to the name, carrying all node configurations of the
/// original. Undoing the operation removes the duplicate.
///
/// # Errors
///
/// This function will return an error if the request fails or the UUID is not found.
pub async fn post_pump_scenario_duplicate(uuid: Uuid) -> Result<MutationResult<Uuid>, String> {
    HTTP_API_CLIENT()
        .post_no_body::<MutationResult<Uuid>>(&format!("/api/pump_scenarios/{uuid}/duplicate"))
        .await
}

/// Delete a pump scenario.
///
/// Also strips it from the selection of every analyzer that was running it - see the endpoint's
/// own doc comment.
///
/// # Errors
///
/// This function will return an error if the request fails or the UUID is not found.
pub async fn delete_pump_scenario(uuid: Uuid) -> Result<Option<EncodedDocumentDelta>, String> {
    HTTP_API_CLIENT()
        .delete::<Option<EncodedDocumentDelta>>(&format!("/api/pump_scenarios/{uuid}"))
        .await
}

/// Rename a pump scenario.
///
/// # Errors
///
/// This function will return an error if the request fails or the UUID is not found.
pub async fn put_pump_scenario_name(
    uuid: Uuid,
    name: String,
) -> Result<Option<EncodedDocumentDelta>, String> {
    HTTP_API_CLIENT()
        .put_receive_json(&format!("/api/pump_scenarios/{uuid}/name"), name)
        .await
}

/// Set the gain model a node runs with within a pump scenario.
///
/// [`GainModel::None`] takes the node out of the scenario again.
///
/// # Errors
///
/// This function will return an error if the request fails or the UUID is not found.
pub async fn put_pump_scenario_gain_model(
    scenario_id: Uuid,
    node_id: Uuid,
    gain_model: GainModel,
) -> Result<Option<EncodedDocumentDelta>, String> {
    HTTP_API_CLIENT()
        .put_receive_json(
            &format!("/api/pump_scenarios/{scenario_id}/gain_model"),
            SetScenarioGainModel {
                node_id,
                gain_model,
            },
        )
        .await
}

/// Set how a node's medium is pumped within a pump scenario.
///
/// The counterpart of [`put_pump_scenario_gain_model`] for the other half of the node's
/// configuration. [`PumpSource::Unpumped`] leaves the medium unpumped, and takes the node out of the
/// scenario if it does not amplify either.
///
/// # Errors
///
/// This function will return an error if the request fails or the UUID is not found.
pub async fn put_pump_scenario_pump_source(
    scenario_id: Uuid,
    node_id: Uuid,
    pump: PumpSource,
) -> Result<Option<EncodedDocumentDelta>, String> {
    HTTP_API_CLIENT()
        .put_receive_json(
            &format!("/api/pump_scenarios/{scenario_id}/pump_source"),
            SetScenarioPumpSource { node_id, pump },
        )
        .await
}

/// Set which pump scenarios an analyzer runs in.
///
/// The analyzer produces one report per listed scenario, in the given order; an empty list is a
/// single passive run, which is what every analyzer did before scenarios existed.
///
/// This addresses an analyzer rather than a scenario, but it lives here with the other scenario
/// calls: it is the operating point half of the analyzer's configuration, and the endpoints that
/// keep it consistent (deleting a scenario strips it from every selection) are the ones above.
///
/// # Errors
///
/// This function will return an error if the request fails, the analyzer UUID is not found or one
/// of the listed scenarios does not exist.
pub async fn put_analyzer_pump_scenarios(
    analyzer_id: Uuid,
    scenarios: Vec<Uuid>,
) -> Result<Option<EncodedDocumentDelta>, String> {
    HTTP_API_CLIENT()
        .put_receive_json(
            &format!("/api/analyzers/{analyzer_id}/pump_scenarios"),
            scenarios,
        )
        .await
}
