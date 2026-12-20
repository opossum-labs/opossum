//! Editor of a continuous spectrum: its shape and its spectral phase.
use super::{gaussian_editor::GaussianSpectrumEditor, spectral_phase_inputs::SpectralPhaseInputs};
use crate::components::node_editor::{
    analyzer_node_editor::light_data_editor::default_gaussian,
    inputs::{input_components::LabeledSelect, select_options_from_enum_iterator},
};
use dioxus::prelude::*;
use opossum_core::{
    distributions::spectral::{
        ContinuousSpectrum, Gaussian, SpecDistType, SpectralPhase, SpectralShape,
    },
    utils::default_from_name::DefaultFromName,
};

/// Edits a continuous spectrum: the kind of its shape, the parameters of that shape, and the
/// spectral phase, which every shape has. Every change saves the whole spectrum.
#[component]
pub fn ContinuousSpectrumEditor(
    spectrum: ContinuousSpectrum,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Element {
    let phase = spectrum.phase().clone();
    let shape = spectrum.shape().clone();
    let of_phase = spectrum.clone();
    let save_shape = EventHandler::new(move |shape: SpectralShape| {
        let mut spectrum = spectrum.clone();
        spectrum.set_shape(shape);
        on_save.call(spectrum.into());
    });
    let save_phase = EventHandler::new(move |phase: SpectralPhase| {
        let mut spectrum = of_phase.clone();
        spectrum.set_phase(phase);
        on_save.call(spectrum.into());
    });
    let shape_editor = match &shape {
        SpectralShape::Gaussian(gaussian) => rsx! {
            GaussianSpectrumEditor {
                gaussian: gaussian.clone(),
                on_save: move |gaussian: Gaussian| save_shape.call(gaussian.into()),
                readonly,
            }
        },
    };
    rsx! {
        LabeledSelect {
            id: "selectSpectralShape",
            label: "Spectral shape",
            options: select_options_from_enum_iterator(&shape, None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(shape) = SpectralShape::default_from_name(e.value().as_str()) {
                    let default_wvl = crate::APP_CONFIG.read().default_wavelength();
                    let configured_shape = match shape {
                        SpectralShape::Gaussian(_) => default_gaussian(default_wvl).into(),
                    };
                    save_shape.call(configured_shape);
                }
            },
        }
        {shape_editor}
        SpectralPhaseInputs { phase, on_save: save_phase, readonly }
    }
}
