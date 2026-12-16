//! Headless Dioxus 0.7 input and display components for strongly typed physical quantities from
//! the [`uom`] crate.
//!
//! # Architecture Overview
//!
//! `uom` encodes physical dimensions and units at compile time, whereas GUI forms must parse and
//! validate free-form user input at runtime. This crate bridges both worlds through four layers:
//!
//! 1. **[`SiDimension`]**: An 8-component SI dimension vector (`[m, kg, s, A, K, mol, cd, rad]`)
//!    that tracks dimensional algebra at runtime and keeps plane angles (`rad`, `deg`) distinct
//!    from dimensionless ratios (`%`, `ppm`).
//! 2. **[`UnitExpr`] & [`parse_quantity`]**: A tokenizer and recursive-descent parser for
//!    compound and powered unit expressions (such as `"J/cm²"`, `"mJ/mm^2"`, `"mJ cm⁻²"`, `"°C"`,
//!    or `"2\""`), locale decimal separators (`.` and `,`), and fallback to a configurable
//!    `default_unit`.
//! 3. **[`UnitQuantity`]**: A lightweight trait implemented for standard [`uom::si::f64`] types
//!    (and extensible via [`impl_unit_quantity!`]) converting between SI base `f64` values and
//!    typed `uom` structs.
//! 4. **[`QuantityInput`], [`OptionalQuantityInput`] & [`QuantityDisplay`]**: Reactive Dioxus 0.7
//!    components with live validation feedback, trailing-zero trimming, and configurable
//!    [`UnitDisplayMode`] and [`NumberFormat`] rules.

pub mod components;
pub mod dimension;
pub mod format;
pub mod parser;
pub mod quantity;
mod step;

pub use components::{
    OptionalQuantityInput, OptionalQuantityInputProps, QuantityDisplay, QuantityDisplayProps,
    QuantityInput, QuantityInputProps,
};
pub use dimension::SiDimension;
pub use format::{
    NumberFormat, UnitDisplayMode, auto_scale_unit, format_number, format_number_with_format,
    format_quantity_value, format_quantity_value_with_format,
};
pub use parser::{ParseError, ParsedQuantity, SimpleUnitInfo, UnitExpr, parse_quantity};
pub use quantity::UnitQuantity;

#[cfg(feature = "web")]
use dioxus_web as _;
#[cfg(target_arch = "wasm32")]
use web_sys as _;
