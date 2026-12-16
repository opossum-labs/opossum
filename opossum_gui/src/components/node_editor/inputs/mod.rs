pub mod input_components;
use approx::relative_eq;
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    error::{OpmResult, OpossumError},
    utils::geom_transformation::{RotationAxis, TranslationAxis},
};
use regex::Regex;
use std::{fmt::Display, str::FromStr};
use strum::IntoEnumIterator;

use crate::components::node_editor::inputs::input_components::UnitHandling;

const EXP_NOTATION_MIN: i32 = -30;
const EXP_NOTATION_MAX: i32 = 30;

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
                self.create_callback(obj.clone(), handler), // Für Legacy/Events
                self.create_callback_str(obj, handler),     // Für Flushable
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

/// Parses a numeric string together with an SI prefix into a floating-point value.
///
/// The numeric string may use either `.` or `,` as the decimal separator.
/// The parsed value is scaled according to the given SI prefix.
///
/// # Arguments
///
/// * `num_str` - The numeric part of the input (e.g. `"1.23"` or `"4,7"`).
/// * `prefix_str` - The SI prefix as a string (e.g. `"m"`, `"k"`, `"µ"`).
///
/// # Returns
///
/// `Some(f64)` containing the scaled value if parsing succeeds, or `None` if
/// the numeric string is invalid.
pub fn parse_si_number(num_str: &str, prefix_str: &str, reciprocal: bool) -> Option<f64> {
    let factor = si_prefix_to_exponent(prefix_str, reciprocal);

    let normalized = num_str.replace(',', ".");
    normalized
        .parse::<f64>()
        .ok()
        .map(|parsed| parsed * 10f64.powi(factor))
}
/// Parses a unit input consisting of a numeric value and an optional SI-prefixed unit.
///
/// If no unit suffix is provided (e.g. `"0.05"` or `"12,5"`), the value is interpreted
/// directly in `base_unit` with an empty SI prefix.
///
/// # Errors
/// Returns an error if the numeric part is invalid or if a non-matching unit/prefix is supplied.
pub fn parse_unit_input_permissive(input: &str, base_unit: &str) -> OpmResult<(String, String)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(OpossumError::Other("Empty input".into()));
    }

    // Check if input is a pure number without any unit suffix
    if let Ok(normalized_num) = parse_exp_input_strict(trimmed) {
        return Ok((normalized_num, String::new()));
    }

    parse_unit_input_strict(trimmed, base_unit)
}
pub fn parse_exp_input_strict(input: &str) -> OpmResult<String> {
    let regex = Regex::new(r"^[+-]?(?:(\d+([.,]\d*)?)|([.,]\d+))([eE][+-]?\d+)?$")
        .map_err(|e| OpossumError::Other(format!("Error compiling regex: {e}")))?;
    let trimmed = input.trim().replace(',', ".");
    if regex.is_match(&trimmed) {
        return Ok(trimmed);
    }
    Err(OpossumError::Other(
        "Could not match regular expression".into(),
    ))
}

/// Strictly parses a unit input consisting of a numeric value and an SI-prefixed unit.
///
/// Unlike permissive parsing, this function requires a complete and valid
/// numeric representation observed and rejects malformed inputs. The unit
/// must match the given base unit, optionally preceded by a single valid
/// SI prefix.
///
/// # Arguments
///
/// * `input` - The input string containing a value and unit.
/// * `base_unit` - The expected base unit (e.g. `"A"`, `"Ω"`).
///
/// # Returns
///
/// `Ok((value, prefix))` where `value` is the numeric string and `prefix`
/// is the extracted SI prefix (or empty if none is present).
/// Returns `Err(())` if the input does not strictly conform to the expected format.
pub fn parse_unit_input_strict(input: &str, base_unit: &str) -> OpmResult<(String, String)> {
    let regex = Regex::new(
        r"^(?P<value>[+-]?(?:\d*(?:[.,]\d*)?|[.,]\d+)(?:[eE][+-]?\d*)?)\s*(?P<unit>\S+)$",
    )
    .map_err(|e| OpossumError::Other(format!("Error compiling regex: {e}")))?;

    let valid_prefixes = [
        'q', 'r', 'y', 'z', 'a', 'f', 'p', 'n', 'µ', 'u', 'm', 'k', 'M', 'G', 'T', 'P', 'E', 'Z',
        'Y', 'R', 'Q',
    ];

    let caps = regex
        .captures(input.trim())
        .ok_or_else(|| OpossumError::Other("error during capture".into()))?;

    let value = caps.name("value").unwrap().as_str().replace(',', ".");
    if value.is_empty() {
        return Err(OpossumError::Other("Could not convert prefix".into()));
    }

    let unit = caps.name("unit").unwrap().as_str();
    if unit == base_unit {
        return Ok((value, String::new()));
    }

    if let Some(prefix_part) = unit.strip_suffix(base_unit)
        && prefix_part.chars().count() == 1
    {
        let prefix_char = prefix_part.chars().next().unwrap();
        if valid_prefixes.contains(&prefix_char) {
            return Ok((value, prefix_char.to_string()));
        }
    }
    Err(OpossumError::Other("error parsing input".into()))
}

