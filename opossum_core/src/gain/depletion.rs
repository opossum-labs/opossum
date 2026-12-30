#![warn(missing_docs)]
//! How the rays of one pass share the excited ions of a medium.
//!
//! **In a cell**, the gain `g` of the ions and the absorption `α` of the host act together. A ray of
//! the energy `E` leaves a length `l` with `E·eˣ`, `x = (g − α)·l`, and the ions see the energy
//! `J = ∫E ds = E·l·(eˣ − 1)/x` along it. They emit `g·J/hν` photons, which is what the medium loses;
//! `α·J` heats the host. A negative `g` excites ions, without a case of its own.
//!
//! **The order** is that of arrival. The time a ray enters the medium at is not enough: through a
//! tilted face, one side of a beam enters later than the other and still meets the same cells at
//! the same time. The rays are therefore ordered by the time at which they reach a plane across the
//! beam. The rays of one sample of a source pass together, at their mean time: a lens delays the
//! middle of a beam against its edge by a fraction of a picosecond, and without that rule the edge
//! would take the gain of the middle.
//!
//! **In slices**, the medium is kept as it is while a part of the light passes, and gives off what
//! that part extracts afterwards. A slice takes light until the most exposed cell has seen the
//! fluence step, a share of the saturation fluence `hν/(σ_e + σ_a)`; a group of rays that brings more
//! is split. So the step bounds the error wherever the light is strongest, whatever the pulse looks
//! like in time. A slice of the relative fluence `s`, of which `s_a` is absorbed by the ions, turns
//! the excited share `b` into `b·(1 − s) + s_a`. As `s_a ≤ s < 1`, the share stays between 0 and 1.
//!
//! **Until the next rays arrive**, the excited ions decay (see [`Decay`]), and with them those the
//! slice so far has excited.

use super::{
    inversion_field::{CellIndex, InversionField},
    pass_warning::{
        MAX_INTERFERENCE, MIN_CELLS_PER_RADIUS, MIN_CELLS_PER_RADIUS_MULTIPASS, MIN_RAYS_PER_CELL,
        MIN_STRETCH, PassWarning,
    },
    population::{Decay, MediumPass},
};
use crate::{
    error::{OpmResult, OpossumError},
    geometry::body::Body,
    light::{
        LightPath, Ray, Rays,
        ray::TIME_ROUNDING,
        spectral_samples::{frequency_spacing, rms_widths},
    },
    utils::{
        math_utils::weighted_standard_deviation,
        physical_constants::{angular_frequency, photon_energy, speed_of_light_in_vacuum},
        to_f64,
    },
};
use indexmap::IndexMap;
use itertools::Itertools;
use nalgebra::{Point3, Vector3};
use num_traits::Zero;
use rayon::prelude::*;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    f64::consts::LN_2,
};
use uom::si::f64::{
    AngularVelocity, Area, Energy, Length, ReciprocalLength, Time, Volume, VolumetricNumberDensity,
};
use uuid::Uuid;

/// The share of the light at the beginning and at the end of a pass that is not counted when two
/// passes are asked whether they overlap: together 1 %, too little to change the gain of the other.
const FAINT_SHARE: f64 = 0.005;

/// How the medium acts on light of one wavelength.
pub(super) struct Interaction {
    /// The emission cross section of an excited ion.
    pub emission: Area,
    /// The absorption cross section of an ion that is not excited.
    pub reabsorption: Area,
    /// The absorption of the host material per length.
    pub host_absorption: ReciprocalLength,
}

