//! Inputs of a spectral phase: its group delay and third-order dispersion.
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
};

/// How many digits after the decimal point the dispersions show. Fitted values, as those that undo
/// a compressor, have seven digits or more.
const DECIMALS: usize = 9;

/// Emits a changed spectral phase, or logs why it is not valid.
fn save_phase(phase: OpmResult<SpectralPhase>, on_save: EventHandler<SpectralPhase>) {
    match phase {
        Ok(phase) => on_save.call(phase),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in spectral phase: {err}")),
    }
}

/// Inputs of a spectral phase. Every change saves the whole phase.
#[component]
pub fn SpectralPhaseInputs(
    phase: SpectralPhase,
    on_save: EventHandler<SpectralPhase>,
    readonly: bool,
) -> Element {
    let (gdd, tod) = (phase.gdd(), phase.tod());
    let inputs = vec![
        rsx! {
            LabeledQuantityInput::<GroupDelayDispersion> {
                id: "spectralPhaseGdd".to_string(),
                label: "Group delay dispersion (GDD)".to_string(),
                value: gdd,
                default_unit: "fs²",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(DECIMALS),
                readonly,
                onchange: move |gdd: GroupDelayDispersion| {
                    save_phase(SpectralPhase::new(gdd, tod), on_save);
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<ThirdOrderDispersion> {
                id: "spectralPhaseTod".to_string(),
                label: "Third-order dispersion (TOD)".to_string(),
                value: tod,
                default_unit: "fs³",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(DECIMALS),
                readonly,
                onchange: move |tod: ThirdOrderDispersion| {
                    save_phase(SpectralPhase::new(gdd, tod), on_save);
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements: inputs, num_per_row: 2, fixed_cols: true }
    }
}
