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
//!    compound and powered unit expressions (such as `"J/cm²"`, `"mJ/mm^2"`, `"mJ cm⁻²"`, or
//!    `"2\""`), locale decimal separators (`.` and `,`), and fallback to a configurable
//!    `default_unit`.
//! 3. **[`UnitQuantity`]**: A lightweight trait implemented for standard [`uom::si::f64`] types
//!    (and extensible via [`impl_unit_quantity!`]) converting between SI base `f64` values and
//!    typed `uom` structs.
//! 4. **[`QuantityInput`] & [`QuantityDisplay`]**: Reactive Dioxus 0.7 components with live
//!    validation feedback, trailing-zero trimming, and configurable [`UnitDisplayMode`] rules.
//!
//! # Unit Display Modes ([`UnitDisplayMode`])
//!
//! - [`UnitDisplayMode::KeepUnit`] *(default)*: Preserves the unit entered by the user across
//!   commits and external `value` updates (falling back to `default_unit` initially or when a
//!   bare number without unit is entered).
//! - [`UnitDisplayMode::AutoSiPrefix`]: Automatically selects an engineering SI prefix (`f`..`P`)
//!   so the mantissa lies in `[1, 1000)` for simple prefixable units (e.g. `2500 m` $\rightarrow$
//!   `2.5 km`). Compound/powered units like `J/cm²` remain unchanged.
//! - [`UnitDisplayMode::DefaultUnit`]: Always converts and formats values back into `default_unit`.
//!
//! # Semantic CSS Classes
//!
//! Both components apply `text-align: right;` and expose semantic classes for styling:
//! - `uom-input`: Applied to the `<input type="text">` element of [`QuantityInput`].
//! - `uom-input--invalid`: Added live while typing whenever parsing or dimensional checks fail.
//! - `uom-input--readonly`: Added when `readonly` is `true`.
//! - `uom-display`: Applied to the `<span>` element of [`QuantityDisplay`].
//!
//! # Usage Example
//! ```rust,no_run
//! use dioxus::prelude::*;
//! use dioxus_uom_input::{QuantityDisplay, QuantityInput, UnitDisplayMode};
//! use uom::si::f64::{Length, RadiantExposure};
//! use uom::si::length::millimeter;
//! use uom::si::radiant_exposure::joule_per_square_centimeter;
//!
//! #[component]
//! fn LaserParameterPanel() -> Element {
//!     let mut focal_length = use_signal(|| Length::new::<millimeter>(500.0));
//!     let mut damage_threshold =
//!         use_signal(|| RadiantExposure::new::<joule_per_square_centimeter>(2.5));
//!     let locked = use_signal(|| false);
//!
//!     rsx! {
//!         QuantityInput::<Length> {
//!             value: focal_length,
//!             onchange: move |new_len| focal_length.set(new_len),
//!             default_unit: "mm",
//!             display_mode: UnitDisplayMode::AutoSiPrefix,
//!             decimals: Some(3),
//!             readonly: *locked.read(),
//!             class: "form-control".to_string(),
//!         }
//!         QuantityInput::<RadiantExposure> {
//!             value: damage_threshold,
//!             onchange: move |new_fluence| damage_threshold.set(new_fluence),
//!             default_unit: "J/cm²",
//!             decimals: Some(3),
//!         }
//!         QuantityDisplay::<RadiantExposure> {
//!             value: damage_threshold,
//!             unit: "mJ/mm²",
//!             decimals: Some(2),
//!         }
//!     }
//! }
//! ```

pub mod components;
pub mod dimension;
pub mod format;
pub mod parser;
pub mod quantity;
mod step;

pub use components::{QuantityDisplay, QuantityDisplayProps, QuantityInput, QuantityInputProps};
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
