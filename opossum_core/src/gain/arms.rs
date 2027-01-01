#![warn(missing_docs)]
//! Where the light of a pass comes from, and what its fields would do that its rays do not.
//!
//! A pass adds up the energies of its rays. That is right as long as light that came over several
//! paths does not interfere, and as long as the colors of a pulse pass one after the other. To tell
//! how far that holds, the rays are sorted here by the source and the path they came over.

use super::{depletion::length_of, pass_warning::MIN_STRETCH};
use crate::{
    light::{
        LightPath, Ray,
        spectral_samples::{frequency_spacing, rms_widths},
    },
    utils::physical_constants::angular_frequency,
};
use indexmap::IndexMap;
use itertools::Itertools;
use num_traits::Zero;
use std::{
    collections::{BTreeMap, HashSet},
    f64::consts::LN_2,
};
use uom::si::f64::{AngularVelocity, Energy, Length, Time};
use uuid::Uuid;

/// The light of a pass that came from one source over one path, as over an arm of an interferometer.
struct Arm {
    /// The start points of its rays.
    beamlets: HashSet<u32>,
    /// The arrival time, the angular frequency and the energy of each sample.
    samples: BTreeMap<u32, (Time, AngularVelocity, Energy)>,
    /// The light in each cell of the pass: its energy times the length of its way there.
    light: Vec<f64>,
}
impl Arm {
    /// Return whether the light has a continuous spectrum. Laser lines have none, and neither has
    /// light of a single wavelength.
    fn is_continuous(&self) -> bool {
        let samples = self.samples.iter();
        frequency_spacing(&samples.map(|(place, (_, omega, _))| (*place, *omega))).is_some()
    }
    /// Return how far the light of two arms of one source interferes where it meets, from 0 to 1.
    ///
    /// Two copies of a pulse interfere by the autocorrelation of their field. At the delay `τ` that is
    /// `exp(−(σ_ω·τ)²/2)`, with `σ_ω` the RMS width of the spectrum, or `exp(−(τ/2σ_t)²/2)` for a pulse
    /// of one wavelength and the RMS duration `σ_t`; exactly so for Gaussian ones. A chirp does not
    /// count: it stretches the pulse, but behind a longer delay, different colors meet, whose beat
    /// averages out while the pulse passes. Laser lines have no duration, so they have to arrive at once.
    ///
    /// # Arguments
    ///
    /// * `other` - the other arm.
    /// * `rounding` - how far equal arrivals may lie apart by rounding alone.
    fn coherence_with(&self, other: &Self, rounding: Time) -> f64 {
        let (duration, bandwidth) = rms_widths(&self.samples.values().copied());
        let is_continuous = self.is_continuous();
        let omegas = self.samples.values().map(|(_, omega, _)| omega);
        let has_one_color = omegas.map(|omega| omega.value.to_bits()).all_equal();
        let coherence_at = |delay: Time| {
            let lag = if is_continuous {
                (bandwidth * delay).value
            } else if has_one_color {
                (0.5 * delay / duration).value
            } else {
                f64::INFINITY
            };
            if delay <= rounding {
                1.0
            } else {
                (-0.5 * lag * lag).exp()
            }
        };
        let in_common = self
            .samples
            .iter()
            .filter_map(|(place, (arrival, _, energy))| {
                let (other_arrival, _, other_energy) = other.samples.get(place)?;
                let amplitudes = (energy.value * other_energy.value).sqrt();
                Some(amplitudes * coherence_at((*arrival - *other_arrival).abs()))
            });
        let energy = |arm: &Self| -> f64 { arm.samples.values().map(|(_, _, e)| e.value).sum() };
        in_common.sum::<f64>() / (energy(self) * energy(other)).sqrt()
    }
}

