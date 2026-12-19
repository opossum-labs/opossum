#![warn(missing_docs)]
//! The pulse a [`PulseMonitor`](super::PulseMonitor) records: one sample per ray.

use crate::{light::Rays, properties::Proptype, types::SiScalarSchema};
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
    /// Returns when the first ray arrives, or `None` if there are no samples.
    #[must_use]
    pub fn first_arrival(&self) -> Option<Time> {
        self.samples.iter().map(|s| s.time).reduce(Time::min)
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
    /// The first arrival is the earliest time, not that of the first sample.
    #[test]
    fn the_first_arrival_is_the_earliest_sample() {
        let pulse = PulseData {
            samples: vec![sample(3.0, 1.0), sample(1.0, 1.0), sample(2.0, 1.0)],
        };
        assert_eq!(pulse.first_arrival(), Some(Time::new::<picosecond>(1.0)));
        assert!(PulseData::default().first_arrival().is_none());
    }
}
