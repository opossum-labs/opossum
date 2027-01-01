#![warn(missing_docs)]
//! The rays of a pulse monitor sorted into beamlets, those a source sent out from one position, and how
//! the paths of a beamlet interfere.

use super::{
    footprint::{Doubt, Footprints, MIN_OVERLAP, Overlap},
    ray_tubes::{TubePiece, step_profile, tubes_of_path},
    time_profile::TimeProfile,
};
use crate::{
    light::{Rays, SourceSample},
    utils::{
        physical_constants::{angular_frequency, speed_of_light_in_vacuum},
        to_f64,
    },
};
use itertools::{EitherOrBoth, Itertools};
use nalgebra::{Point3, Vector3};
use num_traits::Zero;
use std::collections::HashMap;
use uom::si::{
    angle::radian,
    energy::joule,
    f64::{Angle, AngularVelocity, Energy, Length, Time},
};
use uuid::Uuid;

/// One ray of a beamlet: its place in the beamlet and what the profile reads from it.
pub(super) struct BeamletSample {
    pub(super) tag: SourceSample,
    pub(super) position: Point3<Length>,
    /// The direction of the ray times the refractive index: how fast its optical path grows along
    /// each axis.
    pub(super) index_direction: Vector3<f64>,
    /// Arrival time, the group delay.
    pub(super) time: Time,
    /// Optical path over the speed of light.
    pub(super) phase_delay: Time,
    /// Phase the surfaces added beside the optical path.
    pub(super) surface_phase: Angle,
    pub(super) energy: Energy,
    /// Angular frequency.
    pub(super) omega: AngularVelocity,
}
impl BeamletSample {
    /// Returns the phase delay of this ray at another point near it: a ray stands for a piece of a
    /// plane wave, whose phase is the same all over the plane across its direction.
    pub(super) fn phase_delay_at(&self, point: &Point3<Length>) -> Time {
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
                omega: angular_frequency(ray.wavelength()),
            });
        }
    }
    for beamlet in &mut beamlets {
        beamlet.sort_by_key(|s| (s.tag.path, s.tag.sample));
    }
    (beamlets, untagged)
}

/// Returns the note on rays left out because they do not know their place in a source.
pub(super) fn untagged_note(untagged: usize) -> Option<String> {
    (untagged > 0).then(|| {
        format!(
            "{untagged} rays do not know their place in a source, as raw rays do, and are left \
             out of the temporal profile."
        )
    })
}

/// Returns the energy of the given rays.
pub(super) fn energy_of_samples<'a>(
    samples: impl IntoIterator<Item = &'a BeamletSample>,
) -> Energy {
    samples.into_iter().map(|sample| sample.energy).sum()
}

/// Returns whether all rays of a beamlet have one frequency, as those of a narrowband pulse.
pub(super) fn one_frequency(beamlet: &[BeamletSample]) -> bool {
    beamlet
        .windows(2)
        .all(|pair| pair[0].omega.value.to_bits() == pair[1].omega.value.to_bits())
}

