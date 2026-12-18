//! A flat envelope in time.
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{f64::Time, time::nanosecond};

use crate::{
    error::OpmResult,
    generic_validators::{AllNormal, AllNotZero, AllPositive},
    types::SiScalarSchema,
    utils::to_f64,
    validated, validated_type,
};

/// A pulse of constant power over its duration, centered at time zero.
///
/// It is sampled at the centers of `num_points` equal bins over its duration, each with the same
/// share of the energy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
pub struct TempFlatTop {
    /// Duration of the pulse.
    #[schemars(with = "SiScalarSchema")]
    duration: validated_type!(Time, AllPositive && AllNormal),
    /// Number of samples in time.
    #[schemars(with = "usize")]
    num_points: validated_type!(usize, AllNotZero),
}

impl TempFlatTop {
    /// Creates a flat envelope.
    ///
    /// # Arguments
    ///
    /// * `duration` - the duration of the pulse.
    /// * `num_points` - the number of samples in time.
    ///
    /// # Errors
    ///
    /// This function returns an error if the duration is not positive and finite, or if the
    /// number of samples is zero.
    pub fn new(duration: Time, num_points: usize) -> OpmResult<Self> {
        Ok(Self {
            duration: validated!(duration, AllPositive && AllNormal)?,
            num_points: validated!(num_points, AllNotZero)?,
        })
    }
    /// Returns the duration of the pulse.
    #[must_use]
    pub const fn duration(&self) -> Time {
        *self.duration.get()
    }
    /// Returns the number of samples in time.
    #[must_use]
    pub const fn num_points(&self) -> usize {
        *self.num_points.get()
    }
    /// Sets the duration of the pulse.
    ///
    /// # Errors
    ///
    /// This function returns an error, and keeps the old value, if the duration is not positive
    /// and finite.
    pub fn set_duration(&mut self, duration: Time) -> OpmResult<()> {
        self.duration.set(duration)?;
        Ok(())
    }
    /// Sets the number of samples in time.
    ///
    /// # Errors
    ///
    /// This function returns an error, and keeps the old value, if the number is zero.
    pub fn set_num_points(&mut self, num_points: usize) -> OpmResult<()> {
        self.num_points.set(num_points)?;
        Ok(())
    }
    /// Returns the samples of this envelope: their times and their equal shares of the energy.
    #[must_use]
    pub fn samples(&self) -> Vec<(Time, f64)> {
        let n = to_f64(self.num_points());
        (0..self.num_points())
            .map(|i| (self.duration() * ((to_f64(i) + 0.5) / n - 0.5), 1.0 / n))
            .collect()
    }
}

impl Default for TempFlatTop {
    /// A flat top of 1 ns in 20 samples.
    fn default() -> Self {
        Self {
            duration: validated!(Time::new::<nanosecond>(1.0), AllPositive && AllNormal).unwrap(),
            num_points: validated!(20_usize, AllNotZero).unwrap(),
        }
    }
}

impl From<TempFlatTop> for super::TemporalEnvelope {
    fn from(flat_top: TempFlatTop) -> Self {
        Self::FlatTop(flat_top)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use approx::assert_relative_eq;
    use uom::si::time::picosecond;

    #[test]
    fn invalid_parameters_are_refused() {
        let ps = Time::new::<picosecond>(1.0);
        assert!(TempFlatTop::new(ps * 0.0, 10).is_err());
        assert!(TempFlatTop::new(ps * f64::INFINITY, 10).is_err());
        assert!(TempFlatTop::new(ps, 0).is_err());
    }
    /// A setter takes a valid value and refuses an invalid one, keeping the old value.
    #[test]
    fn the_setters_keep_the_old_value_on_an_invalid_one() -> OpmResult<()> {
        let ps = Time::new::<picosecond>(1.0);
        let mut envelope = TempFlatTop::default();
        envelope.set_duration(ps * 400.0)?;
        envelope.set_num_points(4)?;
        assert!(envelope.set_duration(ps * f64::INFINITY).is_err());
        assert!(envelope.set_num_points(0).is_err());
        assert_eq!(envelope, TempFlatTop::new(ps * 400.0, 4)?);
        Ok(())
    }
    /// Four samples over 400 ps sit at -150, -50, 50 and 150 ps with a quarter each.
    #[test]
    fn the_samples_tile_the_duration_evenly() -> OpmResult<()> {
        let samples = TempFlatTop::new(Time::new::<picosecond>(400.0), 4)?.samples();
        let expected = [-150.0, -50.0, 50.0, 150.0];
        assert_eq!(samples.len(), 4);
        for ((t, w), e) in samples.iter().zip(expected) {
            assert_relative_eq!(t.get::<picosecond>(), e, epsilon = 1e-9);
            assert_relative_eq!(*w, 0.25);
        }
        Ok(())
    }
}
