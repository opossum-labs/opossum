//! Editor of the spectroscopic properties of a laser medium.
use crate::{
    OPOSSUM_UI_LOGS,
    components::{
        inputs::absorption_editor::{format_spectrum_summary, selected_file_path},
        node_editor::{
            hooks::use_synced_signal,
            inputs::input_components::{LabeledFileInput, LabeledOptionalQuantityInput},
        },
        primitives::card::{Card, CardContent, CardHeader, CardTitle},
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::{NumberFormat, QuantityDisplay, UnitDisplayMode};
use opossum_core::material::{CrossSection, SpectroscopicProperties};
use std::path::Path;
use uom::si::f64::{Area, Length, RadiantExposure, Time, VolumetricNumberDensity};

/// A change of the spectroscopic properties: the whole new section, or `None` to remove it.
#[derive(Debug, Clone, PartialEq)]
pub struct SpectroscopicPropertiesChangeEvent {
    pub spectroscopic: Option<SpectroscopicProperties>,
}

/// The values entered so far. The section exists only once all of them are given, as a laser
/// medium without any of them cannot be computed.
#[derive(Debug, Clone, PartialEq, Default)]
struct Draft {
    emission: Option<CrossSection>,
    absorption: Option<CrossSection>,
    density: Option<VolumetricNumberDensity>,
    lifetime: Option<Time>,
}

impl From<Option<&SpectroscopicProperties>> for Draft {
    fn from(spectroscopic: Option<&SpectroscopicProperties>) -> Self {
        spectroscopic.map_or_else(Self::default, |s| Self {
            emission: Some(s.emission_cross_section().clone()),
            absorption: Some(s.absorption_cross_section().clone()),
            density: Some(s.dopant_density()),
            lifetime: Some(s.fluorescence_lifetime()),
        })
    }
}

impl Draft {
    /// Emits the section if all values are given, or logs why they do not form one.
    fn save(&self, on_change: EventHandler<SpectroscopicPropertiesChangeEvent>) {
        let (Some(emission), Some(absorption), Some(density), Some(lifetime)) = (
            self.emission.clone(),
            self.absorption.clone(),
            self.density,
            self.lifetime,
        ) else {
            return;
        };
        match SpectroscopicProperties::new(emission, absorption, density, lifetime) {
            Ok(spectroscopic) => on_change.call(SpectroscopicPropertiesChangeEvent {
                spectroscopic: Some(spectroscopic),
            }),
            Err(err) => OPOSSUM_UI_LOGS.write().add_log(&format!(
                "Validation failed in spectroscopic properties: {err}"
            )),
        }
    }
}

/// Reads a cross section from a CSV file in nm and cm², or logs why it cannot.
fn load_cross_section(e: &Event<FormData>) -> Option<CrossSection> {
    let file_path = selected_file_path(e)?;
    match CrossSection::from_csv(Path::new(&file_path)) {
        Ok(cross_section) => Some(cross_section),
        Err(err) => {
            let msg = format!("Failed to read cross section CSV '{file_path}': {err}");
            log::error!("{msg}");
            OPOSSUM_UI_LOGS.write().add_log(&msg);
            None
        }
    }
}

/// The peak of the emission cross section and the saturation fluence there, if the medium has
/// one.
fn peak_of(spectroscopic: &SpectroscopicProperties) -> Option<(Length, Area, RadiantExposure)> {
    let emission = spectroscopic.emission_cross_section();
    let wavelength = emission.peak_wavelength()?;
    let sigma = emission.at(wavelength).ok()?;
    let fluence = spectroscopic.saturation_fluence(wavelength).ok()?;
    Some((wavelength, sigma, fluence))
}

/// Edits the spectroscopic properties of a material: two cross sections read from CSV files,
/// the dopant density and the fluorescence lifetime. Below them it shows the peak of the emission
/// cross section and the saturation fluence there, read only.
#[component]
pub fn SpectroscopicPropertiesEditor(
    spectroscopic: ReadSignal<Option<SpectroscopicProperties>>,
    on_change: EventHandler<SpectroscopicPropertiesChangeEvent>,
    #[props(default = "spectroscopicProps".to_string())] base_id: String,
    #[props(default = false)] readonly: bool,
) -> Element {
    let stored = spectroscopic();
    let mut draft = use_synced_signal(Draft::from(stored.as_ref()));
    let density_memo = use_memo(move || draft.read().density);
    let lifetime_memo = use_memo(move || draft.read().lifetime);
    let summary = |table: Option<&CrossSection>| {
        table.map_or_else(
            || "not loaded".to_string(),
            |t| format_spectrum_summary(t.as_ref()),
        )
    };
    let current = draft();
    let is_complete = stored.is_some();
    let peak = stored.as_ref().and_then(peak_of);

    rsx! {
        Card {
            CardHeader {
                CardTitle { "Spectroscopic properties" }
            }
            CardContent {
                p { class: "small text-muted",
                    "Only a laser medium needs these. The section is saved once both cross sections \
                     are loaded and the dopant density and the fluorescence lifetime are set. CSV \
                     files hold the wavelength in nm and the cross section in cm²."
                }
                div { class: "row gy-3",
                    div { class: "col-md-6",
                        LabeledFileInput {
                            id: format!("{base_id}_emission"),
                            label: "Emission cross section (CSV)".to_string(),
                            value: summary(current.emission.as_ref()),
                            accept: ".csv".to_string(),
                            readonly,
                            onchange: move |e: Event<FormData>| {
                                if let Some(table) = load_cross_section(&e) {
                                    draft.write().emission = Some(table);
                                    let entered = draft();
                                    entered.save(on_change);
                                }
                            },
                        }
                    }
                    div { class: "col-md-6",
                        LabeledFileInput {
                            id: format!("{base_id}_absorption"),
                            label: "Absorption cross section (CSV)".to_string(),
                            value: summary(current.absorption.as_ref()),
                            accept: ".csv".to_string(),
                            readonly,
                            onchange: move |e: Event<FormData>| {
                                if let Some(table) = load_cross_section(&e) {
                                    draft.write().absorption = Some(table);
                                    let entered = draft();
                                    entered.save(on_change);
                                }
                            },
                        }
                    }
                    div { class: "col-md-6",
                        LabeledOptionalQuantityInput::<VolumetricNumberDensity> {
                            id: format!("{base_id}_density"),
                            label: "Dopant density".to_string(),
                            value: density_memo,
                            default_unit: "cm⁻³",
                            number_format: NumberFormat::Scientific,
                            readonly,
                            onchange: move |v: Option<VolumetricNumberDensity>| {
                                draft.write().density = v;
                                let entered = draft();
                                entered.save(on_change);
                            },
                        }
                    }
                    div { class: "col-md-6",
                        LabeledOptionalQuantityInput::<Time> {
                            id: format!("{base_id}_lifetime"),
                            label: "Fluorescence lifetime (shown only)".to_string(),
                            value: lifetime_memo,
                            default_unit: "µs",
                            readonly,
                            onchange: move |v: Option<Time>| {
                                draft.write().lifetime = v;
                                let entered = draft();
                                entered.save(on_change);
                            },
                        }
                    }
                }
                if let Some((wavelength, sigma, fluence)) = peak {
                    div { class: "mt-3 small",
                        "Peak of the emission cross section: "
                        QuantityDisplay::<Area> {
                            value: sigma,
                            unit: "cm²",
                            display_mode: UnitDisplayMode::KeepUnit,
                            number_format: NumberFormat::Scientific,
                            decimals: Some(3),
                        }
                        " at "
                        QuantityDisplay::<Length> {
                            value: wavelength,
                            unit: "nm",
                            display_mode: UnitDisplayMode::KeepUnit,
                            decimals: Some(1),
                        }
                        "; saturation fluence there: "
                        QuantityDisplay::<RadiantExposure> {
                            value: fluence,
                            unit: "J/cm²",
                            display_mode: UnitDisplayMode::KeepUnit,
                            decimals: Some(3),
                        }
                    }
                }
                if is_complete || current != Draft::default() {
                    button {
                        class: "btn btn-sm btn-outline-danger mt-3",
                        r#type: "button",
                        disabled: readonly,
                        onclick: move |_| {
                            draft.set(Draft::default());
                            on_change.call(SpectroscopicPropertiesChangeEvent {
                                spectroscopic: None,
                            });
                        },
                        "Remove spectroscopic properties"
                    }
                }
            }
        }
    }
}
