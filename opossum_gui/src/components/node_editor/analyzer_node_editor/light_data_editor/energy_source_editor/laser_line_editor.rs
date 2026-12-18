use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::{
        hooks::use_synced_signal,
        inputs::input_components::{LabeledQuantityInput, RowedElements},
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::{QuantityDisplay, UnitDisplayMode};
use opossum_core::{
    joule,
    prelude::{EnergyDataBuilder, EnergyLaserLines},
};
use uom::si::f64::{Energy, Length};

/// Editor for adding and removing discrete energy laser lines and configuring spectral resolution.
#[component]
pub fn EnergyLaserLineEditor(
    energy_laser_lines: EnergyLaserLines,
    on_save: EventHandler<EnergyDataBuilder>,
    readonly: bool,
) -> Element {
    let initial_wvl = energy_laser_lines
        .lines()
        .last()
        .map_or_else(|| crate::APP_CONFIG.read().default_wavelength(), |ll| ll.0);
    let initial_energy = energy_laser_lines
        .lines()
        .last()
        .map_or_else(|| joule!(1.0), |ll| ll.1);
    let spectral_resolution = *energy_laser_lines.spectral_resolution();

    // Local staging signals updated on commit (Enter/blur) and resynced when the last line changes.
    let mut draft_wvl = use_synced_signal(initial_wvl);
    let mut draft_energy = use_synced_signal(initial_energy);

    let ll_submit = energy_laser_lines.clone();
    let ll_res = energy_laser_lines.clone();

    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "energyLaserLinesWavelength".to_string(),
                label: "Wavelength".to_string(),
                value: draft_wvl,
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    draft_wvl.set(val);
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Energy> {
                id: "energyLaserLinesEnergy".to_string(),
                label: "Energy".to_string(),
                value: draft_energy,
                default_unit: "mJ",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Energy| {
                    draft_energy.set(val);
                },
            }
        },
    ];

    rsx! {
        form {
            onsubmit: move |e: Event<FormData>| {
                e.prevent_default();
                if !readonly {
                    let mut updated = ll_submit.clone();
                    match updated.add_lines(vec![(*draft_wvl.peek(), *draft_energy.peek())]) {
                        Ok(()) => on_save.call(EnergyDataBuilder::LaserLines(updated)),
                        Err(err) => {
                            OPOSSUM_UI_LOGS
                                .write()
                                .add_log(&format!("Error adding laser line: {err}"));
                        }
                    }
                }
            },
            RowedElements { elements, num_per_row: 2, fixed_cols: true }
            input {
                class: " border-start btn",
                r#type: "submit",
                id: "energylaserlinesubmit",
                value: "Add laser line",
                readonly,
                disabled: readonly,
            }
            LaserLineList {
                laser_lines: energy_laser_lines,
                on_save,
                readonly,
            }
        }
        LabeledQuantityInput::<Length> {
            id: "energyLaserLinesSpectralResolution".to_string(),
            label: "Resolution".to_string(),
            value: spectral_resolution,
            default_unit: "nm",
            display_mode: UnitDisplayMode::KeepUnit,
            readonly,
            onchange: move |new_res: Length| {
                let mut updated = ll_res.clone();
                match updated.set_spectral_resolution(new_res) {
                    Ok(()) => on_save.call(EnergyDataBuilder::LaserLines(updated)),
                    Err(err) => OPOSSUM_UI_LOGS.write().add_log(&format!(
                        "Validation failed in `set_spectral_resolution`: {err}"
                    )),
                }
            },
        }
    }
}

#[component]
fn LaserLineList(
    laser_lines: EnergyLaserLines,
    on_save: EventHandler<EnergyDataBuilder>,
    readonly: bool,
) -> Element {
    rsx! {
        ul { class: "list-group border-start", id: "laserLineList",
            for (i, line) in laser_lines.lines().iter().enumerate() {
                {
                    let class = if i % 2 == 0 {
                        "list-group-item d-grid text-secondary"
                    } else {
                        "list-group-item d-grid text-secondary list-group-item-dark"
                    };
                    rsx! {
                        li { class,
                            span {
                                "λ: "
                                QuantityDisplay::<Length> {
                                    value: line.0,
                                    unit: "nm",
                                    display_mode: UnitDisplayMode::KeepUnit,
                                    decimals: Some(3),
                                }
                            }
                            span {
                                "E: "
                                QuantityDisplay::<Energy> {
                                    value: line.1,
                                    unit: "mJ",
                                    display_mode: UnitDisplayMode::AutoSiPrefix,
                                    decimals: Some(3),
                                }
                            }
                            a {
                                class: if readonly { "ms-auto text-muted" } else { "text-danger ms-auto" },
                                onclick: {
                                    let laser_lines = laser_lines.clone();
                                    move |_| {
                                        if !readonly {
                                            let mut laser_lines = laser_lines.clone();
                                            if laser_lines.delete_line(i).is_ok() {
                                                on_save.call(EnergyDataBuilder::LaserLines(laser_lines));
                                            }
                                        }
                                    }
                                },
                                role: if readonly { "" } else { "button" },
                                "🗑︎"
                            }
                        }
                    }
                }
            }
        }
    }
}
