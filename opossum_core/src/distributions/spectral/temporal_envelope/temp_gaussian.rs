//! A Gaussian or super-Gaussian envelope in time.
use kahan::KahanSummator;
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{
    f64::Time,
    time::{nanosecond, second},
};

use crate::{
    error::OpmResult,
    generic_validators::{AllNormal, AllNotZero, AllPositive},
    types::SiScalarSchema,
    utils::{math_distribution_functions::gaussian, to_f64},
    validated, validated_type,
};

/// A Gaussian envelope in time, or a super-Gaussian one for a power above 1.
///
/// The envelope is sampled at the centers of `num_points` equal bins over twice its FWHM on
/// either side of its center at time zero; each sample carries the envelope's value there, all
/// shares together add up to 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
pub struct TempGaussian {
    /// Full width at half maximum of the envelope.
    #[schemars(with = "SiScalarSchema")]
    fwhm: validated_type!(Time, AllPositive && AllNormal),
    /// Power of the envelope: 1 for a Gaussian, larger for a flatter super-Gaussian.
    #[schemars(with = "f64")]
    power: validated_type!(f64, AllPositive && AllNormal),
    /// Number of samples in time.
    #[schemars(with = "usize")]
    num_points: validated_type!(usize, AllNotZero),
}

impl TempGaussian {
    /// Creates a Gaussian envelope.
    ///
    /// # Arguments
    ///
    /// * `fwhm` - the full width at half maximum.
    /// * `power` - 1 for a Gaussian, larger for a super-Gaussian.
    /// * `num_points` - the number of samples in time.
    ///
    /// # Errors
    ///
    /// This function returns an error if the FWHM or the power is not positive and finite, or if
    /// the number of samples is zero.
    pub fn new(fwhm: Time, power: f64, num_points: usize) -> OpmResult<Self> {
        Ok(Self {
            fwhm: validated!(fwhm, AllPositive && AllNormal)?,
            power: validated!(power, AllPositive && AllNormal)?,
            num_points: validated!(num_points, AllNotZero)?,
        })
    }
    /// Returns the full width at half maximum of the envelope.
    #[must_use]
    pub const fn fwhm(&self) -> Time {
        *self.fwhm.get()
    }
    /// Returns the power of the envelope.
    #[must_use]
    pub const fn power(&self) -> f64 {
        *self.power.get()
    }
    /// Returns the number of samples in time.
    #[must_use]
    pub const fn num_points(&self) -> usize {
        *self.num_points.get()
    }
    /// Sets the full width at half maximum of the envelope.
    ///
    /// # Errors
    ///
    /// This function returns an error, and keeps the old value, if the FWHM is not positive and
    /// finite.
    pub fn set_fwhm(&mut self, fwhm: Time) -> OpmResult<()> {
        self.fwhm.set(fwhm)?;
        Ok(())
    }
    /// Sets the power of the envelope.
    ///
    /// # Errors
    ///
    /// This function returns an error, and keeps the old value, if the power is not positive and
    /// finite.
    pub fn set_power(&mut self, power: f64) -> OpmResult<()> {
        self.power.set(power)?;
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
    /// Returns the samples of this envelope: their times and their shares of the energy.
    #[must_use]
    pub fn samples(&self) -> Vec<(Time, f64)> {
        let fwhm = self.fwhm().value;
        let n = to_f64(self.num_points());
        let times: Vec<f64> = (0..self.num_points())
            .map(|i| 4.0 * fwhm * ((to_f64(i) + 0.5) / n - 0.5))
            .collect();
        let values = gaussian(&times, 0.0, fwhm, self.power());
        let sum: f64 = values.iter().kahan_sum().sum();
        times
            .iter()
            .zip(values)
            .map(|(t, v)| (Time::new::<second>(*t), v / sum))
            .collect()
    }
}

impl Default for TempGaussian {
    /// A Gaussian of 1 ns FWHM in 21 samples.
    fn default() -> Self {
        Self {
            fwhm: validated!(Time::new::<nanosecond>(1.0), AllPositive && AllNormal).unwrap(),
            power: validated!(1.0, AllPositive && AllNormal).unwrap(),
            num_points: validated!(21_usize, AllNotZero).unwrap(),
        }
    }
}

impl From<TempGaussian> for super::TemporalEnvelope {
    fn from(gaussian: TempGaussian) -> Self {
        Self::Gaussian(gaussian)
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
        assert!(TempGaussian::new(ps * 0.0, 1.0, 10).is_err());
        assert!(TempGaussian::new(ps * -1.0, 1.0, 10).is_err());
        assert!(TempGaussian::new(ps * f64::NAN, 1.0, 10).is_err());
        assert!(TempGaussian::new(ps, 0.0, 10).is_err());
        assert!(TempGaussian::new(ps, 1.0, 0).is_err());
    }
    /// A setter takes a valid value and refuses an invalid one, keeping the old value.
    #[test]
    fn the_setters_keep_the_old_value_on_an_invalid_one() -> OpmResult<()> {
        let ps = Time::new::<picosecond>(1.0);
        let mut envelope = TempGaussian::default();
        envelope.set_fwhm(ps * 300.0)?;
        envelope.set_power(2.0)?;
        envelope.set_num_points(5)?;
        assert!(envelope.set_fwhm(ps * -1.0).is_err());
        assert!(envelope.set_power(f64::NAN).is_err());
        assert!(envelope.set_num_points(0).is_err());
        assert_eq!(envelope, TempGaussian::new(ps * 300.0, 2.0, 5)?);
        Ok(())
    }
    #[test]
    fn the_shares_add_up_to_one_around_time_zero() -> OpmResult<()> {
        let samples = TempGaussian::new(Time::new::<picosecond>(300.0), 1.0, 41)?.samples();
        assert_eq!(samples.len(), 41);
        let total: f64 = samples.iter().map(|(_, w)| w).sum();
        assert_relative_eq!(total, 1.0, epsilon = 1e-14);
        let centroid: f64 = samples.iter().map(|(t, w)| t.value * w).sum();
        assert!(centroid.abs() < 1e-24, "centroid {centroid}");
        Ok(())
    }
    /// The RMS duration of the samples settles as they get denser, close to
    /// sigma = FWHM / (2 sqrt(2 ln 2)). What remains, about 3e-5, is the envelope cut off at
    /// twice the FWHM (4.7 sigma), not the sampling.
    #[test]
    fn the_rms_duration_settles_at_the_gaussian_sigma() -> OpmResult<()> {
        let fwhm = Time::new::<picosecond>(300.0);
        let sigma = fwhm.value / (2.0 * (2.0 * 2.0_f64.ln()).sqrt());
        let rms_error = |n: usize| -> OpmResult<f64> {
            let samples = TempGaussian::new(fwhm, 1.0, n)?.samples();
            let variance: f64 = samples.iter().map(|(t, w)| t.value.powi(2) * w).sum();
            Ok(variance.sqrt() / sigma - 1.0)
        };
        let coarse_step = (rms_error(41)? - rms_error(11)?).abs();
        let fine_step = (rms_error(401)? - rms_error(101)?).abs();
        assert!(fine_step < coarse_step, "{coarse_step} then {fine_step}");
        let limit = rms_error(401)?;
        assert!(limit.abs() < 3e-5, "{limit}");
        Ok(())
    }
}
