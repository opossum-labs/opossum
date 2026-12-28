//! Editor for the [`SpectralGain`] of one node within one pump scenario, and the quantities that
//! follow from it.
//!
//! As in the pump source editor beside it, every change hands the parent a complete, valid model.

use crate::components::node_editor::{
    inputs::{
        input_components::{
            LabeledOptionalQuantityInput, LabeledQuantityInput, LabeledSelect,
            NodeConfigPlainF64Input, NodeConfigUsizeInput,
        },
        select_options_from_enum_iterator,
    },
    pump_source_editor::save,
};
use dioxus::prelude::*;
use dioxus_uom_input::{NumberFormat, QuantityDisplay, UnitDisplayMode, UnitQuantity};
use opossum_core::{
    gain::{InversionLevel, InversionSummary, SpectralGain},
    utils::default_from_name::DefaultFromName,
};
use uom::si::{
    f64::{Energy, Length, RadiantExposure, Ratio, ReciprocalLength, VolumetricNumberDensity},
    ratio::ratio,
};

/// The parameters of a [`SpectralGain`]: how strongly the medium is inverted, the wavelength that
/// refers to, and the grid the medium is resolved on.
///
/// `summary` holds the quantities that follow from the current model, if they are known. Picking
/// the other kind of level restates the current inversion with it, so that the pick alone changes
/// no result.
#[component]
pub fn SpectralGainFields(
    id_prefix: String,
    model: SpectralGain,
    summary: Option<InversionSummary>,
    on_change: EventHandler<SpectralGain>,
) -> Element {
    let rebuilt = move |level, wavelength, grid| {
        save(SpectralGain::new(level, wavelength, grid), on_change);
    };
    let (level, wavelength, grid) = (model.level(), model.reference_wavelength(), model.grid());
    rsx! {
        LabeledSelect {
            id: format!("{id_prefix}-level"),
            label: "Inversion given by".to_string(),
            options: select_options_from_enum_iterator(&level, None),
            onchange: move |e: Event<FormData>| {
                if let Some(picked) = InversionLevel::default_from_name(&e.value()) {
                    rebuilt(picked.restating(summary.as_ref()), wavelength, grid);
                }
            },
        }
        match level {
            InversionLevel::AxialGain(gain) => rsx! {
                NodeConfigPlainF64Input {
                    id: format!("{id_prefix}-axial-gain"),
                    label: "Axial gain G₀".to_string(),
                    value: gain,
                    onchange: move |gain: f64| {
                        rebuilt(InversionLevel::AxialGain(gain), wavelength, grid);
                    },
                }
            },
            InversionLevel::StoredEnergy { energy } => rsx! {
                LabeledQuantityInput::<Energy> {
                    id: format!("{id_prefix}-stored-energy"),
                    label: "Stored energy".to_string(),
                    value: energy,
                    default_unit: "J",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    onchange: move |energy: Energy| {
                        rebuilt(InversionLevel::StoredEnergy { energy }, wavelength, grid);
                    },
                }
            },
        }
        LabeledOptionalQuantityInput::<Length> {
            id: format!("{id_prefix}-reference-wavelength"),
            label: "Reference wavelength (empty: emission peak)".to_string(),
            value: wavelength,
            default_unit: "nm",
            onchange: move |wavelength: Option<Length>| rebuilt(level, wavelength, grid),
        }
        div { class: "ssg-params-grid",
            NodeConfigUsizeInput {
                id: format!("{id_prefix}-cells-x"),
                label: "Cells x".to_string(),
                value: grid.0,
                onchange: move |v| rebuilt(level, wavelength, (v, grid.1, grid.2)),
            }
            NodeConfigUsizeInput {
                id: format!("{id_prefix}-cells-y"),
                label: "Cells y".to_string(),
                value: grid.1,
                onchange: move |v| rebuilt(level, wavelength, (grid.0, v, grid.2)),
            }
            NodeConfigUsizeInput {
                id: format!("{id_prefix}-cells-z"),
                label: "Cells z".to_string(),
                value: grid.2,
                onchange: move |v| rebuilt(level, wavelength, (grid.0, grid.1, v)),
            }
        }
    }
}

/// The quantities that follow from the inversion of a medium, read only.
#[component]
pub fn InversionSummaryView(summary: InversionSummary) -> Element {
    rsx! {
        div { class: "amp-config-block amp-card-sub",
            SummaryLine::<Length> {
                label: "Reference wavelength",
                value: summary.reference_wavelength,
                unit: "nm",
            }
            SummaryLine::<Ratio> {
                label: "Excited ions at the pump peak",
                value: Ratio::new::<ratio>(summary.peak_fraction),
                unit: "%",
            }
            SummaryLine::<VolumetricNumberDensity> {
                label: "Their density",
                value: summary.peak_density,
                unit: "cm⁻³",
                number_format: NumberFormat::Scientific,
            }
            SummaryLine::<ReciprocalLength> {
                label: "Gain coefficient at the pump peak",
                value: summary.peak_gain_coefficient,
                unit: "1/cm",
            }
            SummaryLine::<RadiantExposure> {
                label: "Saturation fluence",
                value: summary.saturation_fluence,
                unit: "J/cm²",
            }
            SummaryLine::<Energy> {
                label: "Stored energy",
                value: summary.stored_energy,
                unit: "J",
                display_mode: UnitDisplayMode::AutoSiPrefix,
            }
            if let Some(axis) = summary.axis {
                SummaryLine::<Ratio> {
                    label: "Axial gain G₀",
                    value: Ratio::new::<ratio>(axis.gain),
                    unit: "",
                }
                SummaryLine::<RadiantExposure> {
                    label: "Stored fluence on the axis",
                    value: axis.stored_fluence,
                    unit: "J/cm²",
                }
            } else {
                div { "The crystal axis does not pass through the medium, so there is no axial gain." }
            }
        }
    }
}

/// One line of the [`InversionSummaryView`]: what the quantity is, and its value on the right.
#[component]
fn SummaryLine<Q: UnitQuantity>(
    label: &'static str,
    value: Q,
    unit: &'static str,
    #[props(default)] display_mode: UnitDisplayMode,
    #[props(default)] number_format: NumberFormat,
) -> Element {
    rsx! {
        div { class: "d-flex justify-content-between",
            span { "{label}" }
            QuantityDisplay::<Q> {
                value,
                unit,
                display_mode,
                number_format,
                decimals: Some(3),
            }
        }
    }
}
