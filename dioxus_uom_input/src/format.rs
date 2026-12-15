//! Formatting utilities for physical quantities, decimal trimming, and SI prefix auto-scaling.

use crate::parser::{SimpleUnitInfo, UnitExpr};

/// Determines which physical unit is used when rendering or updating a [`crate::QuantityInput`]
/// or [`crate::QuantityDisplay`].
///
/// Because `uom` stores every quantity internally in canonical SI base units (such as meters or
/// joules per square meter), UI components require a strategy for selecting the human-readable
/// display unit across initial rendering, user edits, and external signal updates.
///
/// # Behavior Summary (`default_unit = "mm"`)
///
/// | Event | `KeepUnit` | `AutoSiPrefix` | `DefaultUnit` |
/// | :--- | :--- | :--- | :--- |
/// | Initial value `0.5 m` | `"500 mm"` | `"500 mm"` | `"500 mm"` |
/// | User types `"2500 m"` + `Enter` | `"2500 m"` | `"2.5 km"` | `"2500000 mm"` |
/// | External update to `0.000532 m` | `"0.000532 m"` | `"532 nm"` | `"0.532 mm"` |
/// | User types bare `"120"` + `Enter` | `"120 mm"` | `"120 mm"` | `"120 mm"` |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnitDisplayMode {
    /// Preserves the unit entered by the user across commits and external `value` updates.
    #[default]
    KeepUnit,
    /// Automatically chooses an engineering SI prefix (`f`, `p`, `n`, `µ`, `m`, `""`, `k`, `M`,
    /// `G`, `T`, `P`) so that the displayed mantissa lies in `[1, 1000)` for non-zero values.
    AutoSiPrefix,
    /// Always converts and formats every committed or externally updated value in `default_unit`.
    DefaultUnit,
}

/// Controls how numeric values are formatted independently of the chosen physical unit.
///
/// Combine [`NumberFormat::Scientific`] (or [`NumberFormat::ScientificUpper`]) with
/// [`UnitDisplayMode::DefaultUnit`] or [`UnitDisplayMode::KeepUnit`] for domains such as
/// vacuum technology where pressures are conventionally written as `1.3e-3 mbar` rather than
/// `1.3 µbar` or `0.0013 mbar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberFormat {
    /// Uses standard decimal notation for everyday magnitudes (`1e-4 <= |x| < 1e6`, provided
    /// `decimals` does not round a non-zero value to zero) and switches automatically to
    /// compact scientific notation (`1.4e8`, `1e-5`) for very large or very small numbers.
    #[default]
    Auto,
    /// Always formats non-zero values in normalized scientific notation with a lowercase `e`
    /// (e.g. `1.3e-3`, `5e-7`, `1.4e8`). When `decimals` is set, it limits the fractional
    /// digits of the mantissa.
    Scientific,
    /// Always formats non-zero values in normalized scientific notation with an uppercase `E`
    /// (e.g. `1.3E-3`, `5E-7`, `1.4E8`). When `decimals` is set, it limits the fractional
    /// digits of the mantissa.
    ScientificUpper,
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

const SCI_UPPER_THRESHOLD: f64 = 1e6;
const SCI_LOWER_THRESHOLD: f64 = 1e-4;

/// Computes an auto-scaled [`UnitExpr`] for simple units when `si_value` is non-zero.
///
/// For compound units (such as `"J/cm²"`), non-prefixable units (such as `"\""` or `"%"`), or
/// zero values, returns `current_unit` unchanged.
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

/// Formats a floating-point number using [`NumberFormat::Auto`].
#[must_use]
pub fn format_number(value: f64, decimals: Option<usize>) -> String {
    format_number_with_format(value, decimals, NumberFormat::Auto)
}

/// Formats a floating-point number with an explicit [`NumberFormat`] and optional maximum
/// fractional digits (always trimming trailing zeroes and dangling decimal points).
#[must_use]
pub fn format_number_with_format(
    value: f64,
    decimals: Option<usize>,
    number_format: NumberFormat,
) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }

    match number_format {
        NumberFormat::Scientific => format_scientific(value, decimals, false),
        NumberFormat::ScientificUpper => format_scientific(value, decimals, true),
        NumberFormat::Auto => {
            let abs_val = value.abs();
            // Switch to scientific notation for very large/small magnitudes or whenever
            // fixed-point rounding to `decimals` would collapse a non-zero value to "0".
            let underflows_decimals = decimals.is_some_and(|prec| {
                let clamped_prec = prec.min(15);
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                let half_ulp = 0.5 * 10_f64.powi(-(clamped_prec as i32));
                abs_val < half_ulp
            });
            let use_scientific = abs_val >= SCI_UPPER_THRESHOLD
                || abs_val < SCI_LOWER_THRESHOLD
                || underflows_decimals;

            if use_scientific {
                format_scientific(value, decimals, false)
            } else {
                let raw =
                    decimals.map_or_else(|| format!("{value}"), |prec| format!("{value:.prec$}"));
                trim_decimal_string(&raw)
            }
        }
    }
}

