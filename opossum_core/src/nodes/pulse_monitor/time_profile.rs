#![warn(missing_docs)]
//! The temporal profile of a pulse, its power over time, and how a
//! [`PulseMonitor`](super::PulseMonitor) builds it from its rays.

use std::{collections::HashMap, f64::consts::PI, fmt::Display};

use super::{
    chirp_z::ChirpZPlanner,
    footprint::{Doubt, Footprints, MIN_OVERLAP, Overlap},
};
use crate::{
    distributions::spectral::SpecDistType,
    light::{Rays, SourceSample, lightdata::ray_data_source::RayDataSource},
    properties::Proptype,
    types::SiScalarSchema,
    utils::{
        default_from_name::DefaultFromName, math_utils::full_width_at_half_maximum,
        physical_constants::speed_of_light_in_vacuum, to_f64,
    },
};
use itertools::{EitherOrBoth, Itertools};
use nalgebra::{Complex, Point3, Vector3};
use num_traits::Zero;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::EnumIter;
use uom::si::{
    angle::radian,
    angular_velocity::radian_per_second,
    energy::joule,
    f64::{Angle, AngularVelocity, Energy, Length, Power, Time},
    power::watt,
    ratio::percent,
    time::second,
};
use uuid::Uuid;

/// The stretch, the product `2·σ_t·σ_ω` of a beamlet, below which its ray tubes are not valid: the
/// stretch is 1 for a Fourier-limited Gaussian pulse.
const MIN_STRETCH: f64 = 10.0;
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
    /// Rebuild the field of each beamlet from the amplitudes and phases of its spectral samples
    /// (see [`TimeProfile::from_coherent_field`]). Right also near the Fourier limit and for
    /// interfering paths; needs a spectrum sampled finely enough for the chirp.
    #[default]
    Coherent,
    /// Add up power alone, without any phase: the energy of neighboring samples is spread between
    /// their arrival times, as in a ray tube (see [`TimeProfile::from_ray_tubes`]). Cheap and
    /// right for strongly chirped pulses; wrong near the Fourier limit, and without interference.
    Incoherent,
}
impl ProfileMethod {
    /// Builds the temporal profile of the given rays with this method.
    #[must_use]
    pub fn profile(self, rays: &Rays) -> ProfileResult {
        match self {
            Self::Coherent => TimeProfile::from_coherent_field(rays),
            Self::Incoherent => TimeProfile::from_ray_tubes(rays),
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
        let mut interference = Energy::zero();
        for beamlet in &beamlets {
            for paths in overlapping_paths(beamlet, &footprints) {
                interference += if one_frequency(beamlet) {
                    let pairs = interfering_envelopes(&paths, &footprints);
                    pairs.iter().map(InterferingPair::energy).sum()
                } else {
                    interference_of_paths(&paths, &footprints)
                };
            }
        }
        interference
    }
    /// Returns why this method gives no temporal profile for the light of `source`, as far as its
    /// definition tells, so an editor can say so before an analysis runs.
    ///
    /// # Returns
    ///
    /// The reason, or `None` if the method suits the source. Whether the spectrum is sampled
    /// finely enough only shows at the monitor, whose report then says so.
    #[must_use]
    pub fn reason_against(self, source: &RayDataSource) -> Option<&'static str> {
        let lines = match source.get_spectral_distribution_type() {
            None => return Some("raw and image rays do not know their place in the source"),
            Some(SpecDistType::LaserLines(lines)) => lines,
            Some(_) => return None,
        };
        if lines.lines().len() == 1 {
            return Some("a single laser line has no duration; a narrowband pulse has one");
        }
        (self == Self::Coherent).then_some(
            "its laser lines are no continuous spectrum; the profile method 'Incoherent' can use \
             them",
        )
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

/// One ray of a beamlet: its place in the beamlet and what the profile reads from it.
pub(super) struct BeamletSample {
    pub(super) tag: SourceSample,
    pub(super) position: Point3<Length>,
    /// The direction of the ray times the refractive index: how fast its optical path grows along
    /// each axis.
    index_direction: Vector3<f64>,
    /// Arrival time, the group delay.
    time: Time,
    /// Optical path over the speed of light.
    phase_delay: Time,
    /// Phase the surfaces added beside the optical path.
    surface_phase: Angle,
    pub(super) energy: Energy,
    /// Angular frequency.
    omega: AngularVelocity,
}
impl BeamletSample {
    /// Returns the phase delay of this ray at another point near it: a ray stands for a piece of a
    /// plane wave, whose phase is the same all over the plane across its direction.
    fn phase_delay_at(&self, point: &Point3<Length>) -> Time {
        let aside = point - self.position;
        let direction = self.index_direction;
        let path = aside.x * direction.x + aside.y * direction.y + aside.z * direction.z;
        self.phase_delay + path / speed_of_light_in_vacuum()
    }
    /// Returns the phase of this ray against another one of the same frequency, at a point near both.
    fn phase_against(&self, other: &Self, point: &Point3<Length>) -> Angle {
        let delay = self.phase_delay_at(point) - other.phase_delay_at(point);
        let of_paths = Angle::new::<radian>((self.omega * delay).value);
        of_paths + self.surface_phase - other.surface_phase
    }
}

/// The interference of two paths of a narrowband beamlet.
struct InterferingPair {
    /// What the interference adds to the power of both paths, and where it takes light away.
    pieces: Vec<TubePiece>,
    /// The energy that arrives together over both paths: the integral of the lower power over time.
    shared: Energy,
    /// Why the overlap of both paths is not certain, if it is not.
    doubt: Option<Doubt>,
}
impl InterferingPair {
    /// Returns the energy the interference adds. It is negative where light cancels.
    fn energy(&self) -> Energy {
        self.pieces.iter().map(|piece| piece.energy).sum()
    }
}

/// A piece of energy spread evenly between two times. Interference that takes light away has a
/// negative energy.
struct TubePiece {
    from: Time,
    to: Time,
    energy: Energy,
}

/// The part of one ray in the field of its beamlet.
struct FieldTerm {
    /// Its place on the frequency grid of the beamlet.
    place: usize,
    /// Angular frequency.
    omega: AngularVelocity,
    /// Optical path to the common point of the beamlet over the speed of light.
    phase_delay: Time,
    /// Phase the surfaces added beside the optical path.
    surface_phase: Angle,
    /// Amplitude in √W, a unit `uom` cannot express.
    amplitude: f64,
}

/// The fields of one beamlet over the paths that overlap, rebuilt from its spectral samples on one
/// frequency grid, and the window of time they are evaluated in.
struct CoherentBeamlet {
    /// For each path the part of each ray in its field.
    paths: Vec<Vec<FieldTerm>>,
    /// For each pair of paths, by their index, how far their beams overlap.
    overlaps: Vec<(usize, usize, Overlap)>,
    /// The number of places on the frequency grid.
    places: usize,
    /// The spacing of the frequency grid from one place to the next, negative if the frequency falls.
    spacing: AngularVelocity,
    /// Start of the window.
    from: Time,
    /// End of the window.
    to: Time,
    /// The time step that samples the field.
    step: Time,
}

/// Why a beamlet has no coherent field.
enum Unfit {
    /// Its samples do not lie on one equidistant frequency grid.
    OffGrid,
    /// Its spectrum is narrower than the spacing of its frequency grid can resolve.
    Unresolved,
    /// Its pulse is longer than the period of its frequency grid; it needs this many samples.
    Aliased(usize),
}

/// The energy of the beamlets that have no coherent field, by the reason (see [`Unfit`]).
#[derive(Default)]
struct UnfitLight {
    off_grid: Energy,
    unresolved: Energy,
    aliased: Energy,
    /// The number of samples the longest aliased pulse needs.
    needed: usize,
    /// Whether some of the aliased light arrives over several paths.
    aliased_paths: bool,
}
impl UnfitLight {
    /// Adds the light of a beamlet.
    ///
    /// # Arguments
    ///
    /// * `energy` - the energy of the beamlet.
    /// * `reason` - why it has no coherent field.
    /// * `has_several_paths` - whether it arrives over several paths.
    fn add(&mut self, energy: Energy, reason: &Unfit, has_several_paths: bool) {
        match reason {
            Unfit::OffGrid => self.off_grid += energy,
            Unfit::Unresolved => self.unresolved += energy,
            Unfit::Aliased(samples) => {
                self.aliased += energy;
                self.needed = self.needed.max(*samples);
                self.aliased_paths |= has_several_paths;
            }
        }
    }
    /// Returns a note for each reason that leaves out a large enough share of the energy `total` of
    /// all light (see [`noted_share`]).
    fn notes(&self, total: Energy) -> impl Iterator<Item = String> {
        let off_grid = noted_share(self.off_grid, total).map(|share| {
            format!(
                "{share:.1} % of the energy is not sampled on one equidistant frequency grid, as \
                 laser lines are not, and is left out of the coherent profile."
            )
        });
        let unresolved = noted_share(self.unresolved, total).map(|share| {
            format!(
                "{share:.1} % of the energy belongs to pulses with nearly all their light in one \
                 spectral sample, so their duration is unknown. It is left out of the coherent \
                 profile; it needs a finer sampled spectrum."
            )
        });
        let aliased = noted_share(self.aliased, total).map(|share| {
            let of_energy = if self.aliased_paths {
                " Some of it arrives over several paths, whose interference may be sampled too \
                 coarsely as well, so the total energy may be wrong."
            } else {
                ""
            };
            let needed = self.needed;
            format!(
                "{share:.1} % of the energy is chirped too strongly for its spectral sampling: the \
                 pulse is longer than the period 2π/δω of the frequency grid. It is left out of the \
                 coherent profile; it needs at least {needed} spectral samples, or the profile \
                 method 'Incoherent'.{of_energy}"
            )
        });
        [off_grid, unresolved, aliased].into_iter().flatten()
    }
}

/// The spread of a frequency grid, a relative deviation of a sample from its grid frequency
/// beyond which the samples are not on one grid.
const GRID_TOLERANCE: f64 = 1e-6;
/// The RMS width `σ_ω` of a spectrum, in spacings δω of its grid, below which it is not resolved. A
/// sample that holds the share p of the energy leaves `σ_ω² ≥ p·(1 − p)·δω²`, so below a quarter
/// one sample holds more than 93 %, and `σ_ω` says nothing about the duration of the pulse.
const MIN_SPECTRAL_WIDTH: f64 = 0.25;
/// How many Fourier-limited RMS durations, `1/(2·σ_ω)`, the window of a coherent field reaches
/// beyond its earliest and its latest group delay: a Gaussian pulse keeps all but e^(−32) of its
/// energy.
const WINDOW_MARGIN: f64 = 8.0;
/// The share of the energy of the rays below which their light cancels: what is left is rounding.
/// The phase of an optical path L errs by 2π·L/λ times 2^(−53) at each of some ten roundings, 1e-6 rad
/// for 100 m, and the light left by its square.
const MIN_BRIGHTNESS: f64 = 1e-12;
/// The share of their arrival time by which rays that arrive together may differ: each rounding errs
/// by up to 2^(−53) ≈ 1.1e-16 of the time, and some ten of them at each of a hundred surfaces add
/// up to 1e-13. After a path of 100 m this is 3e-20 s, the time light takes for 0.01 nm.
const TIME_ROUNDING: f64 = 1e-13;
/// How many time samples a coherent field gets per 2π/Δω, Δω the span of its frequency grid.
const OVERSAMPLING: f64 = 8.0;
/// The number of parts the fields of all beamlets are summed up in, at the same time. It does not go
/// by the number of threads: the order of a sum changes its last digits, and the profile shall be
/// the same on every machine. Each part keeps a profile of its own in memory.
const PARALLEL_PARTS: usize = 64;

impl TimeProfile {
    /// Returns the points of the profile as its [`ProfileDisplay`] shows them.
    ///
    /// For [`ProfileDisplay::Midpoints`] the middle of every step, a stretch of constant power
    /// between two points of different times, replaces its two ends. The first and the last point
    /// stay, and so do points that bound no step, as the samples of a field.
    #[must_use]
    pub fn displayed(&self) -> Vec<(Time, Power)> {
        if self.display == ProfileDisplay::Exact {
            return self.samples.clone();
        }
        let mut shown = Vec::with_capacity(self.samples.len());
        let mut ends_step = false;
        for (index, &(time, power)) in self.samples.iter().enumerate() {
            let next = self.samples.get(index + 1);
            let step_end = next.filter(|(t, p)| time < *t && power == *p);
            let is_outer = index == 0 || next.is_none();
            if is_outer || !(ends_step || step_end.is_some()) {
                shown.push((time, power));
            }
            if let Some((end, _)) = step_end {
                shown.push(((time + *end) / 2.0, power));
            }
            ends_step = step_end.is_some();
        }
        shown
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
    fn common_steps(&self, other: &Self) -> Vec<(Time, Time, Power, Power)> {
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
    fn shared_energy(&self, other: &Self) -> Energy {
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
    /// Builds the temporal profile from 1D ray tubes.
    ///
    /// The rays of a beamlet, those a source sent out from one position, are ordered by their
    /// sample in the source (see [`SourceSample`](crate::light::SourceSample)). Between two
    /// neighboring samples lies a tube: half the energy of each is spread evenly between their
    /// arrival times, so the power is high where the rays arrive close together. The end samples
    /// spread their outer half over half a tube beyond them. Tubes that fold back in time add up.
    /// A gap in the samples, where rays were lost, ends a chain of tubes.
    ///
    /// A tube joins only rays that took the same path (see [`LightPath`](crate::light::LightPath)).
    /// The paths of a beamlet add up in power. Where their beams overlap and arrive at the same time
    /// they would interfere, which the tubes leave out; a note says so.
    ///
    /// The profile is the sum of the tubes: a step at every end of a tube, with no time grid of
    /// its own. Energy that arrives at a single instant, from a lone sample or a tube of no
    /// length, has no width and is left out with a note.
    ///
    /// The tubes follow the arrival times, the group delays, alone. They hold for a pulse that is
    /// stretched far beyond its Fourier limit, and for a narrowband pulse. Near the Fourier limit
    /// they fail: the tubes collapse, and a note says so.
    ///
    /// The notes on light that interferes, has no width or collapsed come only if it is more than
    /// 1 % of the energy.
    ///
    /// # Arguments
    ///
    /// * `rays` - the rays the monitor recorded.
    ///
    /// # Returns
    ///
    /// The profile and notes on it. There is no profile, but a note, if no ray knows its place in
    /// its source, or if all light arrives at single instants.
    #[must_use]
    pub fn from_ray_tubes(rays: &Rays) -> ProfileResult {
        let (beamlets, untagged) = collect_beamlets(rays);
        let mut notes: Vec<String> = untagged_note(untagged).into_iter().collect();
        let footprints = Footprints::from(&beamlets[..]);
        let total = energy_of_samples(beamlets.iter().flatten());
        let mut pieces = Vec::new();
        let (mut overlap, mut collapsed) = (Energy::zero(), Energy::zero());
        for beamlet in &beamlets {
            overlap += add_tubes_of_paths(beamlet, &footprints, &mut pieces);
            collapsed += chains(beamlet)
                .filter(|chain| stretch(chain).is_some_and(|stretch| stretch < MIN_STRETCH))
                .map(energy_of_samples)
                .sum::<Energy>();
        }
        if noted_share(overlap, total).is_some() {
            notes.push(
                "Light of one beamlet arrives over several paths at the same time. The profile \
                 method 'Incoherent' adds up its power and leaves out its interference, which the \
                 method 'Coherent' computes for a continuous spectrum or a narrowband pulse."
                    .into(),
            );
        }
        notes.extend(noted_share(collapsed, total).map(|share| {
            format!(
                "{share:.1} % of the energy belongs to pulses stretched less than {MIN_STRETCH} \
                 times their Fourier limit (2·σ_t·σ_ω). The profile method 'Incoherent' does not \
                 hold there."
            )
        }));
        let profile = step_profile(&pieces);
        notes.extend(instant_note(&pieces, total, profile.is_some()));
        ProfileResult { profile, notes }
    }
    /// Builds the temporal profile from the coherent field of each beamlet.
    ///
    /// The rays of a beamlet are samples of its spectrum on one equidistant grid of angular
    /// frequency `ω_j`, spaced δω. Each carries the amplitude `√(E_j·δω/2π)` and the phase
    /// `φ_j = ω_j·L_j/c + ψ_j` of its optical path `L_j` and of the surfaces that reflected it (see
    /// [`Ray::surface_phase`](crate::light::Ray::surface_phase)). The field is
    /// `E(t) = Σ_j √(E_j·δω/2π)·e^{iφ_j}·e^{−iω_j·t}`, and its power `|E(t)|²` holds the energy
    /// `Σ_j E_j` over one period 2π/δω, if each sample arrives once.
    /// Beamlets of different positions or sources add up in power.
    ///
    /// Each path k of a beamlet (see [`LightPath`](crate::light::LightPath)) has a field `E_k` of its
    /// own, and the paths interfere as far as their beams overlap. The power is
    /// `Σ_k |E_k|² + Σ_{k<l} 2·γ_kl·Re(E_k·E_l*)`, with the overlap `γ_kl` of the amplitudes of both
    /// beams, taken as Gaussian, from 0 for beams apart to 1. Waves are only compared at one place:
    /// all optical paths are extended, along the direction of each ray, to a common point in the
    /// middle between the paths. Paths that overlap by less than 1 % arrive apart. Each then has a
    /// point of its own and counts as a beamlet of its own.
    ///
    /// Notes tell where this is only an estimate: where the beams of paths that arrive at the same
    /// time overlap in part, image the source differently, or are offset in a direction without start
    /// points, and where the wavelengths of a beamlet arrive side by side.
    ///
    /// The field peaks where its phase does not change with ω, at the group delay dφ/dω. It lies
    /// within the window from the earliest to the latest group delay between neighboring samples,
    /// widened by eight Fourier-limited RMS durations `1/(2·σ_ω)`. It is sampled at an eighth of
    /// 2π/Δω, Δω the span of the grid. The group delay is that at the common point. It differs from
    /// the arrival time of the rays where the direction depends on the wavelength, as behind a
    /// grating, whose pulse front is tilted.
    ///
    /// A beamlet of one frequency, a narrowband pulse, has no spectral samples: its power over each
    /// path is its envelope `P_k`, which its ray tubes rebuild exactly (see
    /// [`from_ray_tubes`](Self::from_ray_tubes)). Its field `√P_k·e^{iφ_k}` has one phase `φ_k` over the
    /// whole pulse, that of its optical path at the common point. The paths interfere as above, and
    /// the result is again a profile of steps. The envelopes keep the arrival times of the rays.
    ///
    /// # Arguments
    ///
    /// * `rays` - the rays the monitor recorded.
    ///
    /// # Returns
    ///
    /// The profile, sampled on one time grid, and notes on it. If all beamlets are narrowband, it
    /// is the steps of their tubes instead. A beamlet is left out, with a note if light left out for
    /// the same reason is more than 1 % of the energy,
    ///
    /// - if its samples do not lie on one frequency grid, as laser lines do not,
    /// - if its spectrum is narrower than its sampling, as behind a filter that passes one sample, or
    /// - if its pulse is longer than the period 2π/δω, so that its field would overlap itself.
    ///
    /// A beamlet without energy is left out without a note. If the light of all paths cancels, there
    /// is no profile, but a note.
    #[must_use]
    pub fn from_coherent_field(rays: &Rays) -> ProfileResult {
        let (beamlets, untagged) = collect_beamlets(rays);
        let footprints = Footprints::from(&beamlets[..]);
        let total = energy_of_samples(beamlets.iter().flatten());
        let mut notes: Vec<String> = untagged_note(untagged).into_iter().collect();
        let mut pieces = Vec::new();
        let mut fields = Vec::new();
        let mut colors_apart = Energy::zero();
        // the energy that arrives together over two paths whose overlap is in doubt
        let (mut estimated, mut unmeasured) = (Energy::zero(), Energy::zero());
        // the energy of the rays in the profile, and what their interference adds to it
        let (mut of_rays, mut interference) = (Energy::zero(), Energy::zero());
        let mut unfit = UnfitLight::default();
        for beamlet in &beamlets {
            for paths in overlapping_paths(beamlet, &footprints) {
                let energy = energy_of_samples(paths.iter().copied().flatten());
                if one_frequency(beamlet) {
                    of_rays += energy;
                    pieces.extend(paths.iter().flat_map(|path| tubes_of_path(path)));
                    for pair in interfering_envelopes(&paths, &footprints) {
                        interference += pair.energy();
                        match pair.doubt {
                            Some(Doubt::Estimated) => estimated += pair.shared,
                            Some(Doubt::Unmeasured) => unmeasured += pair.shared,
                            None => {}
                        }
                        pieces.extend(pair.pieces);
                    }
                    continue;
                }
                match CoherentBeamlet::new(&paths, &footprints) {
                    Ok(field) => {
                        of_rays += energy;
                        interference += interference_of_paths(&paths, &footprints);
                        fields.push(field);
                        let are_apart = |s: &BeamletSample| footprints.are_colors_apart(&s.tag);
                        colors_apart += paths
                            .iter()
                            .filter(|path| path.first().is_some_and(are_apart))
                            .map(|path| energy_of_samples(*path))
                            .sum::<Energy>();
                    }
                    Err(reason) => unfit.add(energy, &reason, paths.len() > 1),
                }
            }
        }
        notes.extend(unfit.notes(total));
        notes.extend(noted_share(colors_apart, total).map(|share| {
            format!(
                "{share:.1} % of the energy arrives with its wavelengths side by side, as behind a \
                 grating without its counterpart. The field adds them up as if they arrived at one \
                 place, so the duration of the pulse is only an estimate."
            )
        }));
        let profile = if let Some(sampled) = sampled_profile(&fields, &pieces) {
            estimated += sampled.estimated;
            unmeasured += sampled.unmeasured;
            Some(sampled.profile)
        } else {
            step_profile(&pieces)
        };
        if noted_share(estimated, total).is_some() {
            notes.push(
                "The beams of several paths overlap only in part, or bring the light of one start \
                 point to different places. How far they interfere is only estimated, as for \
                 Gaussian beams."
                    .into(),
            );
        }
        if noted_share(unmeasured, total).is_some() {
            notes.push(
                "The beams of several paths arrive offset in a direction in which the start points \
                 of the source have no extent, so their overlap is unknown and counts as complete. \
                 More start points in that direction tell how far they interfere."
                    .into(),
            );
        }
        let is_dark = of_rays + interference <= MIN_BRIGHTNESS * of_rays;
        if is_dark && of_rays > Energy::zero() {
            notes.push(
                "The light that arrives over several paths cancels, so the pulse has no profile."
                    .into(),
            );
            return ProfileResult {
                profile: None,
                notes,
            };
        }
        notes.extend(instant_note(&pieces, total, profile.is_some()));
        ProfileResult { profile, notes }
    }
}

impl CoherentBeamlet {
    /// Prepares the fields of a beamlet of several frequencies.
    ///
    /// # Arguments
    ///
    /// * `paths` - the samples of each path, sorted by their place in the source. Each path brings
    ///   energy, and the paths overlap (see [`overlapping_paths`]).
    /// * `footprints` - the footprints of all paths.
    ///
    /// # Errors
    ///
    /// [`Unfit::OffGrid`] if the samples are not on one equidistant frequency grid,
    /// [`Unfit::Unresolved`] if the spectrum is narrower than that grid resolves, or
    /// [`Unfit::Aliased`] if the pulse is longer than the period of that grid.
    fn new(paths: &[&[BeamletSample]], footprints: &Footprints) -> Result<Self, Unfit> {
        let samples = || paths.iter().copied().flatten();
        let (Some(first), Some(last)) = (
            samples().min_by_key(|s| s.tag.sample),
            samples().max_by_key(|s| s.tag.sample),
        ) else {
            return Err(Unfit::OffGrid);
        };
        if first.tag.sample == last.tag.sample {
            return Err(Unfit::Unresolved);
        }
        let place = |s: &BeamletSample| (s.tag.sample - first.tag.sample) as usize;
        let spacing = (last.omega - first.omega) / to_f64(place(last));
        let on_grid = samples().all(|s| {
            let grid = first.omega + spacing * to_f64(place(s));
            (s.omega - grid).abs() <= spacing.abs() * GRID_TOLERANCE
        });
        if !on_grid || !spacing.value.is_normal() {
            return Err(Unfit::OffGrid);
        }
        let d_omega = spacing.abs();
        let places = place(last) + 1;
        let bandwidth = d_omega * to_f64(places);
        let total: f64 = samples().map(|s| s.energy.value).sum();
        let mean = |f: &dyn Fn(&BeamletSample) -> f64| {
            samples().map(|s| f(s) * s.energy.value).sum::<f64>() / total
        };
        let omega_0 = mean(&|s| s.omega.value);
        let sigma_omega = mean(&|s| (s.omega.value - omega_0).powi(2)).sqrt();
        if sigma_omega < MIN_SPECTRAL_WIDTH * d_omega.value {
            return Err(Unfit::Unresolved);
        }
        let common_point = common_point(paths);
        let fields: Vec<Vec<FieldTerm>> = paths
            .iter()
            .map(|path| {
                path.iter()
                    .map(|s| FieldTerm {
                        place: place(s),
                        omega: s.omega,
                        phase_delay: s.phase_delay_at(&common_point),
                        surface_phase: s.surface_phase,
                        amplitude: (s.energy.value * d_omega.value / (2.0 * PI)).sqrt(),
                    })
                    .collect()
            })
            .collect();
        // the slope of the phase ω·τ from one sample to the next; a lone sample has none
        let group_delays = || {
            let slopes = fields.iter().flat_map(|field| {
                field.iter().zip(field.iter().skip(1)).map(|(a, b)| {
                    let step = a.omega / (b.omega - a.omega);
                    b.phase_delay + (b.phase_delay - a.phase_delay) * step
                })
            });
            let lone = paths.iter().filter(|path| path.len() == 1);
            slopes.chain(lone.copied().flatten().map(|s| s.time))
        };
        let margin = Time::new::<second>(WINDOW_MARGIN / (2.0 * sigma_omega));
        let (Some(earliest), Some(latest)) = (
            group_delays().reduce(Time::min),
            group_delays().reduce(Time::max),
        ) else {
            return Err(Unfit::Unresolved);
        };
        let (from, to) = (earliest - margin, latest + margin);
        let fits_period = to - from < Time::new::<second>(2.0 * PI / d_omega.value);
        if !fits_period {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let cells = (((to - from) * bandwidth).value / (2.0 * PI)).ceil() as usize;
            return Err(Unfit::Aliased(cells.saturating_add(1)));
        }
        let overlaps = paths
            .iter()
            .filter_map(|path| path.first())
            .enumerate()
            .array_combinations()
            .map(|[(i, a), (j, b)]| (i, j, footprints.overlap(&a.tag, &b.tag)))
            .collect();
        Ok(Self {
            paths: fields,
            overlaps,
            places,
            spacing,
            from,
            to,
            step: Time::new::<second>(2.0 * PI / (OVERSAMPLING * bandwidth.value)),
        })
    }
    /// Returns the fields of all paths at the times of a grid that lie in their window: the sum
    /// `Σ_k a_k·e^(i·(ω_k·(τ_k − t) + φ_k))` over the terms of each path.
    ///
    /// The fields leave out the phase ω₀·t of the first frequency since the first of those times.
    /// All paths share it, so it changes neither their power nor their interference.
    ///
    /// # Arguments
    ///
    /// * `planner` - plans the transform of the fields.
    /// * `start`, `step` - the first time of the grid, not after the window begins, and its spacing.
    ///
    /// # Returns
    ///
    /// The number of times of the grid before the window, and the field of each path, in √W, at the
    /// times in it.
    fn fields_on_grid(
        &self,
        planner: &mut ChirpZPlanner,
        start: Time,
        step: Time,
    ) -> (usize, Vec<Vec<Complex<f64>>>) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (before, until) = (
            ((self.from - start) / step).value.ceil() as usize,
            ((self.to - start) / step).value.floor() as usize + 1,
        );
        let times = until.saturating_sub(before);
        let first = start + step * to_f64(before);
        let angle = Angle::new::<radian>((self.spacing * step).value);
        let transform = planner.plan(self.places, times, angle);
        let fields = self
            .paths
            .iter()
            .map(|path| {
                let mut terms = vec![Complex::zero(); self.places];
                for term in path {
                    let path_phase = (term.omega * (term.phase_delay - first)).value;
                    let phase = path_phase + term.surface_phase.value;
                    if let Some(at_place) = terms.get_mut(term.place) {
                        *at_place = Complex::from_polar(term.amplitude, phase);
                    }
                }
                transform.transform(&terms, times)
            })
            .collect();
        (before, fields)
    }
    /// Returns the power of the given fields, one of each path at one time (see
    /// [`fields_on_grid`](Self::fields_on_grid)).
    ///
    /// It is the power of the sum of all fields, less the interference that is lost because the
    /// beams do not overlap completely.
    fn power_of(&self, fields: &[Complex<f64>]) -> Power {
        let lost: f64 = self
            .overlaps
            .iter()
            .filter_map(|(i, j, overlap)| {
                let (a, b) = (fields.get(*i)?, fields.get(*j)?);
                Some(2.0 * (1.0 - overlap.factor) * (a * b.conj()).re)
            })
            .sum();
        Power::new::<watt>(fields.iter().sum::<Complex<f64>>().norm_sqr() - lost)
    }
    /// Returns the power that arrives together over two paths whose overlap is in `doubt`: the lower
    /// power of each such pair of the given fields (see [`fields_on_grid`](Self::fields_on_grid)).
    fn doubtful_power(&self, fields: &[Complex<f64>], doubt: Doubt) -> Power {
        let shared = self
            .overlaps
            .iter()
            .filter(|(_, _, overlap)| overlap.doubt == Some(doubt))
            .filter_map(|(i, j, _)| {
                Some(fields.get(*i)?.norm_sqr().min(fields.get(*j)?.norm_sqr()))
            })
            .sum();
        Power::new::<watt>(shared)
    }
}

/// Splits a beamlet, sorted by path and sample, into groups of paths whose beams overlap (see
/// [`MIN_OVERLAP`]), directly or over other paths. Paths without energy are left out.
fn overlapping_paths<'a>(
    beamlet: &'a [BeamletSample],
    footprints: &Footprints,
) -> Vec<Vec<&'a [BeamletSample]>> {
    let overlaps = |a: &[BeamletSample], b: &[BeamletSample]| {
        a.first()
            .zip(b.first())
            .is_some_and(|(a, b)| footprints.overlap(&a.tag, &b.tag).factor >= MIN_OVERLAP)
    };
    let mut groups: Vec<Vec<&[BeamletSample]>> = Vec::new();
    for path in beamlet
        .chunk_by(|a, b| a.tag.path == b.tag.path)
        .filter(|path| path.iter().any(|s| s.energy > Energy::zero()))
    {
        // the path joins all groups it overlaps into one
        let (joined, apart): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|group| group.iter().any(|other| overlaps(other, path)));
        groups = apart;
        groups.push(joined.into_iter().flatten().chain([path]).collect());
    }
    groups
}

/// Returns the energy the interference of overlapping paths of a beamlet adds to that of its rays:
/// `2·γ·√(E_a·E_b)·cos Δφ` for each pair of paths at each wavelength that arrives over both, with the
/// overlap γ and the phase difference Δφ at the common point. Over a whole period of its field, light
/// of different wavelengths adds up in energy alone.
///
/// # Arguments
///
/// * `paths` - the samples of each path, sorted by their place in the source (see
///   [`overlapping_paths`]).
/// * `footprints` - the footprints of all paths.
fn interference_of_paths(paths: &[&[BeamletSample]], footprints: &Footprints) -> Energy {
    let common_point = common_point(paths);
    let of_samples = |a: &BeamletSample, b: &BeamletSample| {
        let cosine = a.phase_against(b, &common_point).cos().value;
        2.0 * (a.energy.value * b.energy.value).sqrt() * cosine
    };
    let energy = paths
        .iter()
        .array_combinations()
        .filter_map(|[a, b]| {
            let overlap = footprints.overlap(&a.first()?.tag, &b.first()?.tag);
            let complete: f64 = a
                .iter()
                .merge_join_by(b.iter(), |a, b| a.tag.sample.cmp(&b.tag.sample))
                .filter_map(EitherOrBoth::both)
                .map(|(a, b)| of_samples(a, b))
                .sum();
            Some(overlap.factor * complete)
        })
        .sum();
    Energy::new::<joule>(energy)
}

/// Returns the interference of each pair of overlapping paths of a narrowband beamlet. While both
/// arrive, with the powers `P_a` and `P_b` of their envelopes, it adds the power `2·γ·√(P_a·P_b)·cos Δφ`,
/// with the overlap γ and the phase difference Δφ at the common point, which is the same over the
/// whole pulse.
///
/// # Arguments
///
/// * `paths` - the samples of each path, sorted by their place in the source (see
///   [`overlapping_paths`]).
/// * `footprints` - the footprints of all paths.
fn interfering_envelopes(
    paths: &[&[BeamletSample]],
    footprints: &Footprints,
) -> Vec<InterferingPair> {
    let common_point = common_point(paths);
    let envelopes: Vec<(&BeamletSample, TimeProfile)> = paths
        .iter()
        .filter_map(|path| path.first().zip(step_profile(&tubes_of_path(path))))
        .collect();
    envelopes
        .iter()
        .array_combinations()
        .map(|[(a, of_a), (b, of_b)]| {
            let overlap = footprints.overlap(&a.tag, &b.tag);
            let part = 2.0 * overlap.factor * a.phase_against(b, &common_point).cos().value;
            let pieces = of_a
                .common_steps(of_b)
                .into_iter()
                .map(|(from, to, power_a, power_b)| TubePiece {
                    from,
                    to,
                    energy: part * (power_a * power_b).sqrt() * (to - from),
                })
                .collect();
            InterferingPair {
                pieces,
                shared: of_a.shared_energy(of_b),
                doubt: overlap.doubt,
            }
        })
        .collect()
}

/// Returns the point in the middle between the paths of a beamlet, where their waves are compared:
/// the mean of the places at which their light arrives, each path weighted alike. There the
/// interference of two equal Gaussian beams that are offset and tilted is exact.
fn common_point(paths: &[&[BeamletSample]]) -> Point3<Length> {
    let mut sum = Vector3::<Length>::zeros();
    for path in paths {
        let total = energy_of_samples(*path);
        for sample in *path {
            let weight = (sample.energy / total).value / to_f64(paths.len());
            sum += sample.position.coords.map(|coordinate| coordinate * weight);
        }
    }
    Point3::from(sum)
}

/// Groups the valid rays by beamlet, the bundle and the position they were sent out from, in the
/// order the beamlets first appear, each sorted by the path of its rays and, within a path, by
/// their place in the source.
///
/// # Returns
///
/// The beamlets and the number of valid rays that do not know their place in a source.
pub(super) fn collect_beamlets(rays: &Rays) -> (Vec<Vec<BeamletSample>>, usize) {
    let mut beamlets: Vec<Vec<BeamletSample>> = Vec::new();
    let mut index_of: HashMap<(Uuid, u32), usize> = HashMap::new();
    let mut untagged = 0_usize;
    let c = speed_of_light_in_vacuum();
    for ray in rays.iter().filter(|ray| ray.valid()) {
        let Some(tag) = ray.source_sample() else {
            untagged += 1;
            continue;
        };
        let index = *index_of
            .entry((tag.bundle, tag.beamlet))
            .or_insert_with(|| {
                beamlets.push(Vec::new());
                beamlets.len() - 1
            });
        if let Some(beamlet) = beamlets.get_mut(index) {
            beamlet.push(BeamletSample {
                tag,
                position: ray.position(),
                index_direction: ray.direction().normalize() * ray.refractive_index(),
                time: ray.time(),
                phase_delay: ray.path_length() / c,
                surface_phase: ray.surface_phase(),
                energy: ray.energy(),
                omega: AngularVelocity::new::<radian_per_second>(
                    2.0 * PI * (c / ray.wavelength()).value,
                ),
            });
        }
    }
    for beamlet in &mut beamlets {
        beamlet.sort_by_key(|s| (s.tag.path, s.tag.sample));
    }
    (beamlets, untagged)
}

/// Returns the note on rays left out because they do not know their place in a source.
fn untagged_note(untagged: usize) -> Option<String> {
    (untagged > 0).then(|| {
        format!(
            "{untagged} rays do not know their place in a source, as raw rays do, and are left \
             out of the temporal profile."
        )
    })
}

/// Returns the energy of the given rays.
fn energy_of_samples<'a>(samples: impl IntoIterator<Item = &'a BeamletSample>) -> Energy {
    samples.into_iter().map(|sample| sample.energy).sum()
}

