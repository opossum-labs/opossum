//! Pure-Rust helpers for stepping a selected decimal digit in a quantity input string.

use crate::format::{
    NumberFormat, UnitDisplayMode, auto_scale_unit, format_quantity_value_with_format,
};
use crate::parser::{UnitExpr, parse_quantity};
use crate::quantity::UnitQuantity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DigitKind {
    /// Mantissa digit with `(mantissa_power, effective_power)`.
    Mantissa {
        mantissa_power: i32,
        effective_power: i32,
    },
    /// Scientific exponent digit with `exp_power` (e.g. `0` for ones, `1` for tens).
    Exponent { exp_power: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DigitInfo {
    /// Byte offset of the ASCII digit in the string.
    byte_idx: usize,
    kind: DigitKind,
}

#[derive(Debug, Clone)]
struct NumberLayout {
    digits: Vec<DigitInfo>,
    exponent: i32,
    mantissa_frac_digits: usize,
}

/// Result of stepping a single digit of a quantity string.
#[derive(Debug, Clone, PartialEq)]
pub struct StepResult<Q> {
    pub quantity: Q,
    pub si_value: f64,
    pub unit: UnitExpr,
    pub formatted: String,
    /// New selection range `(start, end)` in UTF-16 code units to highlight the stepped digit.
    pub selection_utf16: (usize, usize),
}

/// Attempts to increment (`direction = 1`) or decrement (`direction = -1`) the digit selected
/// by `(sel_start_utf16, sel_end_utf16)` in `raw`.
///
/// For a collapsed caret (`sel_start == sel_end`), prefers the digit immediately before the
/// cursor and falls back to the digit immediately after the cursor (e.g. at index `0` or after `.`).
/// Supports both mantissa digits and scientific exponent digits (`e`/`E`).
///
/// Returns `None` if `raw` does not parse as a valid `Q`, if no numeric digit is targeted by
/// the current cursor/selection, or if the resulting value is non-finite.
#[allow(clippy::too_many_arguments)]
pub fn step_quantity_digit<Q: UnitQuantity>(
    raw: &str,
    sel_start_utf16: usize,
    sel_end_utf16: usize,
    direction: i32,
    default_unit: &UnitExpr,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
) -> Option<StepResult<Q>> {
    if direction == 0 {
        return None;
    }
    let parsed = parse_quantity::<Q>(raw, default_unit).ok()?;
    let layout = analyze_leading_number(raw)?;
    if layout.digits.is_empty() {
        return None;
    }

    let sel_start = utf16_to_byte_index(raw, sel_start_utf16);
    let sel_end = utf16_to_byte_index(raw, sel_end_utf16);
    let target = select_target_digit(&layout.digits, sel_start, sel_end)?;

    let display_value = (parsed.si_value - parsed.unit.si_offset) / parsed.unit.to_si_factor;
    let exp_scale = 10_f64.powi(layout.exponent);
    let mantissa_value = display_value / exp_scale;

    let new_display_value = match target.kind {
        DigitKind::Mantissa { mantissa_power, .. } => {
            let delta_mantissa = f64::from(direction) * 10_f64.powi(mantissa_power);
            let raw_new_mantissa = mantissa_value + delta_mantissa;
            let frac_digits = layout
                .mantissa_frac_digits
                .max(usize::try_from(-mantissa_power).unwrap_or(0))
                .min(15);
            let rounded_mantissa = round_to_decimals(raw_new_mantissa, frac_digits);
            rounded_mantissa * exp_scale
        }
        DigitKind::Exponent { exp_power } => {
            let step_exp = direction * 10_i32.pow(u32::try_from(exp_power).unwrap_or(0));
            let new_exp = layout.exponent.saturating_add(step_exp);
            let clean_mantissa =
                round_to_decimals(mantissa_value, layout.mantissa_frac_digits.min(15));
            clean_mantissa * 10_f64.powi(new_exp)
        }
    };

    let new_si_raw = f64::mul_add(
        new_display_value,
        parsed.unit.to_si_factor,
        parsed.unit.si_offset,
    );
    if !new_si_raw.is_finite() {
        return None;
    }
    let new_si_value = if new_si_raw == 0.0 { 0.0 } else { new_si_raw };
    let next_unit = match display_mode {
        UnitDisplayMode::KeepUnit => parsed.unit.clone(),
        UnitDisplayMode::DefaultUnit => default_unit.clone(),
        UnitDisplayMode::AutoSiPrefix => auto_scale_unit(&parsed.unit, new_si_value),
    };
    let unit_power_shift = compute_unit_power_shift(&parsed.unit, &next_unit);
    let formatted =
        format_quantity_value_with_format(new_si_value, &next_unit, decimals, number_format);
    let selection_utf16 = find_selection_for_target(&formatted, target.kind, unit_power_shift);
    Some(StepResult {
        quantity: Q::from_si_value(new_si_value),
        si_value: new_si_value,
        unit: next_unit,
        formatted,
        selection_utf16,
    })
}

/// Computes the base-10 exponent shift when converting from `from_unit` to `to_unit`
/// (e.g., `+3` when reformatting `"µm"` into `"nm"`).
fn compute_unit_power_shift(from_unit: &UnitExpr, to_unit: &UnitExpr) -> i32 {
    if from_unit.to_si_factor > 0.0
        && to_unit.to_si_factor > 0.0
        && from_unit.to_si_factor.is_finite()
        && to_unit.to_si_factor.is_finite()
    {
        #[allow(clippy::cast_possible_truncation)]
        let shift = (from_unit.to_si_factor / to_unit.to_si_factor)
            .log10()
            .round() as i32;
        shift
    } else {
        0
    }
}

fn round_to_decimals(value: f64, decimals: usize) -> f64 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let scale = 10_f64.powi(decimals.min(15) as i32);
    (value * scale).round() / scale
}

fn select_target_digit(
    digits: &[DigitInfo],
    sel_start: usize,
    sel_end: usize,
) -> Option<DigitInfo> {
    if sel_start < sel_end {
        // Range selection: pick the least-significant digit inside the selected span.
        digits
            .iter()
            .copied()
            .rfind(|d| d.byte_idx >= sel_start && d.byte_idx < sel_end)
    } else {
        // Collapsed caret: always prefer the digit immediately BEFORE the cursor,
        // falling back to the digit immediately AT/AFTER the cursor (e.g. `|500` or `12.|34`).
        if sel_start > 0
            && let Some(left) = digits.iter().copied().find(|d| d.byte_idx + 1 == sel_start)
        {
            return Some(left);
        }
        digits.iter().copied().find(|d| d.byte_idx == sel_start)
    }
}

fn find_selection_for_target(
    formatted: &str,
    target_kind: DigitKind,
    unit_power_shift: i32,
) -> (usize, usize) {
    let Some(layout) = analyze_leading_number(formatted) else {
        return (0, 0);
    };
    let best = match target_kind {
        DigitKind::Mantissa {
            effective_power, ..
        } => {
            let adjusted_power = effective_power.saturating_add(unit_power_shift);
            layout
                .digits
                .iter()
                .filter_map(|d| match d.kind {
                    DigitKind::Mantissa {
                        effective_power: p, ..
                    } => Some((d, (p - adjusted_power).abs())),
                    DigitKind::Exponent { .. } => None,
                })
                .min_by_key(|&(_, dist)| dist)
                .map(|(d, _)| *d)
        }
        DigitKind::Exponent { exp_power } => layout
            .digits
            .iter()
            .filter_map(|d| match d.kind {
                DigitKind::Exponent { exp_power: p } => Some((d, (p - exp_power).abs())),
                DigitKind::Mantissa { .. } => None,
            })
            .min_by_key(|&(_, dist)| dist)
            .map(|(d, _)| *d)
            .or_else(|| layout.digits.last().copied()),
    };
    if let Some(digit) = best {
        let start = byte_to_utf16_index(formatted, digit.byte_idx);
        return (start, start + 1);
    }
    (0, 0)
}

fn analyze_leading_number(input: &str) -> Option<NumberLayout> {
    let bytes = input.as_bytes();
    let mut idx = 0;

    // Skip leading whitespace.
    while idx < input.len() {
        let ch = input[idx..].chars().next()?;
        if ch.is_whitespace() {
            idx += ch.len_utf8();
        } else {
            break;
        }
    }

    // Optional leading sign.
    if idx < bytes.len() && matches!(bytes[idx], b'+' | b'-') {
        idx += 1;
    }

    let mut int_indices = Vec::new();
    while idx < bytes.len() && bytes[idx].is_ascii_digit() {
        int_indices.push(idx);
        idx += 1;
    }

    let mut frac_indices = Vec::new();
    if idx < bytes.len() && matches!(bytes[idx], b'.' | b',') {
        idx += 1;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            frac_indices.push(idx);
            idx += 1;
        }
    }

    if int_indices.is_empty() && frac_indices.is_empty() {
        return None;
    }

    // Optional scientific exponent (`e` / `E` followed by optional sign and at least one digit).
    let mut exponent = 0_i32;
    let mut exp_indices = Vec::new();
    if idx < bytes.len() && matches!(bytes[idx], b'e' | b'E') {
        let mut exp_idx = idx + 1;
        let mut exp_sign = 1_i32;
        if exp_idx < bytes.len() && matches!(bytes[exp_idx], b'+' | b'-') {
            if bytes[exp_idx] == b'-' {
                exp_sign = -1;
            }
            exp_idx += 1;
        }
        let exp_digits_start = exp_idx;
        while exp_idx < bytes.len() && bytes[exp_idx].is_ascii_digit() {
            exp_indices.push(exp_idx);
            exp_idx += 1;
        }
        if exp_idx > exp_digits_start
            && let Ok(exp_abs) = input[exp_digits_start..exp_idx].parse::<i32>()
        {
            exponent = exp_sign * exp_abs;
        } else {
            exp_indices.clear();
        }
    }

    let mut digits = Vec::with_capacity(int_indices.len() + frac_indices.len() + exp_indices.len());
    let int_len = int_indices.len();
    for (pos, byte_idx) in int_indices.into_iter().enumerate() {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let mantissa_power = (int_len - 1 - pos) as i32;
        digits.push(DigitInfo {
            byte_idx,
            kind: DigitKind::Mantissa {
                mantissa_power,
                effective_power: mantissa_power + exponent,
            },
        });
    }
    for (pos, byte_idx) in frac_indices.iter().copied().enumerate() {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let mantissa_power = -((pos + 1) as i32);
        digits.push(DigitInfo {
            byte_idx,
            kind: DigitKind::Mantissa {
                mantissa_power,
                effective_power: mantissa_power + exponent,
            },
        });
    }
    let exp_len = exp_indices.len();
    for (pos, byte_idx) in exp_indices.into_iter().enumerate() {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let exp_power = (exp_len - 1 - pos) as i32;
        digits.push(DigitInfo {
            byte_idx,
            kind: DigitKind::Exponent { exp_power },
        });
    }

    Some(NumberLayout {
        digits,
        exponent,
        mantissa_frac_digits: frac_indices.len(),
    })
}

