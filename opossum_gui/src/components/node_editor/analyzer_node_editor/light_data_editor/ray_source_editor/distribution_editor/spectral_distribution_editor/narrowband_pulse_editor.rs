//! Editor of a narrowband pulse: its wavelength and its envelope in time.
use crate::components::{
    logger::LogResultExt,
    node_editor::inputs::{
        InputParam, IntoInputData, IntoInputDataStrings,
        input_components::{LabeledSelect, RowedInputs},
        select_options_from_enum_iterator,
    },
};
use dioxus::prelude::*;
use opossum_core::{
    distributions::spectral::{
        NarrowbandPulse, SpecDistType,
        temporal_envelope::{TempFlatTop, TempGaussian, TemporalEnvelope},
    },
    meter,
    utils::{default_from_name::DefaultFromName, try_f64_to_usize},
};
use strum::EnumIter;
use uom::si::{f64::Time, time::second};

/// The parameters of a narrowband pulse besides its envelope.
#[derive(Clone, Copy, PartialEq, Debug, Eq, EnumIter)]
pub enum NarrowbandPulseParam {
    Wavelength,
}

impl From<NarrowbandPulseParam> for InputParam {
    fn from(value: NarrowbandPulseParam) -> Self {
        match value {
            NarrowbandPulseParam::Wavelength => Self::SIUnit("λ".into(), "m".into()),
        }
    }
}

impl IntoInputDataStrings<NarrowbandPulse> for NarrowbandPulseParam {
    fn create_id_string(&self) -> String {
        let id_str = match self {
            Self::Wavelength => "Wavelength",
        };
        format!("spectralNarrowbandPulse{id_str}Input")
    }

    fn create_value_string(&self, obj: &NarrowbandPulse) -> String {
        match self {
            Self::Wavelength => format!("{}", obj.wavelength().value),
        }
    }
}

impl IntoInputData<f64, NarrowbandPulse, SpecDistType> for NarrowbandPulseParam {
    fn setter_from_obj(&self) -> impl FnMut(&mut NarrowbandPulse, f64) {
        match self {
            Self::Wavelength => move |obj: &mut NarrowbandPulse, val: f64| {
                obj.set_wavelength(meter!(val))
                    .log_err_with_context("`set_wavelength` of narrowband pulse");
            },
        }
    }
}

/// The parameters of a Gaussian envelope in time.
#[derive(Clone, Copy, PartialEq, Debug, Eq, EnumIter)]
pub enum TempGaussianParam {
    Fwhm,
    Power,
    NumPoints,
}

impl From<TempGaussianParam> for InputParam {
    fn from(value: TempGaussianParam) -> Self {
        match value {
            TempGaussianParam::Fwhm => Self::SIUnit("FWHM".into(), "s".into()),
            TempGaussianParam::Power => Self::F64("Power".into()),
            TempGaussianParam::NumPoints => Self::Usize("#Points in time".into()),
        }
    }
}

impl IntoInputDataStrings<TempGaussian> for TempGaussianParam {
    fn create_id_string(&self) -> String {
        let id_str = match self {
            Self::Fwhm => "FWHM",
            Self::Power => "Power",
            Self::NumPoints => "NumPoints",
        };
        format!("temporalGaussian{id_str}Input")
    }

    fn create_value_string(&self, obj: &TempGaussian) -> String {
        match self {
            Self::Fwhm => format!("{}", obj.fwhm().value),
            Self::Power => format!("{}", obj.power()),
            Self::NumPoints => format!("{}", obj.num_points()),
        }
    }
}

impl IntoInputData<f64, TempGaussian, TemporalEnvelope> for TempGaussianParam {
    fn setter_from_obj(&self) -> impl FnMut(&mut TempGaussian, f64) {
        match self {
            Self::Fwhm => move |obj: &mut TempGaussian, val: f64| {
                obj.set_fwhm(Time::new::<second>(val))
                    .log_err_with_context("`set_fwhm` of temporal gaussian envelope");
            },
            Self::Power => move |obj: &mut TempGaussian, val: f64| {
                obj.set_power(val)
                    .log_err_with_context("`set_power` of temporal gaussian envelope");
            },
            Self::NumPoints => move |obj: &mut TempGaussian, val: f64| {
                if let Some(val) = try_f64_to_usize(val) {
                    obj.set_num_points(val)
                        .log_err_with_context("`set_num_points` of temporal gaussian envelope");
                }
            },
        }
    }
}

/// The parameters of a flat envelope in time.
#[derive(Clone, Copy, PartialEq, Debug, Eq, EnumIter)]
pub enum TempFlatTopParam {
    Duration,
    NumPoints,
}

impl From<TempFlatTopParam> for InputParam {
    fn from(value: TempFlatTopParam) -> Self {
        match value {
            TempFlatTopParam::Duration => Self::SIUnit("Duration".into(), "s".into()),
            TempFlatTopParam::NumPoints => Self::Usize("#Points in time".into()),
        }
    }
}

impl IntoInputDataStrings<TempFlatTop> for TempFlatTopParam {
    fn create_id_string(&self) -> String {
        let id_str = match self {
            Self::Duration => "Duration",
            Self::NumPoints => "NumPoints",
        };
        format!("temporalFlatTop{id_str}Input")
    }

    fn create_value_string(&self, obj: &TempFlatTop) -> String {
        match self {
            Self::Duration => format!("{}", obj.duration().value),
            Self::NumPoints => format!("{}", obj.num_points()),
        }
    }
}

impl IntoInputData<f64, TempFlatTop, TemporalEnvelope> for TempFlatTopParam {
    fn setter_from_obj(&self) -> impl FnMut(&mut TempFlatTop, f64) {
        match self {
            Self::Duration => move |obj: &mut TempFlatTop, val: f64| {
                obj.set_duration(Time::new::<second>(val))
                    .log_err_with_context("`set_duration` of temporal flat-top envelope");
            },
            Self::NumPoints => move |obj: &mut TempFlatTop, val: f64| {
                if let Some(val) = try_f64_to_usize(val) {
                    obj.set_num_points(val)
                        .log_err_with_context("`set_num_points` of temporal flat-top envelope");
                }
            },
        }
    }
}

/// Edits a narrowband pulse: its wavelength, the kind of its envelope in time, and the
/// parameters of that envelope. Every change saves the whole pulse.
#[component]
pub fn NarrowbandPulseEditor(
    pulse: NarrowbandPulse,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Element {
    let pulse_with_envelope = pulse.clone();
    let on_envelope_save = EventHandler::new(move |envelope: TemporalEnvelope| {
        let mut pulse = pulse_with_envelope.clone();
        pulse.set_envelope(envelope);
        on_save.call(pulse.into());
    });
    let envelope_inputs = match pulse.envelope() {
        TemporalEnvelope::Gaussian(gaussian) => {
            TempGaussianParam::to_input_data_vec(gaussian, on_envelope_save, readonly)
        }
        TemporalEnvelope::FlatTop(flat_top) => {
            TempFlatTopParam::to_input_data_vec(flat_top, on_envelope_save, readonly)
        }
    };
    rsx! {
        RowedInputs { inputs: NarrowbandPulseParam::to_input_data_vec(&pulse, on_save, readonly) }
        LabeledSelect {
            id: "selectNarrowbandPulseEnvelope",
            label: "Temporal envelope",
            options: select_options_from_enum_iterator(pulse.envelope(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(envelope) = TemporalEnvelope::default_from_name(e.value().as_str()) {
                    on_envelope_save.call(envelope);
                }
            },
        }
        RowedInputs { inputs: envelope_inputs }
    }
}
