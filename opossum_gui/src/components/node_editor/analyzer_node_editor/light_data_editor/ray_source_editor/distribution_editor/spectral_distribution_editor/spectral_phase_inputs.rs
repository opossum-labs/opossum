//! Inputs of the spectral phase of a source: its group delay and third-order dispersion.
use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{LabeledQuantityInput, RowedElements},
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::spectral::spectral_phase::{
        GroupDelayDispersion, SpectralPhase, ThirdOrderDispersion,
    },
    error::OpmResult,
    prelude::RayDataSource,
};

/// How many digits after the decimal point the dispersions show. Fitted values, as those that undo
/// a compressor, have seven digits or more.
const DECIMALS: usize = 9;

/// Saves `source` with a changed spectral phase, or logs why the new phase is not valid.
///
/// # Arguments
///
/// * `source` - the source as it is now.
/// * `on_save` - takes the changed source.
/// * `change` - makes the new phase from the old one.
fn save_changed_phase(
    mut source: RayDataSource,
    on_save: EventHandler<RayDataSource>,
    change: impl FnOnce(&SpectralPhase) -> OpmResult<SpectralPhase>,
) {
    let phase = source.spectral_phase().cloned().unwrap_or_default();
    match change(&phase) {
        Ok(phase) => {
            source.set_spectral_phase(phase);
            on_save.call(source);
        }
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in spectral phase: {err}")),
    }
}

/// Inputs of the spectral phase that belongs to the spectrum of a source. Every change saves the
/// whole source.
#[component]
pub fn SpectralPhaseInputs(
    spectral_phase: SpectralPhase,
    ray_data_builder_sig: ReadSignal<RayDataSource>,
    on_save: EventHandler<RayDataSource>,
    readonly: bool,
) -> Element {
    let inputs = vec![
        rsx! {
            LabeledQuantityInput::<GroupDelayDispersion> {
                id: "spectralPhaseGdd".to_string(),
                label: "Group delay dispersion (GDD)".to_string(),
                value: spectral_phase.gdd(),
                default_unit: "fs²",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(DECIMALS),
                readonly,
                onchange: move |gdd: GroupDelayDispersion| {
                    let source = ray_data_builder_sig.read().clone();
                    save_changed_phase(source, on_save, |phase| SpectralPhase::new(gdd, phase.tod()));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<ThirdOrderDispersion> {
                id: "spectralPhaseTod".to_string(),
                label: "Third-order dispersion (TOD)".to_string(),
                value: spectral_phase.tod(),
                default_unit: "fs³",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(DECIMALS),
                readonly,
                onchange: move |tod: ThirdOrderDispersion| {
                    let source = ray_data_builder_sig.read().clone();
                    save_changed_phase(source, on_save, |phase| SpectralPhase::new(phase.gdd(), tod));
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements: inputs, num_per_row: 2, fixed_cols: true }
    }
}
