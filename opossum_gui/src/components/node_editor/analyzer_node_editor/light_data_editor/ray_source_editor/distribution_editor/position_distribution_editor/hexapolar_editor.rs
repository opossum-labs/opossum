use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigU8Input, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::distributions::position::{Hexapolar, PosDistType};
use uom::si::f64::Length;

/// Editor for a hexapolar ray position distribution.
#[component]
pub fn HexapolarEditor(
    hexapolar: Hexapolar,
    on_save: EventHandler<PosDistType>,
    readonly: bool,
) -> Element {
    let elements = vec![
        rsx! {
            NodeConfigU8Input {
                id: "hexapolarNrOfRings".to_string(),
                label: "#Rings".to_string(),
                value: hexapolar.nr_of_rings(),
                readonly,
                onchange: move |val: u8| {
                    let mut updated = hexapolar;
                    updated.set_nr_of_rings(val);
                    on_save.call(updated.into());
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "hexapolarRadius".to_string(),
                label: "Radius".to_string(),
                value: hexapolar.radius(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    let mut updated = hexapolar;
                    match updated.set_radius(val) {
                        Ok(()) => on_save.call(updated.into()),
                        Err(err) => OPOSSUM_UI_LOGS.write().add_log(&format!(
                            "Validation failed in `set_radius` of hexapolar: {err}"
                        )),
                    }
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