/// Returns the share of `part` in the energy `total` in percent, if it is large enough for a note (see
/// [`MAX_UNNOTED_SHARE`]).
fn noted_share(part: Energy, total: Energy) -> Option<f64> {
    (part > MAX_UNNOTED_SHARE * total).then(|| (part / total).get::<percent>())
}

/// Returns the note on energy left out because it arrives at single instants: all of it, if
/// there is no profile, or its share in the energy `total` of all light.
fn instant_note(pieces: &[TubePiece], total: Energy, has_profile: bool) -> Option<String> {
    if pieces.is_empty() {
        return None;
    }
    if !has_profile {
        return Some("All light arrives at single instants, so the pulse has no profile.".into());
    }
    let rounding = rounding_of_times(pieces);
    let instant: Energy = pieces
        .iter()
        .filter(|p| p.length() <= rounding)
        .map(|p| p.energy)
        .sum();
    noted_share(instant, total).map(|share| {
        format!(
            "{share:.1} % of the energy arrives at single instants, so it has no duration, and is \
             left out of the profile."
        )
    })
}

/// Returns whether all rays of a beamlet have one frequency, as those of a narrowband pulse.
fn one_frequency(beamlet: &[BeamletSample]) -> bool {
    beamlet
        .windows(2)
        .all(|pair| pair[0].omega.value.to_bits() == pair[1].omega.value.to_bits())
}

