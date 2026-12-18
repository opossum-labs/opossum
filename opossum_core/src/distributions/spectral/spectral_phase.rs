//! The spectral phase of a source: when each wavelength of its spectrum starts.
use std::f64::consts::PI;

use num_traits::Zero;
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::{
    si::{
        ISQ, Quantity, SI,
        f64::{Frequency, Length, Time},
    },
    typenum::{P2, P3, Z0},
};

use crate::{
    error::OpmResult, generic_validators::AllFinite, types::SiScalarSchema,
    utils::physical_constants::speed_of_light_in_vacuum, validated, validated_type,
};

/// A group delay dispersion, in s².
pub type GroupDelayDispersion = Quantity<ISQ<Z0, Z0, P2, Z0, Z0, Z0, Z0>, SI<f64>, f64>;
/// A third-order dispersion, in s³.
pub type ThirdOrderDispersion = Quantity<ISQ<Z0, Z0, P3, Z0, Z0, Z0, Z0>, SI<f64>, f64>;

/// The spectral phase of a pulse, given by its group delay dispersion and its third-order
/// dispersion around the central wavelength of the spectrum.
///
/// Each wavelength starts at its group delay
///
/// τ(ω) = GDD·Δω + TOD/2·Δω², with Δω = ω − ω₀.
///
/// The phase adds no samples, so the duration of the pulse follows from its spectrum and its
/// phase and cannot contradict either. A positive GDD puts the longer wavelengths, which have the
/// lower frequencies, in front. A phase of zero starts all light at once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
pub struct SpectralPhase {
    /// Group delay dispersion.
    #[schemars(with = "SiScalarSchema")]
    gdd: validated_type!(GroupDelayDispersion, AllFinite),
    /// Third-order dispersion.
    #[schemars(with = "SiScalarSchema")]
    tod: validated_type!(ThirdOrderDispersion, AllFinite),
}

impl SpectralPhase {
    /// Creates a spectral phase.
    ///
    /// # Arguments
    ///
    /// * `gdd` - the group delay dispersion.
    /// * `tod` - the third-order dispersion.
    ///
    /// # Errors
    ///
    /// This function returns an error if either value is not finite.
    pub fn new(gdd: GroupDelayDispersion, tod: ThirdOrderDispersion) -> OpmResult<Self> {
        Ok(Self {
            gdd: validated!(gdd, AllFinite)?,
            tod: validated!(tod, AllFinite)?,
        })
    }
    /// Returns the group delay dispersion.
    #[must_use]
    pub const fn gdd(&self) -> GroupDelayDispersion {
        *self.gdd.get()
    }
    /// Returns the third-order dispersion.
    #[must_use]
    pub const fn tod(&self) -> ThirdOrderDispersion {
        *self.tod.get()
    }
    /// Returns whether this phase starts all light at once.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        self.gdd().is_zero() && self.tod().is_zero()
    }
    /// Returns the group delay of a wavelength.
    ///
    /// # Arguments
    ///
    /// * `wavelength` - the wavelength of the light.
    /// * `reference` - the wavelength that starts at time zero, the central wavelength of the
    ///   spectrum.
    #[must_use]
    pub fn group_delay(&self, wavelength: Length, reference: Length) -> Time {
        let c = speed_of_light_in_vacuum();
        let d_omega: Frequency = 2.0 * PI * (c / wavelength - c / reference);
        self.gdd() * d_omega + 0.5 * self.tod() * d_omega * d_omega
    }
    /// Returns the optical path that carries the phase of a wavelength.
    ///
    /// The phase φ = GDD/2·Δω² + TOD/6·Δω³ is the integral of the group delay over ω. A ray
    /// carries its phase as optical path L, with φ = ω·L/c, so a source starts each ray with this
    /// path, and a reconstruction of the field from the rays sees the phase of the source.
    ///
    /// # Arguments
    ///
    /// * `wavelength` - the wavelength of the light.
    /// * `reference` - the wavelength whose phase is zero, the central wavelength of the spectrum.
    #[must_use]
    pub fn optical_path(&self, wavelength: Length, reference: Length) -> Length {
        let c = speed_of_light_in_vacuum();
        let omega: Frequency = 2.0 * PI * c / wavelength;
        let d_omega: Frequency = omega - 2.0 * PI * c / reference;
        let mean_delay: Time = 0.5 * self.gdd() * d_omega + self.tod() * d_omega * d_omega / 6.0;
        mean_delay * d_omega * c / omega
    }
}

