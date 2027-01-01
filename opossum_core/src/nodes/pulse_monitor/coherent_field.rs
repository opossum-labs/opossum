#![warn(missing_docs)]
//! The temporal profile of a pulse from the coherent field of each beamlet, rebuilt from the amplitudes
//! and phases of its samples.

use super::{
    beamlet::{
        BeamletSample, OverlappingPaths, collect_beamlets, energy_of_samples, untagged_note,
    },
    chirp_z::ChirpZPlanner,
    footprint::{Doubt, Footprints, Overlap},
    ray_tubes::{
        TubePiece, instant_note, profile_of_tubes, rounding_of_times, step_profile, tubes_of_path,
    },
    time_profile::{ProfileResult, TimeProfile, noted_share},
};
use crate::{
    light::{Rays, spectral_samples::frequency_spacing},
    utils::{math_utils::weighted_standard_deviation, to_f64},
};
use nalgebra::Complex;
use num_traits::Zero;
use rayon::prelude::*;
use std::{collections::BTreeMap, f64::consts::PI};
use uom::si::{
    angle::radian,
    f64::{Angle, AngularVelocity, Energy, Power, Time},
    power::watt,
    time::second,
};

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

/// How many time samples a coherent field gets per 2π/Δω, Δω the span of its frequency grid.
const OVERSAMPLING: f64 = 8.0;

/// The number of parts the fields of all beamlets are summed up in, at the same time. It does not go
/// by the number of threads: the order of a sum changes its last digits, and the profile shall be
/// the same on every machine. Each part keeps a profile of its own in memory.
const PARALLEL_PARTS: usize = 64;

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
/// [`profile_from_ray_tubes`](super::ray_tubes::profile_from_ray_tubes)). Its field `√P_k·e^{iφ_k}` has one phase `φ_k` over the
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
pub(super) fn profile_from_coherent_field(rays: &Rays) -> ProfileResult {
    let (beamlets, untagged) = collect_beamlets(rays);
    let footprints = Footprints::from(&beamlets[..]);
    let total = energy_of_samples(beamlets.iter().flatten());
    let mut notes: Vec<String> = untagged_note(untagged).into_iter().collect();
    let (mut pieces, mut curves) = (Vec::new(), Vec::new());
    let mut fields = Vec::new();
    let mut colors_apart = Energy::zero();
    // the energy that arrives together over two paths whose overlap is in doubt
    let mut doubtful: BTreeMap<Doubt, Energy> = BTreeMap::new();
    // the energy of the rays in the profile, and what their interference adds to it
    let (mut of_rays, mut interference) = (Energy::zero(), Energy::zero());
    let mut unfit = UnfitLight::default();
    for beamlet in &beamlets {
        for overlapping in OverlappingPaths::of_beamlet(beamlet, &footprints) {
            let paths = &overlapping.paths;
            let energy = energy_of_samples(paths.iter().copied().flatten());
            if overlapping.is_narrowband {
                of_rays += energy;
                let mut tubes: Vec<_> = paths.iter().flat_map(|path| tubes_of_path(path)).collect();
                for pair in overlapping.interfering_envelopes() {
                    interference += pair.energy();
                    if let Some(doubt) = pair.doubt {
                        *doubtful.entry(doubt).or_default() += pair.shared;
                    }
                    tubes.extend(pair.pieces);
                }
                // one curve for all: the interference alone may be negative
                curves.extend(step_profile(&tubes).map(|profile| profile.middles_of_steps()));
                pieces.append(&mut tubes);
                continue;
            }
            match CoherentBeamlet::new(&overlapping) {
                Ok(field) => {
                    of_rays += energy;
                    interference += overlapping.interference();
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
    let profile = sampled_profile(&fields, &pieces, &mut doubtful)
        .or_else(|| profile_of_tubes(&pieces, curves));
    for (doubt, energy) in doubtful {
        notes.extend(noted_share(energy, total).map(|_| doubt.note().into()));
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
impl CoherentBeamlet {
    /// Prepares the fields of a beamlet of several frequencies.
    ///
    /// # Arguments
    ///
    /// * `overlapping` - the paths of the beamlet that overlap.
    ///
    /// # Errors
    ///
    /// [`Unfit::OffGrid`] if the samples are not on one equidistant frequency grid,
    /// [`Unfit::Unresolved`] if the spectrum is narrower than that grid resolves, or
    /// [`Unfit::Aliased`] if the pulse is longer than the period of that grid.
    fn new(overlapping: &OverlappingPaths<'_>) -> Result<Self, Unfit> {
        let paths = &overlapping.paths;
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
        let spacing =
            frequency_spacing(&samples().map(|s| (s.tag.sample, s.omega))).ok_or(Unfit::OffGrid)?;
        let d_omega = spacing.abs();
        let places = place(last) + 1;
        let bandwidth = d_omega * to_f64(places);
        let sigma_omega =
            weighted_standard_deviation(&samples().map(|s| (s.omega.value, s.energy.value)));
        if sigma_omega < MIN_SPECTRAL_WIDTH * d_omega.value {
            return Err(Unfit::Unresolved);
        }
        let fields: Vec<Vec<FieldTerm>> = paths
            .iter()
            .map(|path| {
                path.iter()
                    .map(|s| FieldTerm {
                        place: place(s),
                        omega: s.omega,
                        phase_delay: s.phase_delay_at(&overlapping.common_point),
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
        Ok(Self {
            paths: fields,
            overlaps: overlapping.overlaps.clone(),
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
    /// Returns the power that arrives together over each pair of paths whose overlap is in doubt, with
    /// that doubt: the lower power of both of the given fields (see
    /// [`fields_on_grid`](Self::fields_on_grid)).
    fn doubtful_powers(&self, fields: &[Complex<f64>]) -> impl Iterator<Item = (Doubt, Power)> {
        self.overlaps.iter().filter_map(|(i, j, overlap)| {
            let shared = fields.get(*i)?.norm_sqr().min(fields.get(*j)?.norm_sqr());
            Some((overlap.doubt?, Power::new::<watt>(shared)))
        })
    }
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

/// Samples the coherent fields and the tubes of narrowband beamlets on one time grid: from the
/// earliest to the latest window or tube, at the finest step of the fields.
///
/// # Arguments
///
/// * `fields`, `pieces` - the fields and the tubes.
/// * `doubtful` - gets the energy of the fields added that arrives together over two paths whose
///   overlap is in doubt.
///
/// # Returns
///
/// `None` if there are no fields.
fn sampled_profile(
    fields: &[CoherentBeamlet],
    pieces: &[TubePiece],
    doubtful: &mut BTreeMap<Doubt, Energy>,
) -> Option<TimeProfile> {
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
    // the powers of some beamlets, and the energy in doubt
    let powers_of = |beamlets: &[CoherentBeamlet]| {
        let mut doubtful: BTreeMap<Doubt, Energy> = BTreeMap::new();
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
                for (doubt, power) in beamlet.doubtful_powers(&fields) {
                    *doubtful.entry(doubt).or_default() += power * step;
                }
            }
        }
        (powers, doubtful)
    };
    let parts: Vec<_> = fields
        .par_chunks(fields.len().div_ceil(PARALLEL_PARTS))
        .map(powers_of)
        .collect();
    let mut powers = vec![Power::zero(); count];
    for (of_part, doubtful_part) in parts {
        for (power, part) in powers.iter_mut().zip(of_part) {
            *power += part;
        }
        for (doubt, energy) in doubtful_part {
            *doubtful.entry(doubt).or_default() += energy;
        }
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
    Some(TimeProfile {
        samples,
        ..TimeProfile::default()
    })
}