fn format_scientific(value: f64, decimals: Option<usize>, uppercase: bool) -> String {
    let clamped_log = value.abs().log10().floor().clamp(-400.0, 400.0);
    #[allow(clippy::cast_possible_truncation)]
    let mut exp = clamped_log as i32;
    let mut mantissa = value / 10_f64.powi(exp);

    // Compensate for floating-point log10() inaccuracy at exact powers of 10 (e.g. 1e-15).
    if mantissa.abs() >= 10.0 {
        exp += 1;
        mantissa /= 10.0;
    } else if mantissa != 0.0 && mantissa.abs() < 1.0 {
        exp -= 1;
        mantissa *= 10.0;
    }

    // Handle mantissa rollover after rounding (e.g. 9.9999e-3 with decimals=Some(2) -> 1e-2).
    if let Some(prec) = decimals {
        let clamped_prec = prec.min(15);
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let scale = 10_f64.powi(clamped_prec as i32);
        if (mantissa.abs() * scale).round() >= 10.0 * scale {
            exp += 1;
            mantissa /= 10.0;
        }
    }

    let raw_mantissa = decimals.map_or_else(
        || format!("{mantissa}"),
        |prec| format!("{mantissa:.prec$}"),
    );
    let trimmed_mantissa = trim_decimal_string(&raw_mantissa);
    let marker = if uppercase { 'E' } else { 'e' };
    format!("{trimmed_mantissa}{marker}{exp}")
}

fn trim_decimal_string(raw: &str) -> String {
    let trimmed = if raw.contains('.') && !raw.contains(['e', 'E']) {
        raw.trim_end_matches('0').trim_end_matches('.')
    } else {
        raw
    };
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Formats a raw SI value in the given `unit` using [`NumberFormat::Auto`].
#[must_use]
pub fn format_quantity_value(si_value: f64, unit: &UnitExpr, decimals: Option<usize>) -> String {
    format_quantity_value_with_format(si_value, unit, decimals, NumberFormat::Auto)
}

/// Formats a raw SI value in the given `unit`, `decimals` precision, and [`NumberFormat`].
#[must_use]
pub fn format_quantity_value_with_format(
    si_value: f64,
    unit: &UnitExpr,
    decimals: Option<usize>,
    number_format: NumberFormat,
) -> String {
    let scaled = si_value / unit.to_si_factor;
    let num_str = format_number_with_format(scaled, decimals, number_format);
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
        assert_eq!(format_number(0.0, Some(3)), "0");
        assert_eq!(format_number(-0.000_01, Some(3)), "-1e-5");
        assert_eq!(format_number(5e-4, Some(2)), "5e-4");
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

    #[test]
    fn format_number_uses_scientific_notation_for_large_and_small_values() {
        assert_eq!(format_number(1.4e8, Some(3)), "1.4e8");
        assert_eq!(format_number(1.4567e8, Some(3)), "1.457e8");
        assert_eq!(format_number(9.9999e8, Some(2)), "1e9");
        assert_eq!(format_number(1.4e8, None), "1.4e8");
        assert_eq!(format_number(1e-5, Some(2)), "1e-5");
        assert_eq!(format_number(1.4e-6, None), "1.4e-6");
    }

    #[test]
    fn format_vacuum_pressure_always_scientific() {
        let mbar = UnitExpr::parse("mbar").expect("valid mbar unit");
        // 1.3e-3 mbar == 0.13 Pa
        let si_pa = 0.13;

        assert_eq!(
            format_quantity_value_with_format(si_pa, &mbar, Some(2), NumberFormat::Scientific),
            "1.3e-3 mbar"
        );
        assert_eq!(
            format_quantity_value_with_format(
                si_pa,
                &mbar,
                Some(2),
                NumberFormat::ScientificUpper
            ),
            "1.3E-3 mbar"
        );
        // 1e-5 mbar == 1e-3 Pa
        assert_eq!(
            format_quantity_value_with_format(1e-3, &mbar, Some(2), NumberFormat::Scientific),
            "1e-5 mbar"
        );
        assert_eq!(
            format_quantity_value_with_format(
                100_000.0,
                &mbar,
                Some(2),
                NumberFormat::Scientific
            ),
            "1e3 mbar"
        );
    }
}