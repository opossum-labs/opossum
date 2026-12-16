//! Editor for the [`PumpSource`] of one node within one pump scenario.
//!
//! The counterpart of the gain switch next to it: that one says what a beam makes of the medium,
//! this one says how the medium got its inversion in the first place. Both belong to the scenario
//! rather than to the node, so everything here edits one node *within one operating point*.
//!
//! Every widget below hands its parent a **complete** [`PumpSource`], rebuilt from the value
//! currently shown plus the one thing the user just changed. Nothing keeps a half-edited pump source
//! around, so no state can drift out of sync with what the document holds — and a value the core
//! refuses simply never leaves this module.

use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::{
        hooks::use_synced_signal,
        inputs::{
            input_components::{
                FormContext, LabeledCheckboxInput, LabeledQuantityInput, LabeledSelect,
                NodeConfigPlainF64Input, NodeConfigUsizeInput,
            },
            select_options_from_enum_iterator,
        },
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use nalgebra::Point2;
use opossum_core::{
    gain::{
        AnalyticPump, LambertBeerProfile, LongitudinalProfile, PumpDirection, PumpSource,
        TransversalProfile,
    },
    utils::{default_from_name::DefaultFromName, super_gaussian::SuperGaussianShape},
};
use uom::si::f64::{Angle, Length, ReciprocalLength};

/// The pump source of one node in one scenario: a variant dropdown plus, per variant, its
/// parameters.
#[component]
pub fn PumpSourceEditor(
    id_prefix: String,
    source: PumpSource,
    on_change: EventHandler<PumpSource>,
) -> Element {
    let flush_trigger = use_signal(|| 0usize);
    let dirty_count = use_signal(|| 0usize);
    use_context_provider(|| FormContext {
        flush_trigger,
        dirty_count,
    });

    rsx! {
        div { class: "amp-config-block",
            LabeledSelect {
                id: format!("{id_prefix}-pump"),
                label: "Pump".to_string(),
                options: select_options_from_enum_iterator(&source, None),
                onchange: move |e: Event<FormData>| {
                    if let Some(picked) = PumpSource::default_from_name(&e.value()) {
                        on_change.call(picked);
                    }
                },
            }
            match source {
                PumpSource::Analytic(analytic) => rsx! {
                    AnalyticPumpFields { id_prefix, analytic, on_change }
                },
                _ => rsx! {},
            }
        }
    }
}

/// The parameters of an [`AnalyticPump`]: one dropdown per profile it composes, plus the grid the
/// shape is resolved on.
#[allow(clippy::cast_possible_truncation)]
#[component]
fn AnalyticPumpFields(
    id_prefix: String,
    analytic: AnalyticPump,
    on_change: EventHandler<PumpSource>,
) -> Element {
    let rebuilt = move |transversal, longitudinal, grid| {
        save(
            AnalyticPump::new(transversal, longitudinal, grid).map(PumpSource::Analytic),
            on_change,
        );
    };
    let (transversal, longitudinal) = (analytic.transversal(), analytic.longitudinal());
    let grid = analytic.grid();
    rsx! {
        LabeledSelect {
            id: format!("{id_prefix}-pump-transversal"),
            label: "Transversal profile".to_string(),
            options: select_options_from_enum_iterator(&transversal, None),
            onchange: move |e: Event<FormData>| {
                if let Some(picked) = TransversalProfile::default_from_name(&e.value()) {
                    rebuilt(picked, longitudinal, grid);
                }
            },
        }
        if let TransversalProfile::SuperGaussian(shape) = transversal {
            SuperGaussianFields {
                id_prefix: id_prefix.clone(),
                shape,
                on_change: move |shaped| rebuilt(TransversalProfile::SuperGaussian(shaped), longitudinal, grid),
            }
        }
        LabeledSelect {
            id: format!("{id_prefix}-pump-longitudinal"),
            label: "Longitudinal profile".to_string(),
            options: select_options_from_enum_iterator(&longitudinal, None),
            onchange: move |e: Event<FormData>| {
                if let Some(picked) = LongitudinalProfile::default_from_name(&e.value()) {
                    rebuilt(transversal, picked, grid);
                }
            },
        }
        if let LongitudinalProfile::LambertBeer(profile) = longitudinal {
            LambertBeerFields {
                id_prefix: id_prefix.clone(),
                profile,
                on_change: move |absorbed| rebuilt(
                    transversal,
                    LongitudinalProfile::LambertBeer(absorbed),
                    grid,
                ),
            }
        }
        div { class: "amp-pump-nested",
            div { class: "ssg-params-grid",
                NodeConfigUsizeInput {
                    id: format!("{id_prefix}-pump-cells-x"),
                    label: "Cells x".to_string(),
                    value: grid.0,
                    onchange: move |v| rebuilt(transversal, longitudinal, (v, grid.1, grid.2)),
                }
                NodeConfigUsizeInput {
                    id: format!("{id_prefix}-pump-cells-y"),
                    label: "Cells y".to_string(),
                    value: grid.1,
                    onchange: move |v| rebuilt(transversal, longitudinal, (grid.0, v, grid.2)),
                }
                NodeConfigUsizeInput {
                    id: format!("{id_prefix}-pump-cells-z"),
                    label: "Cells z".to_string(),
                    value: grid.2,
                    onchange: move |v| rebuilt(transversal, longitudinal, (grid.0, grid.1, v)),
                }
            }
        }
    }
}

/// The parameters of a [`SuperGaussianShape`]: where the pump spot sits, how wide it is, how steep
/// its flanks are and how it is turned.
#[component]
fn SuperGaussianFields(
    id_prefix: String,
    shape: SuperGaussianShape,
    on_change: EventHandler<SuperGaussianShape>,
) -> Element {
    let rebuilt = move |center, sigma, power, theta, rectangular| {
        save(
            SuperGaussianShape::new(center, sigma, power, theta, rectangular),
            on_change,
        );
    };
    let (center, sigma) = (shape.center(), shape.sigma());
    let (power, theta, rectangular) = (shape.power(), shape.theta(), shape.rectangular());

    let sig_sigma_x = use_synced_signal(sigma.x);
    let sig_sigma_y = use_synced_signal(sigma.y);
    let sig_center_x = use_synced_signal(center.x);
    let sig_center_y = use_synced_signal(center.y);
    let sig_theta = use_synced_signal(theta);
    let sig_power = use_synced_signal(power);

    rsx! {
        div { class: "amp-pump-nested",
            div { class: "field-pair",
                LabeledQuantityInput::<Length> {
                    id: format!("{id_prefix}-spot-sigma-x"),
                    label: "σx".to_string(),
                    value: sig_sigma_x,
                    default_unit: "mm",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    onchange: move |x_len: Length| {
                        rebuilt(
                            center,
                            Point2::new(x_len, sigma.y),
                            power,
                            theta,
                            rectangular,
                        );
                    },
                }
                LabeledQuantityInput::<Length> {
                    id: format!("{id_prefix}-spot-sigma-y"),
                    label: "σy".to_string(),
                    value: sig_sigma_y,
                    default_unit: "mm",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    onchange: move |y_len: Length| {
                        rebuilt(
                            center,
                            Point2::new(sigma.x, y_len),
                            power,
                            theta,
                            rectangular,
                        );
                    },
                }
            }
            div { class: "field-pair",
                LabeledQuantityInput::<Length> {
                    id: format!("{id_prefix}-spot-mu-x"),
                    label: "Center x".to_string(),
                    value: sig_center_x,
                    default_unit: "mm",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    onchange: move |x_len: Length| {
                        rebuilt(
                            Point2::new(x_len, center.y),
                            sigma,
                            power,
                            theta,
                            rectangular,
                        );
                    },
                }
                LabeledQuantityInput::<Length> {
                    id: format!("{id_prefix}-spot-mu-y"),
                    label: "Center y".to_string(),
                    value: sig_center_y,
                    default_unit: "mm",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    onchange: move |y_len: Length| {
                        rebuilt(
                            Point2::new(center.x, y_len),
                            sigma,
                            power,
                            theta,
                            rectangular,
                        );
                    },
                }
            }
            NodeConfigPlainF64Input {
                id: format!("{id_prefix}-spot-power"),
                label: "Order (1 = Gaussian)".to_string(),
                value: sig_power,
                onchange: move |value: f64| {
                    rebuilt(center, sigma, value, theta, rectangular);
                },
            }
            LabeledQuantityInput::<Angle> {
                id: format!("{id_prefix}-spot-theta"),
                label: "Rotation".to_string(),
                value: sig_theta,
                default_unit: "°",
                onchange: move |new_theta: Angle| {
                    rebuilt(center, sigma, power, new_theta, rectangular);
                },
            }
            LabeledCheckboxInput {
                id: format!("{id_prefix}-spot-rectangular"),
                label: "Rectangular flanks".to_string(),
                value: format!("{rectangular}"),
                onchange: move |e: Event<FormData>| {
                    rebuilt(center, sigma, power, theta, e.checked());
                },
            }
        }
    }
}

/// The parameters of a [`LambertBeerProfile`]: how strongly the pump is absorbed, and which face it
/// enters through.
#[component]
fn LambertBeerFields(
    id_prefix: String,
    profile: LambertBeerProfile,
    on_change: EventHandler<LambertBeerProfile>,
) -> Element {
    let (absorption, direction) = (profile.absorption(), profile.direction());
    let sig_absorption = use_synced_signal(absorption);
    rsx! {
        div { class: "amp-pump-nested",
            LabeledQuantityInput::<ReciprocalLength> {
                id: format!("{id_prefix}-beer-alpha"),
                label: "Absorption α".to_string(),
                value: sig_absorption,
                default_unit: "1/m",
                onchange: move |v: ReciprocalLength| {
                    save(LambertBeerProfile::new(v, direction), on_change);
                },
            }
            LabeledSelect {
                id: format!("{id_prefix}-beer-direction"),
                label: "Pumped from".to_string(),
                options: select_options_from_enum_iterator(&direction, None),
                onchange: move |e: Event<FormData>| {
                    if let Some(picked) = PumpDirection::default_from_name(&e.value()) {
                        save(LambertBeerProfile::new(absorption, picked), on_change);
                    }
                },
            }
        }
    }
}

fn save<T: 'static>(rebuilt: opossum_core::error::OpmResult<T>, on_change: EventHandler<T>) {
    match rebuilt {
        Ok(value) => on_change.call(value),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("cannot apply that pump setting: {err}")),
    }
}
