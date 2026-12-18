use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledCheckboxInput, LabeledQuantityInput, NodeConfigPlainF64Input, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::energy::{EnergyDistType, EnergyDistribution, General2DGaussian},
    error::OpmResult,
};
use uom::si::f64::{Angle, Energy, Length};

/// Applies a fallible mutation to a copy of `gaussian` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_gaussian(
    mut gaussian: General2DGaussian,
    context: &str,
    on_save: EventHandler<EnergyDistType>,
    mutate: impl FnOnce(&mut General2DGaussian) -> OpmResult<()>,
) {
    match mutate(&mut gaussian) {
        Ok(()) => on_save.call(gaussian.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for a 2D (super-)Gaussian ray energy distribution.
#[component]
pub fn General2DGaussianEditor(
    gaussian: General2DGaussian,
    on_save: EventHandler<EnergyDistType>,
    readonly: bool,
) -> Element {
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "energyGaussianCenterX".to_string(),
                label: "Center X".to_string(),
                value: gaussian.center().x,
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_gaussian(gaussian, "`set_center_x` of gaussian energy distribution", on_save, |g| g.set_center_x(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "energyGaussianCenterY".to_string(),
                label: "Center Y".to_string(),
                value: gaussian.center().y,
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_gaussian(gaussian, "`set_center_y` of gaussian energy distribution", on_save, |g| g.set_center_y(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "energyGaussianSigmaX".to_string(),
                label: "Sigma X".to_string(),
                value: gaussian.sigma().x,
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_gaussian(gaussian, "`set_sigma_x` of gaussian energy distribution", on_save, |g| g.set_sigma_x(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "energyGaussianSigmaY".to_string(),
                label: "Sigma Y".to_string(),
                value: gaussian.sigma().y,
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    update_gaussian(gaussian, "`set_sigma_y` of gaussian energy distribution", on_save, |g| g.set_sigma_y(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Energy> {
                id: "energyGaussianEnergy".to_string(),
                label: "Energy".to_string(),
                value: gaussian.get_total_energy(),
                default_unit: "mJ",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Energy| {
                    update_gaussian(gaussian, "`set_energy` of gaussian energy distribution", on_save, |g| g.set_energy(val));
                },
            }
        },
        rsx! {
            NodeConfigPlainF64Input {
                id: "energyGaussianPower".to_string(),
                label: "Power".to_string(),
                value: gaussian.power(),
                readonly,
                onchange: move |val: f64| {
                    update_gaussian(gaussian, "`set_power` of gaussian energy distribution", on_save, |g| g.set_power(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Angle> {
                id: "energyGaussianTheta".to_string(),
                label: "Theta".to_string(),
                value: gaussian.theta(),
                default_unit: "°",
                readonly,
                onchange: move |val: Angle| {
                    update_gaussian(gaussian, "`set_theta` of gaussian energy distribution", on_save, |g| g.set_theta(val));
                },
            }
        },
        rsx! {
            LabeledCheckboxInput {
                id: "energyGaussianRectangular".to_string(),
                label: "Rectangular".to_string(),
                value: format!("{}", gaussian.rectangular()),
                readonly,
                onchange: move |e: Event<FormData>| {
                    let mut updated = gaussian;
                    updated.set_rectangular(e.checked());
                    on_save.call(updated.into());
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
