//! Runtime parser for numeric quantities and compound physical unit expressions.

use crate::dimension::SiDimension;
use crate::quantity::UnitQuantity;
use std::error::Error;
use std::f64::consts::PI;
use std::fmt;

/// Error returned when parsing a quantity string or unit expression fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// The input string is empty or contains only whitespace.
    EmptyInput,
    /// No valid floating-point number was found at the start of the input.
    InvalidNumber,
    /// The parsed number is `NaN` or infinite.
    NonFiniteNumber,
    /// The unit expression has invalid syntax (e.g., unmatched parentheses or trailing operator).
    InvalidUnitSyntax(String),
    /// An unknown unit symbol was encountered.
    UnknownUnit(String),
    /// The parsed unit dimension does not match the target quantity dimension.
    DimensionMismatch {
        /// Expected SI dimension of the target `uom` type.
        expected: SiDimension,
        /// Actual SI dimension of the parsed unit expression.
        actual: SiDimension,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "input is empty"),
            Self::InvalidNumber => write!(f, "invalid numeric value"),
            Self::NonFiniteNumber => write!(f, "numeric value must be finite"),
            Self::InvalidUnitSyntax(msg) => write!(f, "invalid unit syntax: {msg}"),
            Self::UnknownUnit(unit) => write!(f, "unknown unit: '{unit}'"),
            Self::DimensionMismatch { expected, actual } => {
                write!(
                    f,
                    "dimension mismatch: expected [{expected}], got [{actual}]"
                )
            }
        }
    }
}

impl Error for ParseError {}

/// Metadata for a simple single-factor unit eligible for automatic SI prefix scaling.
#[derive(Debug, Clone, PartialEq)]
pub struct SimpleUnitInfo {
    /// Base unit symbol without SI prefix (e.g., `"m"`, `"J"`, `"W"`).
    pub base_symbol: &'static str,
    /// Factor converting 1 unprefixed base unit into SI base units (e.g., `1.0` for `"m"`, `1e-3` for `"g"`).
    pub base_to_si: f64,
    /// SI dimension of the unit.
    pub dimension: SiDimension,
}

/// Parsed representation of a physical unit expression (e.g., `"mm"`, `"J/cm²"`, `"mJ/mm^2"`).
#[derive(Debug, Clone, PartialEq)]
pub struct UnitExpr {
    /// Human-readable unit text preserved for display.
    pub text: String,
    /// Multiplicative factor converting 1 unit of this expression into SI base units.
    pub to_si_factor: f64,
    /// Resulting SI dimension vector.
    pub dimension: SiDimension,
    /// Present when this expression is a single prefixable unit with exponent `+1`.
    pub simple_unit: Option<SimpleUnitInfo>,
}

impl UnitExpr {
    /// Parses a standalone unit expression string (such as `"mm"` or `"J/cm²"`).
    ///
    /// # Errors
    /// Returns a [`ParseError`] if the unit syntax is malformed or contains unknown symbols.
    pub fn parse(input: &str) -> Result<Self, ParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(ParseError::EmptyInput);
        }
        let tokens = tokenize_unit(trimmed)?;
        let mut cursor = TokenCursor::new(&tokens);
        let eval = cursor.parse_expr()?;
        if !cursor.is_at_end() {
            return Err(ParseError::InvalidUnitSyntax(
                "unexpected trailing tokens".to_string(),
            ));
        }
        Ok(Self {
            text: trimmed.to_string(),
            to_si_factor: eval.to_si_factor,
            dimension: eval.dimension,
            simple_unit: eval.simple_unit,
        })
    }
}

/// Result of parsing a complete quantity string (value + unit).
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedQuantity<Q> {
    /// Typed `uom` quantity constructed from the parsed value.
    pub quantity: Q,
    /// Raw value in SI base units.
    pub si_value: f64,
    /// Unit expression associated with the parsed input (either explicit or `default_unit`).
    pub unit: UnitExpr,
}

/// Parses a user input string into a typed `uom` quantity `Q`.
///
/// * Accepts both `.` and `,` as decimal separators.
/// * Falls back to `default_unit` when the user enters a bare number (e.g. `"500"`).
/// * Validates that the resulting unit dimension matches `Q::DIMENSION`.
///
/// # Errors
/// Returns a [`ParseError`] if the number or unit cannot be parsed or if dimensions mismatch.
pub fn parse_quantity<Q: UnitQuantity>(
    input: &str,
    default_unit: &UnitExpr,
) -> Result<ParsedQuantity<Q>, ParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ParseError::EmptyInput);
    }

    let (raw_value, unit_part) = parse_leading_number(trimmed)?;

    let unit_expr = if unit_part.is_empty() {
        default_unit.clone()
    } else {
        UnitExpr::parse(unit_part)?
    };

    if unit_expr.dimension != Q::DIMENSION {
        return Err(ParseError::DimensionMismatch {
            expected: Q::DIMENSION,
            actual: unit_expr.dimension,
        });
    }

    let si_value = raw_value * unit_expr.to_si_factor;
    if !si_value.is_finite() {
        return Err(ParseError::NonFiniteNumber);
    }

    Ok(ParsedQuantity {
        quantity: Q::from_si_value(si_value),
        si_value,
        unit: unit_expr,
    })
}