/// A ray on its way through the medium, with all of it that does not depend on the excited ions.
struct Passage<'a> {
    ray: &'a mut Ray,
    /// The cells the ray crosses, by their number in the [`Pass`], and the length it travels in each.
    segments: Vec<(usize, Length)>,
    interaction: Interaction,
    /// When the ray passes the medium, compared to the other rays of the pass.
    arrival: Time,
    /// The energy that has left the medium so far.
    leaving: Energy,
    /// The energy the host has absorbed so far.
    lost_to_host: Energy,
}
impl Passage<'_> {
    /// Compare two rays by what they are, so that the order they are given in does not count.
    fn cmp_content(&self, other: &Self) -> Ordering {
        let content = |ray: &Ray| {
            let (position, direction) = (ray.position(), ray.direction());
            [
                ray.time().value,
                ray.wavelength().value,
                position.x.value,
                position.y.value,
                position.z.value,
                direction.x,
                direction.y,
                direction.z,
                ray.energy().value,
            ]
        };
        content(self.ray)
            .iter()
            .zip(&content(other.ray))
            .map(|(one, other)| one.total_cmp(other))
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }
    /// The source sample this ray belongs to, on its path through the setup, if a source built it.
    /// The bundle is a random number: it tells two samples apart, but must not order them.
    fn sample(&self) -> Option<(Uuid, u32, LightPath)> {
        self.ray
            .source_sample()
            .map(|tag| (tag.bundle, tag.sample, tag.path))
    }
    /// Send the whole ray through the medium as it is now.
    ///
    /// # Arguments
    ///
    /// * `cells` - the cells of the pass.
    /// * `dopant_density` - the density of all dopant ions.
    fn cross(&self, cells: &[CrossedCell], dopant_density: VolumetricNumberDensity) -> Crossing {
        let Interaction {
            emission,
            reabsorption,
            host_absorption,
        } = self.interaction;
        let photon = photon_energy(self.ray.wavelength());
        let mut energy = self.ray.energy();
        let mut lost_to_host = Energy::zero();
        let loads = self
            .segments
            .iter()
            .map(|&(number, length)| {
                let cell = &cells[number];
                let gain: ReciprocalLength = (emission * cell.excited
                    - reabsorption * (1.0 - cell.excited))
                    * dopant_density;
                let exponent = ((gain - host_absorption) * length).value;
                let mean_factor = if exponent == 0.0 {
                    1.0
                } else {
                    exponent.exp_m1() / exponent
                };
                // the photons that pass the cell, per area
                let photons = energy * length * mean_factor / photon / cell.volume;
                // An opaque host has no coefficient to integrate: it takes all there is.
                lost_to_host += if host_absorption.is_finite() {
                    energy * (host_absorption * length * mean_factor)
                } else {
                    energy
                };
                energy *= exponent.exp();
                CellLoad {
                    fluence: ((emission + reabsorption) * photons).value,
                    absorbed: (reabsorption * photons).value,
                }
            })
            .collect();
        Crossing {
            leaving: energy,
            lost_to_host,
            loads,
        }
    }
}

/// What becomes of a whole ray in the medium as it is.
struct Crossing {
    /// The energy that leaves the medium.
    leaving: Energy,
    /// The energy the host absorbs.
    lost_to_host: Energy,
    /// What each crossed cell sees of the ray.
    loads: Vec<CellLoad>,
}

/// A cell of the medium that a ray of the pass crosses.
struct CrossedCell {
    index: CellIndex,
    /// The volume of the medium in the cell.
    volume: Volume,
    /// The share of the dopant ions that is excited.
    excited: f64,
}
impl CrossedCell {
    /// Return the share of the dopant ions that is excited behind the given light.
    fn excited_behind(&self, load: &CellLoad) -> f64 {
        self.excited.mul_add(1.0 - load.fluence, load.absorbed)
    }
}

/// What a cell sees of the light, in units of the saturation fluence.
#[derive(Clone, Copy, Default)]
struct CellLoad {
    /// The fluence.
    fluence: f64,
    /// The part of it the ions absorb where none is excited.
    absorbed: f64,
}
impl CellLoad {
    /// Add the given share of another load.
    // It runs for every cell each ray crosses, where `mul_add` without FMA is a library call.
    #[allow(clippy::suboptimal_flops)]
    fn add(&mut self, load: Self, share: f64) {
        self.fluence += load.fluence * share;
        self.absorbed += load.absorbed * share;
    }
}

