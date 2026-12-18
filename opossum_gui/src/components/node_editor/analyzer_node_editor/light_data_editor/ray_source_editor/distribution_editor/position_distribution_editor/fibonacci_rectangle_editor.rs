use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigUsizeInput, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::position::{FibonacciRectangle, PosDistType},
    error::OpmResult,
};
use uom::si::f64::Length;

/// Applies a fallible mutation to a copy of `rect` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_rect(
    mut rect: FibonacciRectangle,
    context: &str,
    on_save: EventHandler<PosDistType>,
    mutate: impl FnOnce(&mut FibonacciRectangle) -> OpmResult<()>,
) {
    match mutate(&mut rect) {
        Ok(()) => on_save.call(rect.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for a Fibonacci-rectangle ray position distribution.
#[component]
pub fn FibonacciRectangleEditor(
    rect: FibonacciRectangle,
    on_save: EventHandler<PosDistType>,
    readonly: bool,
) -> Element {
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "fibonacciRectLengthX".to_string(),
                label: "Length X".to_string(),
                value: rect.side_length_x(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_rect(rect, "`set_side_length_x` of fibonacci-rectangle", on_save, |r| r.set_side_length_x(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "fibonacciRectLengthY".to_string(),
                label: "Length Y".to_string(),
                value: rect.side_length_y(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_rect(rect, "`set_side_length_y` of fibonacci-rectangle", on_save, |r| r.set_side_length_y(val));
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "fibonacciRectPoints".to_string(),
                label: "#Points".to_string(),
                value: rect.nr_of_points(),
                readonly,
                onchange: move |val: usize| {
                    update_rect(rect, "`set_nr_of_points` of fibonacci-rectangle", on_save, |r| r.set_nr_of_points(val));
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
