//! Spectral distribution functions
use std::fmt::Display;

use crate::{error::OpmResult, utils::default_from_name::DefaultFromName};
use num_traits::Zero;
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::EnumIter;
use uom::si::f64::{Length, Time};

pub mod continuous_spectrum;
pub mod gaussian;
pub mod laser_lines;
pub mod narrowband_pulse;
pub mod spectral_phase;
pub mod temporal_envelope;
pub use continuous_spectrum::{ContinuousSpectrum, SpectralShape};
pub use gaussian::Gaussian;
pub use laser_lines::LaserLines;
pub use narrowband_pulse::NarrowbandPulse;
pub use spectral_phase::SpectralPhase;

/// Returns the mean of the wavelengths of spectral samples, weighted by their shares.
///
/// # Arguments
///
/// * `samples` - the wavelengths and shares, as [`SpectralDistribution::generate`] gives them.
#[must_use]
pub fn central_wavelength(samples: &[(Length, f64)]) -> Length {
    let (weighted, total) = samples.iter().fold(
        (Length::zero(), 0.0),
        |(weighted, total), (wavelength, share)| (weighted + *wavelength * *share, total + share),
    );
    weighted / total
}

pub trait SpectralDistribution {
    /// Returns the samples of the spectrum: their wavelengths and their shares of the energy, which
    /// add up to 1.
    ///
    /// # Errors
    ///
    /// This function returns an error if the spectrum cannot be sampled.
    fn generate(&self) -> OpmResult<Vec<(Length, f64)>>;
    /// Returns the samples in time of each wavelength, relative to its group delay: their times
    /// and their shares of its energy, which add up to 1.
    ///
    /// Only a spectrum too narrow to sample has an envelope; any other starts each wavelength at
    /// one time, set by its [`spectral_phase`](Self::spectral_phase) alone.
    fn envelope_samples(&self) -> Vec<(Time, f64)>;
    /// Returns the phase that tells when each wavelength starts. Only wavelengths that belong
    /// together, as those of a [`ContinuousSpectrum`], have one; it is zero for any other spectrum.
    fn spectral_phase(&self) -> SpectralPhase;
}

#[derive(
    Debug, Clone, PartialEq, Serialize, Deserialize, EnumIter, EnsureValidated, JsonSchema,
)]
/// Enum representing different types of spectral distributions
pub enum SpecDistType {
    /// A spectrum of a given shape with a spectral phase; see [`ContinuousSpectrum`].
    Continuous(ContinuousSpectrum),
    /// Separate wavelengths, which start at once; see [`LaserLines`].
    LaserLines(laser_lines::LaserLines),
    /// A single line with an envelope in time; see [`NarrowbandPulse`].
    NarrowbandPulse(NarrowbandPulse),
}
impl SpecDistType {
    /// Generates the spectral distribution
    /// # Errors
    /// This function only propagates errors of the contained functions
    #[must_use]
    pub fn generate(&self) -> &dyn SpectralDistribution {
        match self {
            Self::Continuous(c) => c,
            Self::LaserLines(l) => l,
            Self::NarrowbandPulse(p) => p,
        }
    }
}
impl DefaultFromName for SpecDistType {}

impl Default for SpecDistType {
    fn default() -> Self {
        Self::LaserLines(LaserLines::default())
    }
}

impl Display for SpecDistType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dist_string = match self {
            Self::LaserLines(_) => "Laser Lines",
            Self::Continuous(_) => "Continuous spectrum",
            Self::NarrowbandPulse(_) => "Narrowband pulse",
        };
        write!(f, "{dist_string}")
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use strum::IntoEnumIterator;

    #[test]
    fn every_variant_is_found_by_its_name() {
        for variant in SpecDistType::iter() {
            assert_eq!(
                SpecDistType::default_from_name(&variant.to_string()),
                Some(variant)
            );
        }
    }
    /// A broad spectrum and laser lines start each wavelength at one time; a narrowband pulse
    /// spreads its line over its envelope.
    #[test]
    fn only_a_narrowband_pulse_has_an_envelope() {
        for variant in SpecDistType::iter() {
            let samples = variant.generate().envelope_samples();
            match variant {
                SpecDistType::NarrowbandPulse(ref pulse) => {
                    assert_eq!(samples, pulse.envelope().samples());
                }
                _ => assert_eq!(samples, vec![(Time::zero(), 1.0)], "{variant}"),
            }
        }
    }
    /// A continuous spectrum passes on its phase; separate lines and a narrowband pulse have none.
    #[test]
    fn only_a_continuous_spectrum_has_a_phase() -> OpmResult<()> {
        let ps = Time::new::<uom::si::time::picosecond>(1.0);
        let chirp = SpectralPhase::new(ps * ps, ps * ps * ps * 0.0)?;
        for mut variant in SpecDistType::iter() {
            if let SpecDistType::Continuous(spectrum) = &mut variant {
                spectrum.set_phase(chirp.clone());
                assert_eq!(variant.generate().spectral_phase(), chirp);
            } else {
                assert!(variant.generate().spectral_phase().is_zero(), "{variant}");
            }
        }
        Ok(())
    }
}
