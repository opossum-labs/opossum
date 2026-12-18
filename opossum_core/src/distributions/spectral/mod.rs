//! Spectral distribution functions
use std::fmt::Display;

use crate::{error::OpmResult, utils::default_from_name::DefaultFromName};
use num_traits::Zero;
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::EnumIter;
use uom::si::f64::{Length, Time};

pub mod gaussian;
pub mod laser_lines;
pub mod narrowband_pulse;
pub mod spectral_phase;
pub mod temporal_envelope;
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
    /// Creates a Gaussian spectral distribution
    /// # Errors
    /// This function only propagates errors of the contained functions
    fn generate(&self) -> OpmResult<Vec<(Length, f64)>>;
    /// Returns the samples in time of each wavelength, relative to its group delay: their times
    /// and their shares of its energy, which add up to 1.
    ///
    /// Only a spectrum too narrow to sample has an envelope; any other starts each wavelength at
    /// one time, set by the spectral phase of the source alone.
    fn envelope_samples(&self) -> Vec<(Time, f64)>;
}

#[derive(
    Debug, Clone, PartialEq, Serialize, Deserialize, EnumIter, EnsureValidated, JsonSchema,
)]
/// Enum representing different types of spectral distributions
pub enum SpecDistType {
    Gaussian(gaussian::Gaussian),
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
            Self::Gaussian(g) => g,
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
            Self::Gaussian(_) => "Gaussian",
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
}
