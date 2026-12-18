#![warn(missing_docs)]
//! The pulse a [`PulseMonitor`](super::PulseMonitor) records: one sample per ray, and the
//! temporal profile binned from them.

use crate::{
    light::Rays,
    properties::Proptype,
    types::SiScalarSchema,
    utils::{math_utils::full_width_at_half_maximum, to_f64},
};
use num_traits::Zero;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::f64::{Energy, Length, Time};

/// One ray of a pulse: when it arrives, its wavelength and its energy.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct PulseSample {
    /// Arrival time of the ray.
    #[schemars(with = "SiScalarSchema")]
    pub time: Time,
    /// Wavelength of the ray.
    #[schemars(with = "SiScalarSchema")]
    pub wavelength: Length,
    /// Energy of the ray.
    #[schemars(with = "SiScalarSchema")]
    pub energy: Energy,
}

/// A pulse as the (λ, t) samples of its rays, the picture of a pulse in a ray model.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct PulseData {
    /// One sample per valid ray, in the order of the rays.
    pub samples: Vec<PulseSample>,
}

impl PulseData {
    /// Returns the energy of all samples.
    #[must_use]
    pub fn total_energy(&self) -> Energy {
        self.samples.iter().map(|s| s.energy).sum()
    }
    /// Returns the energy-weighted mean arrival time.
    ///
    /// # Returns
    ///
    /// `None` if the samples carry no positive energy.
    #[must_use]
    pub fn centroid(&self) -> Option<Time> {
        let total = self.total_energy();
        (total > Energy::zero()).then(|| {
            self.samples
                .iter()
                .map(|s| s.time * (s.energy / total).value)
                .sum()
        })
    }
    /// Returns the energy-weighted RMS spread of the arrival times around their centroid.
    ///
    /// # Returns
    ///
    /// `None` if the samples carry no positive energy.
    #[must_use]
    pub fn rms_duration(&self) -> Option<Time> {
        let centroid = self.centroid()?;
        let total = self.total_energy();
        let variance: f64 = self
            .samples
            .iter()
            .map(|s| (s.time - centroid).value.powi(2) * (s.energy / total).value)
            .sum();
        Some(Time::new::<uom::si::time::second>(variance.sqrt()))
    }
    /// Returns the temporal profile: the energy arriving in each of `bins` equal time bins between
    /// the earliest and the latest sample.
    ///
    /// # Arguments
    ///
    /// * `bins` - the number of time bins.
    ///
    /// # Returns
    ///
    /// `None` if there are no samples or `bins` is zero. If all samples arrive at once, the profile
    /// is a single bin at that time.
    #[must_use]
    pub fn time_profile(&self, bins: usize) -> Option<TimeProfile> {
        let first = self.samples.iter().map(|s| s.time).reduce(Time::min)?;
        let last = self.samples.iter().map(|s| s.time).reduce(Time::max)?;
        if bins == 0 {
            return None;
        }
        if last <= first {
            return Some(TimeProfile {
                bins: vec![(first, self.total_energy())],
            });
        }
        let width = (last - first) / to_f64(bins);
        let mut energies = vec![Energy::zero(); bins];
        for sample in &self.samples {
            let position = ((sample.time - first) / width).value;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let index = (position.floor() as usize).min(bins - 1);
            if let Some(energy) = energies.get_mut(index) {
                *energy += sample.energy;
            }
        }
        Some(TimeProfile {
            bins: energies
                .into_iter()
                .enumerate()
                .map(|(i, energy)| (first + width * (to_f64(i) + 0.5), energy))
                .collect(),
        })
    }
}

impl From<&Rays> for PulseData {
    /// Takes one sample from each valid ray.
    fn from(rays: &Rays) -> Self {
        Self {
            samples: rays
                .iter()
                .filter(|ray| ray.valid())
                .map(|ray| PulseSample {
                    time: ray.time(),
                    wavelength: ray.wavelength(),
                    energy: ray.energy(),
                })
                .collect(),
        }
    }
}

impl From<PulseData> for Proptype {
    fn from(value: PulseData) -> Self {
        Self::PulseData(value)
    }
}

