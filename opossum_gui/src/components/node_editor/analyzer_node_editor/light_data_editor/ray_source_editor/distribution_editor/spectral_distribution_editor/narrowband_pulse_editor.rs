//! Editor of a narrowband pulse: its wavelength and its envelope in time.
use crate::components::node_editor::inputs::{
    input_components::{
        LabeledQuantityInput, LabeledSelect, NodeConfigPlainF64Input, NodeConfigUsizeInput,
        RowedElements,
    },
    save_if_valid, select_options_from_enum_iterator,
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    distributions::spectral::{
        NarrowbandPulse, SpecDistType,
        temporal_envelope::{TempFlatTop, TempGaussian, TemporalEnvelope},
    },
    utils::default_from_name::DefaultFromName,
};
use uom::si::f64::{Length, Time};

/// Inputs of a Gaussian envelope in time: FWHM, power and number of samples.
fn temp_gaussian_inputs(
    gaussian: &TempGaussian,
    on_save: EventHandler<TemporalEnvelope>,
    readonly: bool,
) -> Vec<Element> {
    let (fwhm, power, points) = (gaussian.fwhm(), gaussian.power(), gaussian.num_points());
    let rebuilt = move |fwhm, power, points| {
        let envelope = TempGaussian::new(fwhm, power, points);
        save_if_valid(envelope.map(TemporalEnvelope::from), on_save);
    };
    vec![
        rsx! {
            LabeledQuantityInput::<Time> {
                id: "temporalGaussianFwhm".to_string(),
                label: "FWHM".to_string(),
                value: fwhm,
                default_unit: "ps",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |fwhm: Time| rebuilt(fwhm, power, points),
            }
        },
        rsx! {
            NodeConfigPlainF64Input {
                id: "temporalGaussianPower".to_string(),
                label: "Power".to_string(),
                value: power,
                readonly,
                onchange: move |power: f64| rebuilt(fwhm, power, points),
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "temporalGaussianNumPoints".to_string(),
                label: "#Points in time".to_string(),
                value: points,
                readonly,
                onchange: move |points: usize| rebuilt(fwhm, power, points),
            }
        },
    ]
}

/// Inputs of a flat envelope in time: duration and number of samples.
fn temp_flat_top_inputs(
    flat_top: &TempFlatTop,
    on_save: EventHandler<TemporalEnvelope>,
    readonly: bool,
) -> Vec<Element> {
    let (duration, points) = (flat_top.duration(), flat_top.num_points());
    let rebuilt = move |duration, points| {
        let envelope = TempFlatTop::new(duration, points);
        save_if_valid(envelope.map(TemporalEnvelope::from), on_save);
    };
    vec![
        rsx! {
            LabeledQuantityInput::<Time> {
                id: "temporalFlatTopDuration".to_string(),
                label: "Duration".to_string(),
                value: duration,
                default_unit: "ps",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |duration: Time| rebuilt(duration, points),
            }
        },
        rsx! {
            NodeConfigUsizeInput {
                id: "temporalFlatTopNumPoints".to_string(),
                label: "#Points in time".to_string(),
                value: points,
                readonly,
                onchange: move |points: usize| rebuilt(duration, points),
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
    let (wavelength, envelope) = (pulse.wavelength(), pulse.envelope().clone());
    let rebuilt = move |wavelength, envelope| {
        let pulse = NarrowbandPulse::new(wavelength, envelope);
        save_if_valid(pulse.map(SpecDistType::from), on_save);
    };
    let save_envelope = EventHandler::new(move |envelope| rebuilt(wavelength, envelope));
    let envelope_inputs = match &envelope {
        TemporalEnvelope::Gaussian(gaussian) => {
            temp_gaussian_inputs(gaussian, save_envelope, readonly)
        }
        TemporalEnvelope::FlatTop(flat_top) => {
            temp_flat_top_inputs(flat_top, save_envelope, readonly)
        }
    };
    let wavelength_input = vec![rsx! {
        LabeledQuantityInput::<Length> {
            id: "spectralNarrowbandPulseWavelength".to_string(),
            label: "λ".to_string(),
            value: wavelength,
            default_unit: "nm",
            display_mode: UnitDisplayMode::KeepUnit,
            readonly,
            onchange: move |wavelength: Length| rebuilt(wavelength, envelope.clone()),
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
                if let Some(picked) = TemporalEnvelope::default_from_name(e.value().as_str()) {
                    save_envelope.call(picked);
                }
            },
        }
        RowedElements { elements: envelope_inputs, num_per_row: 2, fixed_cols: true }
    }
}
