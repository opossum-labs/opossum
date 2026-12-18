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

/// Parsed representation of a physical unit expression (e.g., `"mm"`, `"J/cm²"`, `"°C"`).
#[derive(Debug, Clone, PartialEq)]
pub struct UnitExpr {
    /// Human-readable unit text preserved for display.
    pub text: String,
    /// Multiplicative factor converting 1 unit of this expression into SI base units.
    pub to_si_factor: f64,
    /// Additive offset applied after scaling to reach SI base units (e.g., `273.15` for `"°C"`).
    pub si_offset: f64,
    /// Resulting SI dimension vector.
    pub dimension: SiDimension,
    /// Present when this expression is a single prefixable unit with exponent `+1`.
    pub simple_unit: Option<SimpleUnitInfo>,
}

impl UnitExpr {
    /// Parses a standalone unit expression string (such as `"mm"`, `"J/cm²"`, or `"°C"`).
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
            si_offset: eval.si_offset,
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
/// * Supports scientific `e`/`E` notation as well as power-of-10 expressions (`1.4*10^8`).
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
    let si_value = f64::mul_add(raw_value, unit_expr.to_si_factor, unit_expr.si_offset);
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
                    let magnitude: i16 = raw_digits.parse().map_err(|_| {
                        ParseError::InvalidUnitSyntax(format!(
                            "exponent out of range: {raw_digits}"
                        ))
                    })?;
                    let signed_val = i16::from(sign) * magnitude;
                    let value = i8::try_from(signed_val).map_err(|_| {
                        ParseError::InvalidUnitSyntax(format!(
                            "exponent out of range: {signed_val}"
                        ))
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
    c.is_alphabetic() || matches!(c, 'µ' | 'μ' | '°' | '℃' | 'Ω' | 'Ω' | '%' | '‰' | '"' | '″')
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
    si_offset: f64,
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
                    ensure_no_offset(&lhs, &rhs)?;
                    lhs = EvalNode {
                        to_si_factor: lhs.to_si_factor * rhs.to_si_factor,
                        si_offset: 0.0,
                        dimension: lhs.dimension * rhs.dimension,
                        simple_unit: None,
                    };
                }
                UnitToken::Div => {
                    self.next();
                    let rhs = self.parse_power()?;
                    ensure_no_offset(&lhs, &rhs)?;
                    lhs = EvalNode {
                        to_si_factor: lhs.to_si_factor / rhs.to_si_factor,
                        si_offset: 0.0,
                        dimension: lhs.dimension / rhs.dimension,
                        simple_unit: None,
                    };
                }
                UnitToken::Ident(_) | UnitToken::LParen => {
                    let rhs = self.parse_power()?;
                    ensure_no_offset(&lhs, &rhs)?;
                    lhs = EvalNode {
                        to_si_factor: lhs.to_si_factor * rhs.to_si_factor,
                        si_offset: 0.0,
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
            if base.si_offset != 0.0 && exp != 1 {
                return Err(ParseError::InvalidUnitSyntax(
                    "offset units cannot be raised to a power".to_string(),
                ));
            }
            let simple_unit = if exp == 1 { base.simple_unit } else { None };
            let si_offset = if exp == 1 { base.si_offset } else { 0.0 };
            Ok(EvalNode {
                to_si_factor: base.to_si_factor.powi(i32::from(exp)),
                si_offset,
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
                si_offset: 0.0,
                dimension: SiDimension::DIMENSIONLESS,
                simple_unit: None,
            }),
            Some(UnitToken::LParen) => {
                let inner = self.parse_expr()?;
                match self.next() {
                    Some(UnitToken::RParen) => Ok(EvalNode {
                        to_si_factor: inner.to_si_factor,
                        si_offset: inner.si_offset,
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

fn ensure_no_offset(lhs: &EvalNode, rhs: &EvalNode) -> Result<(), ParseError> {
    if lhs.si_offset != 0.0 || rhs.si_offset != 0.0 {
        return Err(ParseError::InvalidUnitSyntax(
            "offset units cannot be combined in compound expressions".to_string(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
struct UnitDef {
    symbol: &'static str,
    canonical_symbol: &'static str,
    to_si: f64,
    si_offset: f64,
    dimension: SiDimension,
    allow_si_prefix: bool,
}

const fn linear_unit(
    symbol: &'static str,
    canonical_symbol: &'static str,
    to_si: f64,
    dimension: SiDimension,
    allow_si_prefix: bool,
) -> UnitDef {
    UnitDef {
        symbol,
        canonical_symbol,
        to_si,
        si_offset: 0.0,
        dimension,
        allow_si_prefix,
    }
}

const UNIT_DEFS: &[UnitDef] = &[
    // Length
    linear_unit("m", "m", 1.0, SiDimension::LENGTH, true),
    linear_unit("in", "in", 0.0254, SiDimension::LENGTH, false),
    linear_unit("inch", "in", 0.0254, SiDimension::LENGTH, false),
    linear_unit("\"", "\"", 0.0254, SiDimension::LENGTH, false),
    linear_unit("″", "\"", 0.0254, SiDimension::LENGTH, false),
    linear_unit("ft", "ft", 0.3048, SiDimension::LENGTH, false),
    linear_unit("Å", "Å", 1e-10, SiDimension::LENGTH, false),
    // Mass (base SI unit is kg; defining "g" with 1e-3 makes "kg" evaluate to 1.0 kg)
    linear_unit("g", "g", 1e-3, SiDimension::MASS, true),
    linear_unit("t", "t", 1e3, SiDimension::MASS, false),
    // Time
    linear_unit("s", "s", 1.0, SiDimension::TIME, true),
    linear_unit("sec", "s", 1.0, SiDimension::TIME, false),
    linear_unit("min", "min", 60.0, SiDimension::TIME, false),
    linear_unit("h", "h", 3600.0, SiDimension::TIME, false),
    linear_unit("hr", "h", 3600.0, SiDimension::TIME, false),
    linear_unit("d", "d", 86_400.0, SiDimension::TIME, false),
    // Electric current, temperature, substance, luminosity
    linear_unit("A", "A", 1.0, SiDimension::ELECTRIC_CURRENT, true),
    linear_unit("K", "K", 1.0, SiDimension::TEMPERATURE, true),
    UnitDef {
        symbol: "°C",
        canonical_symbol: "°C",
        to_si: 1.0,
        si_offset: 273.15,
        dimension: SiDimension::TEMPERATURE,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "degC",
        canonical_symbol: "°C",
        to_si: 1.0,
        si_offset: 273.15,
        dimension: SiDimension::TEMPERATURE,
        allow_si_prefix: false,
    },
    UnitDef {
        symbol: "℃",
        canonical_symbol: "°C",
        to_si: 1.0,
        si_offset: 273.15,
        dimension: SiDimension::TEMPERATURE,
        allow_si_prefix: false,
    },
    linear_unit("mol", "mol", 1.0, SiDimension::AMOUNT_OF_SUBSTANCE, true),
    linear_unit("cd", "cd", 1.0, SiDimension::LUMINOUS_INTENSITY, true),
    // Angles
    linear_unit("rad", "rad", 1.0, SiDimension::ANGLE, true),
    linear_unit("deg", "deg", PI / 180.0, SiDimension::ANGLE, false),
    linear_unit("°", "°", PI / 180.0, SiDimension::ANGLE, false),
    linear_unit("arcmin", "arcmin", PI / 10_800.0, SiDimension::ANGLE, false),
    linear_unit(
        "arcsec",
        "arcsec",
        PI / 648_000.0,
        SiDimension::ANGLE,
        false,
    ),
    linear_unit("sr", "sr", 1.0, SiDimension::SOLID_ANGLE, true),
    // Derived SI units
    linear_unit("Hz", "Hz", 1.0, SiDimension::FREQUENCY, true),
    linear_unit("N", "N", 1.0, SiDimension::FORCE, true),
    linear_unit("Pa", "Pa", 1.0, SiDimension::PRESSURE, true),
    linear_unit("bar", "bar", 1e5, SiDimension::PRESSURE, true),
    linear_unit("Bar", "bar", 1e5, SiDimension::PRESSURE, true),
    linear_unit("Pa", "Pa", 1.0, SiDimension::PRESSURE, true),
    linear_unit("bar", "bar", 1e5, SiDimension::PRESSURE, true),
    linear_unit("Bar", "bar", 1e5, SiDimension::PRESSURE, true),
    linear_unit(
        "Torr",
        "Torr",
        101_325.0 / 760.0,
        SiDimension::PRESSURE,
        true,
    ),
    linear_unit("J", "J", 1.0, SiDimension::ENERGY, true),
    linear_unit("eV", "eV", 1.602_176_634e-19, SiDimension::ENERGY, true),
    linear_unit("W", "W", 1.0, SiDimension::POWER, true),
    linear_unit("C", "C", 1.0, SiDimension::ELECTRIC_CHARGE, true),
    linear_unit("V", "V", 1.0, SiDimension::ELECTRIC_POTENTIAL, true),
    linear_unit("Ohm", "Ω", 1.0, SiDimension::ELECTRICAL_RESISTANCE, true),
    linear_unit("Ω", "Ω", 1.0, SiDimension::ELECTRICAL_RESISTANCE, true),
    linear_unit("F", "F", 1.0, SiDimension::CAPACITANCE, true),
    linear_unit("Wb", "Wb", 1.0, SiDimension::MAGNETIC_FLUX, true),
    linear_unit("T", "T", 1.0, SiDimension::MAGNETIC_FLUX_DENSITY, true),
    linear_unit("H", "H", 1.0, SiDimension::INDUCTANCE, true),
    // Dimensionless ratios and counting units
    linear_unit("%", "%", 1e-2, SiDimension::DIMENSIONLESS, false),
    linear_unit("percent", "%", 1e-2, SiDimension::DIMENSIONLESS, false),
    linear_unit("pct", "%", 1e-2, SiDimension::DIMENSIONLESS, false),
    linear_unit("‰", "‰", 1e-3, SiDimension::DIMENSIONLESS, false),
    linear_unit("ppm", "ppm", 1e-6, SiDimension::DIMENSIONLESS, false),
    linear_unit("ppb", "ppb", 1e-9, SiDimension::DIMENSIONLESS, false),
    linear_unit("line", "line", 1.0, SiDimension::DIMENSIONLESS, false),
    linear_unit("lines", "lines", 1.0, SiDimension::DIMENSIONLESS, false),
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
    // 1. Prefer exact match against unprefixed units (e.g., "m", "min", "mol", "cd", "Pa", "°C").
    if let Some(def) = lookup_exact_unit(ident) {
        let simple_unit = def.allow_si_prefix.then_some(SimpleUnitInfo {
            base_symbol: def.canonical_symbol,
            base_to_si: def.to_si,
            dimension: def.dimension,
        });
        return Ok(EvalNode {
            to_si_factor: def.to_si,
            si_offset: def.si_offset,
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
                si_offset: 0.0,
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
    use super::*;
    use crate::quantity::{
        Angle, Energy, HeatFluxDensity, Length, LinearNumberDensity, MassDensity, Power, Pressure,
        RadiantExposure, Ratio, TemperatureCoefficient, ThermalConductivity,
        ThermodynamicTemperature,
    };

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
        let p1 =
            parse_quantity::<RadiantExposure>("2.5 J/cm²", &default_fluence).expect("parse J/cm²");
        assert_approx(p1.si_value, 2.5e4, 1e-12);

        let p2 = parse_quantity::<RadiantExposure>("10 mJ/mm^2", &default_fluence)
            .expect("parse mJ/mm^2");
        assert_approx(p2.si_value, 1.0e4, 1e-12);

        let p3 = parse_quantity::<RadiantExposure>("5 mJ cm^-2", &default_fluence)
            .expect("parse mJ cm^-2");
        assert_approx(p3.si_value, 50.0, 1e-12);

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
        let bare = parse_quantity::<Length>("2", &default_inch).expect("parse bare 2");
        assert_approx(bare.si_value, 0.0508, 1e-12);
        assert_eq!(bare.unit.text, "\"");

        let explicit = parse_quantity::<Length>("1.5\"", &default_inch).expect("parse 1.5\"");
        assert_approx(explicit.si_value, 0.0381, 1e-12);

        let spaced = parse_quantity::<Length>("0,5 \"", &default_inch).expect("parse 0,5 \"");
        assert_approx(spaced.si_value, 0.0127, 1e-12);

        let unicode_prime = parse_quantity::<Length>("2″", &default_inch).expect("parse 2″");
        assert_approx(unicode_prime.si_value, 0.0508, 1e-12);
    }

    #[test]
    fn parse_grating_line_density() {
        let default_per_mm = UnitExpr::parse("1/mm").expect("valid 1/mm unit");
        let bare = parse_quantity::<LinearNumberDensity>("1200", &default_per_mm)
            .expect("parse bare 1200");
        assert_approx(bare.si_value, 1.2e6, 1e-12);
        assert_eq!(bare.unit.text, "1/mm");

        let recip = parse_quantity::<LinearNumberDensity>("600 mm^-1", &default_per_mm)
            .expect("parse 600 mm^-1");
        assert_approx(recip.si_value, 6.0e5, 1e-12);

        let lines = parse_quantity::<LinearNumberDensity>("1800 lines/mm", &default_per_mm)
            .expect("parse 1800 lines/mm");
        assert_approx(lines.si_value, 1.8e6, 1e-12);
    }

    #[test]
    fn parse_power_of_ten_scientific_notation() {
        let default_irradiance = UnitExpr::parse("W/cm²").expect("valid W/cm² unit");
        let p1 = parse_quantity::<HeatFluxDensity>("1.4*10^8 W/cm²", &default_irradiance)
            .expect("parse 1.4*10^8 W/cm²");
        assert_approx(p1.si_value, 1.4e12, 1e-12);
        assert_eq!(p1.unit.text, "W/cm²");

        let p2 = parse_quantity::<Length>("1,4 × 10⁻⁸ m", &UnitExpr::parse("m").unwrap())
            .expect("parse 1,4 × 10⁻⁸ m");
        assert_approx(p2.si_value, 1.4e-8, 1e-12);

        let p3 = parse_quantity::<HeatFluxDensity>("1.4*10^8", &default_irradiance)
            .expect("parse bare 1.4*10^8");
        assert_approx(p3.si_value, 1.4e12, 1e-12);

        let p4 = parse_quantity::<HeatFluxDensity>("10^8 W/cm²", &default_irradiance)
            .expect("parse 10^8 W/cm²");
        assert_approx(p4.si_value, 1.0e12, 1e-12);

        assert!(parse_quantity::<HeatFluxDensity>("1.4*10^", &default_irradiance).is_err());
        let overflow = parse_quantity::<HeatFluxDensity>("1.4*10^500 W/cm²", &default_irradiance)
            .expect_err("overflow must fail");
        assert_eq!(overflow, ParseError::NonFiniteNumber);
    }

    #[test]
    fn parse_material_and_celsius_units() {
        let default_pct = UnitExpr::parse("%").expect("valid %");
        let p1 = parse_quantity::<Ratio>("98.5 percent", &default_pct).expect("parse percent");
        assert_approx(p1.si_value, 0.985, 1e-12);

        let p2 = parse_quantity::<Ratio>("5 ‰", &default_pct).expect("parse permille");
        assert_approx(p2.si_value, 0.005, 1e-12);

        let default_mbar = UnitExpr::parse("mBar").expect("valid mBar");
        let vac = parse_quantity::<Pressure>("1.3E-3 mBar", &default_mbar).expect("parse mBar");
        assert_approx(vac.si_value, 0.13, 1e-12);

        // Mass density: 2.51 g/cm³ == 2510 kg/m³
        let density_unit = UnitExpr::parse("g/cm³").expect("valid g/cm³");
        let density = parse_quantity::<MassDensity>("2.51", &density_unit).expect("parse density");
        assert_approx(density.si_value, 2510.0, 1e-12);

        // Thermal conductivity: 1.114 W/(m K)
        let cond_unit = UnitExpr::parse("W/(m K)").expect("valid W/(m K)");
        let cond =
            parse_quantity::<ThermalConductivity>("1.114", &cond_unit).expect("parse conductivity");
        assert_approx(cond.si_value, 1.114, 1e-12);

        // Thermal expansion: 7.1 ppm/K == 7.1e-6 1/K
        let exp_unit = UnitExpr::parse("ppm/K").expect("valid ppm/K");
        let coeff =
            parse_quantity::<TemperatureCoefficient>("7.1", &exp_unit).expect("parse ppm/K");
        assert_approx(coeff.si_value, 7.1e-6, 1e-12);

        // Celsius temperature offset: 20 °C == 293.15 K
        let celsius = UnitExpr::parse("°C").expect("valid °C");
        let temp = parse_quantity::<ThermodynamicTemperature>("20", &celsius).expect("parse 20 °C");
        assert_approx(temp.si_value, 293.15, 1e-12);
        assert!(UnitExpr::parse("1/°C").is_err());
    }
}
