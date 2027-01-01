#![warn(missing_docs)]
//! The temporal profile of a pulse, its power over time, and the methods a
//! [`PulseMonitor`](super::PulseMonitor) builds it from its rays with.

use super::{
    beamlet::{OverlappingPaths, collect_beamlets},
    coherent_field::profile_from_coherent_field,
    footprint::Footprints,
    ray_tubes::profile_from_ray_tubes,
};
use crate::{
    light::Rays,
    properties::Proptype,
    types::SiScalarSchema,
    utils::{default_from_name::DefaultFromName, math_utils::full_width_at_half_maximum},
};
use num_traits::Zero;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt::Display;
use strum::EnumIter;
use uom::si::{
    f64::{Energy, Power, Time},
    ratio::percent,
    time::second,
};

/// The share of the energy that may be missing in the profile, or be wrong in it, before a note says
/// so. Weak rays at the edge of a beam, of whose spectra only a part is left, stay far below it.
const MAX_UNNOTED_SHARE: f64 = 0.01;

/// The power of a pulse over time, as points joined by straight lines.
///
/// A jump in power is two points at one time, so a profile of steps, as the ray tubes give it,
/// is kept exactly. How it is shown, and its FWHM measured, is its [`ProfileDisplay`].
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct TimeProfile {
    /// The time and the power of each point, in ascending time.
    #[schemars(with = "Vec<(SiScalarSchema, SiScalarSchema)>")]
    pub samples: Vec<(Time, Power)>,
    /// The points of the curve [`ProfileDisplay::Midpoints`] shows for a profile of steps. Empty if the
    /// samples form no steps, as those of a coherent field.
    #[serde(default)]
    #[schemars(with = "Vec<(SiScalarSchema, SiScalarSchema)>")]
    pub midpoints: Vec<(Time, Power)>,
    /// How the profile is shown and its FWHM measured.
    #[serde(default)]
    pub display: ProfileDisplay,
    /// When the first ray arrives, which a plot counts the time from. The profile begins a little
    /// earlier. Zero unless a [`PulseMonitor`](super::PulseMonitor) set it.
    #[serde(default = "Time::zero")]
    #[schemars(with = "SiScalarSchema")]
    pub first_arrival: Time,
}

/// How a temporal profile is shown and its FWHM measured.
#[derive(
    Default, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, EnumIter, JsonSchema,
)]
pub enum ProfileDisplay {
    /// The middles of the steps joined by straight lines, from zero at the start to zero at the
    /// end. Smoother, and closer to a smooth pulse; a sharp edge spreads over about one step.
    /// The light of each start position has a curve of its own, and the curves add up, so start
    /// positions that arrive slightly apart leave no stairs.
    /// The samples of a coherent field form no steps and are joined as they are.
    #[default]
    Midpoints,
    /// The points as they were computed: the steps of the ray tubes, or the samples of a
    /// coherent field.
    Exact,
}
impl Display for ProfileDisplay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Midpoints => write!(f, "Midpoints"),
            Self::Exact => write!(f, "Exact"),
        }
    }
}
impl DefaultFromName for ProfileDisplay {}
impl From<ProfileDisplay> for Proptype {
    fn from(value: ProfileDisplay) -> Self {
        Self::ProfileDisplay(value)
    }
}