/// Parses a leading numeric value (supporting `.` and `,` decimal separators, scientific `e`/`E`
/// notation, and power-of-10 expressions such as `1.4*10^8`, `1.4 × 10⁻⁸`, or `10^8`) and returns
/// `(value, remaining_unit_str)`.
fn parse_leading_number(input: &str) -> Result<(f64, &str), ParseError> {
    let bytes = input.as_bytes();
    let mut idx = 0;

    if idx < bytes.len() && (bytes[idx] == b'+' || bytes[idx] == b'-') {
        idx += 1;
    }

    let int_digits_start = idx;
    let mut has_digits = false;
    while idx < bytes.len() && bytes[idx].is_ascii_digit() {
        has_digits = true;
        idx += 1;
    }
    let int_digits = &input[int_digits_start..idx];

    let mut has_decimal_sep = false;
    if idx < bytes.len() && (bytes[idx] == b'.' || bytes[idx] == b',') {
        has_decimal_sep = true;
        idx += 1;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            has_digits = true;
            idx += 1;
        }
    }

    if !has_digits {
        return Err(ParseError::InvalidNumber);
    }

    // Parse optional scientific exponent only if followed by optional sign and at least one digit.
    // This keeps expressions like "1 eV" or "1eV" unambiguous.
    let mut has_e_notation = false;
    if idx < bytes.len() && (bytes[idx] == b'e' || bytes[idx] == b'E') {
        let mut exp_idx = idx + 1;
        if exp_idx < bytes.len() && (bytes[exp_idx] == b'+' || bytes[exp_idx] == b'-') {
            exp_idx += 1;
        }
        let exp_digits_start = exp_idx;
        while exp_idx < bytes.len() && bytes[exp_idx].is_ascii_digit() {
            exp_idx += 1;
        }
        if exp_idx > exp_digits_start {
            idx = exp_idx;
            has_e_notation = true;
        }
    }

    let num_part = &input[..idx];
    let normalized_num = num_part.replace(',', ".");
    let mantissa: f64 = normalized_num
        .parse()
        .map_err(|_| ParseError::InvalidNumber)?;
    if !mantissa.is_finite() {
        return Err(ParseError::NonFiniteNumber);
    }

    // Case 1: Standalone power of 10 without explicit mantissa (e.g., "10^8 W/cm²" or "-10⁻³ m").
    if !has_decimal_sep
        && !has_e_notation
        && int_digits == "10"
        && let Some((exp, after_exp)) = parse_exponent_at(&input[idx..])
    {
        let value = mantissa.signum() * 10_f64.powi(exp);
        if !value.is_finite() {
            return Err(ParseError::NonFiniteNumber);
        }
        return Ok((value, after_exp.trim()));
    }

    // Case 2: Explicit power-of-10 factor (e.g., "1.4*10^8 W/cm²", "1.4 × 10^-8 m", "1,4·10⁸").
    if let Some((exp, after_exp)) = parse_times_ten_power(&input[idx..]) {
        let value = mantissa * 10_f64.powi(exp);
        if !value.is_finite() {
            return Err(ParseError::NonFiniteNumber);
        }
        return Ok((value, after_exp.trim()));
    }

    Ok((mantissa, input[idx..].trim()))
}

/// Attempts to parse `<optional_space> <mul_op> <optional_space> 10 <exponent>` at the start of `rest`.
fn parse_times_ten_power(rest: &str) -> Option<(i32, &str)> {
    let after_ws1 = rest.trim_start_matches([' ', '\t']);
    let mut chars = after_ws1.chars();
    let mul_char = chars.next()?;
    if !matches!(mul_char, '*' | '×' | '·' | '⋅' | 'x' | 'X') {
        return None;
    }

    let after_ws2 = chars.as_str().trim_start_matches([' ', '\t']);
    let after_ten = after_ws2.strip_prefix("10")?;
    parse_exponent_at(after_ten)
}

