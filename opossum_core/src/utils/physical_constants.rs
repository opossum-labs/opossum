//! Physical constants as quantities with units.
//!
//! Only the constants the crate uses are defined here. Their values are exact by the definition
//! of the SI units since 2019, so they never need updating.
use uom::si::{
    action::joule_second,
    f64::{Action, Velocity},
    velocity::meter_per_second,
};

/// The speed of light in vacuum, 299 792 458 m/s, exact by the definition of the meter.
#[must_use]
pub fn speed_of_light_in_vacuum() -> Velocity {
    Velocity::new::<meter_per_second>(299_792_458.0)
}

/// The Planck constant, 6.626 070 15·10⁻³⁴ J·s, exact by the definition of the kilogram.
#[must_use]
pub fn planck_constant() -> Action {
    Action::new::<joule_second>(6.626_070_15e-34)
}
