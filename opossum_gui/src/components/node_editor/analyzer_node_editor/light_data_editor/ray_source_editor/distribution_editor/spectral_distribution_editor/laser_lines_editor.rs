use crate::{
    OPOSSUM_UI_LOGS,
    components::{
        logger::LogResultExt,
        node_editor::inputs::{
            InputParam, IntoInputData, IntoInputDataStrings, SiQuantityKind,
            input_components::RowedInputs,
        },
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::{QuantityDisplay, UnitDisplayMode, UnitExpr, parse_quantity};
use opossum_core::distributions::spectral::{LaserLines, SpecDistType};
use strum::EnumIter;
use uom::si::f64::Length;

#[derive(Clone, Copy, PartialEq, Debug, Eq, EnumIter)]
pub enum LaserLinesParam {
    Wavelength,
    RelativeIntensity,
}

impl From<LaserLinesParam> for InputParam {
    fn from(value: LaserLinesParam) -> Self {
        match value {
            LaserLinesParam::Wavelength => {
                Self::SIUnit("Wavelength".into(), SiQuantityKind::wavelength())
            }
            LaserLinesParam::RelativeIntensity => Self::F64("Relative intensity".into()),
        }
    }
}

impl IntoInputDataStrings<LaserLines> for LaserLinesParam {
    fn create_id_string(&self) -> String {
        let id_str = match self {
            Self::Wavelength => "Wavelength",
            Self::RelativeIntensity => "RelativeIntensity",
        };
        format!("laserLines{id_str}Input")
    }

    fn create_value_string(&self, obj: &LaserLines) -> String {
        obj.lines().last().map_or_else(
            || match self {
                Self::Wavelength => {
                    let default_wvl = crate::APP_CONFIG.read().default_wavelength();
                    format!("{}", default_wvl.value)
                }
                Self::RelativeIntensity => format!("{:.3}", 1.0),
            },
            |laser_line| match self {
                Self::Wavelength => format!("{}", laser_line.0.value),
                Self::RelativeIntensity => format!("{:.3}", laser_line.1),
            },
        )
    }
}

impl IntoInputData<f64, LaserLines, SpecDistType> for LaserLinesParam {
    fn parse_value(&self, e: Event<FormData>) -> Option<f64> {
        e.value().parse::<f64>().ok()
    }

    fn setter_from_obj(&self) -> impl FnMut(&mut LaserLines, f64) {
        move |_: &mut LaserLines, _: f64| {}
    }
}

#[component]
pub fn LaserLineInput(
    laser_lines: LaserLines,
    on_save: EventHandler<SpecDistType>,
    readonly: bool,
) -> Element {
    let inputs = LaserLinesParam::to_input_data_vec(&laser_lines, on_save, readonly);
    rsx! {
        form {
            onsubmit: {
                let mut ll = laser_lines;
                move |e: Event<FormData>| {
                    if !readonly {
                        let wvl_opt = e.data().get_first(&inputs[0].id);
                        let rel_int_opt = e.data().get_first(&inputs[1].id);
                        if let (
                            Some(FormValue::Text(wvl_val)),
                            Some(FormValue::Text(rel_int_val)),
                        ) = (wvl_opt.clone(), rel_int_opt.clone()) {
                            let default_nm = UnitExpr::parse("nm").expect("valid nm unit");
                            if let (Ok(parsed_wvl), Ok(rel_int)) = (
                                parse_quantity::<Length>(&wvl_val, &default_nm),
                                rel_int_val.trim().replace(',', ".").parse::<f64>(),
                            ) {
                                match ll.add_lines(vec![(parsed_wvl.quantity, rel_int)]) {
                                    Ok(()) => {
                                        on_save.call(SpecDistType::LaserLines(ll.clone()));
                                    }
                                    Err(err) => {
                                        OPOSSUM_UI_LOGS
                                            .write()
                                            .add_log(&format!("Error adding laser line: {err}"));
                                    }
                                }
                            } else {
                                OPOSSUM_UI_LOGS
                                    .write()
                                    .add_log(
                                        &format!(
                                            "Could not parse laser line inputs! Wavelength: {wvl_opt:?}. Relative Intensity: {rel_int_opt:?}",
                                        ),
                                    );
                            }
                        }
                    }
                }
            },
            RowedInputs { inputs: inputs.clone() }
            input {
                class: " border-start btn",
                r#type: "submit",
                id: "laserlinesubmit",
                value: "Add laser line",
                readonly,
                disabled: readonly,
            }
            LaserLineList { laser_lines: laser_lines.clone(), on_save, readonly }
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
            for (i, line) in laser_lines.clone().lines().iter().enumerate() {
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
                                            laser_lines.delete_line(i).log_err_with_context("Deleting line failed");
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