/// Formats a floating-point value in scientific notation with an exponent.
///
/// The value is expressed as a mantissa multiplied by 10 raised to an integer
/// exponent, where the exponent changes in steps of 3. Infinite values are rendered as `"∞"`.
/// This function is intended for display of numeric values where a fixed exponent
/// format is preferred over SI engineering notation.
pub fn format_exp_number_notation(x: f64) -> String {
    if x.is_infinite() {
        return "∞".into();
    }

    let (mantissa, exponent) = get_mantissa_and_exponent(x);

    if relative_eq!(mantissa, 0.0) {
        return "0.0 ".into();
    }

    if exponent == 0 {
        mantissa.to_string()
    } else {
        format!("{mantissa}e{exponent}")
    }
}

fn format_si_notation_rounded(x: f64, reciprocal: bool, max_decimals: Option<usize>) -> String {
    if x.is_infinite() {
        return "∞".into();
    }

    let (raw_mantissa, exponent) = get_mantissa_and_exponent(x);
    let mantissa = max_decimals.map_or(raw_mantissa, |d| round_to_decimals(raw_mantissa, d));

    let prefix = if reciprocal {
        si_prefix_from_exponent(-exponent)
    } else {
        si_prefix_from_exponent(exponent)
    };

    if relative_eq!(mantissa, 0.0) {
        return "0.0 ".into();
    }

    format!("{mantissa} {prefix}")
}
/// Formats a floating-point value with an SI prefix and a base unit.
///
/// The value is converted to engineering notation with an appropriate SI prefix,
/// and the specified base unit is appended. The `reciprocal` flag indicates
/// whether the SI prefix should be inverted (e.g. "m" becomes "k").
/// Infinite values are rendered as `"∞"` followed by the base unit.
pub fn format_si_with_base_unit(
    value: f64,
    unit_config: &UnitHandling,
    reciprocal: bool,
) -> String {
    let scaled_value = value * unit_config.display_scale;
    if unit_config.handle_prefix {
        format!(
            "{}{}",
            format_si_notation_rounded(scaled_value, reciprocal, unit_config.max_decimals),
            unit_config.base_unit
        )
    } else if scaled_value.is_infinite() {
        format!("∞ {}", unit_config.base_unit)
    } else {
        let display_val = unit_config
            .max_decimals
            .map_or(scaled_value, |d| round_to_decimals(scaled_value, d));
        format!("{display_val} {}", unit_config.base_unit)
    }
}

/// Splits a floating-point value into an engineering mantissa and exponent.
///
/// The exponent is always a multiple of three, suitable for use with SI prefixes.
/// The mantissa retains the original sign of the input.
///
/// # Arguments
///
/// * `x` - The value to decompose.
///
/// # Returns
///
/// A tuple `(mantissa, exponent)` where `x = mantissa × 10^exponent`.
fn get_mantissa_and_exponent(x: f64) -> (f64, i32) {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x_abs = x.abs();

    let exp3 = get_exponent(x_abs);
    if exp3 < EXP_NOTATION_MIN {
        (
            normalize_f64_noise(sign * (x_abs / 10f64.powi(EXP_NOTATION_MIN))),
            EXP_NOTATION_MIN,
        )
    } else if exp3 > EXP_NOTATION_MAX {
        (
            normalize_f64_noise(sign * (x_abs / 10f64.powi(EXP_NOTATION_MAX))),
            EXP_NOTATION_MAX,
        )
    } else {
        (normalize_f64_noise(sign * (x_abs / 10f64.powi(exp3))), exp3)
    }
}

