use crate::{
    OPOSSUM_UI_LOGS, components::node_editor::inputs::input_components::NodeConfigPlainF64Input,
};
use dioxus::prelude::*;
use opossum_core::absorption::absorption_model::AbsorptionModel;

/// Editor for the dimensionless optical extinction coefficient `k`.
#[component]
pub fn ExtinctionModelEditor(
    k: f64,
    on_change: EventHandler<AbsorptionModel>,
    readonly: bool,
) -> Element {
    rsx! {
        NodeConfigPlainF64Input {
            id: "extinctionK".to_string(),
            label: "Extinction coefficient (k)".to_string(),
            value: k,
            readonly,
            onchange: move |new_val: f64| {
                // Extinction coefficient must be finite and non-negative.
                if new_val >= 0.0 && new_val.is_finite() {
                    on_change.call(AbsorptionModel::ExtinctionCoefficient(new_val));
                } else {
                    OPOSSUM_UI_LOGS.write().add_log(&format!(
                        "Extinction coefficient (k) must be finite and non-negative (got {new_val})"
                    ));
                }
            },
        }
    }
}