impl Default for SpectralPhase {
    /// A phase of zero: all light starts at once.
    fn default() -> Self {
        Self {
            gdd: validated!(GroupDelayDispersion::zero(), AllFinite).unwrap(),
            tod: validated!(ThirdOrderDispersion::zero(), AllFinite).unwrap(),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{meter, nanometer};
    use approx::assert_relative_eq;
    use uom::si::time::{picosecond, second};

    /// A phase of `gdd` ps² and `tod` ps³.
    fn phase(gdd: f64, tod: f64) -> OpmResult<SpectralPhase> {
        let ps = Time::new::<picosecond>(1.0);
        SpectralPhase::new(ps * ps * gdd, ps * ps * ps * tod)
    }
    #[test]
    fn invalid_parameters_are_refused() {
        assert!(phase(f64::NAN, 0.0).is_err());
        assert!(phase(0.0, f64::INFINITY).is_err());
    }
    #[test]
    fn the_default_starts_all_light_at_once() {
        let zero = SpectralPhase::default();
        assert!(zero.is_zero());
        assert_eq!(
            zero.group_delay(nanometer!(780.0), nanometer!(800.0)),
            Time::zero()
        );
    }
    /// The reference wavelength starts at time zero, and each wavelength at GDD·Δω + TOD/2·Δω²,
    /// written out here with c = 299 792 458 m/s.
    #[test]
    fn each_wavelength_starts_at_its_group_delay() -> OpmResult<()> {
        let (gdd, tod) = (2e-24, 3e-38);
        let phase = phase(2.0, 0.03)?;
        assert!(!phase.is_zero());
        let reference = nanometer!(800.0);
        assert_eq!(phase.group_delay(reference, reference), Time::zero());
        let d_omega = 2.0 * PI * 299_792_458.0 * (1.0 / 780e-9 - 1.0 / 800e-9);
        assert_relative_eq!(
            phase
                .group_delay(nanometer!(780.0), reference)
                .get::<second>(),
            gdd * d_omega + 0.5 * tod * d_omega * d_omega,
            epsilon = 0.0,
            max_relative = 1e-12
        );
        Ok(())
    }
    /// The phase ω·L/c of the optical path is zero at the reference and rises with the group delay
    /// as its slope: a central difference over ±h in ω differs from τ(ω) only by TOD·h²/6.
    #[test]
    fn the_optical_path_holds_the_phase_whose_slope_is_the_group_delay() -> OpmResult<()> {
        let c = 299_792_458.0;
        let phase = phase(2.0, 0.03)?;
        let reference = nanometer!(800.0);
        assert_eq!(phase.optical_path(reference, reference), Length::zero());
        assert_eq!(
            SpectralPhase::default().optical_path(nanometer!(780.0), reference),
            Length::zero()
        );
        let omega = 2.0 * PI * c / 780e-9;
        let h = 1e10;
        let phi = |w: f64| {
            w * phase
                .optical_path(meter!(2.0 * PI * c / w), reference)
                .value
                / c
        };
        assert_relative_eq!(
            (phi(omega + h) - phi(omega - h)) / (2.0 * h),
            phase
                .group_delay(nanometer!(780.0), reference)
                .get::<second>(),
            epsilon = 0.0,
            max_relative = 1e-6
        );
        Ok(())
    }
    /// A positive GDD delays the shorter wavelength: red starts first.
    #[test]
    fn a_positive_gdd_puts_red_in_front() -> OpmResult<()> {
        let phase = phase(1.0, 0.0)?;
        let reference = nanometer!(800.0);
        let red = phase.group_delay(nanometer!(820.0), reference);
        let blue = phase.group_delay(nanometer!(780.0), reference);
        assert!(red < blue);
        Ok(())
    }
    /// A file holds the dispersions in s² and s³, and cannot carry one that is not finite.
    #[test]
    fn a_file_holds_si_values_and_cannot_smuggle_past_the_validation() -> OpmResult<()> {
        let read = ron::from_str::<SpectralPhase>("(gdd: 2e-24, tod: 3e-38)")
            .map_err(|e| crate::error::OpossumError::Other(e.to_string()))?;
        assert_relative_eq!(read.gdd().value, 2e-24, epsilon = 0.0);
        assert_relative_eq!(read.tod().value, 3e-38, epsilon = 0.0);
        assert!(ron::from_str::<SpectralPhase>("(gdd: inf, tod: 0.0)").is_err());
        assert!(ron::from_str::<SpectralPhase>("(gdd: 0.0, tod: NaN)").is_err());
        Ok(())
    }
}