/// Splits a beamlet, sorted by path and sample, into chains of neighboring samples on one path: a
/// gap where rays were lost ends a chain.
fn chains(beamlet: &[BeamletSample]) -> impl Iterator<Item = &[BeamletSample]> {
    beamlet.chunk_by(|a, b| {
        a.tag.path == b.tag.path && a.tag.sample.checked_add(1) == Some(b.tag.sample)
    })
}

/// Returns the tubes of one path of a beamlet, sorted by sample.
fn tubes_of_path(path: &[BeamletSample]) -> Vec<TubePiece> {
    let mut tubes = Vec::new();
    chains(path).for_each(|chain| add_tube_pieces(chain, &mut tubes));
    tubes
}

/// Adds the tubes of a beamlet, sorted by path and sample, each path with tubes of its own.
///
/// # Returns
///
/// The energy that arrives together over two paths whose beams overlap, where the light interferes:
/// of each such pair of paths the integral of the lower power over time.
fn add_tubes_of_paths(
    beamlet: &[BeamletSample],
    footprints: &Footprints,
    pieces: &mut Vec<TubePiece>,
) -> Energy {
    let mut overlap = Energy::zero();
    let mut profiles: Vec<(SourceSample, TimeProfile)> = Vec::new();
    for path in beamlet.chunk_by(|a, b| a.tag.path == b.tag.path) {
        let mut tubes = tubes_of_path(path);
        if let (Some(ray), Some(profile)) = (path.first(), step_profile(&tubes)) {
            overlap += profiles
                .iter()
                .filter(|(tag, _)| footprints.overlap(tag, &ray.tag).factor >= MIN_OVERLAP)
                .map(|(_, other)| profile.shared_energy(other))
                .sum::<Energy>();
            profiles.push((ray.tag, profile));
        }
        pieces.append(&mut tubes);
    }
    overlap
}

/// Adds the tubes of a chain of neighboring samples, with half a tube beyond each end. A single
/// sample arrives at one instant.
fn add_tube_pieces(chain: &[BeamletSample], pieces: &mut Vec<TubePiece>) {
    match chain {
        [] => {}
        [only] => pieces.push(TubePiece {
            from: only.time,
            to: only.time,
            energy: only.energy,
        }),
        [first, next, ..] => {
            pieces.push(TubePiece {
                from: first.time - 0.5 * (next.time - first.time),
                to: first.time,
                energy: 0.5 * first.energy,
            });
            for pair in chain.windows(2) {
                if let [a, b] = pair {
                    pieces.push(TubePiece {
                        from: a.time,
                        to: b.time,
                        energy: 0.5 * (a.energy + b.energy),
                    });
                }
            }
            if let [.., before, last] = chain {
                pieces.push(TubePiece {
                    from: last.time,
                    to: last.time + 0.5 * (last.time - before.time),
                    energy: 0.5 * last.energy,
                });
            }
        }
    }
}

/// Returns the stretch `2·σ_t·σ_ω` of a chain, its energy-weighted spreads of arrival time and
/// angular frequency, or `None` for a chain of one frequency or without energy.
fn stretch(chain: &[BeamletSample]) -> Option<f64> {
    let total: f64 = chain.iter().map(|s| s.energy.value).sum();
    if one_frequency(chain) || total <= 0.0 {
        return None;
    }
    let mean = |f: &dyn Fn(&BeamletSample) -> f64| {
        chain.iter().map(|s| f(s) * s.energy.value).sum::<f64>() / total
    };
    let (t0, w0) = (mean(&|s| s.time.value), mean(&|s| s.omega.value));
    let sigma_t = mean(&|s| (s.time.value - t0).powi(2)).sqrt();
    let sigma_w = mean(&|s| (s.omega.value - w0).powi(2)).sqrt();
    Some(2.0 * sigma_t * sigma_w)
}

/// Returns how far the times of the pieces may lie apart by rounding alone (see [`TIME_ROUNDING`]).
fn rounding_of_times(pieces: &[TubePiece]) -> Time {
    let latest = pieces
        .iter()
        .flat_map(|piece| [piece.from.abs(), piece.to.abs()])
        .fold(Time::zero(), Time::max);
    TIME_ROUNDING * latest
}

/// Sums the pieces into steps of power: each piece adds its energy over its length from its
/// earlier to its later end. A point pair marks each time where the power changes. Where no piece
/// lies, the power is exactly zero.
///
/// Times that differ only by rounding (see [`rounding_of_times`]) count as one: rays that arrive
/// together would otherwise split an edge into steps of no real length, whose middles
/// [`displayed`](TimeProfile::displayed) would show. Likewise a piece no longer than that carries no
/// power.
///
/// # Returns
///
/// `None` if no piece has a length.
fn step_profile(pieces: &[TubePiece]) -> Option<TimeProfile> {
    let rounding = rounding_of_times(pieces);
    // the time, the change of the power, and that of the number of pieces
    let mut changes: Vec<(Time, Power, i64)> = pieces
        .iter()
        .filter(|piece| piece.length() > rounding)
        .flat_map(|piece| {
            let power = piece.energy / piece.length();
            let (from, to) = (piece.from.min(piece.to), piece.from.max(piece.to));
            [(from, power, 1), (to, -power, -1)]
        })
        .collect();
    if changes.is_empty() {
        return None;
    }
    changes.sort_by(|a, b| a.0.value.total_cmp(&b.0.value));
    let mut samples = Vec::with_capacity(changes.len());
    let (mut power, mut count) = (Power::zero(), 0);
    let mut rest = changes.as_slice();
    while let Some(&(time, _, _)) = rest.first() {
        // measured from the first time, so that many close times do not chain up to a long group
        let (group, later) = rest.split_at(rest.partition_point(|(t, _, _)| *t - time <= rounding));
        rest = later;
        let before = power;
        power += group.iter().map(|(_, change, _)| *change).sum::<Power>();
        count += group.iter().map(|(_, _, change)| change).sum::<i64>();
        if count == 0 {
            power = Power::zero();
        }
        samples.push((time, before));
        samples.push((time, power));
    }
    Some(TimeProfile {
        samples,
        ..TimeProfile::default()
    })
}

/// A profile sampled from coherent fields, and the energy in it that arrives together over two paths
/// whose overlap is in doubt (see [`CoherentBeamlet::doubtful_power`]).
struct SampledProfile {
    profile: TimeProfile,
    /// The energy in [`Doubt::Estimated`].
    estimated: Energy,
    /// The energy in [`Doubt::Unmeasured`].
    unmeasured: Energy,
}

