//! Physical constants as quantities with units.
//!
//! Only the constants the crate uses are defined here. Their values are exact by the definition
//! of the SI units since 2019, so they never need updating.
use uom::si::{f64::Velocity, velocity::meter_per_second};

/// The speed of light in vacuum, 299 792 458 m/s, exact by the definition of the meter.
#[must_use]
pub fn speed_of_light_in_vacuum() -> Velocity {
    Velocity::new::<meter_per_second>(299_792_458.0)
}
