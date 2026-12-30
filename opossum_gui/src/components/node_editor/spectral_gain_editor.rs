//! Editor for the [`SpectralGain`] of one node within one pump scenario, and the quantities that
//! follow from it.
//!
//! As in the pump source editor beside it, every change hands the parent a complete, valid model.

use crate::components::node_editor::{
    gain_model_fields::MediumGridFields,
    inputs::{
        input_components::{
            LabeledCheckboxInput, LabeledOptionalQuantityInput, LabeledQuantityInput,
            LabeledSelect, NodeConfigPlainF64Input,
        },
        save_if_valid, select_options_from_enum_iterator,
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::{NumberFormat, QuantityDisplay, UnitDisplayMode, UnitQuantity};
use opossum_core::{
    gain::{
        InversionLevel, InversionSummary, SpectralGain,
        pass_warning::{MIN_CELLS_PER_RADIUS, MIN_CELLS_PER_RADIUS_MULTIPASS},
    },
    utils::default_from_name::DefaultFromName,
};
use uom::si::{
    f64::{Energy, Length, RadiantExposure, Ratio, ReciprocalLength, VolumetricNumberDensity},
    ratio::ratio,
};

const TOOLTIP_DEPLETION: &str = "Whether the light uses up the inversion: later parts of a pulse and later \
     passes find what the earlier ones left, less what decays in between. Turned off, every pass gains the \
     small-signal gain";
const TOOLTIP_FLUENCE_STEP: &str = "How much light a cell sees before its inversion is brought up to date, as \
     a share of the saturation fluence F_sat (0.01 = 1 %). On the default grid, the energy errs by at \
     most about half the step in one pass, and by little more than the step over many. Half the step \
     halves the error and doubles the computing time";
const TOOLTIP_INVERSION_MAPS: &str = "Whether the report shows where the medium is inverted, after pumping and \
     after the last pass: the energy stored per area across the beam, and the share of excited ions along \
     the crystal axis. This changes no result";

/// What the grid of the model asks of the light, or nothing if the light does not deplete the
/// medium.
fn grid_tooltip(model: &SpectralGain) -> String {
    model
        .rays_for_round_beam()
        .map_or_else(String::new, |rays| {
            format!(
                "For an energy within 1 %, this grid needs at least {rays} rays in a beam that fills a \
                 round aperture, and fewer in a narrower beam, in proportion to its area. Count the \
                 rays of one wavelength at one moment. The radius of the beam should cover at least \
                 {MIN_CELLS_PER_RADIUS} cells, and at least {MIN_CELLS_PER_RADIUS_MULTIPASS} if it \
                 passes the same cells several times."
            )
        })
}

/// The parameters of a [`SpectralGain`]: how strongly the medium is inverted, the wavelength that
/// refers to, the grid the medium is resolved on, how the light depletes the medium, and whether the
/// report shows maps of the inversion.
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
        save_if_valid(model.with_inversion(level, wavelength, grid), on_change);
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
        MediumGridFields {
            id_prefix: id_prefix.clone(),
            cells: grid,
            on_change: move |cells| rebuilt(level, wavelength, cells),
            tooltip: grid_tooltip(&model),
        }
        div { title: TOOLTIP_DEPLETION,
            LabeledCheckboxInput {
                id: format!("{id_prefix}-depletion"),
                label: "Light depletes the medium".to_string(),
                value: model.depletion().to_string(),
                onchange: move |e: Event<FormData>| {
                    if let Ok(depletion) = e.value().parse::<bool>() {
                        on_change.call(model.with_depletion(depletion));
                    }
                },
            }
        }
        // Without depletion the medium stays as it is, so there is nothing to bring up to date.
        if model.depletion() {
            div { title: TOOLTIP_FLUENCE_STEP,
                NodeConfigPlainF64Input {
                    id: format!("{id_prefix}-fluence-step"),
                    label: "Max. fluence per step (share of F_sat)".to_string(),
                    value: model.fluence_step(),
                    onchange: move |step: f64| save_if_valid(model.with_fluence_step(step), on_change),
                }
            }
        }
        div { title: TOOLTIP_INVERSION_MAPS,
            LabeledCheckboxInput {
                id: format!("{id_prefix}-inversion-maps"),
                label: "Show inversion maps in the report".to_string(),
                value: model.inversion_maps().to_string(),
                onchange: move |e: Event<FormData>| {
                    if let Ok(maps) = e.value().parse::<bool>() {
                        on_change.call(model.with_inversion_maps(maps));
                    }
                },
            }
        }
    }
}

/// The quantities that follow from the inversion of a medium, read only.
#[component]
pub fn InversionSummaryView(summary: InversionSummary) -> Element {
    rsx! {
        div { class: "amp-summary",
            div { class: "amp-summary-title", "Resulting inversion" }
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
                div { class: "amp-summary-line", "The crystal axis does not pass through the medium, so there is no axial gain." }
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
        div { class: "amp-summary-line",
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

#[cfg(test)]
mod test {
    use super::*;

    /// The grid says how many rays it needs, and says nothing where their number does not matter.
    #[test]
    fn the_grid_says_how_many_rays_it_needs() {
        let model = SpectralGain::default();
        let tooltip = grid_tooltip(&model);
        assert!(tooltip.contains("at least 4022 rays"), "{tooltip}");
        assert!(
            tooltip.contains("at least 3 cells, and at least 5 if"),
            "{tooltip}"
        );
        assert_eq!(grid_tooltip(&model.with_depletion(false)), "");
    }
}