/// The light of a pass, sorted by the source and the path it came over.
pub(super) struct Arms {
    /// The arms by the source and the path of their light.
    by_origin: IndexMap<(Uuid, LightPath), Arm>,
    /// The number of cells the pass crosses.
    cells: usize,
    /// All light of the pass: the sum of the energy of each ray times the length of its way.
    light: f64,
}
impl Arms {
    /// Create the [`Arms`] of a pass without light.
    ///
    /// # Arguments
    ///
    /// * `cells` - the number of cells the pass crosses.
    pub(super) fn new(cells: usize) -> Self {
        Self {
            by_origin: IndexMap::new(),
            cells,
            light: 0.0,
        }
    }
    /// Add a ray. One that does not know its place in a source only counts as light that does not
    /// interfere.
    ///
    /// # Arguments
    ///
    /// * `ray` - the ray, where it enters the medium.
    /// * `arrival` - when it passes the medium, compared to the other rays.
    /// * `segments` - the cells it crosses, by their number, and the length it travels in each.
    pub(super) fn add(&mut self, ray: &Ray, arrival: Time, segments: &[(usize, Length)]) {
        let energy = ray.energy();
        self.light += (energy * length_of(segments)).value;
        let Some(tag) = ray.source_sample() else {
            return;
        };
        let arm = self
            .by_origin
            .entry((tag.bundle, tag.path))
            .or_insert_with(|| Arm {
                beamlets: HashSet::new(),
                samples: BTreeMap::new(),
                light: vec![0.0; self.cells],
            });
        arm.beamlets.insert(tag.beamlet);
        let (_, _, of_sample) = arm.samples.entry(tag.sample).or_insert_with(|| {
            let omega = angular_frequency(ray.wavelength());
            (arrival, omega, Energy::zero())
        });
        *of_sample += energy;
        for (number, length) in segments {
            arm.light[*number] += (energy * *length).value;
        }
    }
    /// Return by which share the fluence of the pass may be higher or lower than the energies of its
    /// light add up to, because light that came over several paths interferes.
    ///
    /// Where two arms of the fluences `F_a` and `F_b` meet, the fluence differs from their sum by up to
    /// `2·γ·√(F_a·F_b)`, whatever their phase, with `γ` from [`Arm::coherence_with`]. The mean over the
    /// cells is weighted with their light. Paths without a start point in common are no arms: they
    /// carry two parts of a beam, of which one ran beside a component.
    ///
    /// # Arguments
    ///
    /// * `rounding` - how far equal arrivals may lie apart by rounding alone.
    pub(super) fn interference(&self, rounding: Time) -> f64 {
        let interfering: f64 = self
            .by_origin
            .iter()
            .array_combinations()
            .filter(|[((source, _), one), ((other_source, _), other)]| {
                source == other_source && !one.beamlets.is_disjoint(&other.beamlets)
            })
            .map(|[(_, one), (_, other)]| {
                let cells = one.light.iter().zip(&other.light);
                let shared: f64 = cells.map(|(a, b)| 2.0 * (a * b).sqrt()).sum();
                shared * one.coherence_with(other, rounding)
            })
            .sum();
        interfering / self.light
    }
    /// Return how many times longer the shortest pulse of the pass lasts than its spectrum allows at
    /// least, and how many times it should.
    ///
    /// A pulse is what a source sends out in a continuous spectrum, on one path through the setup.
    /// Laser lines and light of a single wavelength are none. The shortest one is that which lacks most
    /// of what it needs.
    ///
    /// With the RMS widths `σ_t` of the arrival times and `σ_ω` of the spectrum, a pulse lasts
    /// `√(1 + (2·σ_t·σ_ω)²)` times as long as its spectrum allows, exactly so for a Gaussian one with a
    /// linear chirp. It needs [`MIN_STRETCH`] times `√((1 + q)·(1 + 4·q))`, with `q` the square of the
    /// width of the spectrum over that of the gain line: a narrow line answers slowly. The second factor
    /// is fitted to a solver of the electric field.
    ///
    /// # Arguments
    ///
    /// * `line_width` - the full width at half maximum of the gain line of the medium, or `None` if it
    ///   has none.
    ///
    /// # Returns
    ///
    /// The two numbers, or `None` without a pulse.
    pub(super) fn shortest_pulse(&self, line_width: Option<AngularVelocity>) -> Option<(f64, f64)> {
        let pulses = self.by_origin.values().filter(|arm| arm.is_continuous());
        pulses
            .map(|pulse| {
                let (duration, bandwidth) = rms_widths(&pulse.samples.values().copied());
                let stretch = (2.0 * (duration * bandwidth).value).hypot(1.0);
                // A Gaussian spectrum is √(8·ln 2) times as wide at half maximum as its RMS width.
                let q =
                    line_width.map_or(0.0, |line| 8.0 * LN_2 * (bandwidth / line).value.powi(2));
                let needed = MIN_STRETCH * ((1.0 + q) * 4.0_f64.mul_add(q, 1.0)).sqrt();
                (stretch, needed)
            })
            // The stretch decides between equals, so the order of the map does not count.
            .min_by(|(one, needs), (other, other_needs)| {
                let lacks = (one / needs).total_cmp(&(other / other_needs));
                lacks.then(one.total_cmp(other))
            })
    }
}
