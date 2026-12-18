use crate::components::node_editor::inputs::input_components::{
    LabeledQuantityInput, NodeConfigPlainF64Input, RowedElements,
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{prelude::RefrIndexSchott, refractive_index::RefractiveIndexType};
use uom::si::f64::Length;

fn coeff_input(
    id: &str,
    label: &str,
    value: f64,
    model: RefrIndexSchott,
    setter: fn(&mut RefrIndexSchott, f64),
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

/// Editor for the Schott dispersion model ([`RefrIndexSchott`]).
#[component]
pub fn SchottModelEditor(
    model: RefrIndexSchott,
    on_change: EventHandler<RefractiveIndexType>,
    readonly: bool,
) -> Element {
    let wvl_range = model.wavelength_range();
    let m_start = model.clone();
    let m_end = model.clone();

    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "refractiveIndexSchottWvlStart".to_string(),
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
                id: "refractiveIndexSchottWvlEnd".to_string(),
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
            "refractiveIndexSchottA",
            "A",
            model.a0(),
            model.clone(),
            RefrIndexSchott::set_a0,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSchottB",
            "B",
            model.a1(),
            model.clone(),
            RefrIndexSchott::set_a1,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSchottC",
            "C",
            model.a2(),
            model.clone(),
            RefrIndexSchott::set_a2,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSchottD",
            "D",
            model.a3(),
            model.clone(),
            RefrIndexSchott::set_a3,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSchottE",
            "E",
            model.a4(),
            model.clone(),
            RefrIndexSchott::set_a4,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSchottF",
            "F",
            model.a5(),
            model,
            RefrIndexSchott::set_a5,
            on_change,
            readonly,
        ),
    ];

    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
