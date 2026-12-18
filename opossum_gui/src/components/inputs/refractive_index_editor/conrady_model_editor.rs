use crate::components::node_editor::inputs::input_components::{
    LabeledQuantityInput, NodeConfigPlainF64Input, RowedElements,
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::refractive_index::{RefrIndexConrady, RefractiveIndexType};
use uom::si::f64::Length;

fn coeff_input(
    id: &str,
    label: &str,
    value: f64,
    model: RefrIndexConrady,
    setter: fn(&mut RefrIndexConrady, f64),
    on_change: EventHandler<RefractiveIndexType>,
    readonly: bool,
) -> Element {
    rsx! {
        NodeConfigPlainF64Input {
            id: id.to_string(),
            label: label.to_string(),
            value,
            readonly,
            onchange: move |val: f64| {
                let mut updated = model.clone();
                setter(&mut updated, val);
                on_change.call(updated.into());
            },
        }
    }
}

/// Editor for the Conrady dispersion model ([`RefrIndexConrady`]).
#[component]
pub fn ConradyModelEditor(
    model: RefrIndexConrady,
    on_change: EventHandler<RefractiveIndexType>,
    readonly: bool,
) -> Element {
    let wvl_range = model.wavelength_range();
    let m_start = model.clone();
    let m_end = model.clone();

    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "refractiveIndexConradyWvlStart".to_string(),
                label: "Start λ".to_string(),
                value: wvl_range.start,
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    let mut updated = m_start.clone();
                    updated.set_wavelength_range_start(val);
                    on_change.call(updated.into());
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "refractiveIndexConradyWvlEnd".to_string(),
                label: "End λ".to_string(),
                value: wvl_range.end,
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    let mut updated = m_end.clone();
                    updated.set_wavelength_range_end(val);
                    on_change.call(updated.into());
                },
            }
        },
        coeff_input(
            "refractiveIndexConradyA",
            "A",
            model.n0(),
            model.clone(),
            RefrIndexConrady::set_n0,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexConradyB",
            "B",
            model.a(),
            model.clone(),
            RefrIndexConrady::set_a,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexConradyC",
            "C",
            model.b(),
            model,
            RefrIndexConrady::set_b,
            on_change,
            readonly,
        ),
    ];

    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
