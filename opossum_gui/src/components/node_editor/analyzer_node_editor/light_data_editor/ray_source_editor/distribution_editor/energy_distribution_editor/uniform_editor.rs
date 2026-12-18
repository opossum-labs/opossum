use crate::{
    OPOSSUM_UI_LOGS, components::node_editor::inputs::input_components::LabeledQuantityInput,
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::distributions::energy::{EnergyDistType, EnergyDistribution, UniformDist};
use uom::si::f64::Energy;

/// Editor for a uniform ray energy distribution.
#[component]
pub fn UniformEnergyEditor(
    uniform: UniformDist,
    on_save: EventHandler<EnergyDistType>,
    readonly: bool,
) -> Element {
    rsx! {
        LabeledQuantityInput::<Energy> {
            id: "uniformEnergyInput".to_string(),
            label: "Energy".to_string(),
            value: uniform.get_total_energy(),
            default_unit: "mJ",
            display_mode: UnitDisplayMode::AutoSiPrefix,
            readonly,
            onchange: move |new_energy: Energy| {
                let mut updated = uniform;
                match updated.set_energy(new_energy) {
                    Ok(()) => on_save.call(updated.into()),
                    Err(err) => OPOSSUM_UI_LOGS.write().add_log(&format!(
                        "Validation failed in `set_energy` of uniform energy distribution: {err}"
                    )),
                }
            },
        }
    }
}
