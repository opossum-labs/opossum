use crate::{
    OPOSSUM_UI_LOGS, components::node_editor::inputs::input_components::LabeledQuantityInput,
};
use dioxus::prelude::*;
use opossum_core::absorption::{
    absorption_lb_constant::AbsLBConst, absorption_model::AbsorptionModel,
};
use uom::si::f64::LinearNumberDensity;

/// Editor for the constant Lambert-Beer absorption model ([`AbsLBConst`]).
#[component]
pub fn LambertBeerConstModelEditor(
    model: AbsLBConst,
    on_change: EventHandler<AbsorptionModel>,
    readonly: bool,
) -> Element {
    rsx! {
        LabeledQuantityInput::<LinearNumberDensity> {
            id: "lbConstAlpha".to_string(),
            label: "Absorption coefficient (α)".to_string(),
            value: model.alpha(),
            default_unit: "1/m",
            readonly,
            onchange: move |new_val: LinearNumberDensity| match AbsLBConst::new(new_val) {
                Ok(updated) => on_change.call(updated.into()),
                Err(err) => OPOSSUM_UI_LOGS
                    .write()
                    .add_log(&format!("Invalid absorption coefficient (α): {err}")),
            },
        }
    }
}