/// What a pass did to the light and to the cells it crossed.
pub(super) struct PassOutcome {
    /// When the light has left the medium.
    pub leaves: Time,
    /// The energy of the light where it enters the medium.
    pub energy_in: Energy,
    /// The energy of the light where it leaves the medium.
    pub energy_out: Energy,
    /// The energy the light took from the ions: what it gained and what the host absorbed of it.
    pub extracted: Energy,
    /// The crossed cells, sorted, with the share of excited ions the pass leaves in them.
    pub excited: Vec<(CellIndex, f64)>,
    /// The share of the excited ions that has not decayed since the light before this pass, for the
    /// cells it does not cross.
    pub not_decayed: f64,
    /// The decay behind this pass.
    pub decay: Decay,
    /// The number of slices the light passed in.
    pub slices: usize,
    /// The photons the light gained less the ions the medium lost to it, as a share of the photons and
    /// the excited ions there were before. It is zero but for rounding, and has no meaning if the
    /// medium was left as it was.
    pub photon_balance: f64,
}

/// How finely the rays and the cells resolve the light of a pass.
#[derive(Clone, Copy)]
pub(super) struct Resolution {
    /// The number of rays that share a cell, as the light of the pass meets it on average.
    pub rays_per_cell: f64,
    /// The number of cells across the radius of the beam where it enters the medium, along the one
    /// of the two axes across the medium that has fewer.
    pub cells_per_radius: f64,
}