fn normalize_f64_noise(v: f64) -> f64 {
    if v == 0.0 {
        return 0.0;
    }

    let exp = v.abs().log10().floor();
    let scale = 10f64.powf(14.0 - exp);

    (v * scale).round() / scale
}

/// Computes the engineering exponent (multiple of three) for a positive value.
///
/// The returned exponent corresponds to the largest power of ten divisible
/// by three that does not exceed the magnitude of the input.
///
/// # Arguments
///
/// * `x_abs` - The absolute value of the number.
///
/// # Returns
///
/// The engineering exponent as a multiple of three.
fn get_exponent(x_abs: f64) -> i32 {
    if x_abs < 1e-60 {
        return 0;
    }
    let exp10 = x_abs.log10();
    #[allow(clippy::cast_possible_truncation)]
    let exp3 = (exp10 / 3.0).floor() as i32;
    exp3 * 3
}

/// Converts an engineering exponent into its corresponding SI prefix.
///
/// Only exponents that map to standard SI prefixes are supported. Unsupported
/// exponents result in an empty string.
///
/// # Arguments
///
/// * `exponent` - A power-of-ten exponent (multiple of three).
///
/// # Returns
///
/// A `String` containing the SI prefix, or an empty string if none applies.
fn si_prefix_from_exponent(exponent: i32) -> String {
    let prefix = match exponent {
        -30 => "q",
        -27 => "r",
        -24 => "y",
        -21 => "z",
        -18 => "a",
        -15 => "f",
        -12 => "p",
        -9 => "n",
        -6 => "µ",
        -3 => "m",
        3 => "k",
        6 => "M",
        9 => "G",
        12 => "T",
        15 => "P",
        18 => "E",
        21 => "Z",
        24 => "Y",
        27 => "R",
        30 => "Q",
        _ => "",
    };
    prefix.into()
}

