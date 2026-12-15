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
    ///
    /// - **Initial render:** Uses `default_unit`.
    /// - **User commits explicit unit (e.g. `"0.75 m"` or `"15 mJ/mm²"`):** Displays that unit and
    ///   remembers it as the field's active display unit for future external updates.
    /// - **User commits bare number (e.g. `"250"`):** Interprets the number in `default_unit`
    ///   and resets the active display unit back to `default_unit`.
    /// - **In [`crate::QuantityDisplay`]:** Formats directly in `props.unit`.
    #[default]
    KeepUnit,

    /// Automatically chooses an engineering SI prefix (`f`, `p`, `n`, `µ`, `m`, `""`, `k`, `M`,
    /// `G`, `T`, `P`) so that the displayed mantissa lies in `[1, 1000)` for non-zero values.
    ///
    /// - **Simple prefixable units** (single factor with exponent `+1`, e.g. `m`, `W`, `J`, `s`,
    ///   `Hz`, `rad`): Dynamically scales prefixes on initial render, user commits, and external
    ///   signal updates (e.g. `2500 m` $\rightarrow$ `"2.5 km"`, `532e-9 m` $\rightarrow$ `"532 nm"`).
    /// - **Zero values:** Keeps the current unit instead of collapsing to `"0 fm"`.
    /// - **Compound, powered, or non-SI units** (e.g. `"J/cm²"`, `"mJ/mm²"`, `"\""`, `"%"`,
    ///   `"deg"`): Preserves the unit without prefix rewriting.
    AutoSiPrefix,

    /// Always converts and formats every committed or externally updated value in `default_unit`.
    ///
    /// Even if the user enters a compatible unit such as `"1.064 µm"` on a field configured with
    /// `default_unit: "nm"`, the committed value is immediately normalized and displayed as
    /// `"1064 nm"`.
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
/// For compound units (such as `"J/cm²"`), non-prefixable units (such as `"\""` or `"%"`), or
/// zero values, returns `current_unit` unchanged.
///
/// # Example
/// ```rust
/// use dioxus_uom_input::{UnitExpr, auto_scale_unit, format_quantity_value};
///
/// let meter = UnitExpr::parse("m").unwrap();
/// let scaled = auto_scale_unit(&meter, 2500.0);
/// assert_eq!(format_quantity_value(2500.0, &scaled, Some(3)), "2.5 km");
///
/// // Compound units with exponents are preserved without prefix rewriting:
/// let fluence = UnitExpr::parse("J/cm²").unwrap();
/// let unchanged = auto_scale_unit(&fluence, 25_000.0);
/// assert_eq!(format_quantity_value(25_000.0, &unchanged, Some(3)), "2.5 J/cm²");
/// ```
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

const SCI_UPPER_THRESHOLD: f64 = 1e6;
const SCI_LOWER_THRESHOLD: f64 = 1e-4;

/// Formats a floating-point number with an optional maximum number of fractional digits,
/// always trimming trailing zeroes and any dangling decimal point.
///
/// Magnitudes `>= 1e6` (and non-zero magnitudes `< 1e-4` when `decimals` is `None`) are
/// automatically formatted in compact scientific `e`-notation (e.g. `1.4e8`).
#[must_use]
pub fn format_number(value: f64, decimals: Option<usize>) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }

    let abs_val = value.abs();
    let use_scientific = abs_val >= SCI_UPPER_THRESHOLD
        || (decimals.is_none() && abs_val < SCI_LOWER_THRESHOLD);

    if use_scientific {
        return format_scientific(value, decimals);
    }

    let raw = decimals.map_or_else(|| format!("{value}"), |prec| format!("{value:.prec$}"));
    trim_decimal_string(&raw)
}

fn format_scientific(value: f64, decimals: Option<usize>) -> String {
    let clamped_log = value.abs().log10().floor().clamp(-400.0, 400.0);
    #[allow(clippy::cast_possible_truncation)]
    let mut exp = clamped_log as i32;
    let mut mantissa = value / 10_f64.powi(exp);

    // Handle mantissa rollover after rounding (e.g. 9.9999e8 with decimals=Some(2) -> 1e9).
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
    format!("{trimmed_mantissa}e{exp}")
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
    #[test]
    fn format_number_uses_scientific_notation_for_large_values() {
        assert_eq!(format_number(1.4e8, Some(3)), "1.4e8");
        assert_eq!(format_number(1.4567e8, Some(3)), "1.457e8");
        assert_eq!(format_number(9.9999e8, Some(2)), "1e9");
        assert_eq!(format_number(1.4e8, None), "1.4e8");
        assert_eq!(format_number(1.4e-6, None), "1.4e-6");
    }
}
