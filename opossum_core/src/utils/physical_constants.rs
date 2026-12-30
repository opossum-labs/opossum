//! Physical constants as quantities with units.
//!
//! Only the constants the crate uses are defined here. Their values are exact by the definition
//! of the SI units since 2019, so they never need updating. The energy of a photon and the angular
//! frequency of light, which follow from them alone, are defined here too.
use std::f64::consts::PI;
use uom::si::{
    action::joule_second,
    angular_velocity::radian_per_second,
    f64::{Action, AngularVelocity, Energy, Length, Velocity},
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

/// The energy hc/λ of a photon.
///
/// # Arguments
///
/// * `wavelength` - the wavelength in vacuum.
#[must_use]
pub fn photon_energy(wavelength: Length) -> Energy {
    planck_constant() * speed_of_light_in_vacuum() / wavelength
}

/// The angular frequency `2πc/λ` of light.
///
/// # Arguments
///
/// * `wavelength` - its wavelength in vacuum.
#[must_use]
pub fn angular_frequency(wavelength: Length) -> AngularVelocity {
    AngularVelocity::new::<radian_per_second>(
        2.0 * PI * (speed_of_light_in_vacuum() / wavelength).value,
    )
}
