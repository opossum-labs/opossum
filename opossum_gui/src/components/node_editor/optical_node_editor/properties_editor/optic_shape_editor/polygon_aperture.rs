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
use opossum_core::apertures::{OutlineShape, PolygonShape};
use opossum_core::meter;
use strum::EnumIter;
use uom::si::f64::Length;

#[derive(Clone, Copy, PartialEq, Debug, Eq, EnumIter)]
pub enum PolygonConfigParam {
    X,
    Y,
}

impl From<PolygonConfigParam> for InputParam {
    fn from(value: PolygonConfigParam) -> Self {
        match value {
            PolygonConfigParam::X => Self::SIUnit("Pos x".into(), SiQuantityKind::length()),
            PolygonConfigParam::Y => Self::SIUnit("Pos y".into(), SiQuantityKind::length()),
        }
    }
}

impl IntoInputDataStrings<PolygonShape> for PolygonConfigParam {
    fn create_id_string(&self) -> String {
        let id_str = match self {
            Self::X => "PosX",
            Self::Y => "PosY",
        };
        format!("polygonConfig{id_str}Input")
    }

    fn create_value_string(&self, obj: &PolygonShape) -> String {
        obj.points().last().map_or_else(
            || "0".to_string(),
            |p| match self {
                Self::X => format!("{}", p.x.value),
                Self::Y => format!("{}", p.y.value),
            },
        )
    }
}

impl IntoInputData<f64, PolygonShape, OutlineShape> for PolygonConfigParam {
    fn parse_value(&self, e: Event<FormData>) -> Option<f64> {
        e.value().parse::<f64>().ok()
    }

    fn setter_from_obj(&self) -> impl FnMut(&mut PolygonShape, f64) {
        move |_: &mut PolygonShape, _: f64| {}
    }
}

#[component]
pub fn PolygonApertureInput(
    polygon_config: PolygonShape,
    on_shape_change: EventHandler<OutlineShape>,
    readonly: bool,
) -> Element {
    let inputs = PolygonConfigParam::to_input_data_vec(&polygon_config, on_shape_change, readonly);
    rsx! {
        form {
            onsubmit: {
                let mut pp = polygon_config;
                move |e: Event<FormData>| {
                    if !readonly {
                        let x_pos_opt = e.data().get_first(&inputs[0].id);
                        let y_pos_opt = e.data().get_first(&inputs[1].id);
                        if let (
                            Some(FormValue::Text(x_pos_val)),
                            Some(FormValue::Text(y_pos_val)),
                        ) = (x_pos_opt.clone(), y_pos_opt.clone()) {
                            let default_mm = UnitExpr::parse("mm").expect("valid mm unit");
                            if let (Ok(parsed_x), Ok(parsed_y)) = (
                                parse_quantity::<Length>(&x_pos_val, &default_mm),
                                parse_quantity::<Length>(&y_pos_val, &default_mm),
                            ) {
                                match pp
                                    .add_points(&[meter!(parsed_x.si_value, parsed_y.si_value)])
                                {
                                    Ok(()) => {
                                        on_shape_change.call(OutlineShape::Polygon(pp.clone()));
                                    }
                                    Err(err) => {
                                        OPOSSUM_UI_LOGS
                                            .write()
                                            .add_log(&format!("Error adding polygon points: {err}"));
                                    }
                                }
                            }
                                OPOSSUM_UI_LOGS
                                    .write()
                                    .add_log(
                                        &format!(
                                            "Could not parse polygon point coordinates! X: {x_pos_opt:?}, Y: {y_pos_opt:?}",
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
                id: "polygonPointSubmit",
                value: "Add point",
                readonly,
                disabled: readonly,
            }
            PolygonPointList {
                polygon_config: polygon_config.clone(),
                on_shape_change,
                readonly,
            }
        }
    }
}

#[component]
fn PolygonPointList(
    polygon_config: PolygonShape,
    on_shape_change: EventHandler<OutlineShape>,
    readonly: bool,
) -> Element {
    rsx! {
        ul { class: "list-group border-start", id: "polygonPointList",
            for (i, point) in polygon_config.clone().points().iter().enumerate() {
                {
                    let class = if i % 2 == 0 {
                        "list-group-item d-grid text-secondary"
                    } else {
                        "list-group-item d-grid text-secondary list-group-item-dark"
                    };
                    rsx! {
                        li { class,
                            span {
                                "x: "
                                QuantityDisplay::<Length> {
                                    value: point.x,
                                    unit: "mm",
                                    display_mode: UnitDisplayMode::AutoSiPrefix,
                                    decimals: Some(3),
                                }
                            }
                            span {
                                "y: "
                                QuantityDisplay::<Length> {
                                    value: point.y,
                                    unit: "mm",
                                    display_mode: UnitDisplayMode::AutoSiPrefix,
                                    decimals: Some(3),
                                }
                            }
                            a {
                                class: if readonly { "ms-auto text-muted" } else { "text-danger ms-auto" },
                                onclick: {
                                    let polygon_config = polygon_config.clone();
                                    move |_| {
                                        if !readonly {
                                            let mut polygon_config = polygon_config.clone();
                                            polygon_config
                                                .delete_point(i)
                                                .log_err_with_context("Deleting point failed");
                                            on_shape_change.call(OutlineShape::Polygon(polygon_config));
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