/// The energy of a pulse over its arrival time, in equal bins.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct TimeProfile {
    /// The center time and the energy of each bin, in ascending time.
    #[schemars(with = "Vec<(SiScalarSchema, SiScalarSchema)>")]
    pub bins: Vec<(Time, Energy)>,
}

impl TimeProfile {
    /// Returns the full width at half maximum of the profile.
    ///
    /// It depends on the bin width: a pulse sampled at fewer distinct times than there are bins
    /// leaves empty bins between its samples.
    ///
    /// # Returns
    ///
    /// `None` for a profile of fewer than two bins or without energy.
    #[must_use]
    pub fn fwhm(&self) -> Option<Time> {
        let data: Vec<(f64, f64)> = self
            .bins
            .iter()
            .map(|(time, energy)| (time.value, energy.value))
            .collect();
        full_width_at_half_maximum(&data).map(Time::new::<uom::si::time::second>)
    }
}

impl From<TimeProfile> for Proptype {
    fn from(value: TimeProfile) -> Self {
        Self::TimeProfile(value)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{joule, nanometer};
    use approx::assert_relative_eq;
    use uom::si::time::picosecond;

    fn sample(ps: f64, energy: f64) -> PulseSample {
        PulseSample {
            time: Time::new::<picosecond>(ps),
            wavelength: nanometer!(800.0),
            energy: joule!(energy),
        }
    }
    /// Three samples by hand: 1 J at 0 ps, 2 J at 3 ps, 1 J at 6 ps.
    fn three_samples() -> PulseData {
        PulseData {
            samples: vec![sample(0.0, 1.0), sample(3.0, 2.0), sample(6.0, 1.0)],
        }
    }
    /// Energy 4 J, centroid 3 ps, variance (9 + 0 + 9)/4 ps², so the RMS duration is √4.5 ps.
    #[test]
    fn metrics_match_a_hand_calculation() {
        let pulse = three_samples();
        assert_relative_eq!(pulse.total_energy().value, 4.0);
        assert_relative_eq!(pulse.centroid().unwrap().get::<picosecond>(), 3.0);
        assert_relative_eq!(
            pulse.rms_duration().unwrap().get::<picosecond>(),
            4.5_f64.sqrt()
        );
    }
    #[test]
    fn a_pulse_without_energy_has_no_centroid_or_duration() {
        assert!(PulseData::default().centroid().is_none());
        assert!(PulseData::default().rms_duration().is_none());
        let dark = PulseData {
            samples: vec![sample(1.0, 0.0)],
        };
        assert!(dark.centroid().is_none());
    }
    /// Three bins of 2 ps over 0..6 ps: the last sample sits on the upper edge and falls into the
    /// last bin.
    #[test]
    fn the_profile_bins_energy_by_arrival_time() {
        let profile = three_samples().time_profile(3).unwrap();
        let expected = [(1.0, 1.0), (3.0, 2.0), (5.0, 1.0)];
        assert_eq!(profile.bins.len(), 3);
        for ((time, energy), (t, e)) in profile.bins.iter().zip(expected) {
            assert_relative_eq!(time.get::<picosecond>(), t);
            assert_relative_eq!(energy.value, e);
        }
    }
    /// Half maximum 1 J: the profile 1, 2, 1 J at 1, 3, 5 ps is at half maximum on both outer bins,
    /// so the width is 4 ps.
    #[test]
    fn the_fwhm_follows_from_the_profile() {
        let profile = three_samples().time_profile(3).unwrap();
        assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 4.0);
    }
    #[test]
    fn a_pulse_at_one_moment_is_a_single_bin() {
        let pulse = PulseData {
            samples: vec![sample(2.0, 1.0), sample(2.0, 3.0)],
        };
        let profile = pulse.time_profile(10).unwrap();
        assert_eq!(profile.bins.len(), 1);
        assert_relative_eq!(profile.bins[0].1.value, 4.0);
        assert!(profile.fwhm().is_none());
    }
    #[test]
    fn no_profile_without_samples_or_bins() {
        assert!(PulseData::default().time_profile(10).is_none());
        assert!(three_samples().time_profile(0).is_none());
    }
}
