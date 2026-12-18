use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigUsizeInput, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::position::{PosDistType, Random},
    error::OpmResult,
};
use uom::si::f64::Length;

/// Applies a fallible mutation to a copy of `random` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_random(
    mut random: Random,
    context: &str,
    on_save: EventHandler<PosDistType>,
    mutate: impl FnOnce(&mut Random) -> OpmResult<()>,
) {
    match mutate(&mut random) {
        Ok(()) => on_save.call(random.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for a random ray position distribution.
#[component]
pub fn RandomEditor(random: Random, on_save: EventHandler<PosDistType>, readonly: bool) -> Element {
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "randomLengthX".to_string(),
                label: "Length X".to_string(),
                value: random.side_length_x(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_random(random, "`set_side_length_x` of random", on_save, |r| r.set_side_length_x(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "randomLengthY".to_string(),
                label: "Length Y".to_string(),
                value: random.side_length_y(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_random(random, "`set_side_length_y` of random", on_save, |r| r.set_side_length_y(val));
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "randomPoints".to_string(),
                label: "#Points".to_string(),
                value: random.nr_of_points(),
                readonly,
                onchange: move |val: usize| {
                    update_random(random, "`set_nr_of_points` of random", on_save, |r| r.set_nr_of_points(val));
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
