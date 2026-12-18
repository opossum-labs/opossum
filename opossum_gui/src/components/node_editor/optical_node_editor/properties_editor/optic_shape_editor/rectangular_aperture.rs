use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{LabeledQuantityInput, RowedElements},
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    apertures::{OutlineShape, RectangleShape},
    error::OpmResult,
};
use uom::si::f64::Length;

/// Applies a fallible mutation to a copy of `rectangle` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_rectangle(
    mut rectangle: RectangleShape,
    context: &str,
    on_shape_change: EventHandler<OutlineShape>,
    mutate: impl FnOnce(&mut RectangleShape) -> OpmResult<()>,
) {
    match mutate(&mut rectangle) {
        Ok(()) => on_shape_change.call(OutlineShape::Rectangle(rectangle)),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for a rectangular aperture outline ([`RectangleShape`]).
#[component]
pub fn RectangularApertureEditor(
    rectangle: RectangleShape,
    on_shape_change: EventHandler<OutlineShape>,
    readonly: bool,
) -> Element {
    let rect_width = rectangle;
    let rect_height = rectangle;
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "rectangularApertureWidth".to_string(),
                label: "Width".to_string(),
                value: rectangle.width(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_rectangle(
                        rect_width,
                        "`set_width` of rectangle",
                        on_shape_change,
                        |r| r.set_width(val),
                    );
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "rectangularApertureHeight".to_string(),
                label: "Height".to_string(),
                value: rectangle.height(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_rectangle(
                        rect_height,
                        "`set_height` of rectangle",
                        on_shape_change,
                        |r| r.set_height(val),
                    );
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
