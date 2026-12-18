use crate::components::node_editor::inputs::input_components::{
    LabeledQuantityInput, NodeConfigPlainF64Input, RowedElements,
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{prelude::RefrIndexSellmeier1, refractive_index::RefractiveIndexType};
use uom::si::f64::Length;

fn coeff_input(
    id: &str,
    label: &str,
    value: f64,
    model: RefrIndexSellmeier1,
    setter: fn(&mut RefrIndexSellmeier1, f64),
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

/// Editor for the Sellmeier1 dispersion model ([`RefrIndexSellmeier1`]).
#[component]
pub fn Sellmeier1ModelEditor(
    model: RefrIndexSellmeier1,
    on_change: EventHandler<RefractiveIndexType>,
    readonly: bool,
) -> Element {
    let wvl_range = model.wavelength_range();
    let m_start = model.clone();
    let m_end = model.clone();

    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "refractiveIndexSellmeier1WvlStart".to_string(),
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
                id: "refractiveIndexSellmeier1WvlEnd".to_string(),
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
            "refractiveIndexSellmeier1K1",
            "K1",
            model.k1(),
            model.clone(),
            RefrIndexSellmeier1::set_k1,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSellmeier1K2",
            "K2",
            model.k2(),
            model.clone(),
            RefrIndexSellmeier1::set_k2,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSellmeier1K3",
            "K3",
            model.k3(),
            model.clone(),
            RefrIndexSellmeier1::set_k3,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSellmeier1L1",
            "L1",
            model.l1(),
            model.clone(),
            RefrIndexSellmeier1::set_l1,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSellmeier1L2",
            "L2",
            model.l2(),
            model.clone(),
            RefrIndexSellmeier1::set_l2,
            on_change,
            readonly,
        ),
        coeff_input(
            "refractiveIndexSellmeier1L3",
            "L3",
            model.l3(),
            model,
            RefrIndexSellmeier1::set_l3,
            on_change,
            readonly,
        ),
    ];

    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
