use crate::{
    OPOSSUM_UI_LOGS,
    components::{
        logger::LogResultExt,
        node_editor::inputs::{
            InputData, InputParam, IntoInputData, IntoInputDataStrings, SiQuantityKind,
            input_components::{InputParamLabeledInput, RowedInputs},
        },
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::{QuantityDisplay, UnitDisplayMode, UnitExpr, parse_quantity};
use opossum_core::prelude::{EnergyDataBuilder, EnergyLaserLines, meter};
use strum::{EnumIter, IntoEnumIterator};
use uom::si::f64::{Energy, Length};

#[derive(Clone, Copy, PartialEq, Debug, Eq, EnumIter)]
pub enum EnergyLaserLinesParam {
    Wavelength,
    Energy,
    SpectralResolution,
}

impl From<EnergyLaserLinesParam> for InputParam {
    fn from(value: EnergyLaserLinesParam) -> Self {
        match value {
            EnergyLaserLinesParam::Wavelength => {
                Self::SIUnit("Wavelength".into(), SiQuantityKind::wavelength())
            }
            EnergyLaserLinesParam::Energy => Self::SIUnit("Energy".into(), SiQuantityKind::Energy),
            EnergyLaserLinesParam::SpectralResolution => {
                Self::SIUnit("Resolution".into(), SiQuantityKind::wavelength())
            }
        }
    }
}

impl IntoInputDataStrings<EnergyLaserLines> for EnergyLaserLinesParam {
    fn create_id_string(&self) -> String {
        let id_str = match self {
            Self::Wavelength => "Wavelength",
            Self::SpectralResolution => "SpectralResolution",
            Self::Energy => "Energy",
        };
        format!("energyLaserLines{id_str}Input")
    }

    fn create_value_string(&self, obj: &EnergyLaserLines) -> String {
        match self {
            Self::Wavelength => obj.lines().last().map_or_else(
                || {
                    let default_wvl = crate::APP_CONFIG.read().default_wavelength();
                    format!("{}", default_wvl.value)
                },
                |ll| format!("{}", ll.0.value),
            ),
            Self::Energy => obj
                .lines()
                .last()
                .map_or_else(|| "1.0".to_string(), |ll| format!("{}", ll.1.value)),
            Self::SpectralResolution => {
                format!("{}", obj.spectral_resolution().value)
            }
        }
    }
}

impl IntoInputData<f64, EnergyLaserLines, EnergyDataBuilder> for EnergyLaserLinesParam {
    fn parse_value(&self, e: Event<FormData>) -> Option<f64> {
        e.value().parse::<f64>().ok()
    }

    fn setter_from_obj(&self) -> impl FnMut(&mut EnergyLaserLines, f64) {
        if self == &Self::SpectralResolution {
            move |obj: &mut EnergyLaserLines, val: f64| {
                obj.set_spectral_resolution(meter!(val))
                    .log_err_with_context("Validation failed in `set_spectral_resolution`");
            }
        } else {
            move |_: &mut EnergyLaserLines, _: f64| {}
        }
    }
}

#[component]
pub fn EnergyLaserLineEditor(
    energy_laser_lines: EnergyLaserLines,
    on_save: EventHandler<EnergyDataBuilder>,
    readonly: bool,
) -> Element {
    let mut form_inputs = Vec::<InputData>::new();
    for elp in EnergyLaserLinesParam::iter() {
        if elp != EnergyLaserLinesParam::SpectralResolution {
            form_inputs.push(
                IntoInputData::<f64, EnergyLaserLines, EnergyDataBuilder>::to_input_data(
                    &elp,
                    energy_laser_lines.clone(),
                    on_save,
                    readonly,
                ),
            );
        }
    }
    let spec_res_input = IntoInputData::<f64, EnergyLaserLines, EnergyDataBuilder>::to_input_data(
        &EnergyLaserLinesParam::SpectralResolution,
        energy_laser_lines.clone(),
        on_save,
        readonly,
    );
    rsx! {
        form {
            onsubmit: {
                let mut ll = energy_laser_lines;
                move |e: Event<FormData>| {
                    if !readonly {
                        let wvl_opt = e.data().get_first(&form_inputs[0].id);
                        let energy_opt = e.data().get_first(&form_inputs[1].id);
                        if let (
                            Some(FormValue::Text(wvl_val)),
                            Some(FormValue::Text(energy_val)),
                        ) = (wvl_opt.clone(), energy_opt.clone()) {
                            let default_nm = UnitExpr::parse("nm").expect("valid nm unit");
                            let default_mj = UnitExpr::parse("mJ").expect("valid mJ unit");
                            if let (Ok(parsed_wvl), Ok(parsed_energy)) = (
                                parse_quantity::<Length>(&wvl_val, &default_nm),
                                parse_quantity::<Energy>(&energy_val, &default_mj),
                            ) {
                                match ll
                                    .add_lines(
                                        vec![(parsed_wvl.quantity, parsed_energy.quantity)],
                                    )
                                {
                                    Ok(()) => {
                                        on_save.call(EnergyDataBuilder::LaserLines(ll.clone()));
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
                                            "Could not parse laser line inputs! Wavelength: {wvl_opt:?}. Energy: {energy_opt:?}",
                                        ),
                                    );
                            }
                        }
                    }
                }
            },
            RowedInputs { inputs: form_inputs.clone() }
            input {
                class: " border-start btn",
                r#type: "submit",
                id: "energylaserlinesubmit",
                value: "Add laser line",
                readonly,
                disabled: readonly,
            }
            LaserLineList {
                laser_lines: energy_laser_lines.clone(),
                on_save,
                readonly,
            }
        }
        InputParamLabeledInput { input_data: spec_res_input }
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
