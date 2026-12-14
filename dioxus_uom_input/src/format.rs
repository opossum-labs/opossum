//! Formatting utilities for physical quantities, decimal trimming, and SI prefix auto-scaling.

use crate::parser::{SimpleUnitInfo, UnitExpr};

/// Controls how units are chosen when displaying or updating a quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnitDisplayMode {
    /// Keep the unit entered by the user (or `default_unit` initially).
    #[default]
    KeepUnit,
    /// Automatically select an engineering SI prefix (`f`..`P`) so the mantissa lies in `[1, 1000)`
    /// for simple single-factor units (e.g. `2500 m` -> `2.5 km`). Compound/powered units like
    /// `J/cm²` remain unchanged.
    AutoSiPrefix,
    /// Always convert and display values in `default_unit`.
    DefaultUnit,
}

const ENGINEERING_PREFIXES: &[(&str, f64)] = &[
    ("f", 1e-15),
    ("p", 1e-12),
    ("n", 1e-9),
    ("µ", 1e-6),
    ("m", 1e-3),
    ("", 1.0),
    ("k", 1e3),
    ("M", 1e6),
    ("G", 1e9),
    ("T", 1e12),
    ("P", 1e15),
];

/// Computes an auto-scaled [`UnitExpr`] for simple units when `si_value` is non-zero.
///
/// For compound units (such as `"J/cm²"`) or zero values, returns `current_unit` unchanged.
#[must_use]
pub fn auto_scale_unit(current_unit: &UnitExpr, si_value: f64) -> UnitExpr {
    let Some(simple) = &current_unit.simple_unit else {
        return current_unit.clone();
    };

    if !si_value.is_finite() || si_value == 0.0 {
        return current_unit.clone();
    }

    select_engineering_unit(simple, si_value)
}

fn select_engineering_unit(simple: &SimpleUnitInfo, si_value: f64) -> UnitExpr {
    let unprefixed_value = (si_value / simple.base_to_si).abs();
    let mut chosen = ("", 1.0);

    for &(prefix, factor) in ENGINEERING_PREFIXES {
        chosen = (prefix, factor);
        let scaled = unprefixed_value / factor;
        if scaled < 1000.0 {
            break;
        }
    }

    let (prefix, factor) = chosen;
    let text = format!("{prefix}{}", simple.base_symbol);
    UnitExpr {
        text,
        to_si_factor: factor * simple.base_to_si,
        dimension: simple.dimension,
        simple_unit: Some(simple.clone()),
    }
}

/// Formats a floating-point number with an optional maximum number of fractional digits,
/// always trimming trailing zeroes and any dangling decimal point.
#[must_use]
pub fn format_number(value: f64, decimals: Option<usize>) -> String {
    if !value.is_finite() {
        return value.to_string();
    }

    let raw = decimals.map_or_else(|| format!("{value}"), |prec| format!("{value:.prec$}"));

    let trimmed = if raw.contains('.') && !raw.contains(['e', 'E']) {
        raw.trim_end_matches('0').trim_end_matches('.')
    } else {
        raw.as_str()
    };

    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Formats a raw SI value in the given `unit` and optional `decimals` precision.
#[must_use]
pub fn format_quantity_value(si_value: f64, unit: &UnitExpr, decimals: Option<usize>) -> String {
    let scaled = si_value / unit.to_si_factor;
    let num_str = format_number(scaled, decimals);
    if unit.text.is_empty() {
        num_str
    } else if matches!(unit.text.as_str(), "\"" | "″") {
        format!("{num_str}{}", unit.text)
    } else {
        format!("{num_str} {}", unit.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_number_trims_trailing_zeroes() {
        assert_eq!(format_number(500.0, Some(3)), "500");
        assert_eq!(format_number(12.3400, Some(4)), "12.34");
        assert_eq!(format_number(12.345_67, Some(3)), "12.346");
        assert_eq!(format_number(-0.000_01, Some(3)), "0");
        assert_eq!(format_number(42.5, None), "42.5");
    }

    #[test]
    fn auto_scale_simple_units() {
        let meter = UnitExpr::parse("m").expect("valid unit");

        let km = auto_scale_unit(&meter, 2500.0);
        assert_eq!(km.text, "km");
        assert_eq!(format_quantity_value(2500.0, &km, Some(3)), "2.5 km");

        let nm = auto_scale_unit(&meter, 532e-9);
        assert_eq!(nm.text, "nm");
        assert_eq!(format_quantity_value(532e-9, &nm, Some(3)), "532 nm");

        // Zero keeps original unit instead of jumping to femto-
        let mm = UnitExpr::parse("mm").expect("valid unit");
        let zero = auto_scale_unit(&mm, 0.0);
        assert_eq!(zero.text, "mm");
    }

    #[test]
    fn auto_scale_preserves_compound_units() {
        let fluence = UnitExpr::parse("J/cm²").expect("valid unit");
        let scaled = auto_scale_unit(&fluence, 25_000.0);
        assert_eq!(scaled.text, "J/cm²");
        assert_eq!(
            format_quantity_value(25_000.0, &scaled, Some(3)),
            "2.5 J/cm²"
        );
    }
    #[test]
    fn format_inch_without_space() {
        let inch = UnitExpr::parse("\"").expect("valid inch unit");
        assert_eq!(format_quantity_value(0.0508, &inch, Some(3)), "2\"");
        assert_eq!(format_quantity_value(0.0127, &inch, Some(3)), "0.5\"");
    }
}
