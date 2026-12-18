use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigU8Input, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::distributions::position::{HexagonalTiling, PosDistType};
use uom::si::f64::Length;

/// Editor for a hexagonal-tiling ray position distribution.
#[component]
pub fn HexagonalTilingEditor(
    hexagonal: HexagonalTiling,
    on_save: EventHandler<PosDistType>,
    readonly: bool,
) -> Element {
    let elements = vec![
        rsx! {
            NodeConfigU8Input {
                id: "hexagonalTilingNrOfHex".to_string(),
                label: "#Hexagons".to_string(),
                value: hexagonal.nr_of_hex_along_radius(),
                readonly,
                onchange: move |val: u8| {
                    let mut updated = hexagonal;
                    updated.set_nr_of_hex_along_radius(val);
                    on_save.call(updated.into());
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "hexagonalTilingRadius".to_string(),
                label: "Radius".to_string(),
                value: hexagonal.radius(),
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    let mut updated = hexagonal;
                    match updated.set_radius(val) {
                        Ok(()) => on_save.call(updated.into()),
                        Err(err) => OPOSSUM_UI_LOGS.write().add_log(&format!(
                            "Validation failed in `set_radius` of hexagonal_tiling: {err}"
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