/// How a pulse monitor builds the temporal profile from its rays.
///
/// Both methods add the power of light from different start positions or sources. They differ in
/// the light of one start position, its wavelengths and the paths they arrive over.
#[derive(
    Default, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, EnumIter, JsonSchema,
)]
pub enum ProfileMethod {
    /// Rebuild the field of each beamlet from the amplitudes and phases of its spectral samples.
    /// Right also near the Fourier limit and for interfering paths; needs a spectrum sampled finely
    /// enough for the chirp.
    #[default]
    Coherent,
    /// Add up power alone, without any phase: the energy of neighboring samples is spread between
    /// their arrival times, as in a ray tube. Cheap and right for strongly chirped pulses; wrong near
    /// the Fourier limit, and without interference.
    Incoherent,
}
impl ProfileMethod {
    /// Builds the temporal profile of the given rays with this method.
    #[must_use]
    pub fn profile(self, rays: &Rays) -> ProfileResult {
        match self {
            Self::Coherent => profile_from_coherent_field(rays),
            Self::Incoherent => profile_from_ray_tubes(rays),
        }
    }
    /// Returns the energy the interference adds to that of the given rays, as this method adds up
    /// their light. It is negative where light cancels.
    ///
    /// [`Incoherent`](Self::Incoherent) knows no interference. [`Coherent`](Self::Coherent) takes it
    /// from the rays, with the overlaps and phases of its profile but without its window in time, so
    /// it also counts beamlets that have no profile. Narrowband light interferes while its envelopes
    /// arrive together; light that arrives at a single instant has none and adds nothing.
    #[must_use]
    pub fn interference(self, rays: &Rays) -> Energy {
        if self == Self::Incoherent {
            return Energy::zero();
        }
        let (beamlets, _) = collect_beamlets(rays);
        let footprints = Footprints::from(&beamlets[..]);
        beamlets
            .iter()
            .flat_map(|beamlet| OverlappingPaths::of_beamlet(beamlet, &footprints))
            .map(|paths| paths.interference())
            .sum()
    }
}
impl Display for ProfileMethod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Coherent => write!(f, "Coherent"),
            Self::Incoherent => write!(f, "Incoherent"),
        }
    }
}
impl DefaultFromName for ProfileMethod {}
impl From<ProfileMethod> for Proptype {
    fn from(value: ProfileMethod) -> Self {
        Self::ProfileMethod(value)
    }
}

/// A temporal profile, if one could be built from the rays, and notes that qualify it or say why
/// there is none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileResult {
    /// The profile, or `None` if the rays do not allow one.
    pub profile: Option<TimeProfile>,
    /// Notes for the report.
    pub notes: Vec<String>,
}

