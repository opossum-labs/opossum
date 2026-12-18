use crate::{
    OPOSSUM_UI_LOGS,
    components::{
        logger::LogResultExt,
        node_editor::{
            hooks::use_synced_signal,
            inputs::input_components::{
                LabeledQuantityInput, NodeConfigPlainF64Input, RowedElements,
            },
        },
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::{QuantityDisplay, UnitDisplayMode};
use opossum_core::distributions::spectral::{LaserLines, SpecDistType};
use uom::si::f64::Length;

/// Editor for adding and removing discrete spectral laser lines with relative intensities.
#[component]
pub fn LaserLineInput(
    laser_lines: LaserLines,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Element {
    let initial_wvl = laser_lines
        .lines()
        .last()
        .map_or_else(|| crate::APP_CONFIG.read().default_wavelength(), |ll| ll.0);
    let initial_rel_int = laser_lines.lines().last().map_or(1.0, |ll| ll.1);

    // Local staging signals updated on commit (Enter/blur) and resynced when the last line changes.
    let mut draft_wvl = use_synced_signal(initial_wvl);
    let mut draft_rel_int = use_synced_signal(initial_rel_int);

    let ll_submit = laser_lines.clone();
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "laserLinesWavelength".to_string(),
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
            NodeConfigPlainF64Input {
                id: "laserLinesRelativeIntensity".to_string(),
                label: "Relative intensity".to_string(),
                value: draft_rel_int,
                readonly,
                onchange: move |val: f64| {
                    draft_rel_int.set(val);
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
                    match updated.add_lines(vec![(*draft_wvl.peek(), *draft_rel_int.peek())]) {
                        Ok(()) => on_save.call(SpecDistType::LaserLines(updated)),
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
                id: "laserlinesubmit",
                value: "Add laser line",
                readonly,
                disabled: readonly,
            }
            LaserLineList { laser_lines, on_save, readonly }
        }
    }
}

#[component]
fn LaserLineList(
    laser_lines: LaserLines,
    on_save: EventHandler<SpecDistType>,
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
                            span { {format!("Int: {}", line.1)} }
                            a {
                                class: if readonly { "ms-auto text-muted" } else { "text-danger ms-auto" },
                                onclick: {
                                    let laser_lines = laser_lines.clone();
                                    move |_| {
                                        if !readonly {
                                            let mut laser_lines = laser_lines.clone();
                                            laser_lines
                                                .delete_line(i)
                                                .log_err_with_context("Deleting line failed");
                                            on_save.call(SpecDistType::LaserLines(laser_lines));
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
