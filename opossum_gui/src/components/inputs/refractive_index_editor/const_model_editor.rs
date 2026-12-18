use crate::{
    OPOSSUM_UI_LOGS, components::node_editor::inputs::input_components::NodeConfigPlainF64Input,
};
use dioxus::prelude::*;
use opossum_core::{prelude::RefrIndexConst, refractive_index::RefractiveIndexType};

/// Editor for a constant refractive index model ([`RefrIndexConst`]).
#[component]
pub fn ConstRefModelEditor(
    model: RefrIndexConst,
    on_change: EventHandler<RefractiveIndexType>,
    readonly: bool,
) -> Element {
    rsx! {
        NodeConfigPlainF64Input {
            id: "refractiveIndexConstInput".to_string(),
            label: "Refractive Index".to_string(),
            value: model.refractive_index(),
            readonly,
            onchange: move |val: f64| {
                let mut updated = model;
                match updated.set_refractive_index(val) {
                    Ok(()) => on_change.call(updated.into()),
                    Err(err) => OPOSSUM_UI_LOGS.write().add_log(&format!(
                        "Validation failed in `set_refractive_index` of RefrIndexConst: {err}"
                    )),
                }
            },
        }
    }
}
