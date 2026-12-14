//! Headless Dioxus 0.7 input and display components for physical quantities from the `uom` crate.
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
//!     let mut damage_threshold = use_signal(|| RadiantExposure::new::<joule_per_square_centimeter>(2.5));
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

pub use components::{QuantityDisplay, QuantityDisplayProps, QuantityInput, QuantityInputProps};
pub use dimension::SiDimension;
pub use format::{UnitDisplayMode, auto_scale_unit, format_number, format_quantity_value};
pub use parser::{ParseError, ParsedQuantity, SimpleUnitInfo, UnitExpr, parse_quantity};
pub use quantity::UnitQuantity;