/// Parses an integer exponent starting with `^` (ASCII digits) or Unicode superscripts at the start
/// of `s`, returning `(exponent, remaining_slice)`.
fn parse_exponent_at(s: &str) -> Option<(i32, &str)> {
    if let Some(after_caret) = s.strip_prefix('^') {
        let mut chars = after_caret.char_indices().peekable();
        let mut sign: i32 = 1;
        if let Some(&(_, ch)) = chars.peek() {
            if ch == '-' {
                sign = -1;
                chars.next();
            } else if ch == '+' {
                chars.next();
            }
        }

        let start = chars.peek().map_or(after_caret.len(), |&(i, _)| i);
        let mut end = start;
        while let Some(&(i, ch)) = chars.peek() {
            if ch.is_ascii_digit() {
                end = i + ch.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        if start == end {
            return None;
        }

        // Clamp absurdly large exponents to +/-10_000 so `10_f64.powi(exp)` overflows cleanly to
        // `f64::INFINITY` and triggers `ParseError::NonFiniteNumber`.
        let magnitude: i32 = after_caret[start..end].parse().unwrap_or(10_000);
        return Some((sign * magnitude, &after_caret[end..]));
    }

    let mut chars = s.char_indices().peekable();
    let &(_, first) = chars.peek()?;
    if !is_unicode_superscript(first) {
        return None;
    }

    let mut sign: i32 = 1;
    if first == '⁻' {
        sign = -1;
        chars.next();
    } else if first == '⁺' {
        chars.next();
    }

    let mut value: i32 = 0;
    let mut has_digit = false;
    let mut end = 0;
    while let Some(&(i, ch)) = chars.peek() {
        let digit = match ch {
            '⁰' => 0,
            '¹' => 1,
            '²' => 2,
            '³' => 3,
            '⁴' => 4,
            '⁵' => 5,
            '⁶' => 6,
            '⁷' => 7,
            '⁸' => 8,
            '⁹' => 9,
            _ => break,
        };
        has_digit = true;
        value = value.saturating_mul(10).saturating_add(digit);
        end = i + ch.len_utf8();
        chars.next();
    }

    if !has_digit {
        return None;
    }
    Some((sign * value, &s[end..]))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UnitToken {
    Ident(String),
    One,
    Mul,
    Div,
    Caret,
    LParen,
    RParen,
    Int(i8),
}

fn tokenize_unit(input: &str) -> Result<Vec<UnitToken>, ParseError> {
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();

    while let Some(&(idx, ch)) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }

        match ch {
            '*' | '·' | '⋅' => {
                chars.next();
                tokens.push(UnitToken::Mul);
            }
            '/' => {
                chars.next();
                tokens.push(UnitToken::Div);
            }
            '^' => {
                chars.next();
                tokens.push(UnitToken::Caret);
            }
            '(' => {
                chars.next();
                tokens.push(UnitToken::LParen);
            }
            ')' => {
                chars.next();
                tokens.push(UnitToken::RParen);
            }
            '+' | '-' | '0'..='9' => {
                let sign: i8 = if ch == '-' {
                    chars.next();
                    -1
                } else if ch == '+' {
                    chars.next();
                    1
                } else {
                    1
                };

                let start = chars.peek().map_or(input.len(), |&(i, _)| i);
                let mut end = start;
                while let Some(&(i, c)) = chars.peek() {
                    if c.is_ascii_digit() {
                        end = i + c.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                if start == end {
                    return Err(ParseError::InvalidUnitSyntax(
                        "expected digits in exponent".to_string(),
                    ));
                }
                let raw_digits = &input[start..end];
                if sign == 1
                    && raw_digits == "1"
                    && !matches!(tokens.last(), Some(UnitToken::Caret))
                {
                    tokens.push(UnitToken::One);
                } else {
                    let magnitude: i8 = raw_digits.parse().map_err(|_| {
                        ParseError::InvalidUnitSyntax(format!(
                            "exponent out of range: {raw_digits}"
                        ))
                    })?;
                    let value = sign.checked_mul(magnitude).ok_or_else(|| {
                        ParseError::InvalidUnitSyntax("exponent overflow".to_string())
                    })?;
                    tokens.push(UnitToken::Int(value));
                }
            }
            c if is_unicode_superscript(c) => {
                let exp = parse_unicode_superscript(&mut chars)?;
                tokens.push(UnitToken::Caret);
                tokens.push(UnitToken::Int(exp));
            }
            c if is_unit_ident_char(c) => {
                let start = idx;
                let mut end = idx;
                while let Some(&(i, c)) = chars.peek() {
                    if is_unit_ident_char(c) {
                        end = i + c.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                tokens.push(UnitToken::Ident(input[start..end].to_string()));
            }
            other => {
                return Err(ParseError::InvalidUnitSyntax(format!(
                    "unexpected character '{other}'"
                )));
            }
        }
    }

    Ok(tokens)
}

fn is_unit_ident_char(c: char) -> bool {
    c.is_alphabetic() || matches!(c, 'µ' | 'μ' | '°' | 'Ω' | 'Ω' | '%' | '‰' | '"' | '″')
}

const fn is_unicode_superscript(c: char) -> bool {
    matches!(
        c,
        '⁺' | '⁻' | '⁰' | '¹' | '²' | '³' | '⁴' | '⁵' | '⁶' | '⁷' | '⁸' | '⁹'
    )
}

fn parse_unicode_superscript<I>(chars: &mut std::iter::Peekable<I>) -> Result<i8, ParseError>
where
    I: Iterator<Item = (usize, char)>,
{
    let mut sign: i8 = 1;
    if let Some(&(_, c)) = chars.peek() {
        if c == '⁻' {
            sign = -1;
            chars.next();
        } else if c == '⁺' {
            chars.next();
        }
    }

    let mut value: i8 = 0;
    let mut has_digit = false;
    while let Some(&(_, c)) = chars.peek() {
        let digit = match c {
            '⁰' => 0,
            '¹' => 1,
            '²' => 2,
            '³' => 3,
            '⁴' => 4,
            '⁵' => 5,
            '⁶' => 6,
            '⁷' => 7,
            '⁸' => 8,
            '⁹' => 9,
            _ => break,
        };
        has_digit = true;
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(digit))
            .ok_or_else(|| ParseError::InvalidUnitSyntax("superscript overflow".to_string()))?;
        chars.next();
    }

    if !has_digit {
        return Err(ParseError::InvalidUnitSyntax(
            "expected superscript digits".to_string(),
        ));
    }

    sign.checked_mul(value)
        .ok_or_else(|| ParseError::InvalidUnitSyntax("superscript overflow".to_string()))
}

#[derive(Debug, Clone)]
struct EvalNode {
    to_si_factor: f64,
    dimension: SiDimension,
    simple_unit: Option<SimpleUnitInfo>,
}

struct TokenCursor<'a> {
    tokens: &'a [UnitToken],
    pos: usize,
}

impl<'a> TokenCursor<'a> {
    const fn new(tokens: &'a [UnitToken]) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<&'a UnitToken> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a UnitToken> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    const fn is_at_end(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    /// Parses product/quotient expressions: `power ( ('*' | '/' | implicit_mul) power )*`.
    fn parse_expr(&mut self) -> Result<EvalNode, ParseError> {
        let mut lhs = self.parse_power()?;

        while let Some(tok) = self.peek() {
            match tok {
                UnitToken::Mul => {
                    self.next();
                    let rhs = self.parse_power()?;
                    lhs = EvalNode {
                        to_si_factor: lhs.to_si_factor * rhs.to_si_factor,
                        dimension: lhs.dimension * rhs.dimension,
                        simple_unit: None,
                    };
                }
                UnitToken::Div => {
                    self.next();
                    let rhs = self.parse_power()?;
                    lhs = EvalNode {
                        to_si_factor: lhs.to_si_factor / rhs.to_si_factor,
                        dimension: lhs.dimension / rhs.dimension,
                        simple_unit: None,
                    };
                }
                UnitToken::Ident(_) | UnitToken::LParen => {
                    // Implicit multiplication (e.g., "mJ cm^-2" or "kg m").
                    let rhs = self.parse_power()?;
                    lhs = EvalNode {
                        to_si_factor: lhs.to_si_factor * rhs.to_si_factor,
                        dimension: lhs.dimension * rhs.dimension,
                        simple_unit: None,
                    };
                }
                UnitToken::RParen => break,
                _ => {
                    return Err(ParseError::InvalidUnitSyntax(
                        "unexpected token in unit expression".to_string(),
                    ));
                }
            }
        }

        Ok(lhs)
    }

    /// Parses `atom ( '^' int )?`.
    fn parse_power(&mut self) -> Result<EvalNode, ParseError> {
        let base = self.parse_atom()?;
        if matches!(self.peek(), Some(UnitToken::Caret)) {
            self.next();
            let exp = match self.next() {
                Some(UnitToken::Int(v)) => *v,
                _ => {
                    return Err(ParseError::InvalidUnitSyntax(
                        "expected integer exponent after '^'".to_string(),
                    ));
                }
            };
            let simple_unit = if exp == 1 { base.simple_unit } else { None };
            Ok(EvalNode {
                to_si_factor: base.to_si_factor.powi(i32::from(exp)),
                dimension: base.dimension.powi(exp),
                simple_unit,
            })
        } else {
            Ok(base)
        }
    }

    /// Parses `'1' | '(' expr ')' | ident`.
    fn parse_atom(&mut self) -> Result<EvalNode, ParseError> {
        match self.next() {
            Some(UnitToken::One) => Ok(EvalNode {
                to_si_factor: 1.0,
                dimension: SiDimension::DIMENSIONLESS,
                simple_unit: None,
            }),
            Some(UnitToken::LParen) => {
                let inner = self.parse_expr()?;
                match self.next() {
                    Some(UnitToken::RParen) => Ok(EvalNode {
                        to_si_factor: inner.to_si_factor,
                        dimension: inner.dimension,
                        simple_unit: None,
                    }),
                    _ => Err(ParseError::InvalidUnitSyntax(
                        "missing closing ')'".to_string(),
                    )),
                }
            }
            Some(UnitToken::Ident(ident)) => resolve_prefixed_unit(ident),
            _ => Err(ParseError::InvalidUnitSyntax(
                "expected unit identifier or '('".to_string(),
            )),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct UnitDef {
    symbol: &'static str,
    canonical_symbol: &'static str,
    to_si: f64,
    dimension: SiDimension,
    allow_si_prefix: bool,
}

const UNIT_DEFS: &[UnitDef] = &[
    // Length
    UnitDef {
        symbol: "m",
        canonical_symbol: "m",
        to_si: 1.0,
        dimension: SiDimension::LENGTH,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "in",
        canonical_symbol: "in",
        to_si: 0.0254,
        dimension: SiDimension::LENGTH,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "inch",
        canonical_symbol: "in",
        to_si: 0.0254,
        dimension: SiDimension::LENGTH,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "\"",
        canonical_symbol: "\"",
        to_si: 0.0254,
        dimension: SiDimension::LENGTH,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "″",
        canonical_symbol: "\"",
        to_si: 0.0254,
        dimension: SiDimension::LENGTH,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "ft",
        canonical_symbol: "ft",
        to_si: 0.3048,
        dimension: SiDimension::LENGTH,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "Å",
        canonical_symbol: "Å",
        to_si: 1e-10,
        dimension: SiDimension::LENGTH,
        allow_si_prefix: false,
    },
    // Mass (base SI unit is kg; defining "g" with 1e-3 makes "kg" evaluate to 1.0 kg)
    UnitDef {
        symbol: "g",
        canonical_symbol: "g",
        to_si: 1e-3,
        dimension: SiDimension::MASS,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "t",
        canonical_symbol: "t",
        to_si: 1e3,
        dimension: SiDimension::MASS,
        allow_si_prefix: false,
    },
    // Time
    UnitDef {
        symbol: "s",
        canonical_symbol: "s",
        to_si: 1.0,
        dimension: SiDimension::TIME,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "sec",
        canonical_symbol: "s",
        to_si: 1.0,
        dimension: SiDimension::TIME,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "min",
        canonical_symbol: "min",
        to_si: 60.0,
        dimension: SiDimension::TIME,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "h",
        canonical_symbol: "h",
        to_si: 3600.0,
        dimension: SiDimension::TIME,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "hr",
        canonical_symbol: "h",
        to_si: 3600.0,
        dimension: SiDimension::TIME,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "d",
        canonical_symbol: "d",
        to_si: 86_400.0,
        dimension: SiDimension::TIME,
        allow_si_prefix: false,
    },
    // Electric current, temperature, substance, luminosity
    UnitDef {
        symbol: "A",
        canonical_symbol: "A",
        to_si: 1.0,
        dimension: SiDimension::ELECTRIC_CURRENT,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "K",
        canonical_symbol: "K",
        to_si: 1.0,
        dimension: SiDimension::TEMPERATURE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "mol",
        canonical_symbol: "mol",
        to_si: 1.0,
        dimension: SiDimension::AMOUNT_OF_SUBSTANCE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "cd",
        canonical_symbol: "cd",
        to_si: 1.0,
        dimension: SiDimension::LUMINOUS_INTENSITY,
        allow_si_prefix: true,
    },
    // Angles
    UnitDef {
        symbol: "rad",
        canonical_symbol: "rad",
        to_si: 1.0,
        dimension: SiDimension::ANGLE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "deg",
        canonical_symbol: "deg",
        to_si: PI / 180.0,
        dimension: SiDimension::ANGLE,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "°",
        canonical_symbol: "°",
        to_si: PI / 180.0,
        dimension: SiDimension::ANGLE,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "arcmin",
        canonical_symbol: "arcmin",
        to_si: PI / 10_800.0,
        dimension: SiDimension::ANGLE,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "arcsec",
        canonical_symbol: "arcsec",
        to_si: PI / 648_000.0,
        dimension: SiDimension::ANGLE,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "sr",
        canonical_symbol: "sr",
        to_si: 1.0,
        dimension: SiDimension::SOLID_ANGLE,
        allow_si_prefix: true,
    },
    // Derived SI units
    UnitDef {
        symbol: "Hz",
        canonical_symbol: "Hz",
        to_si: 1.0,
        dimension: SiDimension::FREQUENCY,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "N",
        canonical_symbol: "N",
        to_si: 1.0,
        dimension: SiDimension::FORCE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "Pa",
        canonical_symbol: "Pa",
        to_si: 1.0,
        dimension: SiDimension::PRESSURE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "bar",
        canonical_symbol: "bar",
        to_si: 1e5,
        dimension: SiDimension::PRESSURE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "Bar",
        canonical_symbol: "bar",
        to_si: 1e5,
        dimension: SiDimension::PRESSURE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "J",
        canonical_symbol: "J",
        to_si: 1.0,
        dimension: SiDimension::ENERGY,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "eV",
        canonical_symbol: "eV",
        to_si: 1.602_176_634e-19,
        dimension: SiDimension::ENERGY,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "W",
        canonical_symbol: "W",
        to_si: 1.0,
        dimension: SiDimension::POWER,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "C",
        canonical_symbol: "C",
        to_si: 1.0,
        dimension: SiDimension::ELECTRIC_CHARGE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "V",
        canonical_symbol: "V",
        to_si: 1.0,
        dimension: SiDimension::ELECTRIC_POTENTIAL,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "Ohm",
        canonical_symbol: "Ω",
        to_si: 1.0,
        dimension: SiDimension::ELECTRICAL_RESISTANCE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "Ω",
        canonical_symbol: "Ω",
        to_si: 1.0,
        dimension: SiDimension::ELECTRICAL_RESISTANCE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "F",
        canonical_symbol: "F",
        to_si: 1.0,
        dimension: SiDimension::CAPACITANCE,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "Wb",
        canonical_symbol: "Wb",
        to_si: 1.0,
        dimension: SiDimension::MAGNETIC_FLUX,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "T",
        canonical_symbol: "T",
        to_si: 1.0,
        dimension: SiDimension::MAGNETIC_FLUX_DENSITY,
        allow_si_prefix: true,
    },
    UnitDef {
        symbol: "H",
        canonical_symbol: "H",
        to_si: 1.0,
        dimension: SiDimension::INDUCTANCE,
        allow_si_prefix: true,
    },
    // Dimensionless ratios and counting units
    UnitDef {
        symbol: "%",
        canonical_symbol: "%",
        to_si: 1e-2,
        dimension: SiDimension::DIMENSIONLESS,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "percent",
        canonical_symbol: "%",
        to_si: 1e-2,
        dimension: SiDimension::DIMENSIONLESS,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "pct",
        canonical_symbol: "%",
        to_si: 1e-2,
        dimension: SiDimension::DIMENSIONLESS,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "‰",
        canonical_symbol: "‰",
        to_si: 1e-3,
        dimension: SiDimension::DIMENSIONLESS,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "ppm",
        canonical_symbol: "ppm",
        to_si: 1e-6,
        dimension: SiDimension::DIMENSIONLESS,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "ppb",
        canonical_symbol: "ppb",
        to_si: 1e-9,
        dimension: SiDimension::DIMENSIONLESS,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "line",
        canonical_symbol: "line",
        to_si: 1.0,
        dimension: SiDimension::DIMENSIONLESS,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "lines",
        canonical_symbol: "lines",
        to_si: 1.0,
        dimension: SiDimension::DIMENSIONLESS,
        allow_si_prefix: false,
    },
];

const SI_PREFIXES: &[(&str, f64)] = &[
    ("Q", 1e30),
    ("R", 1e27),
    ("Y", 1e24),
    ("Z", 1e21),
    ("E", 1e18),
    ("P", 1e15),
    ("T", 1e12),
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("h", 1e2),
    ("da", 1e1),
    ("d", 1e-1),
    ("c", 1e-2),
    ("m", 1e-3),
    ("µ", 1e-6),
    ("μ", 1e-6),
    ("u", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
    ("f", 1e-15),
    ("a", 1e-18),
    ("z", 1e-21),
    ("y", 1e-24),
    ("r", 1e-27),
    ("q", 1e-30),
];

fn lookup_exact_unit(symbol: &str) -> Option<&'static UnitDef> {
    UNIT_DEFS.iter().find(|def| def.symbol == symbol)
}

fn resolve_prefixed_unit(ident: &str) -> Result<EvalNode, ParseError> {
    // 1. Prefer exact match against unprefixed units (e.g., "m", "min", "mol", "cd", "Pa").
    if let Some(def) = lookup_exact_unit(ident) {
        let simple_unit = def.allow_si_prefix.then_some(SimpleUnitInfo {
            base_symbol: def.canonical_symbol,
            base_to_si: def.to_si,
            dimension: def.dimension,
        });
        return Ok(EvalNode {
            to_si_factor: def.to_si,
            dimension: def.dimension,
            simple_unit,
        });
    }

    // 2. Try stripping an SI prefix from the front and matching the remaining unit symbol.
    for &(prefix, factor) in SI_PREFIXES {
        if let Some(rest) = ident.strip_prefix(prefix)
            && !rest.is_empty()
            && let Some(def) = lookup_exact_unit(rest)
            && def.allow_si_prefix
        {
            return Ok(EvalNode {
                to_si_factor: factor * def.to_si,
                dimension: def.dimension,
                simple_unit: Some(SimpleUnitInfo {
                    base_symbol: def.canonical_symbol,
                    base_to_si: def.to_si,
                    dimension: def.dimension,
                }),
            });
        }
    }

    Err(ParseError::UnknownUnit(ident.to_string()))
}

#[cfg(test)]
mod tests {
    use uom::si::f64::LinearNumberDensity;

    use super::*;
    use crate::quantity::{Angle, Energy, Length, Power, RadiantExposure, Ratio};

    fn assert_approx(actual: f64, expected: f64, rel_tol: f64) {
        let diff = (actual - expected).abs();
        let scale = expected.abs().max(1e-30);
        assert!(
            diff <= rel_tol * scale,
            "expected {expected}, got {actual} (diff = {diff})"
        );
    }

    #[test]
    fn parse_bare_number_uses_default_unit() {
        let default_mm = UnitExpr::parse("mm").expect("valid unit");
        let parsed = parse_quantity::<Length>("500", &default_mm).expect("parse 500");
        assert_approx(parsed.si_value, 0.5, 1e-12);
        assert_eq!(parsed.unit.text, "mm");
    }

    #[test]
    fn parse_comma_and_scientific_notation() {
        let default_mm = UnitExpr::parse("mm").expect("valid unit");
        let parsed =
            parse_quantity::<Length>("1,5e-3 m", &default_mm).expect("parse comma scientific");
        assert_approx(parsed.si_value, 1.5e-3, 1e-12);
        assert_eq!(parsed.unit.text, "m");
    }

    #[test]
    fn parse_ev_not_confused_with_exponent() {
        let default_j = UnitExpr::parse("J").expect("valid unit");
        let parsed = parse_quantity::<Energy>("1 eV", &default_j).expect("parse eV");
        assert_approx(parsed.si_value, 1.602_176_634e-19, 1e-12);
    }

    #[test]
    fn parse_compound_fluence_units_with_powers() {
        let default_fluence = UnitExpr::parse("J/cm²").expect("valid unit");

        // 2.5 J/cm^2 = 2.5e4 J/m^2
        let p1 =
            parse_quantity::<RadiantExposure>("2.5 J/cm²", &default_fluence).expect("parse J/cm²");
        assert_approx(p1.si_value, 2.5e4, 1e-12);

        // 10 mJ/mm^2 = 10 * 1e-3 J / (1e-3 m)^2 = 1e4 J/m^2
        let p2 = parse_quantity::<RadiantExposure>("10 mJ/mm^2", &default_fluence)
            .expect("parse mJ/mm^2");
        assert_approx(p2.si_value, 1.0e4, 1e-12);

        // Negative exponent syntax: 5 mJ cm^-2 = 5e-3 J / 1e-4 m^2 = 50 J/m^2
        let p3 = parse_quantity::<RadiantExposure>("5 mJ cm^-2", &default_fluence)
            .expect("parse mJ cm^-2");
        assert_approx(p3.si_value, 50.0, 1e-12);

        // Unicode negative superscript: 5 mJ cm⁻²
        let p4 = parse_quantity::<RadiantExposure>("5 mJ cm⁻²", &default_fluence)
            .expect("parse unicode negative superscript");
        assert_approx(p4.si_value, 50.0, 1e-12);
    }

    #[test]
    fn parse_angles_and_dimensionless() {
        let default_deg = UnitExpr::parse("deg").expect("valid unit");
        let angle = parse_quantity::<Angle>("180 °", &default_deg).expect("parse angle");
        assert_approx(angle.si_value, PI, 1e-12);

        let default_ratio = UnitExpr::parse("%").expect("valid unit");
        let ratio = parse_quantity::<Ratio>("25 %", &default_ratio).expect("parse percent");
        assert_approx(ratio.si_value, 0.25, 1e-12);
    }

    #[test]
    fn reject_dimension_mismatch() {
        let default_mm = UnitExpr::parse("mm").expect("valid unit");
        let err = parse_quantity::<Length>("100 mW", &default_mm).expect_err("must mismatch");
        assert!(matches!(err, ParseError::DimensionMismatch { .. }));

        // Angle vs dimensionless must not collide
        let err_angle = parse_quantity::<Angle>("50 %", &UnitExpr::parse("deg").unwrap())
            .expect_err("percent is not an angle");
        assert!(matches!(err_angle, ParseError::DimensionMismatch { .. }));
    }

    #[test]
    fn mass_prefixes_work_properly() {
        let g = UnitExpr::parse("g").expect("g");
        let kg = UnitExpr::parse("kg").expect("kg");
        let mg = UnitExpr::parse("mg").expect("mg");
        assert_approx(g.to_si_factor, 1e-3, 1e-12);
        assert_approx(kg.to_si_factor, 1.0, 1e-12);
        assert_approx(mg.to_si_factor, 1e-6, 1e-12);

        let power = UnitExpr::parse("GW").expect("GW");
        assert_eq!(power.dimension, Power::DIMENSION);
        assert_approx(power.to_si_factor, 1e9, 1e-12);
    }
    #[test]
    fn parse_inch_symbol_and_double_prime() {
        let default_inch = UnitExpr::parse("\"").expect("valid inch symbol");

        // Bare number with default_unit "\"" -> 2" = 50.8 mm
        let bare = parse_quantity::<Length>("2", &default_inch).expect("parse bare 2");
        assert_approx(bare.si_value, 0.0508, 1e-12);
        assert_eq!(bare.unit.text, "\"");

        // Explicit ASCII quote without and with space
        let explicit = parse_quantity::<Length>("1.5\"", &default_inch).expect("parse 1.5\"");
        assert_approx(explicit.si_value, 0.0381, 1e-12);

        let spaced = parse_quantity::<Length>("0,5 \"", &default_inch).expect("parse 0,5 \"");
        assert_approx(spaced.si_value, 0.0127, 1e-12);

        // Unicode double prime (U+2033) from datasheets
        let unicode_prime = parse_quantity::<Length>("2″", &default_inch).expect("parse 2″");
        assert_approx(unicode_prime.si_value, 0.0508, 1e-12);
    }
    #[test]
    fn parse_grating_line_density() {
        let default_per_mm = UnitExpr::parse("1/mm").expect("valid 1/mm unit");

        // Bare number defaults to 1/mm: 1200 1/mm = 1.2e6 1/m
        let bare = parse_quantity::<LinearNumberDensity>("1200", &default_per_mm)
            .expect("parse bare 1200");
        assert_approx(bare.si_value, 1.2e6, 1e-12);
        assert_eq!(bare.unit.text, "1/mm");

        // Reciprocal power notation: 600 mm^-1 = 6.0e5 1/m
        let recip = parse_quantity::<LinearNumberDensity>("600 mm^-1", &default_per_mm)
            .expect("parse 600 mm^-1");
        assert_approx(recip.si_value, 6.0e5, 1e-12);

        // Explicit "lines/mm"
        let lines = parse_quantity::<LinearNumberDensity>("1800 lines/mm", &default_per_mm)
            .expect("parse 1800 lines/mm");
        assert_approx(lines.si_value, 1.8e6, 1e-12);
    }
    #[test]
    fn parse_power_of_ten_scientific_notation() {
        use crate::quantity::HeatFluxDensity;

        let default_irradiance = UnitExpr::parse("W/cm²").expect("valid W/cm² unit");

        // 1.4*10^8 W/cm² = 1.4e12 W/m²
        let p1 = parse_quantity::<HeatFluxDensity>("1.4*10^8 W/cm²", &default_irradiance)
            .expect("parse 1.4*10^8 W/cm²");
        assert_approx(p1.si_value, 1.4e12, 1e-12);
        assert_eq!(p1.unit.text, "W/cm²");

        // Spaces, comma decimal, Unicode multiplication sign, and negative superscript
        let p2 = parse_quantity::<Length>("1,4 × 10⁻⁸ m", &UnitExpr::parse("m").unwrap())
            .expect("parse 1,4 × 10⁻⁸ m");
        assert_approx(p2.si_value, 1.4e-8, 1e-12);

        // Bare power-of-10 with fallback to default_unit
        let p3 = parse_quantity::<HeatFluxDensity>("1.4*10^8", &default_irradiance)
            .expect("parse bare 1.4*10^8");
        assert_approx(p3.si_value, 1.4e12, 1e-12);
        assert_eq!(p3.unit.text, "W/cm²");

        // Standalone 10^8 without explicit mantissa
        let p4 = parse_quantity::<HeatFluxDensity>("10^8 W/cm²", &default_irradiance)
            .expect("parse 10^8 W/cm²");
        assert_approx(p4.si_value, 1.0e12, 1e-12);

        // Incomplete expression while typing must be rejected
        assert!(parse_quantity::<HeatFluxDensity>("1.4*10^", &default_irradiance).is_err());

        // Overflowing exponent must return NonFiniteNumber
        let overflow = parse_quantity::<HeatFluxDensity>("1.4*10^500 W/cm²", &default_irradiance)
            .expect_err("overflow must fail");
        assert_eq!(overflow, ParseError::NonFiniteNumber);
    }
    #[test]
    fn parse_percent_aliases_and_vacuum_mbar() {
        use crate::quantity::Pressure;

        let default_pct = UnitExpr::parse("%").expect("valid %");
        let p1 = parse_quantity::<Ratio>("98.5 percent", &default_pct).expect("parse percent");
        assert_approx(p1.si_value, 0.985, 1e-12);

        let p2 = parse_quantity::<Ratio>("5 ‰", &default_pct).expect("parse permille");
        assert_approx(p2.si_value, 0.005, 1e-12);

        let default_mbar = UnitExpr::parse("mBar").expect("valid mBar");
        let vac = parse_quantity::<Pressure>("1.3E-3 mBar", &default_mbar).expect("parse mBar");
        assert_approx(vac.si_value, 0.13, 1e-12);
    }
}