/// Paths of one beamlet whose beams overlap, directly or over other paths, so that their light
/// interferes. A path that overlaps no other one stands alone.
pub(super) struct OverlappingPaths<'a> {
    /// The samples of each path, sorted by their place in the source. Each path brings energy.
    pub(super) paths: Vec<&'a [BeamletSample]>,
    /// Whether the beamlet has one frequency alone, as that of a narrowband pulse.
    pub(super) is_narrowband: bool,
    /// The point in the middle between the paths, where their waves are compared: the mean of the
    /// places at which their light arrives, each path weighted alike. There the interference of two
    /// equal Gaussian beams that are offset and tilted is exact.
    pub(super) common_point: Point3<Length>,
    /// For each pair of paths, by their index, how far their beams overlap.
    pub(super) overlaps: Vec<(usize, usize, Overlap)>,
}
impl<'a> OverlappingPaths<'a> {
    /// Splits a beamlet, sorted by path and sample, into groups of paths whose beams overlap (see
    /// [`MIN_OVERLAP`]). Paths without energy are left out.
    pub(super) fn of_beamlet(beamlet: &'a [BeamletSample], footprints: &Footprints) -> Vec<Self> {
        let is_narrowband = one_frequency(beamlet);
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
            .into_iter()
            .map(|paths| Self::new(paths, is_narrowband, footprints))
            .collect()
    }
    /// Compares the given paths: where, and how far each pair of them overlaps.
    fn new(paths: Vec<&'a [BeamletSample]>, is_narrowband: bool, footprints: &Footprints) -> Self {
        let mut common_point = Vector3::<Length>::zeros();
        for path in &paths {
            let total = energy_of_samples(*path);
            for sample in *path {
                let weight = (sample.energy / total).value / to_f64(paths.len());
                common_point += sample.position.coords.map(|coordinate| coordinate * weight);
            }
        }
        let overlaps = paths
            .iter()
            .filter_map(|path| path.first())
            .enumerate()
            .array_combinations()
            .map(|[(i, a), (j, b)]| (i, j, footprints.overlap(&a.tag, &b.tag)))
            .collect();
        Self {
            paths,
            is_narrowband,
            common_point: common_point.into(),
            overlaps,
        }
    }
    /// Returns the energy the interference adds to that of the rays. It is negative where light cancels.
    ///
    /// It is `2·γ·√(E_a·E_b)·cos Δφ` for each pair of paths at each wavelength that arrives over both,
    /// with the overlap γ and the phase difference Δφ at the common point. Over a whole period of its
    /// field, light of different wavelengths adds up in energy alone. Narrowband light only interferes
    /// while its envelopes arrive together (see [`interfering_envelopes`](Self::interfering_envelopes)).
    pub(super) fn interference(&self) -> Energy {
        if self.is_narrowband {
            let pairs = self.interfering_envelopes();
            return pairs.iter().map(InterferingPair::energy).sum();
        }
        let of_samples = |a: &BeamletSample, b: &BeamletSample| {
            let cosine = a.phase_against(b, &self.common_point).cos().value;
            2.0 * (a.energy.value * b.energy.value).sqrt() * cosine
        };
        let of_pair = |(i, j, overlap): &(usize, usize, Overlap)| {
            let (a, b) = (self.paths.get(*i)?, self.paths.get(*j)?);
            let complete: f64 = a
                .iter()
                .merge_join_by(b.iter(), |a, b| a.tag.sample.cmp(&b.tag.sample))
                .filter_map(EitherOrBoth::both)
                .map(|(a, b)| of_samples(a, b))
                .sum();
            Some(overlap.factor * complete)
        };
        Energy::new::<joule>(self.overlaps.iter().filter_map(of_pair).sum())
    }
    /// Returns the interference of each pair of paths of a narrowband beamlet. While both arrive, with
    /// the powers `P_a` and `P_b` of their envelopes, it adds the power `2·γ·√(P_a·P_b)·cos Δφ`, with the
    /// overlap γ and the phase difference Δφ at the common point, which is the same over the whole
    /// pulse.
    pub(super) fn interfering_envelopes(&self) -> Vec<InterferingPair> {
        let envelope = |path: &&[BeamletSample]| step_profile(&tubes_of_path(path));
        let envelopes: Vec<Option<TimeProfile>> = self.paths.iter().map(envelope).collect();
        let of_pair = |(i, j, overlap): &(usize, usize, Overlap)| {
            let (a, b) = (self.paths.get(*i)?.first()?, self.paths.get(*j)?.first()?);
            let (of_a, of_b) = (envelopes.get(*i)?.as_ref()?, envelopes.get(*j)?.as_ref()?);
            let cosine = a.phase_against(b, &self.common_point).cos().value;
            let part = 2.0 * overlap.factor * cosine;
            let pieces = of_a
                .common_steps(of_b)
                .into_iter()
                .map(|(from, to, power_a, power_b)| TubePiece {
                    from,
                    to,
                    energy: part * (power_a * power_b).sqrt() * (to - from),
                })
                .collect();
            Some(InterferingPair {
                pieces,
                shared: of_a.shared_energy(of_b),
                doubt: overlap.doubt,
            })
        };
        self.overlaps.iter().filter_map(of_pair).collect()
    }
}

/// The interference of two paths of a narrowband beamlet.
pub(super) struct InterferingPair {
    /// What the interference adds to the power of both paths, and where it takes light away.
    pub(super) pieces: Vec<TubePiece>,
    /// The energy that arrives together over both paths: the integral of the lower power over time.
    pub(super) shared: Energy,
    /// Why the overlap of both paths is not certain, if it is not.
    pub(super) doubt: Option<Doubt>,
}
impl InterferingPair {
    /// Returns the energy the interference adds. It is negative where light cancels.
    pub(super) fn energy(&self) -> Energy {
        self.pieces.iter().map(|piece| piece.energy).sum()
    }
}
