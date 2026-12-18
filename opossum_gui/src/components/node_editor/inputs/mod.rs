pub mod input_components;

use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::utils::geom_transformation::{RotationAxis, TranslationAxis};
use std::{fmt::Display, str::FromStr};
use strum::IntoEnumIterator;

/// Identifies the physical quantity type and default display behavior for [`InputParam::SIUnit`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SiQuantityKind {
    Length {
        default_unit: &'static str,
        display_mode: UnitDisplayMode,
    },
    Angle,
    Energy,
    Pressure,
    Temperature,
    LinearDensity,
    /// Dimensionless ratio (e.g. transmission or reflectivity), stored in `[0.0, 1.0]`.
    Ratio {
        default_unit: &'static str,
        display_mode: UnitDisplayMode,
    },
}

impl SiQuantityKind {
    /// Spatial length defaulting to `"mm"` with automatic engineering SI prefixes.
    #[must_use]
    pub const fn length() -> Self {
        Self::Length {
            default_unit: "mm",
            display_mode: UnitDisplayMode::AutoSiPrefix,
        }
    }

    /// Optical wavelength defaulting to `"nm"` while preserving user-chosen units.
    #[must_use]
    pub const fn wavelength() -> Self {
        Self::Length {
            default_unit: "nm",
            display_mode: UnitDisplayMode::KeepUnit,
        }
    }

    /// Dimensionless ratio defaulting to `"%"` (consistent with `CoatingEditor`).
    #[must_use]
    pub const fn ratio() -> Self {
        Self::Ratio {
            default_unit: "%",
            display_mode: UnitDisplayMode::DefaultUnit,
        }
    }
}

pub trait IntoInputData<T, D, B: 'static>: Into<InputParam>
where
    D: Into<B> + Clone + 'static,
    T: Clone + FromStr + 'static,
    Self: IntoEnumIterator + IntoInputDataStrings<D> + Copy + 'static,
{
    fn setter_from_obj(&self) -> impl FnMut(&mut D, T);

    fn create_callback(
        &self,
        mut obj: D,
        handler: EventHandler<B>,
    ) -> EventHandler<Event<FormData>> {
        let this = *self;
        EventHandler::new(move |e: Event<FormData>| {
            if let Some(value) = this.parse_value(e) {
                let mut setter = this.setter_from_obj();
                setter(&mut obj, value);
                handler.call(obj.clone().into());
            }
        })
    }

    fn create_callback_str(&self, mut obj: D, handler: EventHandler<B>) -> EventHandler<String> {
        let this = *self;
        EventHandler::new(move |val_str: String| {
            if let Ok(value) = val_str.parse::<T>() {
                let mut setter = this.setter_from_obj();
                setter(&mut obj, value);
                handler.call(obj.clone().into());
            }
        })
    }

    fn parse_value(&self, e: Event<FormData>) -> Option<T> {
        let e_value = e.value();
        e_value.parse::<T>().ok()
    }

    fn to_input_data(&self, obj: D, handler: EventHandler<B>, readonly: bool) -> InputData {
        let value_str = self.create_value_string(&obj);
        InputData {
            tooltip: self.create_tooltip(),
            ..InputData::new(
                Into::<InputParam>::into(*self),
                self.create_id_string().as_str(),
                self.create_callback(obj.clone(), handler),
                self.create_callback_str(obj, handler),
                value_str,
                readonly,
            )
        }
    }

    fn to_input_data_vec(obj: &D, handler: EventHandler<B>, readonly: bool) -> Vec<InputData> {
        let mut input_data = Vec::<InputData>::new();
        for enum_variant in Self::iter() {
            input_data.push(enum_variant.to_input_data(obj.clone(), handler, readonly));
        }
        input_data
    }
}

pub trait IntoInputDataStrings<D> {
    fn create_value_string(&self, obj: &D) -> String;
    fn create_id_string(&self) -> String;

    /// Returns what the input sets, shown when the pointer rests on it; `None` shows nothing.
    fn create_tooltip(&self) -> Option<String> {
        None
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum InputParam {
    Usize(String),
    U8(String),
    F64(String),
    Selection(String, Vec<(bool, String)>),
    Bool(String),
    SIUnit(String, SiQuantityKind),
    FilePath(String, String),
}

impl InputParam {
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Usize(label)
            | Self::U8(label)
            | Self::Selection(label, _)
            | Self::F64(label)
            | Self::Bool(label)
            | Self::SIUnit(label, _)
            | Self::FilePath(label, _) => label.clone(),
        }
    }

    #[must_use]
    pub const fn rtype(&self) -> &'static str {
        match self {
            Self::Usize(_) | Self::U8(_) | Self::F64(_) | Self::SIUnit(_, _) => "number",
            Self::Bool(_) => "checkbox",
            Self::FilePath(_, _) => "file",
            Self::Selection(_, _) => "select",
        }
    }

    #[must_use]
    pub fn id_str(&self) -> String {
        let mut label = self.label();
        label.retain(|c| !c.is_whitespace());
        label
    }
}

impl From<TranslationAxis> for InputParam {
    fn from(axis: TranslationAxis) -> Self {
        match axis {
            TranslationAxis::X => Self::SIUnit("X translation".into(), SiQuantityKind::length()),
            TranslationAxis::Y => Self::SIUnit("Y translation".into(), SiQuantityKind::length()),
            TranslationAxis::Z => Self::SIUnit("Z translation".into(), SiQuantityKind::length()),
        }
    }
}

impl From<RotationAxis> for InputParam {
    fn from(axis: RotationAxis) -> Self {
        match axis {
            RotationAxis::Roll => Self::SIUnit("Roll".into(), SiQuantityKind::Angle),
            RotationAxis::Pitch => Self::SIUnit("Pitch".into(), SiQuantityKind::Angle),
            RotationAxis::Yaw => Self::SIUnit("Yaw".into(), SiQuantityKind::Angle),
        }
    }
}

pub fn select_options_from_enum_iterator<T: IntoEnumIterator + Display>(
    active_selection: &T,
    exclude: Option<&[&T]>,
) -> Vec<(bool, String)> {
    let mut options = Vec::<(bool, String)>::new();
    for enum_variant in T::iter() {
        if std::mem::discriminant(&enum_variant) == std::mem::discriminant(active_selection) {
            options.push((true, format!("{enum_variant}")));
        } else if !exclude.is_some_and(|ex| {
            ex.iter()
                .any(|e| std::mem::discriminant(*e) == std::mem::discriminant(&enum_variant))
        }) {
            options.push((false, format!("{enum_variant}")));
        }
    }
    options
}

#[derive(Clone, PartialEq)]
pub struct InputData {
    pub value: String,
    pub id: String,
    pub input_param: InputParam,
    pub callback: EventHandler<Event<FormData>>,
    pub callback_str: EventHandler<String>,
    pub readonly: bool,
    /// What the input sets, shown when the pointer rests on it.
    pub tooltip: Option<String>,
}

impl InputData {
    pub fn new(
        input_param: InputParam,
        id_str_add_on: &str,
        callback: EventHandler<Event<FormData>>,
        callback_str: EventHandler<String>,
        value: String,
        readonly: bool,
    ) -> Self {
        Self {
            value,
            id: format!("{}{}", id_str_add_on, input_param.id_str()),
            input_param,
            callback,
            callback_str,
            readonly,
            tooltip: None,
        }
    }
}