/// Samples the coherent fields and the tubes of narrowband beamlets on one time grid: from the
/// earliest to the latest window or tube, at the finest step of the fields.
///
/// # Returns
///
/// `None` if there are no fields.
fn sampled_profile(fields: &[CoherentBeamlet], pieces: &[TubePiece]) -> Option<SampledProfile> {
    let step = fields.iter().map(|f| f.step).reduce(Time::min)?;
    let ends = fields
        .iter()
        .flat_map(|f| [f.from, f.to])
        .chain(pieces.iter().flat_map(|p| [p.from, p.to]));
    let start = ends.clone().reduce(Time::min)?;
    let end = ends.reduce(Time::max)?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = ((end - start) / step).value.ceil() as usize + 1;
    let rounding = rounding_of_times(pieces);
    // the powers of some beamlets, and their doubtful powers summed up over time
    let powers_of = |beamlets: &[CoherentBeamlet]| {
        let (mut estimated, mut unmeasured) = (Power::zero(), Power::zero());
        let mut powers = vec![Power::zero(); count];
        let mut planner = ChirpZPlanner::new();
        for beamlet in beamlets {
            let (before, of_paths) = beamlet.fields_on_grid(&mut planner, start, step);
            for (n, power) in powers.iter_mut().skip(before).enumerate() {
                let fields: Vec<_> = of_paths.iter().map_while(|f| f.get(n).copied()).collect();
                if fields.is_empty() {
                    break;
                }
                *power += beamlet.power_of(&fields);
                estimated += beamlet.doubtful_power(&fields, Doubt::Estimated);
                unmeasured += beamlet.doubtful_power(&fields, Doubt::Unmeasured);
            }
        }
        (powers, estimated, unmeasured)
    };
    let parts: Vec<_> = fields
        .par_chunks(fields.len().div_ceil(PARALLEL_PARTS))
        .map(powers_of)
        .collect();
    let (mut estimated, mut unmeasured) = (Power::zero(), Power::zero());
    let mut powers = vec![Power::zero(); count];
    for (of_part, estimated_part, unmeasured_part) in parts {
        for (power, part) in powers.iter_mut().zip(of_part) {
            *power += part;
        }
        estimated += estimated_part;
        unmeasured += unmeasured_part;
    }
    let samples = powers
        .into_iter()
        .enumerate()
        .map(|(n, power)| {
            let t = start + step * to_f64(n);
            let tubes: Power = pieces
                .iter()
                .filter(|p| p.length() > rounding && p.from.min(p.to) <= t && t < p.from.max(p.to))
                .map(|p| p.energy / p.length())
                .sum();
            (t, power + tubes)
        })
        .collect();
    let profile = TimeProfile {
        samples,
        ..TimeProfile::default()
    };
    Some(SampledProfile {
        profile,
        estimated: estimated * step,
        unmeasured: unmeasured * step,
    })
}

