//! A narrowband pulse: one wavelength with an envelope in time.
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::f64::{Length, Time};

use super::{SpectralDistribution, SpectralPhase, temporal_envelope::TemporalEnvelope};
use crate::{
    error::OpmResult,
    generic_validators::{AllNormal, AllPositive},
    nanometer,
    types::SiScalarSchema,
    validated, validated_type,
};

/// A pulse whose bandwidth is too narrow to resolve, such as a nanosecond pulse of a single laser
/// line: one wavelength, and an envelope in time that sets its duration.
///
/// A broad spectrum has no envelope of its own: its duration follows from its spectral phase.
/// Only a single line, whose spectrum is not sampled, needs its duration given.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
pub struct NarrowbandPulse {
    /// The wavelength of the pulse.
    #[schemars(with = "SiScalarSchema")]
    wavelength: validated_type!(Length, AllPositive && AllNormal),
    /// The envelope in time.
    envelope: TemporalEnvelope,
}

impl NarrowbandPulse {
    /// Creates a narrowband pulse.
    ///
    /// # Arguments
    ///
    /// * `wavelength` - the wavelength of the pulse.
    /// * `envelope` - its envelope in time.
    ///
    /// # Errors
    ///
    /// This function returns an error if the wavelength is not positive and finite.
    pub fn new(wavelength: Length, envelope: TemporalEnvelope) -> OpmResult<Self> {
        Ok(Self {
            wavelength: validated!(wavelength, AllPositive && AllNormal)?,
            envelope,
        })
    }
    /// Returns the wavelength of the pulse.
    #[must_use]
    pub const fn wavelength(&self) -> Length {
        *self.wavelength.get()
    }
    /// Returns the envelope in time.
    #[must_use]
    pub const fn envelope(&self) -> &TemporalEnvelope {
        &self.envelope
    }
    /// Sets the wavelength of the pulse.
    ///
    /// # Errors
    ///
    /// This function returns an error, and keeps the old value, if the wavelength is not positive
    /// and finite.
    pub fn set_wavelength(&mut self, wavelength: Length) -> OpmResult<()> {
        self.wavelength.set(wavelength)?;
        Ok(())
    }
    /// Sets the envelope in time.
    pub const fn set_envelope(&mut self, envelope: TemporalEnvelope) {
        self.envelope = envelope;
    }
}

impl Default for NarrowbandPulse {
    /// A pulse at 1054 nm with the default Gaussian envelope.
    fn default() -> Self {
        Self {
            wavelength: validated!(nanometer!(1054.0), AllPositive && AllNormal).unwrap(),
            envelope: TemporalEnvelope::default(),
        }
    }
}

impl SpectralDistribution for NarrowbandPulse {
    /// Returns the one wavelength with the whole share.
    fn generate(&self) -> OpmResult<Vec<(Length, f64)>> {
        Ok(vec![(self.wavelength(), 1.0)])
    }
    /// Returns the samples of the envelope.
    fn envelope_samples(&self) -> Vec<(Time, f64)> {
        self.envelope.samples()
    }
    /// Returns a phase of zero: its duration is that of its envelope.
    fn spectral_phase(&self) -> SpectralPhase {
        SpectralPhase::default()
    }
}

impl From<NarrowbandPulse> for super::SpecDistType {
    fn from(pulse: NarrowbandPulse) -> Self {
        Self::NarrowbandPulse(pulse)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::distributions::spectral::temporal_envelope::TempFlatTop;
    use uom::si::time::picosecond;

    #[test]
    fn invalid_parameters_are_refused() {
        for wavelength in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(
                NarrowbandPulse::new(nanometer!(wavelength), TemporalEnvelope::default()).is_err()
            );
        }
    }
    /// The setters take valid values; an invalid wavelength is refused and the old one kept.
    #[test]
    fn the_setters_keep_the_old_wavelength_on_an_invalid_one() -> OpmResult<()> {
        let envelope = TemporalEnvelope::from(TempFlatTop::default());
        let mut pulse = NarrowbandPulse::default();
        pulse.set_wavelength(nanometer!(1064.0))?;
        pulse.set_envelope(envelope.clone());
        assert!(pulse.set_wavelength(nanometer!(-1.0)).is_err());
        assert_eq!(pulse, NarrowbandPulse::new(nanometer!(1064.0), envelope)?);
        Ok(())
    }
    /// The pulse is one line with the whole share, sampled in time by its envelope.
    #[test]
    fn one_line_sampled_in_time_by_its_envelope() -> OpmResult<()> {
        let envelope =
            TemporalEnvelope::FlatTop(TempFlatTop::new(Time::new::<picosecond>(400.0), 4)?);
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), envelope.clone())?;
        assert_eq!(pulse.generate()?, vec![(nanometer!(1064.0), 1.0)]);
        assert_eq!(pulse.envelope_samples(), envelope.samples());
        Ok(())
    }
    /// A file cannot carry a pulse at a wavelength that is not positive, nor a broken envelope.
    #[test]
    fn a_hand_edited_file_cannot_smuggle_past_the_validation() {
        let valid = "(wavelength: 1.064e-6, envelope: FlatTop((duration: 1e-9, num_points: 3)))";
        assert!(ron::from_str::<NarrowbandPulse>(valid).is_ok());
        for ron in [
            "(wavelength: -1.064e-6, envelope: FlatTop((duration: 1e-9, num_points: 3)))",
            "(wavelength: 1.064e-6, envelope: FlatTop((duration: -1e-9, num_points: 3)))",
        ] {
            assert!(ron::from_str::<NarrowbandPulse>(ron).is_err(), "{ron}");
        }
    }
}
