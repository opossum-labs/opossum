use crate::components::{
    logger::LogResultExt,
    node_editor::inputs::{InputParam, IntoInputData, IntoInputDataStrings, SiQuantityKind},
};
use dioxus::prelude::*;
use opossum_core::{
    distributions::position::{FibonacciEllipse, PosDistType},
    meter,
    utils::try_f64_to_usize,
};
use strum::EnumIter;

#[derive(Clone, Copy, PartialEq, Debug, Eq, EnumIter)]
pub enum FibonacciEllipseParam {
    MajorAxis,
    MinorAxis,
    Points,
}

impl From<FibonacciEllipseParam> for InputParam {
    fn from(value: FibonacciEllipseParam) -> Self {
        match value {
            FibonacciEllipseParam::MajorAxis => {
                Self::SIUnit("Major axis".into(), SiQuantityKind::length())
            }
            FibonacciEllipseParam::MinorAxis => {
                Self::SIUnit("Minor axis".into(), SiQuantityKind::length())
            }
            FibonacciEllipseParam::Points => Self::Usize("#Points".into()),
        }
    }
}

impl IntoInputDataStrings<FibonacciEllipse> for FibonacciEllipseParam {
    fn create_id_string(&self) -> String {
        let id_str = match self {
            Self::MajorAxis => "MajorAxis",
            Self::MinorAxis => "MinorAxis",
            Self::Points => "Points",
        };
        format!("fibonacciEllipse{id_str}Input")
    }

    fn create_value_string(&self, obj: &FibonacciEllipse) -> String {
        match self {
            Self::MajorAxis => format!("{}", obj.radius_x().value),
            Self::MinorAxis => format!("{}", obj.radius_y().value),
            Self::Points => format!("{}", obj.nr_of_points()),
        }
    }
}

impl IntoInputData<f64, FibonacciEllipse, PosDistType> for FibonacciEllipseParam {
    fn parse_value(&self, e: Event<FormData>) -> Option<f64> {
        e.value().parse::<f64>().ok()
    }

    fn setter_from_obj(&self) -> impl FnMut(&mut FibonacciEllipse, f64) {
        match self {
            Self::MajorAxis => move |obj: &mut FibonacciEllipse, val: f64| {
                obj.set_radius_x(meter!(val))
                    .log_err_with_context("`set_radius_x` of fibonacci-ellipse.");
            },
            Self::MinorAxis => move |obj: &mut FibonacciEllipse, val: f64| {
                obj.set_radius_y(meter!(val))
                    .log_err_with_context("`set_radius_y` of fibonacci-ellipse.");
            },
            Self::Points => move |obj: &mut FibonacciEllipse, val: f64| {
                if let Some(val) = try_f64_to_usize(val) {
                    obj.set_nr_of_points(val)
                        .log_err_with_context("`set_nr_of_points` of fibonacci-ellipse.");
                }
            },
        }
    }
}