/// Returns the share of `part` in the energy `total` in percent, if it is large enough for a note (see
/// [`MAX_UNNOTED_SHARE`]).
pub(super) fn noted_share(part: Energy, total: Energy) -> Option<f64> {
    (part > MAX_UNNOTED_SHARE * total).then(|| (part / total).get::<percent>())
}
impl TimeProfile {
    /// Returns the points of the profile as its [`ProfileDisplay`] shows them: the
    /// [`midpoints`](Self::midpoints) of a profile of steps, or else its samples.
    #[must_use]
    pub fn displayed(&self) -> &[(Time, Power)] {
        if self.display == ProfileDisplay::Midpoints && !self.midpoints.is_empty() {
            &self.midpoints
        } else {
            &self.samples
        }
    }
    /// Returns the middle of each step of a profile of steps, between its first and its last point.
    pub(super) fn middles_of_steps(&self) -> Vec<(Time, Power)> {
        let middles = self
            .steps()
            .map(|(from, to, power)| ((from + to) / 2.0, power));
        let (first, last) = (self.samples.first(), self.samples.last());
        first
            .copied()
            .into_iter()
            .chain(middles)
            .chain(last.copied())
            .collect()
    }
    /// Returns the start, the end and the power of each step of a profile of steps, in ascending
    /// time.
    fn steps(&self) -> impl Iterator<Item = (Time, Time, Power)> {
        self.samples
            .iter()
            .zip(self.samples.iter().skip(1))
            .filter(|((from, _), (to, _))| from < to)
            .map(|((from, power), (to, _))| (*from, *to, *power))
    }
    /// Returns the stretches of time over which two profiles of steps both have a constant power: the
    /// start, the end and both powers of each, in ascending time.
    ///
    /// # Arguments
    ///
    /// * `other` - the other profile of steps.
    pub(super) fn common_steps(&self, other: &Self) -> Vec<(Time, Time, Power, Power)> {
        let (mut steps, mut other_steps) = (self.steps(), other.steps());
        let (mut a, mut b) = (steps.next(), other_steps.next());
        let mut common = Vec::new();
        while let (Some((from_a, to_a, power_a)), Some((from_b, to_b, power_b))) = (a, b) {
            let (from, to) = (from_a.max(from_b), to_a.min(to_b));
            if from < to {
                common.push((from, to, power_a, power_b));
            }
            if to_a < to_b {
                a = steps.next();
            } else {
                b = other_steps.next();
            }
        }
        common
    }
    /// Returns the energy two profiles of steps have in common: the integral of the lower of both
    /// powers over time.
    ///
    /// # Arguments
    ///
    /// * `other` - the other profile of steps.
    pub(super) fn shared_energy(&self, other: &Self) -> Energy {
        self.common_steps(other)
            .into_iter()
            .map(|(from, to, power, other)| power.min(other) * (to - from))
            .sum()
    }
    /// Returns the full width at half maximum of the profile as its [`ProfileDisplay`] shows it
    /// (see [`displayed`](Self::displayed)).
    ///
    /// # Returns
    ///
    /// `None` for a profile of fewer than two points or without power.
    #[must_use]
    pub fn fwhm(&self) -> Option<Time> {
        let data: Vec<(f64, f64)> = self
            .displayed()
            .iter()
            .map(|(time, power)| (time.value, power.value))
            .collect();
        full_width_at_half_maximum(&data).map(Time::new::<second>)
    }
    /// Returns the RMS duration of the profile: the spread of its power over time about the
    /// centroid of the power. Near the Fourier limit it is longer than the spread of the arrival
    /// times of the rays, which is zero for a pulse without chirp.
    ///
    /// It is taken from the points as they were computed, whatever the [`ProfileDisplay`], since
    /// the midpoints do not keep the energy of each step. Weak tails count strongly: a spectrum cut
    /// off at high power gives the pulse tails that reach over the whole profile.
    ///
    /// # Returns
    ///
    /// `None` for a profile without energy.
    #[must_use]
    pub fn rms_duration(&self) -> Option<Time> {
        let centroid = self.centroid()?.value;
        let variance = self.mean(|t| (t - centroid).powi(2))?;
        Some(Time::new::<second>(variance.sqrt()))
    }
    /// Returns the centroid of the power over time, taken from the points as they were computed,
    /// whatever the [`ProfileDisplay`].
    ///
    /// # Returns
    ///
    /// `None` for a profile without energy.
    #[must_use]
    pub fn centroid(&self) -> Option<Time> {
        self.mean(|t| t).map(Time::new::<second>)
    }
    /// Returns the mean of `weight`, a polynomial of at most second order in the time in seconds,
    /// over the power, or `None` for a profile without energy.
    fn mean(&self, weight: impl Fn(f64) -> f64) -> Option<f64> {
        // Simpson's rule is exact here: the power is linear and the weight at most quadratic.
        let integral = |weight: &dyn Fn(f64) -> f64| -> f64 {
            self.samples
                .iter()
                .zip(self.samples.iter().skip(1))
                .map(|((from, p_from), (to, p_to))| {
                    let (from, p_from, to, p_to) = (from.value, p_from.value, to.value, p_to.value);
                    let middle = 2.0 * (p_from + p_to) * weight(f64::midpoint(from, to));
                    let ends = p_from.mul_add(weight(from), p_to * weight(to));
                    (to - from) / 6.0 * (middle + ends)
                })
                .sum()
        };
        let energy = integral(&|_| 1.0);
        (energy > 0.0).then(|| integral(&weight) / energy)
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
    use approx::assert_relative_eq;
    use uom::si::power::watt;
    use uom::si::time::picosecond;

    /// Steps of 1 W from 0 to 2 ps and 3 W from 2 to 3 ps. As steps the points stay as they are;
    /// as midpoints the curve runs from zero at 0 ps through 1 W at 1 ps and 3 W at 2.5 ps to zero
    /// at 3 ps.
    #[test]
    fn the_midpoints_join_the_middles_of_the_steps() {
        let points = |list: &[(f64, f64)]| -> Vec<(Time, Power)> {
            list.iter()
                .map(|(ps, w)| (Time::new::<picosecond>(*ps), Power::new::<watt>(*w)))
                .collect()
        };
        let steps = points(&[
            (0.0, 0.0),
            (0.0, 1.0),
            (2.0, 1.0),
            (2.0, 3.0),
            (3.0, 3.0),
            (3.0, 0.0),
        ]);
        let mut profile = TimeProfile {
            samples: steps.clone(),
            display: ProfileDisplay::Exact,
            ..TimeProfile::default()
        };
        profile.midpoints = profile.middles_of_steps();
        assert_eq!(profile.displayed(), steps);
        profile.display = ProfileDisplay::Midpoints;
        let expected = points(&[(0.0, 0.0), (1.0, 1.0), (2.5, 3.0), (3.0, 0.0)]);
        for ((time, power), (t, p)) in profile.displayed().iter().zip(&expected) {
            assert_relative_eq!(time.value, t.value, max_relative = 1e-12);
            assert_relative_eq!(power.value, p.value);
        }
        assert_eq!(profile.displayed().len(), expected.len());
    }
    /// The samples of a smooth field form no steps: they are shown as they are in either display.
    /// Their middles would cut the peak of 4 W down to 3 W.
    #[test]
    fn the_midpoints_keep_the_samples_of_a_smooth_curve() {
        let mut profile = TimeProfile {
            samples: [(0.0, 0.0), (1.0, 1.0), (2.0, 4.0), (3.0, 2.0), (4.0, 0.0)]
                .into_iter()
                .map(|(ps, w)| (Time::new::<picosecond>(ps), Power::new::<watt>(w)))
                .collect(),
            display: ProfileDisplay::Exact,
            ..TimeProfile::default()
        };
        for display in [ProfileDisplay::Exact, ProfileDisplay::Midpoints] {
            profile.display = display;
            assert_eq!(profile.displayed(), profile.samples);
        }
    }
    /// The variance of a step of length 6 ps is 6²/12 ps², that of a triangle of half-width 3 ps is
    /// 3²/6 ps², wherever they lie. Both have their centroid in their middle, at 8 ps. It is the same
    /// in either display, though the step is shown as a triangle by its midpoint.
    #[test]
    fn the_centroid_and_the_rms_duration_follow_from_the_profile() {
        let step = [(5.0, 0.0), (5.0, 2.0), (11.0, 2.0), (11.0, 0.0)];
        let triangle = [(5.0, 0.0), (8.0, 2.0), (11.0, 0.0)];
        for (points, variance) in [(&step[..], 3.0_f64), (&triangle[..], 1.5)] {
            for display in [ProfileDisplay::Exact, ProfileDisplay::Midpoints] {
                let mut profile = TimeProfile {
                    samples: points
                        .iter()
                        .map(|&(ps, w)| (Time::new::<picosecond>(ps), Power::new::<watt>(w)))
                        .collect(),
                    display,
                    ..TimeProfile::default()
                };
                profile.midpoints = profile.middles_of_steps();
                assert_relative_eq!(
                    profile.rms_duration().unwrap().get::<picosecond>(),
                    variance.sqrt(),
                    max_relative = 1e-12
                );
                assert_relative_eq!(
                    profile.centroid().unwrap().get::<picosecond>(),
                    8.0,
                    max_relative = 1e-12
                );
            }
        }
        assert!(TimeProfile::default().rms_duration().is_none());
        let dark = TimeProfile {
            samples: [0.0, 1.0]
                .map(|ps| (Time::new::<picosecond>(ps), Power::zero()))
                .to_vec(),
            ..TimeProfile::default()
        };
        assert!(dark.rms_duration().is_none());
        assert!(dark.centroid().is_none());
    }
    /// Half maximum 1 W: the points 1, 2, 1 W at 1, 3, 5 ps are at half maximum on both outer
    /// points, so the width is 4 ps in either display.
    #[test]
    fn the_fwhm_follows_from_the_profile() {
        let mut profile = TimeProfile {
            samples: [(1.0, 1.0), (3.0, 2.0), (5.0, 1.0)]
                .into_iter()
                .map(|(ps, w)| (Time::new::<picosecond>(ps), Power::new::<watt>(w)))
                .collect(),
            display: ProfileDisplay::Exact,
            ..TimeProfile::default()
        };
        assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 4.0);
        profile.display = ProfileDisplay::Midpoints;
        assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 4.0);
        assert!(TimeProfile::default().fwhm().is_none());
    }
}
