use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigUsizeInput, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::position::{PosDistType, SobolDist},
    error::OpmResult,
};
use uom::si::f64::Length;

/// Applies a fallible mutation to a copy of `sobol` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_sobol(
    mut sobol: SobolDist,
    context: &str,
    on_save: EventHandler<PosDistType>,
    mutate: impl FnOnce(&mut SobolDist) -> OpmResult<()>,
) {
    match mutate(&mut sobol) {
        Ok(()) => on_save.call(sobol.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for a Sobol quasi-random ray position distribution.
#[component]
pub fn SobolEditor(
    sobol: SobolDist,
    on_save: EventHandler<PosDistType>,
    readonly: bool,
) -> Element {
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "sobolLengthX".to_string(),
                label: "Length X".to_string(),
                value: sobol.side_length_x(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_sobol(sobol, "`set_side_length_x` of sobol", on_save, |s| s.set_side_length_x(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "sobolLengthY".to_string(),
                label: "Length Y".to_string(),
                value: sobol.side_length_y(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_sobol(sobol, "`set_side_length_y` of sobol", on_save, |s| s.set_side_length_y(val));
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "sobolPoints".to_string(),
                label: "#Points".to_string(),
                value: sobol.nr_of_points(),
                readonly,
                onchange: move |val: usize| {
                    update_sobol(sobol, "`set_nr_of_points` of sobol", on_save, |s| s.set_nr_of_points(val));
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
