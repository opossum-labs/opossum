use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigUsizeInput, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::position::{Grid, PosDistType},
    error::OpmResult,
};
use uom::si::f64::Length;

/// Applies a fallible mutation to a copy of `grid` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_grid(
    mut grid: Grid,
    context: &str,
    on_save: EventHandler<PosDistType>,
    mutate: impl FnOnce(&mut Grid) -> OpmResult<()>,
) {
    match mutate(&mut grid) {
        Ok(()) => on_save.call(grid.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for a rectangular grid ray position distribution.
#[component]
pub fn GridEditor(grid: Grid, on_save: EventHandler<PosDistType>, readonly: bool) -> Element {
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "gridLengthX".to_string(),
                label: "Length X".to_string(),
                value: grid.side_length_x(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_grid(grid, "`set_side_length_x` of grid", on_save, |g| g.set_side_length_x(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "gridLengthY".to_string(),
                label: "Length Y".to_string(),
                value: grid.side_length_y(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_grid(grid, "`set_side_length_y` of grid", on_save, |g| g.set_side_length_y(val));
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "gridNrOfPointsX".to_string(),
                label: "#Points X".to_string(),
                value: grid.nr_of_points_x(),
                readonly,
                onchange: move |val: usize| {
                    update_grid(grid, "`set_nr_of_points_x` of grid", on_save, |g| g.set_nr_of_points_x(val));
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "gridNrOfPointsY".to_string(),
                label: "#Points Y".to_string(),
                value: grid.nr_of_points_y(),
                readonly,
                onchange: move |val: usize| {
                    update_grid(grid, "`set_nr_of_points_y` of grid", on_save, |g| g.set_nr_of_points_y(val));
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
