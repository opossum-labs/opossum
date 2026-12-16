use crate::components::{
    logger::LogResultExt,
    node_editor::inputs::input_components::LabeledQuantityInput,
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::prelude::PointSrc;
use uom::si::f64::Length;

#[component]
pub fn ReferenceLengthEditor(
    point_src: PointSrc,
    ray_data_handler: EventHandler<PointSrc>,
    readonly: bool,
) -> Element {
    rsx! {
        LabeledQuantityInput::<Length> {
            id: "pointsrcRefLength".to_string(),
            label: "Reference Length".to_string(),
            value: *point_src.reference_length(),
            default_unit: "mm",
            display_mode: UnitDisplayMode::AutoSiPrefix,
            readonly,
            onchange: move |new_length: Length| {
                let mut point_src = point_src.clone();
                point_src
                    .set_reference_length(new_length)
                    .log_err_with_context(
                        "validation failed in `set_reference_length` of PointSrc",
                    );
                ray_data_handler.call(point_src);
            },
        }
    }
}