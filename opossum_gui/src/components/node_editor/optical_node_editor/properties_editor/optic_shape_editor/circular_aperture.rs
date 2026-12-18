use crate::{
    OPOSSUM_UI_LOGS, components::node_editor::inputs::input_components::LabeledQuantityInput,
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::apertures::{CircleShape, OutlineShape};
use uom::si::f64::Length;

/// Editor for a circular aperture outline ([`CircleShape`]).
#[component]
pub fn CircularApertureEditor(
    circle: CircleShape,
    on_shape_change: EventHandler<OutlineShape>,
    readonly: bool,
) -> Element {
    rsx! {
        LabeledQuantityInput::<Length> {
            id: "circularApertureRadius".to_string(),
            label: "Radius".to_string(),
            value: circle.radius(),
            default_unit: "mm",
            display_mode: UnitDisplayMode::AutoSiPrefix,
            readonly,
            onchange: move |val: Length| {
                let mut updated = circle;
                match updated.set_radius(val) {
                    Ok(()) => on_shape_change.call(OutlineShape::Circle(updated)),
                    Err(err) => OPOSSUM_UI_LOGS.write().add_log(&format!(
                        "Validation failed in `set_radius` of circular aperture: {err}"
                    )),
                }
            },
        }
    }
}
