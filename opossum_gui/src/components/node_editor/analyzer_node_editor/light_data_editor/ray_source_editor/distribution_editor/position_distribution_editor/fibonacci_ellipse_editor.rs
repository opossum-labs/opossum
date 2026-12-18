use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigUsizeInput, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::position::{FibonacciEllipse, PosDistType},
    error::OpmResult,
};
use uom::si::f64::Length;

/// Applies a fallible mutation to a copy of `ellipse` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_ellipse(
    mut ellipse: FibonacciEllipse,
    context: &str,
    on_save: EventHandler<PosDistType>,
    mutate: impl FnOnce(&mut FibonacciEllipse) -> OpmResult<()>,
) {
    match mutate(&mut ellipse) {
        Ok(()) => on_save.call(ellipse.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for a Fibonacci-ellipse ray position distribution.
#[component]
pub fn FibonacciEllipseEditor(
    ellipse: FibonacciEllipse,
    on_save: EventHandler<PosDistType>,
    readonly: bool,
) -> Element {
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "fibonacciEllipseMajorAxis".to_string(),
                label: "Major axis".to_string(),
                value: ellipse.radius_x(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_ellipse(ellipse, "`set_radius_x` of fibonacci-ellipse", on_save, |e| e.set_radius_x(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "fibonacciEllipseMinorAxis".to_string(),
                label: "Minor axis".to_string(),
                value: ellipse.radius_y(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_ellipse(ellipse, "`set_radius_y` of fibonacci-ellipse", on_save, |e| e.set_radius_y(val));
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "fibonacciEllipsePoints".to_string(),
                label: "#Points".to_string(),
                value: ellipse.nr_of_points(),
                readonly,
                onchange: move |val: usize| {
                    update_ellipse(ellipse, "`set_nr_of_points` of fibonacci-ellipse", on_save, |e| e.set_nr_of_points(val));
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