/// Converts an SI prefix into its corresponding power-of-ten exponent.
///
/// Both `"µ"` and `"u"` are accepted for micro. Unknown prefixes map to `0`.
///
/// # Arguments
///
/// * `prefix` - The SI prefix string.
///
/// # Returns
///
/// The corresponding exponent as a power of ten.
fn si_prefix_to_exponent(prefix: &str, reciprocal: bool) -> i32 {
    let exp = match prefix {
        "q" => -30,
        "r" => -27,
        "y" => -24,
        "z" => -21,
        "a" => -18,
        "f" => -15,
        "p" => -12,
        "n" => -9,
        "µ" | "u" => -6,
        "m" => -3,
        "k" => 3,
        "M" => 6,
        "G" => 9,
        "T" => 12,
        "P" => 15,
        "E" => 18,
        "Z" => 21,
        "Y" => 24,
        "R" => 27,
        "Q" => 30,
        _ => 0,
    };
    if reciprocal { -exp } else { exp }
}
/// Rounds a floating-point value to at most `decimals` decimal places and normalizes `-0.0` to `0.0`.
#[must_use]
pub fn round_to_decimals(val: f64, decimals: usize) -> f64 {
    if !val.is_finite() || val == 0.0 {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let factor = 10f64.powi(decimals.min(12) as i32);
    let rounded = (val * factor).round() / factor;
    if rounded == 0.0 { 0.0 } else { rounded }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_si_prefix_from_exponent_all_valid() {
        let cases = vec![
            (-30, "q"),
            (-27, "r"),
            (-24, "y"),
            (-21, "z"),
            (-18, "a"),
            (-15, "f"),
            (-12, "p"),
            (-9, "n"),
            (-6, "µ"),
            (-3, "m"),
            (3, "k"),
            (6, "M"),
            (9, "G"),
            (12, "T"),
            (15, "P"),
            (18, "E"),
            (21, "Z"),
            (24, "Y"),
            (27, "R"),
            (30, "Q"),
        ];

        for (exp, expected) in cases {
            assert_eq!(
                si_prefix_from_exponent(exp),
                expected,
                "Exponent {exp} should map to '{expected}'"
            );
        }
    }

    #[test]
    fn test_si_prefix_from_exponent_invalid_exponents() {
        let invalid_exponents = vec![0, 1, 2, -1, -2, 4, 5, -31, 31, 100, -100];

        for exp in invalid_exponents {
            assert_eq!(
                si_prefix_from_exponent(exp),
                "",
                "Exponent {exp} should return empty string"
            );
        }
    }

    #[test]
    fn test_si_prefix_from_exponent_edge_cases() {
        let edge_cases = vec![
            (-33, ""), // below supported range
            (-29, ""), // between supported exponents
            (2, ""),   // just below first positive prefix
            (32, ""),  // above supported range
        ];

        for (exp, expected) in edge_cases {
            assert_eq!(
                si_prefix_from_exponent(exp),
                expected,
                "Exponent {exp} edge case should return '{expected}'"
            );
        }
    }

    #[test]
    fn test_standard_prefixes() {
        let cases = vec![
            ("q", false, -30),
            ("r", false, -27),
            ("y", false, -24),
            ("z", false, -21),
            ("a", false, -18),
            ("f", false, -15),
            ("p", false, -12),
            ("n", false, -9),
            ("µ", false, -6),
            ("u", false, -6),
            ("m", false, -3),
            ("k", false, 3),
            ("M", false, 6),
            ("G", false, 9),
            ("T", false, 12),
            ("P", false, 15),
            ("E", false, 18),
            ("Z", false, 21),
            ("Y", false, 24),
            ("R", false, 27),
            ("Q", false, 30),
        ];

        for (prefix, reciprocal, expected) in cases {
            assert_eq!(
                si_prefix_to_exponent(prefix, reciprocal),
                expected,
                "Prefix '{prefix}' with reciprocal={reciprocal} failed"
            );
        }
    }

    #[test]
    fn test_valid_without_prefix_parse_unit_input_strict() -> OpmResult<()> {
        let base_unit = "A";
        let cases = vec![
            ("123A", "123", ""),
            ("+123A", "+123", ""),
            ("-123A", "-123", ""),
            ("0.456A", "0.456", ""),
            ("7,89A", "7,89", ""),
            ("1e3A", "1e3", ""),
            ("-2E-3A", "-2E-3", ""),
        ];

        for (input, expected_value, expected_prefix) in cases {
            let result = parse_unit_input_strict(input, base_unit)?;
            assert_eq!(
                result.0,
                expected_value.replace(',', "."),
                "Input '{input}'"
            );
            assert_eq!(result.1, expected_prefix, "Input '{input}'");
        }
        Ok(())
    }

    #[test]
    fn test_valid_with_prefix_parse_unit_input_strict() -> OpmResult<()> {
        let base_unit = "A";
        let cases = vec![
            ("3.5kA", "3.5", "k"),
            ("-1.2mA", "-1.2", "m"),
            ("7µA", "7", "µ"),
            ("9uA", "9", "u"),
            ("1GA", "1", "G"),
        ];

        for (input, expected_value, expected_prefix) in cases {
            let result = parse_unit_input_strict(input, base_unit)?;
            assert_eq!(result.0, expected_value, "Input '{input}'");
            assert_eq!(result.1, expected_prefix, "Input '{input}'");
        }
        Ok(())
    }

    #[test]
    fn parse_unit_input_strict_valid_without_prefix() -> OpmResult<()> {
        let cases = vec![
            ("123A", "123", "A"),
            ("+123A", "+123", "A"),
            ("-123A", "-123", "A"),
            ("0.456A", "0.456", "A"),
            ("25°C", "25", "°C"),
            ("220Ω", "220", "Ω"),
        ];

        for (input, expected_value, base_unit) in cases {
            let result = parse_unit_input_strict(input, base_unit)?;
            assert_eq!(result.0, expected_value, "Input '{input}'");
            assert_eq!(result.1, "", "Input '{input}'");
        }
        Ok(())
    }

    #[test]
    fn parse_unit_input_strict_valid_with_prefix() -> OpmResult<()> {
        let cases = vec![
            ("3.5kA", "3.5", "A", "k"),
            ("-1.2mA", "-1.2", "A", "m"),
            ("7µA", "7", "A", "µ"),
            ("9uA", "9", "A", "u"),
            ("1GA", "1", "A", "G"),
            ("2.5mΩ", "2.5", "Ω", "m"),
            ("1k°C", "1", "°C", "k"),
        ];

        for (input, expected_value, base_unit, expected_prefix) in cases {
            let result = parse_unit_input_strict(input, base_unit)?;
            assert_eq!(result.0, expected_value, "Input '{input}'");
            assert_eq!(result.1, expected_prefix, "Input '{input}'");
        }
        Ok(())
    }

    #[test]
    fn parse_unit_input_strict_invalid_inputs() {
        let base_unit = "A";
        let invalid_cases = vec![
            "",       // empty
            "123",    // missing unit
            "A",      // missing value
            "12.3AA", // multiple units
            "12.3xA", // invalid prefix
            "12..3A", // malformed number
            "1,2,3A", // malformed number with multiple commas
            "123AB",  // unit mismatch
            "--123A", // invalid sign
            "++123A", // invalid sign
        ];

        for input in invalid_cases {
            assert!(
                parse_unit_input_strict(input, base_unit).is_err(),
                "Input '{input}' should fail strict parsing"
            );
        }
    }

    #[test]
    fn test_unknown_prefix_si_prefix_to_exponent() {
        let unknowns = vec!["", "x", "abc", "1", "#", " "];

        for prefix in unknowns {
            assert_eq!(
                si_prefix_to_exponent(prefix, false),
                0,
                "Unknown prefix '{prefix}' should return 0"
            );
            assert_eq!(
                si_prefix_to_exponent(prefix, true),
                0,
                "Unknown prefix '{prefix}' with reciprocal should return 0"
            );
        }
    }

    #[test]
    fn test_all_prefixes_reciprocal_si_prefix_to_exponent() {
        let cases = vec![
            ("q", true, 30),
            ("r", true, 27),
            ("y", true, 24),
            ("z", true, 21),
            ("a", true, 18),
            ("f", true, 15),
            ("p", true, 12),
            ("n", true, 9),
            ("µ", true, 6),
            ("u", true, 6),
            ("m", true, 3),
            ("k", true, -3),
            ("M", true, -6),
            ("G", true, -9),
            ("T", true, -12),
            ("P", true, -15),
            ("E", true, -18),
            ("Z", true, -21),
            ("Y", true, -24),
            ("R", true, -27),
            ("Q", true, -30),
        ];

        for (prefix, reciprocal, expected) in cases {
            assert_eq!(
                si_prefix_to_exponent(prefix, reciprocal),
                expected,
                "Prefix '{prefix}' with reciprocal={reciprocal} failed"
            );
        }
    }

    #[test]
    fn test_very_small_values_get_exponent() {
        // Anything smaller than 1e-60 should return 0
        let small_values = vec![0.0, 1e-100, 1e-61];
        for &x in &small_values {
            assert_eq!(get_exponent(x), 0, "x = {x} should return 0");
        }
    }

    #[test]
    fn test_exact_powers_of_ten_get_exponent() {
        let cases = vec![
            (1e-30, -30),
            (1e-3, -3),
            (1.0, 0),
            (1e3, 3),
            (1e6, 6),
            (1e9, 9),
            (1e12, 12),
        ];

        for (x, expected) in cases {
            assert_eq!(get_exponent(x), expected, "x = {x}");
        }
    }

    #[test]
    fn test_numbers_between_powers_of_ten_get_exponent() {
        let cases = vec![
            (5e-2, -3), // between 1e-3 and 1e0
            (7e1, 0),   // between 1e0 and 1e3
            (3e5, 3),   // between 1e3 and 1e6
            (9e8, 6),   // between 1e6 and 1e9
            (2e-5, -6), // between 1e-6 and 1e-3
        ];

        for (x, expected) in cases {
            assert_eq!(get_exponent(x), expected, "x = {x}");
        }
    }

    #[test]
    fn test_edge_cases_near_multiple_of_three_get_exponent() {
        let cases = vec![
            (1e-3, -3),
            (1e-2, -3),
            (9e-4, -6),
            (1e0, 0),
            (9e0, 0),
            (1e1, 0),
            (1e3, 3),
            (5e3, 3),
            (9.99e3, 3),
        ];

        for (x, expected) in cases {
            assert_eq!(get_exponent(x), expected, "x = {x}");
        }
    }

    #[test]
    fn test_large_numbers_get_exponent() {
        let cases = vec![(1e15, 15), (5e18, 18), (7e21, 21), (9e24, 24), (1e30, 30)];

        for (x, expected) in cases {
            assert_eq!(get_exponent(x), expected, "x = {x}");
        }
    }

    #[test]
    fn test_parse_exp_input_strict_valid() -> OpmResult<()> {
        let valid_cases = vec![
            "123", "+123", "-123", "0.456", "7,89", "1e10", "-1E-10", "+3.14E+2", ".5", "-.75",
            "42 ", // trailing space
            " 42", // leading space
        ];

        for input in valid_cases {
            let result = parse_exp_input_strict(input)?;
            assert_eq!(
                result,
                input.trim().replace(',', "."),
                "Input '{input}' should parse strictly"
            );
        }
        Ok(())
    }

    #[test]
    fn test_parse_exp_input_strict_invalid() {
        let invalid_cases = vec![
            "", "abc", "12.3.4", "1e10.5", "1,2,3", "--123", "++123", "+", "-",
            "123 456", // extra tokens not allowed strictly
        ];

        for input in invalid_cases {
            assert!(
                parse_exp_input_strict(input).is_err(),
                "Input '{input}' should fail strict parsing"
            );
        }
    }

    #[test]
    fn test_parse_exp_input_strict_edge_cases() -> OpmResult<()> {
        let edge_cases = vec!["0", "0.0", "-0", "+0", "1E0", "-1E0"];

        for input in edge_cases {
            let result = parse_exp_input_strict(input)?;
            assert_eq!(result, input, "Edge case '{input}' should parse strictly");
        }
        Ok(())
    }
    #[test]
    fn test_format_si_notation_normal() {
        let cases = vec![
            (1.0, false, "1 "),
            (1e3, false, "1 k"),
            (1e6, false, "1 M"),
            (1e-3, false, "1 m"),
            (2.5e-6, false, "2.5 µ"),
            (-3.0e9, false, "-3 G"),
            (7.89e-12, false, "7.89 p"),
        ];

        for (x, reciprocal, expected) in cases {
            let result = format_si_notation_rounded(x, reciprocal, None);
            assert_eq!(result, expected, "x={x} reciprocal={reciprocal}");
        }
    }

    #[test]
    fn test_format_si_notation_reciprocal() {
        let cases = vec![
            (1e3, true, "1 m"),
            (1e6, true, "1 µ"),
            (1e-3, true, "1 k"),
            (2.5e-6, true, "2.5 M"),
            (-3.0e9, true, "-3 n"),
        ];

        for (x, reciprocal, expected) in cases {
            let result = format_si_notation_rounded(x, reciprocal, None);
            assert_eq!(result, expected, "x={x} reciprocal={reciprocal}");
        }
    }

    #[test]
    fn test_format_si_notation_zero() {
        let zeros = vec![0.0, -0.0];

        for &x in &zeros {
            let result = format_si_notation_rounded(x, false, None);
            assert_eq!(result, "0.0 ");
        }
    }

    #[test]
    fn test_format_si_notation_infinite() {
        let infinities = vec![f64::INFINITY, f64::NEG_INFINITY];

        for &x in &infinities {
            let result = format_si_notation_rounded(x, false, None);
            assert_eq!(result, "∞");
        }
    }

    #[test]
    fn test_format_si_notation_edge_cases() {
        let cases = vec![
            (999.0, false, "999 "), // just below 1e3 → no prefix
            (1000.0, false, "1 k"), // exact 1e3
            (999.0, true, "999 "),  // reciprocal should still be same for small numbers
            (1000.0, true, "1 m"),  // reciprocal flips exponent
        ];

        for (x, reciprocal, expected) in cases {
            let result = format_si_notation_rounded(x, reciprocal, None);
            assert_eq!(result, expected, "x={x} reciprocal={reciprocal}");
        }
    }
    #[test]
    fn parse_unit_input_permissive_with_and_without_units() -> OpmResult<()> {
        let base_unit = "m";

        // Pure numbers without unit suffix fall back to base_unit with empty prefix
        let unitless_cases = vec![
            ("0.05", "0.05", ""),
            ("12,5", "12.5", ""),
            ("-3.2e-4", "-3.2e-4", ""),
            ("  42,0  ", "42.0", ""),
            (".5", ".5", ""),
        ];
        for (input, expected_val, expected_prefix) in unitless_cases {
            let (val, prefix) = parse_unit_input_permissive(input, base_unit)?;
            assert_eq!(val, expected_val, "Unitless input '{input}' value mismatch");
            assert_eq!(
                prefix, expected_prefix,
                "Unitless input '{input}' prefix mismatch"
            );
        }

        // Inputs with explicit SI prefixes and base unit (no space between prefix and unit)
        let unit_cases = vec![
            ("50 mm", "50", "m"),
            ("12,5µm", "12.5", "µ"),
            ("10 um", "10", "u"),
            ("-1.5 km", "-1.5", "k"),
            ("2.0 m", "2.0", ""),
        ];
        for (input, expected_val, expected_prefix) in unit_cases {
            let (val, prefix) = parse_unit_input_permissive(input, base_unit)?;
            assert_eq!(val, expected_val, "Unit input '{input}' value mismatch");
            assert_eq!(
                prefix, expected_prefix,
                "Unit input '{input}' prefix mismatch"
            );
        }

        Ok(())
    }

    #[test]
    fn parse_unit_input_permissive_rejects_invalid_inputs() {
        let base_unit = "m";
        let invalid_cases = vec![
            "",        // empty
            "   ",     // whitespace only
            "abc",     // non-numeric
            "50 s",    // wrong base unit
            "50 xm",   // invalid SI prefix
            "12,3,4",  // malformed decimal separators
            "12..5 m", // malformed number with unit
        ];

        for input in invalid_cases {
            assert!(
                parse_unit_input_permissive(input, base_unit).is_err(),
                "Input '{input}' should be rejected by permissive parser"
            );
        }
    }

    #[test]
    fn format_and_roundtrip_si_units_with_display_scale() -> OpmResult<()> {
        use approx::assert_relative_eq;
        use std::f64::consts::PI;

        // 1. Standard SI length with engineering prefixes (m -> mm, µm)
        let length_cfg = UnitHandling::new("m", true);
        assert_eq!(format_si_with_base_unit(0.05, &length_cfg, false), "50 mm");
        assert_eq!(
            format_si_with_base_unit(2.5e-6, &length_cfg, false),
            "2.5 µm"
        );
        assert_eq!(format_si_with_base_unit(0.0, &length_cfg, false), "0.0 m");

        // Round-trip: unitless input "0,025" interpreted as meters -> formatted as "25 mm"
        let (num_str, prefix) = parse_unit_input_permissive("0,025", &length_cfg.base_unit)?;
        let parsed_m =
            parse_si_number(&num_str, &prefix, false).unwrap() / length_cfg.display_scale;
        assert_relative_eq!(parsed_m, 0.025, epsilon = 1e-12);
        assert_eq!(
            format_si_with_base_unit(parsed_m, &length_cfg, false),
            "25 mm"
        );

        // 2. Angular quantity stored in radians, displayed in degrees without SI prefixes
        let angle_cfg = UnitHandling::new("°", false).with_display_scale(180.0 / PI);
        assert_eq!(
            format_si_with_base_unit(PI / 4.0, &angle_cfg, false),
            "45 °"
        );
        assert_eq!(
            format_si_with_base_unit(f64::INFINITY, &angle_cfg, false),
            "∞ °"
        );

        // Round-trip: user enters "90" (without "°") or "90 °" -> stored as PI / 2 rad
        for raw_input in ["90", "90 °", "90,0°"] {
            let (num_str, prefix) = parse_unit_input_permissive(raw_input, &angle_cfg.base_unit)?;
            let parsed_rad =
                parse_si_number(&num_str, &prefix, false).unwrap() / angle_cfg.display_scale;
            assert_relative_eq!(parsed_rad, PI / 2.0, epsilon = 1e-12);
        }

        // 3. Reciprocal SI prefix handling (inverts prefix exponent: 1000.0 -> "1 mm")
        assert_eq!(format_si_with_base_unit(1000.0, &length_cfg, true), "1 mm");
        let (r_num, r_prefix) = parse_unit_input_permissive("2.5 mm", &length_cfg.base_unit)?;
        let parsed_reciprocal = parse_si_number(&r_num, &r_prefix, true).unwrap();
        assert_relative_eq!(parsed_reciprocal, 2500.0, epsilon = 1e-12);

        Ok(())
    }
}
