mod gaussian_editor;
mod laser_lines_editor;
mod narrowband_pulse_editor;
mod spectral_phase_inputs;

use crate::components::node_editor::{
    accordion::AccordionItem,
    analyzer_node_editor::light_data_editor::{
        default_gaussian, default_narrowband_pulse, default_ray_laser_lines,
    },
    hooks::use_synced_signal,
    inputs::{input_components::LabeledSelect, select_options_from_enum_iterator},
};
use dioxus::prelude::*;
use gaussian_editor::GaussianSpectrumEditor;
use laser_lines_editor::LaserLineInput;
use narrowband_pulse_editor::NarrowbandPulseEditor;
use opossum_core::{
    distributions::spectral::{SpecDistType, SpectralPhase},
    prelude::RayDataSource,
    utils::default_from_name::DefaultFromName,
};
use spectral_phase_inputs::SpectralPhaseInputs;

#[component]
pub fn RaySpectralDistributionEditor(
    spect_dist_type_sig: ReadSignal<SpecDistType>,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Element {
    match &*spect_dist_type_sig.read() {
        SpecDistType::Gaussian(g) => rsx! {
            GaussianSpectrumEditor {
                gaussian: g.clone(),
                on_save,
                readonly,
            }
        },
        SpecDistType::LaserLines(laser_lines) => {
            rsx! {
                LaserLineInput {
                    laser_lines: laser_lines.clone(),
                    on_save,
                    readonly,
                }
            }
        }
        SpecDistType::NarrowbandPulse(pulse) => {
            rsx! {
                NarrowbandPulseEditor { pulse: pulse.clone(), on_save, readonly }
            }
        }
    }
}

#[component]
pub fn SpectralDistributionEditor(
    spect_dist_type: SpecDistType,
    ray_data_builder_sig: ReadSignal<RayDataSource>,
    on_save: EventHandler<RayDataSource>,
    readonly: bool,
) -> Element {
    let mut spect_dist_type_sig = use_synced_signal(spect_dist_type);
    let on_spect_dist_save = EventHandler::new(move |new_spect_dist_type: SpecDistType| {
        spect_dist_type_sig.set(new_spect_dist_type);
        let mut ray_data_builder = ray_data_builder_sig.read().clone();
        ray_data_builder.set_spectral_dist(spect_dist_type_sig.read().clone());
        on_save.call(ray_data_builder);
    });
    // the phase belongs to its spectrum: a spectrum of another kind starts without one
    let on_kind_change = EventHandler::new(move |new_spect_dist_type: SpecDistType| {
        spect_dist_type_sig.set(new_spect_dist_type.clone());
        let mut source = ray_data_builder_sig.read().clone();
        source.set_spectral_dist(new_spect_dist_type);
        source.set_spectral_phase(SpectralPhase::default());
        on_save.call(source);
    });
    // a phase stretches a continuous spectrum into a pulse; separate lines and a narrowband pulse,
    // which has its own envelope, take none
    let has_phase = matches!(&*spect_dist_type_sig.read(), SpecDistType::Gaussian(_));
    let source = ray_data_builder_sig.read().clone();
    let spectral_phase = source.spectral_phase().cloned().unwrap_or_default();
    let accordion_item_content = rsx! {
        RaySpectralDistributionSelector {
            spect_dist_type_sig,
            on_save: on_kind_change,
            readonly,
        }
        RaySpectralDistributionEditor {
            spect_dist_type_sig,
            on_save: on_spect_dist_save,
            readonly,
        }
        if has_phase {
            SpectralPhaseInputs {
                spectral_phase,
                ray_data_builder_sig,
                on_save,
                readonly,
            }
        }
    };
    rsx! {
        AccordionItem {
            elements: vec![accordion_item_content],
            header: "Spectral Distribution",
            header_id: "sourceSpectralDistHeading",
            parent_id: "accordionSourceDists",
            content_id: "sourceSpectralDistCollapse",
            level: 2,
        }
    }
}

#[component]
pub fn RaySpectralDistributionSelector(
    spect_dist_type_sig: ReadSignal<SpecDistType>,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Element {
    rsx! {
        LabeledSelect {
            id: "selectRaysSpectralDistribution",
            label: "Rays Spectral Distribution",
            options: select_options_from_enum_iterator(&*spect_dist_type_sig.read(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                let val = e.value();
                if let Some(sdt) = SpecDistType::default_from_name(val.as_str()) {
                    let default_wvl = crate::APP_CONFIG.read().default_wavelength();
                    let configured_sdt = match sdt {
                        SpecDistType::Gaussian(_) => {
                            SpecDistType::Gaussian(default_gaussian(default_wvl))
                        }
                        SpecDistType::LaserLines(_) => {
                            SpecDistType::LaserLines(default_ray_laser_lines(default_wvl))
                        }
                        SpecDistType::NarrowbandPulse(_) => {
                            SpecDistType::NarrowbandPulse(default_narrowband_pulse(default_wvl))
                        }
                    };
                    on_save.call(configured_sdt);
                }
            },
        }
    }
}