impl TubePiece {
    /// Returns the length of this piece in time.
    fn length(&self) -> Time {
        (self.to - self.from).abs()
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
    use crate::{
        distributions::{
            energy::UniformDist,
            position::Hexapolar,
            spectral::{
                Gaussian, LaserLines, NarrowbandPulse, SpectralDistribution, SpectralPhase,
                central_wavelength,
                temporal_envelope::{TempFlatTop, TempGaussian, TemporalEnvelope},
            },
        },
        error::OpmResult,
        joule,
        light::{Ray, SourceSample, SurfaceOutcome, lightdata::ray_data_source::CollimatedSrc},
        meter, millimeter, nanometer,
    };
    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use uom::si::time::picosecond;

    /// A ray of 800 nm, or of `nm`, with `energy` J that arrives at `ps` as sample `sample` of
    /// beamlet 0.
    fn tagged(ps: f64, energy: f64, sample: usize, nm: f64) -> OpmResult<Ray> {
        let mut ray = Ray::origin_along_z(nanometer!(nm), joule!(energy))?;
        let tag = SourceSample::new(Uuid::nil(), 0, sample)?;
        ray.set_start(Time::new::<picosecond>(ps), Length::zero(), tag);
        Ok(ray)
    }
    fn rays_of(rays: Vec<Ray>) -> Rays {
        let mut bundle = Rays::default();
        for ray in rays {
            bundle.add_ray(ray);
        }
        bundle
    }
    /// The energy under the profile, its points joined by straight lines.
    fn energy_of(profile: &TimeProfile) -> f64 {
        profile
            .samples
            .windows(2)
            .map(|pair| 0.5 * (pair[0].1 + pair[1].1).value * (pair[1].0 - pair[0].0).value)
            .sum()
    }
    /// The power of a step profile at `ps`, inside one of its steps.
    fn power_at(profile: &TimeProfile, ps: f64) -> f64 {
        let t = ps * 1e-12;
        profile
            .samples
            .windows(2)
            .find(|pair| pair[0].0.value <= t && t < pair[1].0.value)
            .map_or(0.0, |pair| pair[0].1.value)
    }
    /// One beamlet of a source at the origin with 1 J.
    fn one_beamlet(spectrum: &dyn SpectralDistribution, phase: &SpectralPhase) -> OpmResult<Rays> {
        Rays::new_collimated_with_spectrum(
            spectrum,
            phase,
            &UniformDist::new(joule!(1.0))?,
            &Hexapolar::new(millimeter!(1.0), 0)?,
        )
    }

    /// Rays at 0, 2, 4, 2 and 0 ps with 1 J each fold back at 4 ps. Each tube carries 1 J over
    /// 2 ps, the end halves 0.5 J over 1 ps before 0 ps. Both branches add up, so the power is
    /// 1 J/ps from −1 to 4 ps; one branch alone would give half of it.
    ///
    /// - As steps the FWHM is the full 5 ps.
    /// - As midpoints the steps [−1, 0], [0, 2] and [2, 4] ps give the points (−0.5 ps, 1),
    ///   (1 ps, 1) and (3 ps, 1) between zero at −1 and at 4 ps. Half height is crossed at −0.75
    ///   and 3.5 ps: 4.25 ps.
    #[test]
    fn tubes_that_fold_back_add_up() -> OpmResult<()> {
        let rays = (0..5)
            .zip([0.0, 2.0, 4.0, 2.0, 0.0])
            .map(|(sample, ps)| tagged(ps, 1.0, sample, 800.0))
            .collect::<OpmResult<Vec<Ray>>>()?;
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let mut profile = result.profile.unwrap();
        for ps in [-0.5, 0.5, 1.5, 2.5, 3.5] {
            assert_relative_eq!(power_at(&profile, ps), 1e12, max_relative = 1e-12);
        }
        assert_eq!(power_at(&profile, -1.5), 0.0);
        assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 4.25);
        profile.display = ProfileDisplay::Exact;
        assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 5.0);
        assert_relative_eq!(energy_of(&profile), 5.0, max_relative = 1e-12);
        Ok(())
    }
    /// A flat top of 300 ps sampled at the centers of 6 cells, 50 ps apart: the tubes rebuild it
    /// exactly, 1 J over 300 ps from −150 to 150 ps.
    ///
    /// - As steps the edges are as sharp as the flat top itself: the FWHM is 300 ps.
    /// - As midpoints the curve rises from zero at −150 ps to the middle of the outer half tube at
    ///   −137.5 ps and crosses half its height at −143.75 ps, likewise at the end: 287.5 ps.
    #[test]
    fn a_narrowband_flat_top_is_rebuilt_exactly() -> OpmResult<()> {
        let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
        let rays = one_beamlet(&pulse, &SpectralPhase::default())?;
        let result = TimeProfile::from_ray_tubes(&rays);
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let mut profile = result.profile.unwrap();
        for ps in [-149.0, -100.0, 0.0, 75.0, 149.0] {
            assert_relative_eq!(power_at(&profile, ps), 1.0 / 300e-12, max_relative = 1e-9);
        }
        assert_eq!(profile.display, ProfileDisplay::Midpoints);
        assert_relative_eq!(
            profile.fwhm().unwrap().get::<picosecond>(),
            287.5,
            max_relative = 1e-9
        );
        profile.display = ProfileDisplay::Exact;
        assert_relative_eq!(
            profile.fwhm().unwrap().get::<picosecond>(),
            300.0,
            max_relative = 1e-9
        );
        Ok(())
    }
    /// The light of one sample per 50 ps around 2.5 ns, 6 samples of 1 J from each start point, as a
    /// flat top of 300 ps sends it.
    ///
    /// # Arguments
    ///
    /// * `delays` - how much later than the first one each start point arrives.
    fn flat_top_arriving(delays: &[Time]) -> OpmResult<Rays> {
        let mut rays = Vec::new();
        for (beamlet, delay) in delays.iter().enumerate() {
            for sample in 0..6 {
                let mut ray = Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
                let time = Time::new::<picosecond>(2500.0 + 50.0 * to_f64(sample)) + *delay;
                let tag = SourceSample::new(Uuid::nil(), beamlet, sample)?;
                ray.set_start(time, Length::zero(), tag);
                rays.push(ray);
            }
        }
        Ok(rays_of(rays))
    }
    /// The spacing of two neighboring `f64` at 2.5 ns, 2^(−81) s.
    fn last_digit() -> Time {
        Time::new::<second>(2.0_f64.powi(-81))
    }
    /// Light that arrives from seven start points at one time but for the last digits shows the same
    /// pulse as light from one of them: 287.5 ps as in [`a_narrowband_flat_top_is_rebuilt_exactly`].
    /// The edges move by two units of the last digit, 1e-24 s, and the tubes of 25 ps change their
    /// length by as much, 4e-14 of it, so 1e-12 holds for the width and for the energy.
    #[test]
    fn rounded_arrival_times_make_no_steps() -> OpmResult<()> {
        let delays = [0.0, 1.0, 0.0, 2.0, 1.0, 2.0, 0.0].map(|digits| digits * last_digit());
        for method in [ProfileMethod::Incoherent, ProfileMethod::Coherent] {
            for count in [1, delays.len()] {
                let rays = flat_top_arriving(delays.get(..count).unwrap())?;
                let profile = method.profile(&rays).profile.unwrap();
                assert_relative_eq!(
                    profile.fwhm().unwrap().get::<picosecond>(),
                    287.5,
                    max_relative = 1e-12
                );
                let energy = 6.0 * to_f64(count);
                assert_relative_eq!(energy_of(&profile), energy, max_relative = 1e-12);
                // the two ends of each of the 7 tubes, and zero before and behind them
                assert_eq!(profile.samples.len(), 16, "{method}, {count} start points");
            }
        }
        Ok(())
    }
    /// A path longer by 1 nm delays its light by 3.3e-18 s, far more than rounding does: both start
    /// points keep their own steps.
    #[test]
    fn a_real_delay_keeps_its_steps() -> OpmResult<()> {
        let delay = nanometer!(1.0) / speed_of_light_in_vacuum();
        let rays = flat_top_arriving(&[Time::zero(), delay])?;
        let profile = TimeProfile::from_ray_tubes(&rays).profile.unwrap();
        assert_eq!(profile.samples.len(), 32);
        Ok(())
    }
    /// Three wavelengths that arrive at one time but for the last digit arrive at one instant: their
    /// tubes have no length, and the pulse no profile.
    #[test]
    fn wavelengths_apart_by_rounding_arrive_at_one_instant() -> OpmResult<()> {
        let mut rays = Vec::new();
        for (sample, digits) in [0.0, 1.0, 2.0].into_iter().enumerate() {
            let mut ray = tagged(2500.0, 1.0, sample, 800.0 + to_f64(sample))?;
            let time = ray.time() + digits * last_digit();
            let tag = ray.source_sample().unwrap();
            ray.set_start(time, Length::zero(), tag);
            rays.push(ray);
        }
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        assert!(result.profile.is_none());
        assert!(
            result.notes.iter().any(|note| note.contains("All light")),
            "{:?}",
            result.notes
        );
        Ok(())
    }
    /// A narrowband Gaussian pulse of 200 ps FWHM keeps its width. Its 401 samples span 4 FWHM,
    /// Δ = 800/401 ≈ 2 ps apart; σ = 200/2.355 ≈ 85 ps.
    ///
    /// - As steps the power changes only at the samples, so each half-maximum crossing lands on a
    ///   sample within one spacing of the true crossing: the width is right to two spacings, 2 %.
    /// - As midpoints the crossings are interpolated. A step holds the mean of its two samples, and
    ///   joining the middles errs by second order: per side about Δ²/8·|P″/P′| = Δ²/8·0.33/σ, below
    ///   0.002 ps, the same again from the mean. The width is right to 0.05 ps.
    #[test]
    fn a_narrowband_gaussian_keeps_its_width() -> OpmResult<()> {
        let envelope = TempGaussian::new(Time::new::<picosecond>(200.0), 1.0, 401)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::Gaussian(envelope))?;
        let mut profile =
            TimeProfile::from_ray_tubes(&one_beamlet(&pulse, &SpectralPhase::default())?)
                .profile
                .unwrap();
        assert_abs_diff_eq!(
            profile.fwhm().unwrap().get::<picosecond>(),
            200.0,
            epsilon = 0.05
        );
        profile.display = ProfileDisplay::Exact;
        assert_abs_diff_eq!(
            profile.fwhm().unwrap().get::<picosecond>(),
            200.0,
            epsilon = 2.0 * 800.0 / 401.0
        );
        assert_relative_eq!(energy_of(&profile), 1.0, max_relative = 1e-12);
        Ok(())
    }
    /// A linear chirp maps ω to t = GDD·(ω − ω₀). The power is the spectral energy density over
    /// ω, the Gaussian over λ times λ², over GDD; each step follows it at its middle within 1 % of
    /// the peak.
    #[test]
    fn a_linear_chirp_follows_its_spectrum() -> OpmResult<()> {
        let (mu, fwhm) = (1054e-9, 10e-9);
        let spectrum = Gaussian::new(
            (nanometer!(1024.0), nanometer!(1084.0)),
            241,
            meter!(mu),
            meter!(fwhm),
            1.0,
        )?;
        let gdd = 1e-24 * 50.0;
        let ps = Time::new::<picosecond>(1.0);
        let phase = SpectralPhase::new(ps * ps * 50.0, ps * ps * ps * 0.0)?;
        let rays = one_beamlet(&spectrum, &phase)?;
        let result = TimeProfile::from_ray_tubes(&rays);
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        assert_relative_eq!(energy_of(&profile), 1.0, max_relative = 1e-12);

        let c = 299_792_458.0;
        let reference = central_wavelength(&spectrum.generate()?).value;
        let omega_0 = 2.0 * PI * c / reference;
        let density = |t: f64| {
            let lambda = 2.0 * PI * c / (omega_0 + t / gdd);
            let gauss = f64::exp(-4.0 * f64::ln(2.0) * ((lambda - mu) / fwhm).powi(2));
            gauss * lambda * lambda
        };
        // Each step of the profile against the expected curve at its middle, normalized to 1 J.
        let steps: Vec<(f64, f64, f64)> = profile
            .samples
            .windows(2)
            .filter(|pair| pair[0].0 < pair[1].0)
            .map(|pair| {
                let (from, to) = (pair[0].0.value, pair[1].0.value);
                (0.5 * (from + to), to - from, pair[0].1.value)
            })
            .collect();
        let norm: f64 = steps.iter().map(|(mid, len, _)| density(*mid) * len).sum();
        let peak = steps.iter().map(|(_, _, p)| *p).fold(0.0, f64::max);
        for (mid, _, power) in &steps {
            let expected = density(*mid) / norm;
            assert!(
                (power - expected).abs() < 0.01 * peak,
                "at {} ps: {power} W instead of {expected} W",
                mid * 1e12
            );
        }
        Ok(())
    }
    /// A spectral filter that blocks the middle of a chirped spectrum cuts a hole into the pulse,
    /// whether the blocked rays stay with zero energy or are dropped. Neither is light over two
    /// paths: the profile comes without notes, keeps the energy of the passed rays, and is dark
    /// wherever only blocked rays arrive.
    #[test]
    fn a_spectral_gap_cuts_a_hole_into_a_chirped_pulse() -> OpmResult<()> {
        let spectrum = Gaussian::new(
            (nanometer!(1024.0), nanometer!(1084.0)),
            121,
            nanometer!(1054.0),
            nanometer!(10.0),
            1.0,
        )?;
        let ps = Time::new::<picosecond>(1.0);
        let phase = SpectralPhase::new(ps * ps * 50.0, ps * ps * ps * 0.0)?;
        let blocked = 55..66;
        for drop in [false, true] {
            let mut rays = one_beamlet(&spectrum, &phase)?;
            let mut hole = (f64::INFINITY, f64::NEG_INFINITY);
            for ray in rays.iter_mut() {
                let sample = ray.source_sample().map_or(0, |tag| tag.sample as usize);
                if blocked.contains(&sample) {
                    let t = ray.time().get::<second>();
                    hole = (hole.0.min(t), hole.1.max(t));
                    if drop {
                        ray.set_invalid();
                    } else {
                        ray.scale_energy(0.0)?;
                    }
                }
            }
            let passed: f64 = rays
                .iter()
                .filter(|ray| ray.valid())
                .map(|ray| ray.energy().value)
                .sum();
            let result = TimeProfile::from_ray_tubes(&rays);
            assert!(result.notes.is_empty(), "{:?}", result.notes);
            let profile = result.profile.unwrap();
            assert_relative_eq!(energy_of(&profile), passed, max_relative = 1e-12);
            let peak = profile
                .samples
                .iter()
                .map(|(_, p)| p.value)
                .fold(0.0, f64::max);
            // 50 times strictly inside the span of the blocked rays.
            for k in 1..=50 {
                let t = hole.0 + (hole.1 - hole.0) * f64::from(k) / 51.0;
                let power = power_at(&profile, t * 1e12);
                assert!(power < 1e-9 * peak, "{power} W at {} ps", t * 1e12);
            }
        }
        Ok(())
    }
    /// Without a phase all light of a broad spectrum arrives at once: there is no profile, and
    /// the tubes have collapsed. A small chirp gives a profile, still with the note; a large
    /// chirp gives none.
    #[test]
    fn collapsed_tubes_are_noted() -> OpmResult<()> {
        let spectrum = Gaussian::new(
            (nanometer!(1024.0), nanometer!(1084.0)),
            61,
            nanometer!(1054.0),
            nanometer!(10.0),
            1.0,
        )?;
        let ps = Time::new::<picosecond>(1.0);
        let chirp = |gdd: f64| SpectralPhase::new(ps * ps * gdd, ps * ps * ps * 0.0);

        let unchirped = TimeProfile::from_ray_tubes(&one_beamlet(&spectrum, &chirp(0.0)?)?);
        assert!(unchirped.profile.is_none());
        assert_eq!(unchirped.notes.len(), 2, "{:?}", unchirped.notes);

        // σ_ω ≈ 7.2e12 rad/s: a GDD of 0.05 ps² stretches 2·GDD·σ_ω² ≈ 5 times, 5 ps² ≈ 500.
        let slight = TimeProfile::from_ray_tubes(&one_beamlet(&spectrum, &chirp(0.05)?)?);
        assert!(slight.profile.is_some());
        assert_eq!(slight.notes.len(), 1, "{:?}", slight.notes);
        assert!(slight.notes[0].starts_with("100.0 %"), "{:?}", slight.notes);

        let strong = TimeProfile::from_ray_tubes(&one_beamlet(&spectrum, &chirp(5.0)?)?);
        assert!(strong.profile.is_some());
        assert!(strong.notes.is_empty(), "{:?}", strong.notes);
        Ok(())
    }
    /// The samples of one beamlet at 800 nm that a surface transmitted or reflected, each given as
    /// its index and its arrival time in ps, with 0.1 J each.
    fn arm(outcome: SurfaceOutcome, samples: &[(usize, f64)]) -> OpmResult<Vec<Ray>> {
        samples
            .iter()
            .map(|&(sample, ps)| {
                let mut ray = tagged(ps, 0.1, sample, 800.0)?;
                ray.record_surface_outcome(outcome);
                Ok(ray)
            })
            .collect()
    }
    /// A beamlet over two paths gives the sum of what each path gives alone: no tube joins rays of
    /// different paths. `Incoherent` adds up their powers, `Coherent` the amplitudes of the one
    /// wavelength they have, here in phase. The samples of one arm arrive 10 ps apart.
    ///
    /// - The other arm arrives 1 ns later.
    /// - It lost its samples 2 and 3, so it arrives as two chains. Taken as one beamlet, the
    ///   samples of the first arm would fill the gap.
    /// - Its samples arrive in reverse order at the same times, so both arrival curves cross.
    /// - A hole lets the samples 0 to 2 pass and a mirror sends the samples 3 to 5 after them
    ///   1 ns later. No sample arrives twice, and one tube from sample 2 to 3 would fill the 1 ns.
    #[test]
    fn each_path_has_its_own_tubes() -> OpmResult<()> {
        let first: Vec<(usize, f64)> = (0..6).zip([0.0, 10.0, 20.0, 30.0, 40.0, 50.0]).collect();
        let later: Vec<(usize, f64)> = first.iter().map(|(i, ps)| (*i, ps + 1000.0)).collect();
        let gap: Vec<(usize, f64)> = later
            .iter()
            .filter(|(i, _)| ![2, 3].contains(i))
            .copied()
            .collect();
        let reverse: Vec<(usize, f64)> = first.iter().map(|(i, ps)| (*i, 50.0 - ps)).collect();
        for (case, one, other) in [
            ("later", &first[..], &later[..]),
            ("with a gap", &first[..], &gap[..]),
            ("in reverse", &first[..], &reverse[..]),
            ("parted by a hole", &first[..3], &later[3..]),
        ] {
            let one = arm(SurfaceOutcome::Transmitted, one)?;
            let other = arm(SurfaceOutcome::Reflected, other)?;
            let alone = [&one, &other].map(|rays| {
                TimeProfile::from_ray_tubes(&rays_of(rays.clone()))
                    .profile
                    .unwrap()
            });
            let both = rays_of(one.into_iter().chain(other).collect());
            for method in [ProfileMethod::Incoherent, ProfileMethod::Coherent] {
                let profile = method.profile(&both).profile.unwrap();
                // Every 5 ps, between the ends of the tubes, which lie at multiples of 5 ps.
                for n in 0..220 {
                    let ps = f64::from(n).mul_add(5.0, -17.5);
                    let [one, other] = [&alone[0], &alone[1]].map(|profile| power_at(profile, ps));
                    let expected = match method {
                        ProfileMethod::Incoherent => one + other,
                        ProfileMethod::Coherent => (one.sqrt() + other.sqrt()).powi(2),
                    };
                    assert_abs_diff_eq!(power_at(&profile, ps), expected, epsilon = 1e-3);
                }
                assert!(power_at(&profile, 502.5).abs() < 1e-3, "{case}: {method}");
                let of_rays = both.total_energy() + method.interference(&both);
                assert_relative_eq!(energy_of(&profile), of_rays.value, max_relative = 1e-12);
            }
        }
        Ok(())
    }
    /// Two arms of 0.5 J each, flat tops of 300 ps the second of which arrives `delay` ps later,
    /// share 0.5 J·(1 − delay/300 ps) of their 1 J. `Incoherent` notes that their interference is
    /// missing while that is more than 1 %, so up to a delay of 294 ps. `Coherent` adds it, and the
    /// arms, in phase, gain twice what they share. The same light from two sources never interferes
    /// and gets no note.
    #[test]
    fn paths_that_arrive_together_interfere_or_are_noted() -> OpmResult<()> {
        let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
        let single = one_beamlet(&pulse, &SpectralPhase::default())?;
        for (delay, one_source, noted) in [
            (0.0, true, true),
            (293.0, true, true),
            (295.0, true, false),
            (0.0, false, false),
        ] {
            let mut rays = Vec::new();
            for ray in single.iter() {
                let mut transmitted = ray.clone();
                transmitted.scale_energy(0.5)?;
                let mut reflected = transmitted.clone();
                let mut tag = reflected.source_sample().unwrap();
                if !one_source {
                    tag.bundle = Uuid::from_u128(7);
                }
                let time = reflected.time() + Time::new::<picosecond>(delay);
                reflected.set_start(time, reflected.path_length(), tag);
                transmitted.record_surface_outcome(SurfaceOutcome::Transmitted);
                reflected.record_surface_outcome(SurfaceOutcome::Reflected);
                rays.extend([transmitted, reflected]);
            }
            let rays = rays_of(rays);
            let gain = if one_source { 1.0 - delay / 300.0 } else { 0.0 };
            for (method, energy, noted) in [
                (ProfileMethod::Incoherent, 1.0, noted),
                (ProfileMethod::Coherent, 1.0 + gain, false),
            ] {
                let result = method.profile(&rays);
                assert_relative_eq!(
                    energy_of(&result.profile.unwrap()),
                    energy,
                    max_relative = 1e-9
                );
                assert_eq!(
                    result.notes.len(),
                    usize::from(noted),
                    "{method}, {delay} ps: {:?}",
                    result.notes
                );
                assert!(result.notes.iter().all(|n| n.contains("interference")));
            }
        }
        Ok(())
    }
    /// Light of one wavelength interferes over the whole time both arms share. Two flat tops of
    /// 300 ps and 0.5 J, each with the power P, arrive `delay` ps apart, the second with the phase φ
    /// of its longer path. Together they have the power 2P·(1 + cos φ) while both arrive, and P
    /// while one does. They hold 1 J + 1 J·cos φ·(1 − delay/300 ps), in the profile and by the rays.
    ///
    /// Half a wave apart and at the same time they cancel, so there is no profile, but a note.
    #[test]
    fn narrowband_arms_interfere_while_both_arrive() -> OpmResult<()> {
        let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
        let single = one_beamlet(&pulse, &SpectralPhase::default())?;
        let alone = 0.5 / 300e-12;
        for delay in [0.0, 100.0, 400.0] {
            for waves in [0.0, 0.25, 0.5, 0.9] {
                let mut rays = Vec::new();
                for ray in single.iter() {
                    let mut transmitted = ray.clone();
                    transmitted.scale_energy(0.5)?;
                    let mut reflected = transmitted.clone();
                    let tag = reflected.source_sample().unwrap();
                    let time = reflected.time() + Time::new::<picosecond>(delay);
                    let path = reflected.path_length() + reflected.wavelength() * waves;
                    reflected.set_start(time, path, tag);
                    transmitted.record_surface_outcome(SurfaceOutcome::Transmitted);
                    reflected.record_surface_outcome(SurfaceOutcome::Reflected);
                    rays.extend([transmitted, reflected]);
                }
                let rays = rays_of(rays);
                let cosine = (2.0 * PI * waves).cos();
                let energy = (1.0 - delay / 300.0).max(0.0).mul_add(cosine, 1.0);
                let of_rays = rays.total_energy() + ProfileMethod::Coherent.interference(&rays);
                assert_abs_diff_eq!(of_rays.value, energy, epsilon = 1e-12);

                let result = TimeProfile::from_coherent_field(&rays);
                let is_dark = energy < 1e-12;
                assert_eq!(
                    result.notes.len(),
                    usize::from(is_dark),
                    "{:?}",
                    result.notes
                );
                assert!(result.notes.iter().all(|n| n.contains("cancels")));
                assert_eq!(result.profile.is_none(), is_dark);
                let Some(profile) = result.profile else {
                    continue;
                };
                assert_abs_diff_eq!(energy_of(&profile), energy, epsilon = 1e-12);
                // every 10 ps, between the steps at multiples of 50 ps
                for n in 0..60 {
                    let ps = f64::from(n).mul_add(10.0, -165.0);
                    let expected = match (ps.abs() < 150.0, (ps - delay).abs() < 150.0) {
                        (true, true) => 2.0 * alone * (1.0 + cosine),
                        (false, false) => 0.0,
                        _ => alone,
                    };
                    assert_abs_diff_eq!(power_at(&profile, ps), expected, epsilon = 1e-12 * alone);
                }
            }
        }
        Ok(())
    }
    /// Only the light in collapsed tubes counts for their note, not all light of its beamlet: of two
    /// arms with 0.5 J each, one is unchirped and one stretched about 500 times.
    #[test]
    fn only_the_collapsed_path_of_a_beamlet_is_noted() -> OpmResult<()> {
        let mut rays = Vec::new();
        for (gdd, outcome) in [
            (0.0, SurfaceOutcome::Transmitted),
            (5.0, SurfaceOutcome::Reflected),
        ] {
            for ray in one_beamlet(&spectrum_of(61)?, &chirp(gdd)?)?.iter() {
                let mut part = ray.clone();
                let tag = SourceSample {
                    bundle: Uuid::nil(),
                    ..part.source_sample().unwrap()
                };
                part.set_start(part.time(), part.path_length(), tag);
                part.scale_energy(0.5)?;
                part.record_surface_outcome(outcome);
                rays.push(part);
            }
        }
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        let collapsed = result.notes.iter().find(|n| n.contains("stretched"));
        assert!(
            collapsed.is_some_and(|n| n.starts_with("50.0 %")),
            "{:?}",
            result.notes
        );
        Ok(())
    }
    /// A note on light the profile lacks or shows wrongly comes only if that light holds more than
    /// 1 % of the energy, however many beamlets it is. Beside a pulse that suits the method, 100
    /// beamlets that do not share 0.99 % of the energy, or 1.01 %. Unchirped light in ray tubes is
    /// both collapsed and without duration, so it gets two notes.
    #[test]
    fn notes_go_by_the_share_of_the_energy() -> OpmResult<()> {
        let lines = LaserLines::new(vec![
            (nanometer!(1050.0), 1.0),
            (nanometer!(1054.0), 1.0),
            (nanometer!(1060.0), 1.0),
        ])?;
        let unchirped = one_beamlet(&spectrum_of(121)?, &chirp(0.0)?)?;
        let chirped = one_beamlet(&spectrum_of(121)?, &chirp(5.0)?)?;
        let coherent = ProfileMethod::Coherent;
        for (method, good, bad, expected) in [
            (
                coherent,
                &unchirped,
                one_beamlet(&lines, &chirp(1.0)?)?,
                &["equidistant"][..],
            ),
            (
                coherent,
                &unchirped,
                beamlet_lit_in_the_middle(&[1.0])?,
                &["one spectral sample"],
            ),
            (coherent, &unchirped, chirped.clone(), &["at least"]),
            (
                ProfileMethod::Incoherent,
                &chirped,
                unchirped.clone(),
                &["stretched", "single instants"],
            ),
        ] {
            for (share, noted) in [(0.0099, false), (0.0101, true)] {
                let mut rays = Vec::new();
                for ray in good.iter() {
                    let mut ray = ray.clone();
                    ray.scale_energy(1.0 - share)?;
                    rays.push(ray);
                }
                for beamlet in 0..100 {
                    for ray in bad.iter() {
                        let mut ray = ray.clone();
                        let sample = ray.source_sample().unwrap().sample as usize;
                        let tag = SourceSample::new(Uuid::from_u128(7), beamlet, sample)?;
                        ray.set_start(ray.time(), ray.path_length(), tag);
                        ray.scale_energy(share / 100.0)?;
                        rays.push(ray);
                    }
                }
                let result = method.profile(&rays_of(rays));
                assert!(result.profile.is_some());
                let expected = if noted { expected } else { &[] };
                assert_eq!(result.notes.len(), expected.len(), "{:?}", result.notes);
                for (note, words) in result.notes.iter().zip(expected) {
                    assert!(note.starts_with("1.0 %") && note.contains(words), "{note}");
                }
            }
        }
        Ok(())
    }
    /// Rays that do not know their place in a source are left out with a note: alone they give
    /// no profile, beside tagged rays they do not add to it.
    #[test]
    fn rays_without_a_place_in_a_source_are_left_out() -> OpmResult<()> {
        let raw = Ray::origin_along_z(nanometer!(800.0), joule!(3.0))?;
        let alone = TimeProfile::from_ray_tubes(&rays_of(vec![raw.clone()]));
        assert!(alone.profile.is_none());
        assert_eq!(alone.notes.len(), 1);

        let mixed = rays_of(vec![
            tagged(0.0, 1.0, 0, 800.0)?,
            tagged(2.0, 1.0, 1, 800.0)?,
            raw,
        ]);
        let result = TimeProfile::from_ray_tubes(&mixed);
        assert_relative_eq!(
            energy_of(&result.profile.unwrap()),
            2.0,
            max_relative = 1e-12
        );
        assert!(result.notes.iter().any(|n| n.starts_with("1 rays")));
        Ok(())
    }
    /// Two sources whose beamlets have the same index stay apart: samples 0 and 1 of one arrive at
    /// 0 and 1 ps, those of the other at 10 and 11 ps. Each source spans its own tubes, from −0.5
    /// to 1.5 ps and from 9.5 to 11.5 ps, and nothing lies between. Taken as one beamlet, the
    /// samples would arrive twice and give no profile.
    #[test]
    fn beamlets_of_two_sources_stay_apart() -> OpmResult<()> {
        let mut rays = vec![tagged(0.0, 1.0, 0, 800.0)?, tagged(1.0, 1.0, 1, 800.0)?];
        for (sample, ps) in [(0, 10.0), (1, 11.0)] {
            let mut ray = tagged(ps, 1.0, sample, 800.0)?;
            let tag = SourceSample::new(Uuid::from_u128(1), 0, sample)?;
            ray.set_start(Time::new::<picosecond>(ps), Length::zero(), tag);
            rays.push(ray);
        }
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        assert_relative_eq!(power_at(&profile, 0.5), 1e12, max_relative = 1e-12);
        assert_relative_eq!(power_at(&profile, 10.5), 1e12, max_relative = 1e-12);
        assert_eq!(power_at(&profile, 5.0), 0.0);
        assert_relative_eq!(energy_of(&profile), 4.0, max_relative = 1e-12);
        Ok(())
    }
    /// A lone sample, between gaps where rays were lost, has no tube: its energy is left out with
    /// a note that says how much.
    #[test]
    fn a_lone_sample_is_left_out_with_a_note() -> OpmResult<()> {
        let rays = vec![
            tagged(0.0, 1.0, 0, 800.0)?,
            tagged(1.0, 1.0, 1, 800.0)?,
            tagged(5.0, 2.0, 3, 800.0)?,
        ];
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        assert_relative_eq!(
            energy_of(&result.profile.unwrap()),
            2.0,
            max_relative = 1e-12
        );
        assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
        assert!(result.notes[0].starts_with("50.0 %"), "{:?}", result.notes);
        Ok(())
    }
    /// A Gaussian spectrum of 10 nm FWHM around 1054 nm, sampled from 1024 to 1084 nm.
    fn spectrum_of(samples: usize) -> OpmResult<Gaussian> {
        Gaussian::new(
            (nanometer!(1024.0), nanometer!(1084.0)),
            samples,
            nanometer!(1054.0),
            nanometer!(10.0),
            1.0,
        )
    }
    /// A spectral phase of `gdd` ps².
    fn chirp(gdd: f64) -> OpmResult<SpectralPhase> {
        let ps = Time::new::<picosecond>(1.0);
        SpectralPhase::new(ps * ps * gdd, ps * ps * ps * 0.0)
    }
    /// The Fourier-limited intensity FWHM 4·ln2/Δω_S of the test spectrum, Δω_S the FWHM of its
    /// power spectrum over ω, from its half-maximum wavelengths 1049 and 1059 nm.
    fn fourier_limit() -> f64 {
        let c = 299_792_458.0;
        4.0 * f64::ln(2.0) / (2.0 * PI * c * (1.0 / 1049e-9 - 1.0 / 1059e-9))
    }
    /// The powers of a sampled profile.
    fn powers(profile: &TimeProfile) -> Vec<f64> {
        profile.samples.iter().map(|(_, p)| p.value).collect()
    }

    /// Without a phase the field is Fourier limited. Its FWHM is 4·ln2/Δω_S ≈ 163 fs, up to the
    /// part of the λ² weight that is not Gaussian in ω, of order (10/1054)² ≈ 1e-4. The field is
    /// sampled Δt ≈ 7.6 fs apart (an eighth of 2π/Δω over 1024 to 1084 nm), with σ ≈ 69 fs:
    ///
    /// - The highest sample may miss the peak by Δt/2 and lie lower by (Δt/2)²/(2σ²) ≈ 0.15 %;
    ///   the half maximum drops with it and widens the FWHM by that over 2·ln2, 0.18 fs.
    /// - The crossings are interpolated linearly: per side Δt²/8·|P″/P′| = Δt²/8·0.33/σ ≈ 0.04 fs.
    ///
    /// The width is right to 0.5 fs. Over its window the profile holds the energy up to e^(−32),
    /// and its samples, finer than |E|² needs, sum it exactly: 1 J to 1e-6.
    #[test]
    fn a_fourier_limited_gaussian_has_its_time_bandwidth_product() -> OpmResult<()> {
        let rays = one_beamlet(&spectrum_of(121)?, &SpectralPhase::default())?;
        let result = TimeProfile::from_coherent_field(&rays);
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        assert_abs_diff_eq!(
            profile.fwhm().unwrap().value,
            fourier_limit(),
            epsilon = 0.5e-15
        );
        assert_relative_eq!(energy_of(&profile), 1.0, max_relative = 1e-6);
        Ok(())
    }
    /// A linear chirp of 0.5 ps² stretches the Gaussian to τ₀·√(1 + (4·ln2·GDD/τ₀²)²) ≈ 8.5 ps,
    /// τ₀ the Fourier limit. 2001 samples keep the period 2π/δω ≈ 123 ps longer than the pulse.
    /// The λ² weight changes the width by order 1e-4, the sampling by less: right to 0.2 %.
    #[test]
    fn a_chirped_gaussian_has_its_analytic_width() -> OpmResult<()> {
        let rays = one_beamlet(&spectrum_of(2001)?, &chirp(0.5)?)?;
        let result = TimeProfile::from_coherent_field(&rays);
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        let tau_0 = fourier_limit();
        let expected = tau_0 * (4.0 * f64::ln(2.0) * 0.5e-24 / (tau_0 * tau_0)).hypot(1.0);
        assert_relative_eq!(profile.fwhm().unwrap().value, expected, max_relative = 2e-3);
        assert_relative_eq!(energy_of(&profile), 1.0, max_relative = 1e-6);
        Ok(())
    }
    /// The same chirp over 121 samples: the pulse is longer than the period, so the field would
    /// overlap itself. The note names how many samples it needs, and with them the field fits.
    #[test]
    fn too_strong_a_chirp_for_its_sampling_is_noted() -> OpmResult<()> {
        let coarse =
            TimeProfile::from_coherent_field(&one_beamlet(&spectrum_of(121)?, &chirp(0.5)?)?);
        assert!(coarse.profile.is_none());
        let note = coarse
            .notes
            .iter()
            .find(|n| n.contains("at least"))
            .unwrap();
        let needed: usize = note
            .split("at least ")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|n| n.parse().ok())
            .unwrap();
        let fine =
            TimeProfile::from_coherent_field(&one_beamlet(&spectrum_of(needed)?, &chirp(0.5)?)?);
        assert!(fine.notes.is_empty(), "{:?}", fine.notes);
        assert!(fine.profile.is_some());
        Ok(())
    }
    /// Three laser lines at 1050, 1054 and 1060 nm are no equidistant frequency grid: they are
    /// left out of the coherent profile with a note.
    #[test]
    fn laser_lines_are_left_out_of_the_coherent_profile() -> OpmResult<()> {
        let lines = LaserLines::new(vec![
            (nanometer!(1050.0), 1.0),
            (nanometer!(1054.0), 1.0),
            (nanometer!(1060.0), 1.0),
        ])?;
        let result = TimeProfile::from_coherent_field(&one_beamlet(&lines, &chirp(1.0)?)?);
        assert!(result.profile.is_none());
        assert!(
            result.notes.iter().any(|n| n.contains("equidistant")),
            "{:?}",
            result.notes
        );
        Ok(())
    }
    /// The test spectrum over 121 samples, its energies replaced by `energies` in J from the 60th
    /// sample on and by zero elsewhere.
    fn beamlet_lit_in_the_middle(energies: &[f64]) -> OpmResult<Rays> {
        let mut rays = one_beamlet(&spectrum_of(121)?, &SpectralPhase::default())?;
        for (sample, ray) in rays.iter_mut().enumerate() {
            let energy = sample
                .checked_sub(60)
                .and_then(|i| energies.get(i))
                .unwrap_or(&0.0);
            ray.scale_energy(energy / ray.energy().value)?;
        }
        Ok(rays)
    }
    /// A spectrum narrower than its sampling has no pulse width to rebuild: the beamlet is left out
    /// with a note that asks for a finer sampling, not for one against too strong a chirp.
    ///
    /// - One of 121 samples carries all the energy, as behind a narrow filter: σ_ω is zero.
    /// - A Gaussian of 0.1 nm FWHM sampled 1 nm apart: the neighbors of the peak carry
    ///   e^(−4·ln2·100) of its energy, and the window would be about 1e60 periods long.
    /// - Two neighboring samples share the energy as p to 1 − p, so σ_ω = √(p·(1 − p))·δω. The
    ///   limit of δω/4 lies at p = 0.933: 0.94 is left out as unresolved. At 0.92 the spectrum
    ///   counts as resolved, but its pulse is longer than the period, which its own note says.
    #[test]
    fn a_spectrum_narrower_than_its_sampling_is_noted() -> OpmResult<()> {
        let narrow = Gaussian::new(
            (nanometer!(1044.0), nanometer!(1064.0)),
            21,
            nanometer!(1054.0),
            nanometer!(0.1),
            1.0,
        )?;
        for (rays, expected) in [
            (beamlet_lit_in_the_middle(&[1.0])?, "one spectral sample"),
            (
                one_beamlet(&narrow, &SpectralPhase::default())?,
                "one spectral sample",
            ),
            (
                beamlet_lit_in_the_middle(&[0.94, 0.06])?,
                "one spectral sample",
            ),
            (beamlet_lit_in_the_middle(&[0.92, 0.08])?, "at least"),
        ] {
            let result = TimeProfile::from_coherent_field(&rays);
            assert!(result.profile.is_none());
            assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
            assert!(result.notes[0].contains(expected), "{:?}", result.notes);
        }
        Ok(())
    }
    /// A beamlet without energy, as behind a filter that blocks it all, adds nothing to the
    /// profile and is no reason for a note.
    #[test]
    fn a_dark_beamlet_is_left_out_without_a_note() -> OpmResult<()> {
        let dark = beamlet_lit_in_the_middle(&[])?;
        let alone = TimeProfile::from_coherent_field(&dark);
        assert_eq!(alone, ProfileResult::default());

        let lit = one_beamlet(&spectrum_of(121)?, &SpectralPhase::default())?;
        let expected = TimeProfile::from_coherent_field(&lit);
        assert!(expected.profile.is_some());
        let both = rays_of(lit.iter().chain(dark.iter()).cloned().collect());
        assert_eq!(TimeProfile::from_coherent_field(&both), expected);
        Ok(())
    }
    /// What a method says against a source before a run agrees with what it makes of its rays: raw
    /// rays and a single laser line suit neither method, several laser lines suit the ray tubes
    /// only, and a continuous spectrum or a narrowband pulse suits both. The chirp of 1 ps² gives
    /// the lines different arrival times, without which no method could show them; the single line
    /// arrives at one instant all the same.
    #[test]
    fn a_method_names_the_sources_it_does_not_suit() -> OpmResult<()> {
        let single_line = LaserLines::new(vec![(nanometer!(1054.0), 1.0)])?;
        let lines = LaserLines::new(vec![
            (nanometer!(1050.0), 1.0),
            (nanometer!(1054.0), 1.0),
            (nanometer!(1060.0), 1.0),
        ])?;
        let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
        let collimated = |spectrum: SpecDistType| {
            RayDataSource::Collimated(CollimatedSrc::new(
                Hexapolar::default().into(),
                UniformDist::default().into(),
                spectrum,
            ))
        };
        let raw_rays = rays_of(vec![Ray::origin_along_z(nanometer!(1054.0), joule!(1.0))?]);
        let cases = [
            (RayDataSource::Raw(raw_rays.clone()), raw_rays, false, false),
            (
                collimated(single_line.clone().into()),
                one_beamlet(&single_line, &chirp(1.0)?)?,
                false,
                false,
            ),
            (
                collimated(lines.clone().into()),
                one_beamlet(&lines, &chirp(1.0)?)?,
                false,
                true,
            ),
            (
                collimated(spectrum_of(2001)?.into()),
                one_beamlet(&spectrum_of(2001)?, &chirp(0.5)?)?,
                true,
                true,
            ),
            (
                collimated(pulse.clone().into()),
                one_beamlet(&pulse, &SpectralPhase::default())?,
                true,
                true,
            ),
        ];
        for (source, rays, coherent, tubes) in cases {
            for (method, suits) in [
                (ProfileMethod::Coherent, coherent),
                (ProfileMethod::Incoherent, tubes),
            ] {
                assert_eq!(method.reason_against(&source).is_none(), suits);
                assert_eq!(method.profile(&rays).profile.is_some(), suits);
            }
        }
        Ok(())
    }
    /// A narrowband pulse has no spectral samples: its coherent profile is its envelope, the steps
    /// of its ray tubes, and its display is as open to choice as theirs.
    #[test]
    fn a_narrowband_pulse_is_its_envelope() -> OpmResult<()> {
        let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
        let rays = one_beamlet(&pulse, &SpectralPhase::default())?;
        let coherent = TimeProfile::from_coherent_field(&rays);
        assert!(coherent.notes.is_empty(), "{:?}", coherent.notes);
        assert_eq!(coherent, TimeProfile::from_ray_tubes(&rays));
        Ok(())
    }
    /// Each ray of a Fourier-limited beamlet split into two halves over two paths. In phase their
    /// amplitudes √(E/2) add to √(2E): twice the power of the single beamlet everywhere.
    ///
    /// Half a wavelength apart they cancel. If one amplitude is smaller by the part ε, the share
    /// ε²/2 of the energy is left. Below 1e-12, so up to ε = 1.41e-6, it counts as rounding: there is
    /// no profile, but a note. Above it there is one.
    #[test]
    fn two_paths_interfere() -> OpmResult<()> {
        let single = one_beamlet(&spectrum_of(121)?, &SpectralPhase::default())?;
        let reference = powers(&TimeProfile::from_coherent_field(&single).profile.unwrap());
        let peak = reference.iter().copied().fold(0.0, f64::max);
        for (shift, smaller_by, is_lit) in [
            (0.0, 0.0, true),
            (0.5, 0.0, false),
            (0.5, 1.3e-6, false),
            (0.5, 1.6e-6, true),
        ] {
            let mut rays = Vec::new();
            for ray in single.iter() {
                let mut half = ray.clone();
                half.scale_energy(0.5)?;
                let mut other = half.clone();
                other.scale_energy((1.0_f64 - smaller_by).powi(2))?;
                let tag = other.source_sample().unwrap();
                let path = other.path_length() + other.wavelength() * shift;
                other.set_start(other.time(), path, tag);
                half.record_surface_outcome(SurfaceOutcome::Transmitted);
                other.record_surface_outcome(SurfaceOutcome::Reflected);
                rays.extend([half, other]);
            }
            let result = TimeProfile::from_coherent_field(&rays_of(rays));
            assert_eq!(result.profile.is_some(), is_lit, "{shift}, {smaller_by}");
            if !is_lit {
                assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
                assert!(result.notes[0].contains("cancels"), "{:?}", result.notes);
                continue;
            }
            assert!(result.notes.is_empty(), "{:?}", result.notes);
            let profile = powers(&result.profile.unwrap());
            assert_eq!(profile.len(), reference.len());
            for (power, single) in profile.iter().zip(&reference) {
                let expected = if shift > 0.0 { 0.0 } else { 2.0 * single };
                // the light left of 1.6e-6 adds 1.28e-12 of the peak
                assert_abs_diff_eq!(*power, expected, epsilon = 2e-12 * peak);
            }
        }
        Ok(())
    }
    /// The start points of a beam on one axis in mm, each with the length it stands for: even ones,
    /// or ones that lie closer together in the middle.
    fn axis_points(dense_in_the_middle: bool) -> Vec<(f64, f64)> {
        let (end, count) = if dense_in_the_middle {
            (3.0_f64.asinh(), 14)
        } else {
            (3.0, 12)
        };
        let step = 2.0 * end / f64::from(count);
        (0..=count)
            .map(|i| {
                let u = step.mul_add(f64::from(i), -end);
                if dense_in_the_middle {
                    (u.sinh(), u.cosh() * step)
                } else {
                    (u, step)
                }
            })
            .collect()
    }
    /// The start points of a beam in mm, at all pairs of [`axis_points`], each with the area it
    /// stands for.
    fn beam_points(dense_in_the_middle: bool) -> Vec<(f64, f64, f64)> {
        let axis = axis_points(dense_in_the_middle);
        axis.iter()
            .flat_map(|(x, dx)| axis.iter().map(move |(y, dy)| (*x, *y, dx * dy)))
            .collect()
    }
    /// Where and how an arm of light arrives: its start points moved by `offset` and scaled by
    /// `scale`, along `direction`, after an optical path longer by `longer_by`.
    struct Arm {
        offset: (f64, f64),
        scale: f64,
        direction: Vector3<f64>,
        longer_by: Length,
    }
    impl Arm {
        /// An arm that arrives along z, moved by `offset` in mm, longer by `longer_by` nm.
        fn moved(offset: (f64, f64), longer_by: f64) -> Self {
            Self {
                offset,
                scale: 1.0,
                direction: Vector3::z(),
                longer_by: nanometer!(longer_by),
            }
        }
        /// The rays of this arm with 0.5 J: a Gaussian beam of w = 1 mm, sampled at `points` in mm,
        /// each with the area it stands for, and the Fourier-limited test spectrum in 31 samples.
        fn rays(&self, points: &[(f64, f64, f64)], outcome: SurfaceOutcome) -> OpmResult<Vec<Ray>> {
            let lines = one_beamlet(&spectrum_of(31)?, &SpectralPhase::default())?;
            let intensity = |x: f64, y: f64| f64::exp(-2.0 * x.mul_add(x, y * y));
            let total: f64 = points
                .iter()
                .map(|(x, y, area)| intensity(*x, *y) * area)
                .sum();
            let mut rays = Vec::new();
            for (beamlet, (x, y, area)) in points.iter().enumerate() {
                let share = 0.5 * intensity(*x, *y) * area / total;
                for (sample, line) in lines.iter().enumerate() {
                    let position = millimeter!(
                        self.scale.mul_add(*x, self.offset.0),
                        self.scale.mul_add(*y, self.offset.1),
                        0.0
                    );
                    let energy = line.energy() * share;
                    let mut ray = Ray::new(position, self.direction, line.wavelength(), energy)?;
                    let tag = SourceSample::new(Uuid::nil(), beamlet, sample)?;
                    ray.set_start(Time::zero(), self.longer_by, tag);
                    ray.record_surface_outcome(outcome);
                    rays.push(ray);
                }
            }
            Ok(rays)
        }
    }
    /// Words of the notes on two arms whose overlap is only estimated, or not known at all.
    const ESTIMATED: &str = "only estimated";
    const UNMEASURED: &str = "More start points";

    /// The coherent profile of up to three arms with 0.5 J each, which must come with one note that
    /// contains `note`, or without any. The monitor takes their paths in the order given. The energy
    /// of the profile must be that of the rays with their interference, to the 1e-6 of the arms that
    /// the profile may lack.
    fn profile_of_arms(
        points: &[(f64, f64, f64)],
        arms: &[&Arm],
        note: Option<&str>,
    ) -> OpmResult<TimeProfile> {
        let outcomes = [
            SurfaceOutcome::Passed,
            SurfaceOutcome::Transmitted,
            SurfaceOutcome::Reflected,
        ];
        let mut rays = Vec::new();
        for (arm, outcome) in arms.iter().zip(outcomes) {
            rays.extend(arm.rays(points, outcome)?);
        }
        let rays = rays_of(rays);
        let result = TimeProfile::from_coherent_field(&rays);
        let notes = &result.notes;
        assert_eq!(notes.len(), usize::from(note.is_some()), "{notes:?}");
        assert!(
            notes.iter().zip(note).all(|(n, words)| n.contains(words)),
            "{notes:?}"
        );
        let profile = result.profile.unwrap();
        let of_rays = rays.total_energy() + ProfileMethod::Coherent.interference(&rays);
        assert_abs_diff_eq!(
            energy_of(&profile),
            of_rays.value,
            epsilon = 1e-6 * to_f64(arms.len())
        );
        Ok(profile)
    }
    /// The energy-weighted mean of cos(ω·ΔL/c) over the test spectrum, ΔL given in nm: the
    /// interference of two arms of 0.5 J that overlap completely.
    fn interference(longer_by: f64) -> OpmResult<f64> {
        let lines = one_beamlet(&spectrum_of(31)?, &SpectralPhase::default())?;
        Ok(lines
            .iter()
            .map(|ray| {
                let phase = 2.0 * PI * (nanometer!(longer_by) / ray.wavelength()).value;
                ray.energy().value * phase.cos()
            })
            .sum())
    }
    /// Two Gaussian beams of w = 1 mm and 0.5 J each interfere as far as their amplitudes overlap:
    /// together they hold 1 J·(1 + γ·cos φ). The integral of the product of both amplitudes over
    /// the plane is
    ///
    /// - γ = exp(−δ²/(2w²)) for an offset δ, along an axis or across both, and
    /// - γ = 2·w₁·w₂/(w₁² + w₂²) = 12/13 for one beam 1.5 times as wide as the other.
    ///
    /// It does not matter whether the start points lie evenly, with energies that follow the
    /// Gaussian, or closer together in the middle. The sums over them give the variance w²/4 of the
    /// beams to 3e-7, and so γ to 1e-6. The profile holds the energy to 1e-6: 2e-6 in all.
    #[test]
    fn two_beams_interfere_as_far_as_they_overlap() -> OpmResult<()> {
        for (dense_in_the_middle, offset, scale, overlap) in [
            (false, (0.5, 0.0), 1.0, f64::exp(-0.125)),
            (false, (0.6, 0.8), 1.0, f64::exp(-0.5)),
            (true, (0.6, 0.8), 1.0, f64::exp(-0.5)),
            (false, (0.0, 2.0), 1.0, f64::exp(-2.0)),
            (false, (0.0, 0.0), 1.5, 12.0 / 13.0),
        ] {
            let points = beam_points(dense_in_the_middle);
            for longer_by in [0.0, 527.0] {
                let moved = Arm {
                    scale,
                    ..Arm::moved(offset, longer_by)
                };
                let arms = [&Arm::moved((0.0, 0.0), 0.0), &moved];
                let profile = profile_of_arms(&points, &arms, Some(ESTIMATED))?;
                assert_abs_diff_eq!(
                    energy_of(&profile),
                    overlap.mul_add(interference(longer_by)?, 1.0),
                    epsilon = 2e-6
                );
            }
        }
        Ok(())
    }
    /// Two beams 10 mm apart, ten times their size, do not interfere: the monitor holds their 1 J,
    /// whatever the phase between them. Arriving at 45° to the monitor, they still arrive at the
    /// same time, with the duration of one of them. Compared at a point in the middle between them,
    /// one would come 24 ps before the other.
    #[test]
    fn beams_apart_add_in_power() -> OpmResult<()> {
        let points = beam_points(false);
        let oblique = |x: f64, longer_by: f64| Arm {
            direction: Vector3::new(1.0, 0.0, 1.0),
            ..Arm::moved((x, 0.0), longer_by)
        };
        let here = oblique(0.0, 0.0);
        let alone = TimeProfile::from_coherent_field(&rays_of(
            here.rays(&points, SurfaceOutcome::Transmitted)?,
        ))
        .profile
        .unwrap();
        for longer_by in [0.0, 263.5, 527.0] {
            let profile = profile_of_arms(&points, &[&here, &oblique(10.0, longer_by)], None)?;
            assert_relative_eq!(energy_of(&profile), 1.0, max_relative = 1e-6);
            // One arm later by half a wave, 1.8 fs, adds (0.9 fs)² to the variance of (69 fs)².
            assert_relative_eq!(
                profile.rms_duration().unwrap().value,
                alone.rms_duration().unwrap().value,
                epsilon = 0.0,
                max_relative = 1e-4
            );
        }
        Ok(())
    }
    /// Start points on a line along x tell nothing about the size of the beam along y. An offset
    /// along the line overlaps as the integral along it says, exp(−δ²/(2w²)); one across it counts
    /// as complete, and so does any offset of a single start point. A note then asks for more start
    /// points, unless the offset is below 1 µm, about a wavelength.
    #[test]
    fn only_the_extent_of_a_beam_limits_its_overlap() -> OpmResult<()> {
        let line: Vec<(f64, f64, f64)> = axis_points(false)
            .iter()
            .map(|(x, dx)| (*x, 0.0, *dx))
            .collect();
        let point = &[(0.0, 0.0, 1.0)][..];
        for (points, offset, overlap, note) in [
            (&line[..], (1.0, 0.0), f64::exp(-0.5), Some(ESTIMATED)),
            (&line[..], (1.0, 3.0), f64::exp(-0.5), Some(UNMEASURED)),
            (&line[..], (0.0, 3.0), 1.0, Some(UNMEASURED)),
            (point, (1.0, 3.0), 1.0, Some(UNMEASURED)),
            (point, (0.0, 1.1e-3), 1.0, Some(UNMEASURED)),
            (point, (0.0, 0.9e-3), 1.0, None),
        ] {
            let arms = [&Arm::moved((0.0, 0.0), 0.0), &Arm::moved(offset, 0.0)];
            let profile = profile_of_arms(points, &arms, note)?;
            assert_abs_diff_eq!(energy_of(&profile), 1.0 + overlap, epsilon = 2e-6);
        }
        Ok(())
    }
    /// Three beams of 0.5 J in phase, 2.2·w apart in a row. Each interferes with the next one by
    /// γ = e^(−2.42) = 0.089, the outer ones by e^(−9.68) = 6e-5, which alone would set them apart:
    /// 1.5 J + 2·e^(−2.42) + e^(−9.68), whether the one in the middle comes first or last.
    #[test]
    fn a_beam_in_the_middle_joins_two_others() -> OpmResult<()> {
        let points = beam_points(false);
        let [left, middle, right] = [-2.2, 0.0, 2.2].map(|x| Arm::moved((x, 0.0), 0.0));
        let expected = 2.0_f64.mul_add(f64::exp(-2.42), 1.5) + f64::exp(-9.68);
        for arms in [[&middle, &left, &right], [&left, &right, &middle]] {
            let profile = profile_of_arms(&points, &arms, Some(ESTIMATED))?;
            assert_abs_diff_eq!(energy_of(&profile), expected, epsilon = 3e-6);
        }
        Ok(())
    }
    /// How far two arms interfere is only estimated, and a note says so,
    ///
    /// - if their overlap γ lies between 1 and 99 %. Offset by δ they have γ = exp(−δ²/(2w²)), which
    ///   is 99 % at δ = 0.1418·w and 1 % at 3.035·w.
    /// - if their start points do not lie on each other. One arm m times as wide as the other has
    ///   the offsets (m − 1)·x, and their variance is 2·(m − 1)²/(1 + m²) of the mean variance of
    ///   both beams: 1 % at m = 1.1054, where γ = 99.5 % tells nothing. Nor does it for an arm turned
    ///   upside down, m = −1, with γ = 1.
    ///
    /// Arms that arrive one after the other do not interfere and get no note. Of their 1 J, two
    /// Gaussian pulses of the RMS duration σ, Δ apart, share ½·erfc(Δ/(2√2·σ)): 1 % at 4.653·σ.
    /// The λ² weight of the spectrum changes σ by order 1e-4.
    #[test]
    fn an_estimated_interference_is_noted() -> OpmResult<()> {
        let points = beam_points(false);
        let sigma = fourier_limit() / (8.0 * f64::ln(2.0)).sqrt();
        let c = speed_of_light_in_vacuum().value;
        for (offset, scale, delay, noted) in [
            (0.0, 1.0, 0.0, false),
            (0.140, 1.0, 0.0, false),
            (0.143, 1.0, 0.0, true),
            (3.03, 1.0, 0.0, true),
            (3.04, 1.0, 0.0, false),
            (0.0, 1.10, 0.0, false),
            (0.0, 1.11, 0.0, true),
            (0.0, -1.0, 0.0, true),
            (1.0, 1.0, 4.6, true),
            (1.0, 1.0, 4.7, false),
        ] {
            let other = Arm {
                scale,
                ..Arm::moved((offset, 0.0), delay * sigma * c * 1e9)
            };
            let arms = [&Arm::moved((0.0, 0.0), 0.0), &other];
            profile_of_arms(&points, &arms, noted.then_some(ESTIMATED))?;
        }
        Ok(())
    }
    /// A grating without its counterpart leaves the wavelengths of a beam side by side. Each moves
    /// by k times its distance to the mean of the spectrum. Over the spectrum these moves have the
    /// variance k²·σ_λ², and a note comes once that is more than 1 % of the variance of the beam,
    /// 2·w²/4 over both axes for w = 1 mm. `Incoherent` takes only the arrival times and has nothing
    /// to note on it but its collapsed tubes. The start points give the variance of the beam to
    /// 3e-7.
    #[test]
    fn wavelengths_side_by_side_are_noted() -> OpmResult<()> {
        let arm = Arm::moved((0.0, 0.0), 0.0).rays(&beam_points(false), SurfaceOutcome::Passed)?;
        let total: f64 = arm.iter().map(|ray| ray.energy().value).sum();
        let mean = |f: &dyn Fn(f64) -> f64| -> f64 {
            arm.iter()
                .map(|ray| f(ray.wavelength().value) * ray.energy().value / total)
                .sum()
        };
        let center = mean(&|wavelength| wavelength);
        let sigma = mean(&|wavelength| (wavelength - center).powi(2)).sqrt();
        let at_threshold = (0.01 * 0.5e-6_f64).sqrt() / sigma;
        for (dispersion, noted) in [(0.0, false), (0.99, false), (1.01, true)] {
            let mut rays = Vec::new();
            for ray in &arm {
                let aside = dispersion * at_threshold * (ray.wavelength().value - center);
                let position =
                    ray.position() + Vector3::new(meter!(aside), meter!(0.0), meter!(0.0));
                let mut moved =
                    Ray::new(position, ray.direction(), ray.wavelength(), ray.energy())?;
                moved.set_start(Time::zero(), Length::zero(), ray.source_sample().unwrap());
                rays.push(moved);
            }
            let rays = rays_of(rays);
            let notes = TimeProfile::from_coherent_field(&rays).notes;
            assert_eq!(notes.len(), usize::from(noted), "{notes:?}");
            assert!(
                notes
                    .iter()
                    .all(|n| n.starts_with("100.0 %") && n.contains("side by side"))
            );
            let notes = TimeProfile::from_ray_tubes(&rays).notes;
            assert!(!notes.iter().any(|n| n.contains("side by side")));
        }
        Ok(())
    }
    /// Two arms of a narrowband pulse, in phase and offset by δ, interfere as far as they overlap,
    /// by γ = exp(−δ²/(2w²)), which is 1 % at 3.035·w. Below that they arrive side by side, and
    /// neither method has anything to note, though both arrive at the same time.
    ///
    /// - `Incoherent` notes the missing interference.
    /// - `Coherent` adds γ times the energy of both arms, to 1e-6, and notes that a partial overlap
    ///   is only estimated. A single start point tells nothing of the overlap, so it counts as
    ///   complete, and a note asks for more of them.
    #[test]
    fn narrowband_arms_interfere_as_far_as_they_overlap() -> OpmResult<()> {
        let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
        let single = one_beamlet(&pulse, &SpectralPhase::default())?;
        let missing = Some("leaves out its interference");
        let beam = &beam_points(false)[..];
        let point = &[(0.0, 0.0, 1.0)][..];
        let at_low_overlap = f64::exp(-0.5 * 3.03 * 3.03);
        for (points, offset, overlap, incoherent, coherent) in [
            (beam, 0.0, 1.0, missing, None),
            (beam, 1.0, f64::exp(-0.5), missing, Some(ESTIMATED)),
            (beam, 3.03, at_low_overlap, missing, Some(ESTIMATED)),
            (beam, 3.04, 0.0, None, None),
            (point, 1.0, 1.0, missing, Some(UNMEASURED)),
        ] {
            let mut rays = Vec::new();
            for (x, outcome) in [
                (0.0, SurfaceOutcome::Transmitted),
                (offset, SurfaceOutcome::Reflected),
            ] {
                for (beamlet, (px, py, area)) in points.iter().enumerate() {
                    let share = area * f64::exp(-2.0 * px.mul_add(*px, py * py));
                    for (sample, line) in single.iter().enumerate() {
                        let position = millimeter!(px + x, *py, 0.0);
                        let energy = line.energy() * share;
                        let mut ray = Ray::new(position, Vector3::z(), line.wavelength(), energy)?;
                        let tag = SourceSample::new(Uuid::nil(), beamlet, sample)?;
                        ray.set_start(line.time(), Length::zero(), tag);
                        ray.record_surface_outcome(outcome);
                        rays.push(ray);
                    }
                }
            }
            let rays = rays_of(rays);
            for (method, overlap, note) in [
                (ProfileMethod::Incoherent, 0.0, incoherent),
                (ProfileMethod::Coherent, overlap, coherent),
            ] {
                let ProfileResult { profile, notes } = method.profile(&rays);
                assert_eq!(notes.len(), usize::from(note.is_some()), "{notes:?}");
                assert!(
                    notes.iter().zip(note).all(|(n, words)| n.contains(words)),
                    "{notes:?}"
                );
                assert_relative_eq!(
                    energy_of(&profile.unwrap()),
                    rays.total_energy().value * (1.0 + overlap),
                    max_relative = 1e-6
                );
            }
        }
        Ok(())
    }
    /// A dichroic splitter sends a part of the spectrum over one arm and the rest over the other:
    /// the blue half, or the sample in the middle alone. Where both arms meet again, they form the
    /// pulse of the whole spectrum, though no wavelength arrives twice.
    #[test]
    fn the_parts_of_a_spectrum_join_to_one_pulse() -> OpmResult<()> {
        let whole = one_beamlet(&spectrum_of(121)?, &SpectralPhase::default())?;
        let expected = TimeProfile::from_coherent_field(&whole).profile.unwrap();
        for reflected in [0..60, 60..61] {
            let mut rays = Vec::new();
            for (sample, ray) in whole.iter().enumerate() {
                let mut part = ray.clone();
                part.record_surface_outcome(if reflected.contains(&sample) {
                    SurfaceOutcome::Reflected
                } else {
                    SurfaceOutcome::Transmitted
                });
                rays.push(part);
            }
            let joined = TimeProfile::from_coherent_field(&rays_of(rays));
            assert!(joined.notes.is_empty(), "{:?}", joined.notes);
            let joined = joined.profile.unwrap();
            assert_relative_eq!(
                joined.fwhm().unwrap().value,
                expected.fwhm().unwrap().value,
                epsilon = 0.0,
                max_relative = 1e-9
            );
            assert_relative_eq!(energy_of(&joined), 1.0, max_relative = 1e-6);
        }
        Ok(())
    }
    /// A Fourier-limited beamlet delayed by 100 ps in both its arrival times and its optical path
    /// (30 mm of vacuum) peaks at 100 ps, within half a time step of 7.6 fs. With the sign of the
    /// phase turned, its field would lie at −100 ps, outside its window.
    #[test]
    fn a_delayed_beamlet_peaks_at_its_delay() -> OpmResult<()> {
        let delay = Time::new::<picosecond>(100.0);
        let path = delay * crate::utils::physical_constants::speed_of_light_in_vacuum();
        let mut rays = one_beamlet(&spectrum_of(121)?, &SpectralPhase::default())?;
        for ray in rays.iter_mut() {
            let tag = ray.source_sample().unwrap();
            ray.set_start(ray.time() + delay, ray.path_length() + path, tag);
        }
        let profile = TimeProfile::from_coherent_field(&rays).profile.unwrap();
        let (peak_time, _) = profile
            .samples
            .iter()
            .max_by(|a, b| a.1.value.total_cmp(&b.1.value))
            .unwrap();
        assert_abs_diff_eq!(peak_time.value, 100e-12, epsilon = 3.9e-15);
        assert_relative_eq!(energy_of(&profile), 1.0, max_relative = 1e-6);
        Ok(())
    }
    /// The profile is that of the fields summed up directly, Σ_k √(E_k·δω/2π)·e^(i·ω_k·(L_k/c − t)), also
    /// where no time grid suits all light: two chirped pulses with different spectra and samplings,
    /// 3.7 ps apart, of which the first has lost two samples at its edge and one behind a gap.
    ///
    /// Each field ends at the window of its pulse. The light outside it, of the cut edges and of the
    /// gap, has less than 2e-9 of the power a² of the strongest sample. The bound below is 4e-11 of the
    /// square of all amplitudes together, some (30·a)², so twenty times as much.
    ///
    /// The phases reach ω·12 ps ≈ 2.2e4 rad. Some four roundings of 2^(−53) in each of both sums make
    /// them err by 2e-11 rad, and the chirp of the transform adds less than 1e-12. The power errs by
    /// at most twice that times the square of the sum of all amplitudes.
    #[test]
    fn pulses_of_different_spectra_are_summed_up_on_one_time_grid() -> OpmResult<()> {
        let early = one_beamlet(&spectrum_of(121)?, &chirp(0.02)?)?;
        let range = (nanometer!(1032.0), nanometer!(1068.0));
        let spectrum = Gaussian::new(range, 90, nanometer!(1050.0), nanometer!(6.0), 1.0)?;
        let late = one_beamlet(&spectrum, &chirp(-0.03)?)?;
        let kept = |ray: &&Ray| ![0, 1, 6].contains(&ray.source_sample().unwrap().sample);
        let early: Vec<Ray> = early.iter().filter(kept).cloned().collect();
        let delay = Time::new::<picosecond>(3.7);
        let mut late: Vec<Ray> = late.iter().cloned().collect();
        for ray in &mut late {
            let path = ray.path_length() + delay * speed_of_light_in_vacuum();
            ray.set_start(ray.time() + delay, path, ray.source_sample().unwrap());
        }

        // for each pulse the amplitude, the frequency and the phase delay of each ray
        let terms_of = |rays: &[Ray]| -> Vec<(f64, f64, f64)> {
            let c = speed_of_light_in_vacuum();
            let omega = |ray: &Ray| 2.0 * PI * (c / ray.wavelength()).value;
            let sample = |ray: &Ray| f64::from(ray.source_sample().unwrap().sample);
            let (start, end) = (rays.first().unwrap(), rays.last().unwrap());
            let d_omega = ((omega(end) - omega(start)) / (sample(end) - sample(start))).abs();
            rays.iter()
                .map(|ray| {
                    let amplitude = (ray.energy().value * d_omega / (2.0 * PI)).sqrt();
                    (amplitude, omega(ray), (ray.path_length() / c).value)
                })
                .collect()
        };
        let pulses = [terms_of(&early), terms_of(&late)];
        let tolerance: f64 = pulses
            .iter()
            .map(|terms| 2.0 * terms.iter().map(|term| term.0).sum::<f64>().powi(2) * 2.1e-11)
            .sum();

        let result = TimeProfile::from_coherent_field(&rays_of([early, late].concat()));
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        for (time, power) in result.profile.unwrap().samples {
            let direct: f64 = pulses
                .iter()
                .map(|terms| {
                    terms
                        .iter()
                        .map(|(a, omega, delay)| {
                            Complex::from_polar(*a, omega * (delay - time.value))
                        })
                        .sum::<Complex<f64>>()
                        .norm_sqr()
                })
                .sum();
            assert_abs_diff_eq!(power.value, direct, epsilon = tolerance);
        }
        Ok(())
    }
    /// Light from 169 start points, more than there are parts, gives the profile of the same light from
    /// one start point, and the very same numbers on one thread and on four.
    ///
    /// Each beamlet holds 1/169 of the energy and has the same phases, so only the sum of the 169
    /// powers is rounded, by 169·2^(−53) ≈ 2e-14 of it, and the energies and their square roots.
    #[test]
    fn the_profile_does_not_depend_on_the_number_of_threads() -> OpmResult<()> {
        let (spectrum, phase) = (spectrum_of(121)?, chirp(0.02)?);
        let energy = UniformDist::new(joule!(1.0))?;
        let positions = Hexapolar::new(millimeter!(1.0), 7)?;
        let rays = Rays::new_collimated_with_spectrum(&spectrum, &phase, &energy, &positions)?;
        let profile_on = |threads| {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
            let pool = pool.build().unwrap();
            pool.install(|| TimeProfile::from_coherent_field(&rays).profile.unwrap())
        };
        let profile = profile_on(1);
        assert_eq!(profile, profile_on(4));

        let single = TimeProfile::from_coherent_field(&one_beamlet(&spectrum, &phase)?);
        let reference = powers(&single.profile.unwrap());
        let peak = reference.iter().copied().fold(0.0, f64::max);
        assert_eq!(profile.samples.len(), reference.len());
        for (power, single) in powers(&profile).iter().zip(&reference) {
            assert_abs_diff_eq!(*power, *single, epsilon = 1e-13 * peak);
        }
        Ok(())
    }
    /// The same halves, half a wavelength apart, from two sources: beamlets of different sources
    /// add in power and do not interfere, so together they give the power of the single beamlet.
    #[test]
    fn two_sources_add_in_power() -> OpmResult<()> {
        let single = one_beamlet(&spectrum_of(121)?, &SpectralPhase::default())?;
        let reference = powers(&TimeProfile::from_coherent_field(&single).profile.unwrap());
        let peak = reference.iter().copied().fold(0.0, f64::max);
        let mut rays = Vec::new();
        for ray in single.iter() {
            let mut half = ray.clone();
            half.scale_energy(0.5)?;
            let mut other = half.clone();
            let tag = other.source_sample().unwrap();
            let moved = SourceSample::new(
                Uuid::from_u128(7),
                tag.beamlet as usize,
                tag.sample as usize,
            )?;
            let path = other.path_length() + other.wavelength() * 0.5;
            other.set_start(other.time(), path, moved);
            rays.extend([half, other]);
        }
        let profile = powers(
            &TimeProfile::from_coherent_field(&rays_of(rays))
                .profile
                .unwrap(),
        );
        for (power, single) in profile.iter().zip(&reference) {
            assert_abs_diff_eq!(*power, *single, epsilon = 1e-12 * peak);
        }
        Ok(())
    }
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
                let profile = TimeProfile {
                    samples: points
                        .iter()
                        .map(|&(ps, w)| (Time::new::<picosecond>(ps), Power::new::<watt>(w)))
                        .collect(),
                    display,
                    ..TimeProfile::default()
                };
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
    /// The RMS duration holds the Fourier limit: σ_t² = σ₀² + (GDD·σ_ω)², with σ₀ = 1/(2·σ_ω) the
    /// limit of a Gaussian, τ₀/√(8·ln2) ≈ 69 fs, and GDD·σ_ω the spread of the arrival times. The
    /// spread is 0 without a chirp and 72 fs, about the limit, with 0.01 ps².
    ///
    /// Joining the samples, Δt ≈ 7.6 fs apart, by straight lines adds Δt²/6 to σ_t², 0.1 % of σ_t
    /// at the limit. The λ² weight changes the width by order 1e-4. 0.15 % covers both.
    #[test]
    fn the_rms_duration_holds_the_fourier_limit() -> OpmResult<()> {
        let limit = fourier_limit() / (8.0 * f64::ln(2.0)).sqrt();
        for gdd in [0.0, 0.01] {
            let rays = one_beamlet(&spectrum_of(121)?, &chirp(gdd)?)?;
            let profile = TimeProfile::from_coherent_field(&rays).profile.unwrap();
            let spread = gdd * 1e-24 / (2.0 * limit);
            assert_relative_eq!(
                profile.rms_duration().unwrap().value,
                limit.hypot(spread),
                epsilon = 0.0,
                max_relative = 1.5e-3
            );
        }
        Ok(())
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
