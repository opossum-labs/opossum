//! A continuous spectrum: its shape and the phase that stretches it into a pulse.
use std::fmt::Display;

use num_traits::Zero;
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::EnumIter;
use uom::si::f64::{Length, Time};

use super::{Gaussian, SpectralDistribution, SpectralPhase};
use crate::{error::OpmResult, utils::default_from_name::DefaultFromName};

/// The shape of a continuous spectrum: how its energy is spread over the wavelengths.
#[derive(
    Debug, Clone, PartialEq, Serialize, Deserialize, EnumIter, EnsureValidated, JsonSchema,
)]
pub enum SpectralShape {
    /// A Gaussian or super-Gaussian spectrum; see [`Gaussian`].
    Gaussian(Gaussian),
}

impl SpectralShape {
    /// Returns the samples of this shape: their wavelengths and their shares of the energy, which
    /// add up to 1.
    ///
    /// # Errors
    ///
    /// This function returns an error if the shape cannot be sampled.
    pub fn samples(&self) -> OpmResult<Vec<(Length, f64)>> {
        match self {
            Self::Gaussian(gaussian) => gaussian.samples(),
        }
    }
}

impl Default for SpectralShape {
    fn default() -> Self {
        Self::Gaussian(Gaussian::default())
    }
}

impl DefaultFromName for SpectralShape {}

impl Display for SpectralShape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Gaussian(_) => "Gaussian",
        };
        write!(f, "{name}")
    }
}

/// A spectrum whose wavelengths belong together, as those of a short pulse: its shape, and the
/// spectral phase that tells when each wavelength starts.
///
/// The phase stands beside the shape, so every shape has one. Separate laser lines and a
/// [`NarrowbandPulse`](super::NarrowbandPulse), which brings its own envelope in time, have none.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
pub struct ContinuousSpectrum {
    /// How the energy is spread over the wavelengths.
    shape: SpectralShape,
    /// When each wavelength starts; all at once if missing.
    #[serde(default, skip_serializing_if = "SpectralPhase::is_zero")]
    phase: SpectralPhase,
}

impl ContinuousSpectrum {
    /// Creates a continuous spectrum.
    ///
    /// # Arguments
    ///
    /// * `shape` - its shape, or a distribution that is one.
    /// * `phase` - its spectral phase.
    #[must_use]
    pub fn new(shape: impl Into<SpectralShape>, phase: SpectralPhase) -> Self {
        Self {
            shape: shape.into(),
            phase,
        }
    }
    /// Returns the shape.
    #[must_use]
    pub const fn shape(&self) -> &SpectralShape {
        &self.shape
    }
    /// Returns the spectral phase.
    #[must_use]
    pub const fn phase(&self) -> &SpectralPhase {
        &self.phase
    }
    /// Sets the shape and keeps the phase.
    pub const fn set_shape(&mut self, shape: SpectralShape) {
        self.shape = shape;
    }
    /// Sets the spectral phase.
    pub const fn set_phase(&mut self, phase: SpectralPhase) {
        self.phase = phase;
    }
}

impl SpectralDistribution for ContinuousSpectrum {
    /// Returns the samples of the shape.
    fn generate(&self) -> OpmResult<Vec<(Length, f64)>> {
        self.shape.samples()
    }
    /// Returns one sample at time zero: the duration follows from the spectral phase alone.
    fn envelope_samples(&self) -> Vec<(Time, f64)> {
        vec![(Time::zero(), 1.0)]
    }
    fn spectral_phase(&self) -> SpectralPhase {
        self.phase.clone()
    }
}

impl From<SpectralShape> for ContinuousSpectrum {
    /// Returns a spectrum of this shape without a phase: all its light starts at once.
    fn from(shape: SpectralShape) -> Self {
        Self::new(shape, SpectralPhase::default())
    }
}

impl From<ContinuousSpectrum> for super::SpecDistType {
    fn from(spectrum: ContinuousSpectrum) -> Self {
        Self::Continuous(spectrum)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::nanometer;
    use strum::IntoEnumIterator;
    use uom::si::time::picosecond;

    /// A phase of 0.2 ps².
    fn chirp() -> OpmResult<SpectralPhase> {
        let ps = Time::new::<picosecond>(1.0);
        SpectralPhase::new(ps * ps * 0.2, ps * ps * ps * 0.0)
    }
    #[test]
    fn every_shape_is_found_by_its_name() {
        for shape in SpectralShape::iter() {
            assert_eq!(
                SpectralShape::default_from_name(&shape.to_string()),
                Some(shape)
            );
        }
    }
    /// The spectrum has the samples of its shape and passes on its phase. Another shape keeps the
    /// phase, and a shape alone has none.
    #[test]
    fn the_phase_stands_beside_the_shape() -> OpmResult<()> {
        let mut spectrum = ContinuousSpectrum::new(Gaussian::default(), chirp()?);
        assert_eq!(spectrum.generate()?, Gaussian::default().samples()?);
        assert_eq!(spectrum.spectral_phase(), chirp()?);

        let mut wide = Gaussian::default();
        wide.set_fwhm(nanometer!(30.0))?;
        spectrum.set_shape(wide.clone().into());
        assert_eq!(spectrum.generate()?, wide.samples()?);
        assert_eq!(spectrum, ContinuousSpectrum::new(wide.clone(), chirp()?));

        spectrum.set_phase(SpectralPhase::default());
        assert_eq!(
            spectrum,
            ContinuousSpectrum::from(SpectralShape::from(wide))
        );
        Ok(())
    }
    /// A spectrum without a phase writes none, and a file without one is read as such.
    #[test]
    fn a_missing_phase_is_none() -> OpmResult<()> {
        let written = |spectrum: &ContinuousSpectrum| ron::to_string(spectrum).unwrap();
        let chirped = ContinuousSpectrum::new(Gaussian::default(), chirp()?);
        let plain = ContinuousSpectrum::default();
        assert!(written(&chirped).contains("phase"));
        assert!(!written(&plain).contains("phase"));
        for spectrum in [chirped, plain] {
            let read: ContinuousSpectrum = ron::from_str(&written(&spectrum)).unwrap();
            assert_eq!(read, spectrum);
        }
        Ok(())
    }
}
