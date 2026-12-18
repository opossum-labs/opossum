use crate::{
    OPOSSUM_UI_LOGS, components::node_editor::inputs::input_components::NodeConfigPlainF64Input,
};
use dioxus::prelude::*;
use opossum_core::absorption::{absorption_constant::AbsConst, absorption_model::AbsorptionModel};

/// Editor for the constant attenuation absorption model ([`AbsConst`]).
#[component]
pub fn ConstantAttenuationModelEditor(
    model: AbsConst,
    on_change: EventHandler<AbsorptionModel>,
    readonly: bool,
) -> Element {
    rsx! {
        NodeConfigPlainF64Input {
            id: "constAttenuationFactor".to_string(),
            label: "Transmission factor".to_string(),
            value: model.absorption_constant(),
            readonly,
            onchange: move |new_val: f64| match AbsConst::new(new_val) {
                Ok(updated) => on_change.call(updated.into()),
                Err(err) => OPOSSUM_UI_LOGS
                    .write()
                    .add_log(&format!("Invalid transmission factor ({new_val}): {err}")),
            },
        }
    }
}
