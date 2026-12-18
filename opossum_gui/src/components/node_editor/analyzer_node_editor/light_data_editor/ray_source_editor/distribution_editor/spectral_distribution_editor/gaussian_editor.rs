use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigPlainF64Input, NodeConfigUsizeInput, RowedElements,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::spectral::{Gaussian, SpecDistType},
    error::OpmResult,
};
use uom::si::f64::Length;

/// Applies a fallible mutation to a copy of `gaussian` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_gaussian(
    mut gaussian: Gaussian,
    context: &str,
    on_save: EventHandler<SpecDistType>,
    mutate: impl FnOnce(&mut Gaussian) -> OpmResult<()>,
) {
    match mutate(&mut gaussian) {
        Ok(()) => on_save.call(gaussian.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for a Gaussian spectral ray distribution.
#[component]
pub fn GaussianSpectrumEditor(
    gaussian: Gaussian,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Element {
    let g_mu = gaussian.clone();
    let g_fwhm = gaussian.clone();
    let g_power = gaussian.clone();
    let g_start = gaussian.clone();
    let g_end = gaussian.clone();
    let g_points = gaussian.clone();

    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "spectralGaussianCenterWavelength".to_string(),
                label: "Center λ".to_string(),
                value: gaussian.mu(),
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    update_gaussian(
                        g_mu.clone(),
                        "`set_mu` of spectral gaussian distribution",
                        on_save,
                        |g| g.set_mu(val),
                    );
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "spectralGaussianFwhm".to_string(),
                label: "FWHM".to_string(),
                value: gaussian.fwhm(),
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    update_gaussian(
                        g_fwhm.clone(),
                        "`set_fwhm` of spectral gaussian distribution",
                        on_save,
                        |g| g.set_fwhm(val),
                    );
                },
            }
        },
        rsx! {
            NodeConfigPlainF64Input {
                id: "spectralGaussianPower".to_string(),
                label: "Power".to_string(),
                value: gaussian.power(),
                readonly,
                onchange: move |val: f64| {
                    update_gaussian(
                        g_power.clone(),
                        "`set_power` of spectral gaussian distribution",
                        on_save,
                        |g| g.set_power(val),
                    );
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "spectralGaussianStartWavelength".to_string(),
                label: "Start λ".to_string(),
                value: gaussian.wvl_start(),
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    update_gaussian(
                        g_start.clone(),
                        "`set_wvl_start` of spectral gaussian distribution",
                        on_save,
                        |g| g.set_wvl_start(val),
                    );
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "spectralGaussianEndWavelength".to_string(),
                label: "End λ".to_string(),
                value: gaussian.wvl_end(),
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    update_gaussian(
                        g_end.clone(),
                        "`set_wvl_end` of spectral gaussian distribution",
                        on_save,
                        |g| g.set_wvl_end(val),
                    );
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "spectralGaussianNumPoints".to_string(),
                label: "#Points".to_string(),
                value: gaussian.num_points(),
                readonly,
                onchange: move |val: usize| {
                    update_gaussian(
                        g_points.clone(),
                        "`set_num_points` of spectral gaussian distribution",
                        on_save,
                        |g| g.set_num_points(val),
                    );
                },
            }
        },
    ];
    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