fn utf16_to_byte_index(s: &str, utf16_pos: usize) -> usize {
    let mut utf16_count = 0;
    for (byte_idx, ch) in s.char_indices() {
        if utf16_count >= utf16_pos {
            return byte_idx;
        }
        utf16_count += ch.len_utf16();
    }
    s.len()
}

fn byte_to_utf16_index(s: &str, byte_pos: usize) -> usize {
    s[..byte_pos.min(s.len())]
        .chars()
        .map(char::len_utf16)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use uom::si::f64::{HeatFluxDensity, Length, Pressure};

    fn mm_unit() -> UnitExpr {
        UnitExpr::parse("mm").expect("valid unit")
    }

    #[test]
    fn steps_selected_and_caret_before_digit() {
        let mm = mm_unit();
        // Selected '5' in "500 mm" -> "600 mm", keeping '6' selected.
        let res = step_quantity_digit::<Length>(
            "500 mm",
            0,
            1,
            1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "600 mm");
        assert_eq!(res.selection_utf16, (0, 1));
        assert!((res.si_value - 0.6).abs() < 1e-12);

        // Caret after '5' ("5|00 mm", index 1) -> steps digit BEFORE cursor ('5') -> "600 mm".
        let res = step_quantity_digit::<Length>(
            "500 mm",
            1,
            1,
            1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "600 mm");
        assert_eq!(res.selection_utf16, (0, 1));

        // Caret after tens '0' ("50|0 mm", index 2) -> steps tens digit -> "510 mm".
        let res = step_quantity_digit::<Length>(
            "500 mm",
            2,
            2,
            1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "510 mm");
        assert_eq!(res.selection_utf16, (1, 2));

        // Caret at start ("|500 mm", index 0) -> no digit before, falls back to '5' -> "600 mm".
        let res = step_quantity_digit::<Length>(
            "500 mm",
            0,
            0,
            1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "600 mm");
        assert_eq!(res.selection_utf16, (0, 1));

        // Caret at end of number "500| mm" -> steps ones digit down to "499 mm", selects '9' at 2..3.
        let res = step_quantity_digit::<Length>(
            "500 mm",
            3,
            3,
            -1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "499 mm");
        assert_eq!(res.selection_utf16, (2, 3));
    }

    #[test]
    fn handles_carry_borrow_and_sign_crossings() {
        let mm = mm_unit();
        // 99 mm with '9' (tens) selected + 10 -> 109 mm, selects '0' at 1..2.
        let res = step_quantity_digit::<Length>(
            "99 mm",
            0,
            1,
            1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "109 mm");
        assert_eq!(res.selection_utf16, (1, 2));

        // 0 mm -> -1 mm, selects '1' at 1..2.
        let res = step_quantity_digit::<Length>(
            "0 mm",
            0,
            1,
            -1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "-1 mm");
        assert_eq!(res.selection_utf16, (1, 2));

        // -1 mm -> 0 mm, selects '0' at 0..1.
        let res = step_quantity_digit::<Length>(
            "-1 mm",
            1,
            2,
            1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "0 mm");
        assert_eq!(res.selection_utf16, (0, 1));
    }

    #[test]
    fn avoids_floating_point_noise_without_decimals_limit() {
        let mm = mm_unit();
        let res = step_quantity_digit::<Length>(
            "50.8 mm",
            3,
            4,
            -1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            None,
        )
        .expect("valid step");
        assert_eq!(res.formatted, "50.7 mm");
        assert_eq!(res.selection_utf16, (3, 4));
    }

    #[test]
    fn steps_comma_decimal_and_scientific_mantissa_and_exponent() {
        let mm = mm_unit();
        let res = step_quantity_digit::<Length>(
            "1,25 m",
            2,
            3,
            1,
            &mm,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(res.formatted, "1.35 m");
        assert_eq!(res.selection_utf16, (2, 3));

        let mbar = UnitExpr::parse("mbar").expect("valid unit");
        // Mantissa digit '3' in "1.3e-3 mbar"
        let sci = step_quantity_digit::<Pressure>(
            "1.3e-3 mbar",
            2,
            3,
            1,
            &mbar,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Scientific,
            Some(3),
        )
        .expect("valid step");
        assert_eq!(sci.formatted, "1.4e-3 mbar");
        assert_eq!(sci.selection_utf16, (2, 3));

        // Exponent digit '3' in "1.3e-3 mbar" (caret at 6: "1.3e-3| mbar") -> "1.3e-2 mbar"
        let exp_up = step_quantity_digit::<Pressure>(
            "1.3e-3 mbar",
            6,
            6,
            1,
            &mbar,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Scientific,
            Some(3),
        )
        .expect("valid exponent step");
        assert_eq!(exp_up.formatted, "1.3e-2 mbar");
        assert_eq!(exp_up.selection_utf16, (5, 6));

        // Exponent digit '3' down -> "1.3e-4 mbar"
        let exp_down = step_quantity_digit::<Pressure>(
            "1.3e-3 mbar",
            5,
            6,
            -1,
            &mbar,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Scientific,
            Some(3),
        )
        .expect("valid exponent step");
        assert_eq!(exp_down.formatted, "1.3e-4 mbar");
        assert_eq!(exp_down.selection_utf16, (5, 6));

        // Multi-digit exponent: "1.4e12 W/cm²", tens digit '1' (index 4..5) +1 -> "1.4e22 W/cm²"
        let wcm2 = UnitExpr::parse("W/cm²").expect("valid unit");
        let exp_tens = step_quantity_digit::<HeatFluxDensity>(
            "1.4e12 W/cm²",
            4,
            5,
            1,
            &wcm2,
            UnitDisplayMode::KeepUnit,
            NumberFormat::Auto,
            Some(3),
        )
        .expect("valid multi-digit exponent step");
        assert_eq!(exp_tens.formatted, "1.4e22 W/cm²");
        assert_eq!(exp_tens.selection_utf16, (4, 5));
    }

    #[test]
    fn ignores_invalid_input_or_cursor_in_unit() {
        let mm = mm_unit();
        // Cursor in unit "mm"
        assert!(
            step_quantity_digit::<Length>(
                "500 mm",
                5,
                5,
                1,
                &mm,
                UnitDisplayMode::KeepUnit,
                NumberFormat::Auto,
                Some(3),
            )
            .is_none()
        );
        // Invalid unit / dimension mismatch
        assert!(
            step_quantity_digit::<Length>(
                "500 mW",
                0,
                1,
                1,
                &mm,
                UnitDisplayMode::KeepUnit,
                NumberFormat::Auto,
                Some(3),
            )
            .is_none()
        );
    }
    #[test]
    fn preserves_selected_digit_across_unit_scale_shift() {
        let nm = UnitExpr::parse("nm").expect("valid nm unit");
        // User entered "1.064 µm" in DefaultUnit ("nm") mode and selected '6' (index 3..4, 10 nm place).
        // Stepping up produces "1074 nm", and the selection must follow '7' (index 2..3).
        let res = step_quantity_digit::<Length>(
            "1.064 µm",
            3,
            4,
            1,
            &nm,
            UnitDisplayMode::DefaultUnit,
            NumberFormat::Auto,
            Some(2),
        )
        .expect("valid step across unit conversion");
        assert_eq!(res.formatted, "1074 nm");
        assert_eq!(res.selection_utf16, (2, 3));
    }
}