/// The light of a pass that came from one source over one path, as over an arm of an interferometer.
struct Arm {
    /// The start points of its rays.
    beamlets: HashSet<u32>,
    /// The arrival time, the angular frequency and the energy of each sample.
    samples: BTreeMap<u32, (Time, AngularVelocity, Energy)>,
    /// The light in each cell of the pass: its energy times the length of its way there.
    light: Vec<f64>,
}
/// The arms of a pass, by source and path.
type Arms = IndexMap<(Uuid, LightPath), Arm>;
impl Arm {
    /// Create an [`Arm`] without light, for a pass that crosses the given number of cells.
    fn new(cells: usize) -> Self {
        Self {
            beamlets: HashSet::new(),
            samples: BTreeMap::new(),
            light: vec![0.0; cells],
        }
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
        let samples = self.samples.iter();
        let omegas = samples.map(|(place, (_, omega, _))| (*place, *omega));
        let (duration, bandwidth) = rms_widths(&self.samples.values().copied());
        let is_continuous = frequency_spacing(&omegas).is_some();
        let has_one_color = omegas.map(|(_, omega)| omega.value.to_bits()).all_equal();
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

/// The rays of one pass through a medium and the cells they cross.
///
/// See the [module documentation](self) for how they act on each other.
pub(super) struct Pass<'a> {
    /// The rays in the order they arrive.
    passages: Vec<Passage<'a>>,
    /// The center of the light where it enters the medium, weighted with its energy.
    center: Point3<Length>,
    /// The mean direction of the light, or zero without one.
    direction: Vector3<f64>,
    cells: Vec<CrossedCell>,
    dopant_density: VolumetricNumberDensity,
    /// The time the arrivals of the rays are counted from.
    start: Time,
    /// How far the arrivals of rays may lie apart by rounding alone.
    rounding: Time,
}
impl<'a> Pass<'a> {
    /// Create a new [`Pass`].
    ///
    /// Rays without energy, and rays that do not cross the medium, take no part in it.
    ///
    /// # Arguments
    ///
    /// * `body` - the volume of the medium.
    /// * `field` - the share of excited ions in the cells of the medium.
    /// * `dopant_density` - the density of all dopant ions.
    /// * `rays_bundle` - all ray bundles of the pass, starting where they enter the medium.
    /// * `interaction` - how the medium acts on light of the given wavelength, on a path of the
    ///   given length through it.
    ///
    /// # Errors
    ///
    /// This function returns an error if `interaction` does so for one of the rays.
    pub(super) fn new(
        body: &dyn Body,
        field: &InversionField,
        dopant_density: VolumetricNumberDensity,
        rays_bundle: &'a mut [Rays],
        interaction: impl Fn(Length, Length) -> OpmResult<Interaction>,
    ) -> OpmResult<Self> {
        let rays: Vec<&mut Ray> = rays_bundle
            .iter_mut()
            .flat_map(Rays::iter_mut)
            .filter(|ray| ray.valid() && ray.energy() > Energy::zero())
            .collect();
        let paths: Vec<_> = rays
            .par_iter()
            .map(|ray| field.segments_along(body, ray))
            .collect();
        let mut crossed: Vec<CellIndex> = paths.iter().flatten().map(|(cell, _)| *cell).collect();
        crossed.sort_unstable();
        crossed.dedup();
        let mut passages = Vec::with_capacity(rays.len());
        for (ray, path) in rays.into_iter().zip(paths) {
            if path.is_empty() {
                continue;
            }
            passages.push(Passage {
                interaction: interaction(ray.wavelength(), length_of(&path))?,
                segments: path
                    .into_iter()
                    .map(|(cell, length)| (crossed.partition_point(|c| *c < cell), length))
                    .collect(),
                ray,
                arrival: Time::zero(),
                leaving: Energy::zero(),
                lost_to_host: Energy::zero(),
            });
        }
        let cells = crossed
            .into_iter()
            .map(|index| CrossedCell {
                index,
                volume: field.crossed_volume(index),
                excited: field.population(index).unwrap_or_default(),
            })
            .collect();
        let mut pass = Self {
            passages,
            center: Point3::origin(),
            direction: Vector3::zeros(),
            cells,
            dopant_density,
            start: Time::zero(),
            rounding: Time::zero(),
        };
        pass.order_by_arrival();
        Ok(pass)
    }
    /// Find out when each ray passes the medium, and put the rays into that order.
    ///
    /// The time a ray enters the medium at is referred to the plane across the mean direction of
    /// the beam, through its center. For parallel rays of one wavelength this is the order in which
    /// they meet in every cell; for converging rays it is an approximation.
    fn order_by_arrival(&mut self) {
        // Every sum below runs in this order, so not even its rounding depends on the order given.
        self.passages.sort_by(Passage::cmp_content);
        let Some(first) = self.passages.first() else {
            return;
        };
        self.start = first.ray.time();
        let total: Energy = self.passages.iter().map(|p| p.ray.energy()).sum();
        let mut direction = Vector3::zeros();
        let mut center = Vector3::<Length>::zeros();
        for ray in self.passages.iter().map(|passage| &passage.ray) {
            let weight = (ray.energy() / total).value;
            let along = ray.direction();
            direction += along * (weight / along.norm());
            center += ray.position().coords.map(|c| c * weight);
        }
        self.center = center.into();
        self.direction = direction.try_normalize(0.0).unwrap_or_else(Vector3::zeros);
        let mut arrivals = HashMap::new();
        for passage in &mut self.passages {
            let ray = &passage.ray;
            let from_center = ray.position() - self.center;
            let ahead: Length = from_center
                .iter()
                .zip(&self.direction)
                .map(|(distance, component)| *distance * *component)
                .sum();
            let lead: Time = ahead * ray.group_index() / speed_of_light_in_vacuum();
            passage.arrival = ray.time() - self.start - lead;
            self.rounding = self
                .rounding
                .max((ray.time().abs() + lead.abs()) * TIME_ROUNDING);
            if let Some(sample) = passage.sample() {
                let (sum, energy) = arrivals
                    .entry(sample)
                    .or_insert_with(|| (Energy::zero() * Time::zero(), Energy::zero()));
                *sum += ray.energy() * passage.arrival;
                *energy += ray.energy();
            }
        }
        for passage in &mut self.passages {
            if let Some((sum, energy)) = passage.sample().and_then(|sample| arrivals.get(&sample)) {
                passage.arrival = *sum / *energy;
            }
        }
        self.passages
            .sort_by(|one, other| one.arrival.value.total_cmp(&other.arrival.value));
    }
    /// Return how finely the rays and the cells resolve the light of this pass, or `None` without
    /// light.
    ///
    /// # Arguments
    ///
    /// * `body` - the volume of the medium.
    /// * `field` - the grid laid over it.
    pub(super) fn resolution(&self, body: &dyn Body, field: &InversionField) -> Option<Resolution> {
        (!self.passages.is_empty()).then(|| Resolution {
            rays_per_cell: self.rays_per_cell(),
            cells_per_radius: self.cells_per_radius(body, field),
        })
    }
    /// Return what makes the result of this pass unreliable, before it is run.
    ///
    /// # Arguments
    ///
    /// * `resolution` - how finely the light of this pass is resolved.
    /// * `earlier` - the passes that depleted the medium before.
    /// * `line_width` - the full width at half maximum of the gain line of the medium, or `None` if it
    ///   has none.
    pub(super) fn warnings(
        &self,
        resolution: Resolution,
        earlier: &[MediumPass],
        line_width: Option<AngularVelocity>,
    ) -> Vec<PassWarning> {
        let Resolution {
            rays_per_cell,
            cells_per_radius,
        } = resolution;
        let pass = earlier.len() + 1;
        let mut warnings = Vec::new();
        if rays_per_cell < MIN_RAYS_PER_CELL {
            warnings.push(PassWarning::FewRays {
                pass,
                rays_per_cell,
            });
        }
        let meets = |other: &MediumPass| {
            let crosses = |cell: &CrossedCell| other.cells.binary_search(&cell.index).is_ok();
            self.cells.iter().any(crosses)
        };
        let needed = if earlier.iter().any(meets) {
            MIN_CELLS_PER_RADIUS_MULTIPASS
        } else {
            MIN_CELLS_PER_RADIUS
        };
        if cells_per_radius < needed {
            warnings.push(PassWarning::CoarseCells {
                pass,
                cells_per_radius,
                needed,
            });
        }
        let begins = self.time_reached(FAINT_SHARE, |passage| passage.ray.time());
        for (number, other) in (1..).zip(earlier) {
            let by = other.leaves - begins;
            if by > self.rounding && meets(other) {
                warnings.push(PassWarning::Overlap {
                    pass,
                    earlier: number,
                    by,
                });
            }
        }
        let arms = self.arms();
        let share = self.interference(&arms);
        if share > MAX_INTERFERENCE {
            warnings.push(PassWarning::Interference { pass, share });
        }
        warnings.extend(
            Self::shortest_pulse(&arms, line_width)
                .filter(|(stretch, needed)| stretch < needed)
                .map(|(stretch, needed)| PassWarning::ShortPulse {
                    pass,
                    stretch,
                    needed,
                }),
        );
        warnings
    }
    /// Sort the light of this pass by the source and the path it came over. Rays that do not know their
    /// place in a source are left out.
    fn arms(&self) -> Arms {
        let mut arms = Arms::new();
        for passage in &self.passages {
            let Some(tag) = passage.ray.source_sample() else {
                continue;
            };
            let energy = passage.ray.energy();
            let arm = arms
                .entry((tag.bundle, tag.path))
                .or_insert_with(|| Arm::new(self.cells.len()));
            arm.beamlets.insert(tag.beamlet);
            let omega = angular_frequency(passage.ray.wavelength());
            let (_, _, of_sample) = arm
                .samples
                .entry(tag.sample)
                .or_insert_with(|| (passage.arrival, omega, Energy::zero()));
            *of_sample += energy;
            for (number, length) in &passage.segments {
                arm.light[*number] += (energy * *length).value;
            }
        }
        arms
    }
    /// Return by which share the fluence of this pass may be higher or lower than the energies of its
    /// light add up to, because light that came over several paths interferes.
    ///
    /// Where two arms of the fluences `F_a` and `F_b` meet, the fluence differs from their sum by up to
    /// `2·γ·√(F_a·F_b)`, whatever their phase, with `γ` from [`Arm::coherence_with`]. The mean over the
    /// cells is weighted with their light. Paths without a start point in common are no arms: they
    /// carry two parts of a beam, of which one ran beside a component.
    ///
    /// # Arguments
    ///
    /// * `arms` - the light of this pass, from [`Self::arms`].
    fn interference(&self, arms: &Arms) -> f64 {
        let light =
            |passage: &Passage<'_>| (passage.ray.energy() * length_of(&passage.segments)).value;
        let total: f64 = self.passages.iter().map(light).sum();
        let interfering: f64 = arms
            .iter()
            .array_combinations()
            .filter(|[((source, _), one), ((other_source, _), other)]| {
                source == other_source && !one.beamlets.is_disjoint(&other.beamlets)
            })
            .map(|[(_, one), (_, other)]| {
                let cells = one.light.iter().zip(&other.light);
                let shared: f64 = cells.map(|(a, b)| 2.0 * (a * b).sqrt()).sum();
                shared * one.coherence_with(other, self.rounding)
            })
            .sum();
        interfering / total
    }
    /// Return how many times longer the shortest pulse of this pass lasts than its spectrum allows at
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
    /// * `arms` - the light of this pass, from [`Self::arms`].
    /// * `line_width` - as for [`Self::warnings`].
    ///
    /// # Returns
    ///
    /// The two numbers, or `None` without a pulse.
    fn shortest_pulse(arms: &Arms, line_width: Option<AngularVelocity>) -> Option<(f64, f64)> {
        arms.values()
            .filter_map(|Arm { samples, .. }| {
                frequency_spacing(
                    &samples
                        .iter()
                        .map(|(place, (_, omega, _))| (*place, *omega)),
                )?;
                let (duration, bandwidth) = rms_widths(&samples.values().copied());
                let stretch = (2.0 * (duration * bandwidth).value).hypot(1.0);
                // A Gaussian spectrum is √(8·ln 2) times as wide at half maximum as its RMS width.
                let q =
                    line_width.map_or(0.0, |line| 8.0 * LN_2 * (bandwidth / line).value.powi(2));
                let needed = MIN_STRETCH * ((1.0 + q) * 4.0_f64.mul_add(q, 1.0)).sqrt();
                Some((stretch, needed))
            })
            // The stretch decides between equals, so the order of the map does not count.
            .min_by(|(one, needs), (other, other_needs)| {
                let lacks = (one / needs).total_cmp(&(other / other_needs));
                lacks.then(one.total_cmp(other))
            })
    }
    /// Return the small-signal gain the light finds when it arrives, before this pass is run: that
    /// along the line through its center, in its mean direction.
    ///
    /// # Arguments
    ///
    /// * `body` - the volume of the medium.
    /// * `field` - the share of excited ions the light before left in the cells of the medium.
    /// * `decay` - how they decay until this light arrives.
    /// * `emission`, `reabsorption` - the cross sections at the wavelength the gain is asked for.
    ///
    /// # Returns
    ///
    /// The gain, without the absorption of the host, or `None` without light or if the line does not
    /// pass through the medium.
    pub(super) fn small_signal_gain(
        &self,
        body: &dyn Body,
        field: &InversionField,
        mut decay: Decay,
        emission: Area,
        reabsorption: Area,
    ) -> Option<f64> {
        let not_decayed = decay.until(self.start + self.passages.first()?.arrival);
        let frame = body.isometry();
        let (excited, length) = field.along_line(
            body,
            &frame.inverse_transform_point(&self.center),
            &frame.inverse_transform_vector_f64(&self.direction),
        )?;
        let exponent = ((emission + reabsorption) * excited * not_decayed - reabsorption * length)
            * self.dopant_density;
        Some(exponent.value.exp())
    }
    /// Return when the light of this pass has left the medium.
    fn leaves(&self) -> Time {
        self.time_reached(1.0 - FAINT_SHARE, |passage| {
            let delay = length_of(&passage.segments) * passage.ray.group_index()
                / speed_of_light_in_vacuum();
            passage.ray.time() + delay
        })
    }
    /// Return how many rays share a cell, as the light of this pass meets it on average.
    ///
    /// Rays that a source sends out from one point, for each wavelength and moment of a pulse, count
    /// as one: they sample the beam at the same place.
    fn rays_per_cell(&self) -> f64 {
        let mut beamlets = HashSet::new();
        let mut rays = vec![0_usize; self.cells.len()];
        let mut light = vec![0.0; self.cells.len()];
        for passage in &self.passages {
            let tag = passage.ray.source_sample();
            if tag.is_some_and(|tag| !beamlets.insert((tag.bundle, tag.beamlet, tag.path))) {
                continue;
            }
            for (number, length) in &passage.segments {
                rays[*number] += 1;
                light[*number] += (passage.ray.energy() * *length).value;
            }
        }
        let total: f64 = light.iter().sum();
        let shared = rays.iter().zip(&light).map(|(n, l)| to_f64(*n) * l);
        shared.sum::<f64>() / total
    }
    /// Return how many cells cover the radius of the beam where it enters the medium, along the one
    /// of the two axes across the medium that has fewer.
    ///
    /// The radius is twice the standard deviation of the energy, for a Gaussian beam that at which
    /// the fluence falls to 1/e².
    fn cells_per_radius(&self, body: &dyn Body, field: &InversionField) -> f64 {
        let frame = body.isometry();
        let widths = field.cell_widths();
        let entries: Vec<(f64, Vector3<f64>)> = self
            .passages
            .iter()
            .map(|passage| {
                let position = frame.inverse_transform_point(&passage.ray.position());
                let in_cells = position
                    .coords
                    .zip_map(&widths, |at, width| (at / width).value);
                (passage.ray.energy().value, in_cells)
            })
            .collect();
        let radius = |axis: usize| {
            let places = entries.iter().map(|(energy, at)| (at[axis], *energy));
            2.0 * weighted_standard_deviation(&places)
        };
        radius(0).min(radius(1))
    }
    /// Return when the given share of the energy of this pass has reached a point that each ray
    /// reaches at its own time.
    ///
    /// # Arguments
    ///
    /// * `share` - the share of the energy, below 1.
    /// * `time` - when a ray reaches the point.
    fn time_reached(&self, share: f64, time: impl Fn(&Passage<'_>) -> Time) -> Time {
        let mut arrivals: Vec<(Time, Energy)> = self
            .passages
            .iter()
            .map(|passage| (time(passage), passage.ray.energy()))
            .collect();
        arrivals.sort_by(|(one, _), (other, _)| one.value.total_cmp(&other.value));
        let mut missing = arrivals.iter().map(|(_, energy)| *energy).sum::<Energy>() * share;
        for (time, energy) in &arrivals {
            missing -= *energy;
            if missing < Energy::zero() {
                return *time;
            }
        }
        arrivals.last().map_or_else(Time::zero, |(time, _)| *time)
    }
    /// Send the rays through the medium and give each the energy it leaves with.
    ///
    /// # Arguments
    ///
    /// * `fluence_step` - how much light the most exposed cell sees before the medium is brought up
    ///   to date, as a share of the saturation fluence, between 0 and 1; or `None` to leave the
    ///   medium as it is for all rays.
    /// * `decay` - how the excited ions decay from the light before on, unless the medium is left as
    ///   it is.
    ///
    /// # Errors
    ///
    /// This function returns an error if the light is too strong to be split into slices, or if the
    /// energy of a ray would not stay finite.
    pub(super) fn run(
        mut self,
        fluence_step: Option<f64>,
        mut decay: Decay,
    ) -> OpmResult<PassOutcome> {
        let leaves = self.leaves();
        let limit = fluence_step.unwrap_or(f64::INFINITY);
        let mut slices = 0;
        let mut slice = vec![CellLoad::default(); self.cells.len()];
        let mut slice_is_empty = true;
        let excited = excited_volume(&self.cells, &slice);
        let (mut not_decayed, mut decayed) = (1.0, Volume::zero());
        let rounding = self.rounding;
        for group in self
            .passages
            .chunk_by_mut(|one, next| next.arrival - one.arrival <= rounding)
        {
            if let (Some(_), Some(first)) = (fluence_step, group.first()) {
                let left = decay.until(self.start + first.arrival);
                not_decayed *= left;
                decayed += excited_volume(&self.cells, &slice) * (1.0 - left);
                let_decay(&mut self.cells, &mut slice, left);
            }
            let mut remaining = 1.0;
            loop {
                let crossings: Vec<_> = group
                    .par_iter()
                    .map(|passage| passage.cross(&self.cells, self.dopant_density))
                    .collect();
                // Summed on one thread, so that the rounding does not depend on their number.
                let mut group_load = vec![CellLoad::default(); self.cells.len()];
                for (passage, crossing) in group.iter().zip(&crossings) {
                    for ((number, _), load) in passage.segments.iter().zip(&crossing.loads) {
                        group_load[*number].add(*load, 1.0);
                    }
                }
                // In an unchanged medium the load grows with the energy, so the largest share of
                // the group that fits into the slice follows from the most exposed cell.
                let share = slice
                    .iter()
                    .zip(&group_load)
                    .filter(|(_, load)| load.fluence > 0.0)
                    .map(|(taken, load)| (limit - taken.fluence) / load.fluence)
                    .fold(remaining, f64::min)
                    .max(0.0);
                if slice_is_empty && remaining - share >= remaining {
                    return Err(OpossumError::Analysis(
                        "the light in the medium is too strong to compute how it depletes the \
                         inversion: its fluence is many orders of magnitude above the saturation \
                         fluence"
                            .into(),
                    ));
                }
                for (taken, load) in slice.iter_mut().zip(&group_load) {
                    taken.add(*load, share);
                }
                for (passage, crossing) in group.iter_mut().zip(&crossings) {
                    passage.leaving += crossing.leaving * share;
                    passage.lost_to_host += crossing.lost_to_host * share;
                }
                slice_is_empty = false;
                remaining -= share;
                if remaining <= 0.0 {
                    break;
                }
                deplete(&mut self.cells, &mut slice);
                slice_is_empty = true;
                slices += 1;
            }
        }
        if fluence_step.is_some() {
            deplete(&mut self.cells, &mut slice);
        }
        let ions = |volume: Volume| (self.dopant_density * volume).value;
        let ions_lost = ions(excited - decayed - excited_volume(&self.cells, &slice));
        let photons = |energy: &dyn Fn(&Passage<'_>) -> Energy| -> f64 {
            let of = |p: &Passage<'_>| (energy(p) / photon_energy(p.ray.wavelength())).value;
            self.passages.iter().map(of).sum()
        };
        let extracted = |p: &Passage<'_>| p.leaving - p.ray.energy() + p.lost_to_host;
        let outcome = PassOutcome {
            leaves,
            energy_in: self.passages.iter().map(|p| p.ray.energy()).sum(),
            energy_out: self.passages.iter().map(|p| p.leaving).sum(),
            extracted: self.passages.iter().map(extracted).sum(),
            slices: slices + usize::from(!slice_is_empty),
            photon_balance: (photons(&extracted) - ions_lost)
                / (ions(excited) + photons(&|p| p.ray.energy())),
            not_decayed,
            decay,
            excited: self
                .cells
                .into_iter()
                .map(|cell| (cell.index, cell.excited))
                .collect(),
        };
        for passage in self.passages {
            let factor = (passage.leaving / passage.ray.energy()).value;
            passage
                .ray
                .scale_energy_along(factor, length_of(&passage.segments))?;
        }
        Ok(outcome)
    }
}

/// Bring the cells up to date with what a slice of light did to them, and start the next slice.
fn deplete(cells: &mut [CrossedCell], slice: &mut [CellLoad]) {
    for (cell, load) in cells.iter_mut().zip(slice) {
        cell.excited = cell.excited_behind(load);
        *load = CellLoad::default();
    }
}
/// Let the excited ions decay until the share `left` of them is left, also of those the slice so far
/// has excited and the cells do not hold yet.
fn let_decay(cells: &mut [CrossedCell], slice: &mut [CellLoad], left: f64) {
    for (cell, load) in cells.iter_mut().zip(slice) {
        cell.excited *= left;
        load.absorbed *= left;
    }
}
/// Return the volume of the medium in the cells, weighted with the share of its ions that is excited
/// behind the slice so far.
fn excited_volume(cells: &[CrossedCell], slice: &[CellLoad]) -> Volume {
    let excited = |(cell, load): (&CrossedCell, _)| cell.volume * cell.excited_behind(load);
    cells.iter().zip(slice).map(excited).sum()
}

/// The length of a path through the medium, given by its parts in the cells.
fn length_of<T>(segments: &[(T, Length)]) -> Length {
    segments.iter().map(|(_, length)| *length).sum()
}
