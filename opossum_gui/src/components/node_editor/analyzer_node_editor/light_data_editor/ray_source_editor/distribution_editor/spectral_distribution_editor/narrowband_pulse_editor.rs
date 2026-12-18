//! Editor of a narrowband pulse: its wavelength and its envelope in time.
use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::{
        input_components::{
            LabeledQuantityInput, LabeledSelect, NodeConfigPlainF64Input, NodeConfigUsizeInput,
            RowedElements,
        },
        select_options_from_enum_iterator,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::spectral::{
        NarrowbandPulse, SpecDistType,
        temporal_envelope::{TempFlatTop, TempGaussian, TemporalEnvelope},
    },
    error::OpmResult,
    utils::default_from_name::DefaultFromName,
};
use uom::si::f64::{Length, Time};

/// Applies a fallible mutation to a copy of `pulse` and emits it on success, logging validation
/// errors without dispatching a spurious save event.
fn update_pulse(
    mut pulse: NarrowbandPulse,
    context: &str,
    on_save: EventHandler<SpecDistType>,
    mutate: impl FnOnce(&mut NarrowbandPulse) -> OpmResult<()>,
) {
    match mutate(&mut pulse) {
        Ok(()) => on_save.call(pulse.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Inputs of a Gaussian envelope in time: FWHM, power and number of samples.
fn temp_gaussian_inputs(
    pulse: &NarrowbandPulse,
    gaussian: &TempGaussian,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Vec<Element> {
    let (p_fwhm, g_fwhm) = (pulse.clone(), gaussian.clone());
    let (p_power, g_power) = (pulse.clone(), gaussian.clone());
    let (p_points, g_points) = (pulse.clone(), gaussian.clone());
    vec![
        rsx! {
            LabeledQuantityInput::<Time> {
                id: "temporalGaussianFwhm".to_string(),
                label: "FWHM".to_string(),
                value: gaussian.fwhm(),
                default_unit: "ps",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Time| {
                    let mut envelope = g_fwhm.clone();
                    update_pulse(
                        p_fwhm.clone(),
                        "`set_fwhm` of temporal gaussian envelope",
                        on_save,
                        |p| {
                            envelope.set_fwhm(val)?;
                            p.set_envelope(envelope.into());
                            Ok(())
                        },
                    );
                },
            }
        },
        rsx! {
            NodeConfigPlainF64Input {
                id: "temporalGaussianPower".to_string(),
                label: "Power".to_string(),
                value: gaussian.power(),
                readonly,
                onchange: move |val: f64| {
                    let mut envelope = g_power.clone();
                    update_pulse(
                        p_power.clone(),
                        "`set_power` of temporal gaussian envelope",
                        on_save,
                        |p| {
                            envelope.set_power(val)?;
                            p.set_envelope(envelope.into());
                            Ok(())
                        },
                    );
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "temporalGaussianNumPoints".to_string(),
                label: "#Points in time".to_string(),
                value: gaussian.num_points(),
                readonly,
                onchange: move |val: usize| {
                    let mut envelope = g_points.clone();
                    update_pulse(
                        p_points.clone(),
                        "`set_num_points` of temporal gaussian envelope",
                        on_save,
                        |p| {
                            envelope.set_num_points(val)?;
                            p.set_envelope(envelope.into());
                            Ok(())
                        },
                    );
                },
            }
        },
    ]
}

/// Inputs of a flat envelope in time: duration and number of samples.
fn temp_flat_top_inputs(
    pulse: &NarrowbandPulse,
    flat_top: &TempFlatTop,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Vec<Element> {
    let (p_duration, f_duration) = (pulse.clone(), flat_top.clone());
    let (p_points, f_points) = (pulse.clone(), flat_top.clone());
    vec![
        rsx! {
            LabeledQuantityInput::<Time> {
                id: "temporalFlatTopDuration".to_string(),
                label: "Duration".to_string(),
                value: flat_top.duration(),
                default_unit: "ps",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Time| {
                    let mut envelope = f_duration.clone();
                    update_pulse(
                        p_duration.clone(),
                        "`set_duration` of temporal flat-top envelope",
                        on_save,
                        |p| {
                            envelope.set_duration(val)?;
                            p.set_envelope(envelope.into());
                            Ok(())
                        },
                    );
                },
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "temporalFlatTopNumPoints".to_string(),
                label: "#Points in time".to_string(),
                value: flat_top.num_points(),
                readonly,
                onchange: move |val: usize| {
                    let mut envelope = f_points.clone();
                    update_pulse(
                        p_points.clone(),
                        "`set_num_points` of temporal flat-top envelope",
                        on_save,
                        |p| {
                            envelope.set_num_points(val)?;
                            p.set_envelope(envelope.into());
                            Ok(())
                        },
                    );
                },
            }
        },
    ]
}

/// Edits a narrowband pulse: its wavelength, the kind of its envelope in time, and the
/// parameters of that envelope. Every change saves the whole pulse.
#[component]
pub fn NarrowbandPulseEditor(
    pulse: NarrowbandPulse,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Element {
    let p_wavelength = pulse.clone();
    let p_envelope = pulse.clone();
    let envelope_inputs = match pulse.envelope() {
        TemporalEnvelope::Gaussian(gaussian) => {
            temp_gaussian_inputs(&pulse, gaussian, on_save, readonly)
        }
        TemporalEnvelope::FlatTop(flat_top) => {
            temp_flat_top_inputs(&pulse, flat_top, on_save, readonly)
        }
    };
    let wavelength_input = vec![rsx! {
        LabeledQuantityInput::<Length> {
            id: "spectralNarrowbandPulseWavelength".to_string(),
            label: "λ".to_string(),
            value: pulse.wavelength(),
            default_unit: "nm",
            display_mode: UnitDisplayMode::KeepUnit,
            readonly,
            onchange: move |val: Length| {
                update_pulse(
                    p_wavelength.clone(),
                    "`set_wavelength` of narrowband pulse",
                    on_save,
                    |p| p.set_wavelength(val),
                );
            },
        }
    }];
    rsx! {
        RowedElements { elements: wavelength_input, num_per_row: 2, fixed_cols: true }
        LabeledSelect {
            id: "selectNarrowbandPulseEnvelope",
            label: "Temporal envelope",
            options: select_options_from_enum_iterator(pulse.envelope(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(envelope) = TemporalEnvelope::default_from_name(e.value().as_str()) {
                    let mut pulse = p_envelope.clone();
                    pulse.set_envelope(envelope);
                    on_save.call(pulse.into());
                }
            },
        }
        RowedElements { elements: envelope_inputs, num_per_row: 2, fixed_cols: true }
    }
}
