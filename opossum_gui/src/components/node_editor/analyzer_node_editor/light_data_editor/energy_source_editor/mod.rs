mod energy_type_selection;
pub mod spectrum_from_file_editor;

use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::{
        analyzer_node_editor::light_data_editor::ray_source_editor::distribution_editor::spectral_distribution_editor::{
            RaySpectralDistributionEditor, RaySpectralDistributionSelector,
        },
        hooks::use_synced_signal,
        inputs::input_components::LabeledQuantityInput,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use energy_type_selection::EnergyDataBuilderSelector;
use opossum_core::{
    distributions::spectral::SpecDistType,
    prelude::{EnergyDataBuilder, EnergySpectralDist, LightDataBuilder},
};
use uom::si::f64::{Energy, Length};

#[component]
pub fn EnergySourceEditor(
    energy_data_builder: EnergyDataBuilder,
    on_save: EventHandler<LightDataBuilder>,
    readonly: bool,
) -> Element {
    let mut energy_data_builder_sig = use_synced_signal(energy_data_builder);

    let on_energy_data_builder_save = EventHandler::new(move |new_builder: EnergyDataBuilder| {
        if new_builder != *energy_data_builder_sig.read() {
            on_save.call(new_builder.clone().into());
            energy_data_builder_sig.set(new_builder);
        }
    });

    rsx! {
        EnergyDataBuilderSelector {
            energy_data_builder_sig,
            on_energy_data_builder_save,
            readonly,
        }
        EnergyDataEditor {
            energy_data_builder_sig,
            on_save: on_energy_data_builder_save,
            readonly,
        }
    }
}

#[component]
pub fn EnergyDataEditor(
    energy_data_builder_sig: ReadSignal<EnergyDataBuilder>,
    on_save: EventHandler<EnergyDataBuilder>,
    readonly: bool,
) -> Element {
    match energy_data_builder_sig() {
        EnergyDataBuilder::Raw(_) => rsx! {},
        EnergyDataBuilder::SpectralDist(dist) => rsx! {
            EnergySpectralDistEditor { dist, on_save, readonly }
        },
    }
}

#[component]
fn EnergySpectralDistEditor(
    dist: EnergySpectralDist,
    on_save: EventHandler<EnergyDataBuilder>,
    readonly: bool,
) -> Element {
    let mut spect_dist_sig = use_synced_signal(dist.spect_dist().clone());
    let dist_for_spec = dist.clone();
    let dist_for_energy = dist.clone();
    let dist_for_res = dist.clone();
    let show_resolution = matches!(dist.spect_dist(), SpecDistType::LaserLines(_));
    let total_energy = *dist.total_energy();
    let spectral_resolution = *dist.spectral_resolution();

    let on_spect_dist_save = EventHandler::new(move |new_spec: SpecDistType| {
        spect_dist_sig.set(new_spec.clone());
        let mut updated = dist_for_spec.clone();
        updated.set_spect_dist(new_spec);
        on_save.call(EnergyDataBuilder::SpectralDist(updated));
    });

    rsx! {
        LabeledQuantityInput::<Energy> {
            id: "energySpectralDistTotalEnergy".to_string(),
            label: "Total energy".to_string(),
            value: total_energy,
            default_unit: "J",
            display_mode: UnitDisplayMode::KeepUnit,
            readonly,
            onchange: move |new_energy: Energy| {
                let mut updated = dist_for_energy.clone();
                match updated.set_total_energy(new_energy) {
                    Ok(()) => on_save.call(EnergyDataBuilder::SpectralDist(updated)),
                    Err(err) => OPOSSUM_UI_LOGS
                        .write()
                        .add_log(&format!("Validation failed in `set_total_energy`: {err}")),
                }
            },
        }
        RaySpectralDistributionSelector {
            spect_dist_type_sig: spect_dist_sig,
            on_save: on_spect_dist_save,
            readonly,
        }
        RaySpectralDistributionEditor {
            spect_dist_type_sig: spect_dist_sig,
            on_save: on_spect_dist_save,
            readonly,
        }
        if show_resolution {
            LabeledQuantityInput::<Length> {
                id: "energyLaserLinesSpectralResolution".to_string(),
                label: "Resolution".to_string(),
                value: spectral_resolution,
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |new_res: Length| {
                    let mut updated = dist_for_res.clone();
                    match updated.set_spectral_resolution(new_res) {
                        Ok(()) => on_save.call(EnergyDataBuilder::SpectralDist(updated)),
                        Err(err) => OPOSSUM_UI_LOGS.write().add_log(&format!(
                            "Validation failed in `set_spectral_resolution`: {err}"
                        )),
                    }
                },
            }
        }
    }
}
