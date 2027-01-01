#![warn(missing_docs)]
//! Where the light of each path lies on a pulse monitor, and how far the light of two paths
//! overlaps there.

use std::collections::BTreeMap;

use itertools::Itertools;
use nalgebra::{Matrix3, Vector3};
use num_traits::Zero;
use uom::si::f64::Energy;
use uuid::Uuid;

use super::time_profile::BeamletSample;
use crate::light::{LightPath, SourceSample};

/// The RMS width, in meters, below which a beam has no measured extent. It is about a wavelength:
/// no beam is narrower, so hit points closer together count as one.
const MIN_WIDTH: f64 = 1e-6;
/// The overlap of two paths below which they arrive apart, as two beams side by side do. As close to
/// complete, the overlap does not depend on the shape of the beams.
pub(super) const MIN_OVERLAP: f64 = 0.01;
/// The part of the variance of a beam by which light that should arrive at one place may spread
/// without changing the result.
const MAX_SPREAD: f64 = 0.01;

/// The energies of some rays and their places, in meters, summed up to the second order. All are
/// plain numbers, which the linear algebra needs.
#[derive(Default)]
struct Moments {
    energy: f64,
    first: Vector3<f64>,
    second: Matrix3<f64>,
}
impl Moments {
    /// Adds a ray that brought `energy` to `place`.
    fn add(&mut self, energy: f64, place: &Vector3<f64>) {
        self.energy += energy;
        self.first += energy * place;
        self.second += energy * place * place.transpose();
    }
    /// Returns the energy-weighted mean of the places. The energy must not be zero.
    fn centroid(&self) -> Vector3<f64> {
        self.first / self.energy
    }
    /// Returns the covariance of the places times the energy, which must not be zero.
    fn scatter(&self) -> Matrix3<f64> {
        self.second - self.first * self.first.transpose() / self.energy
    }
}

/// The light of one bundle over one path on the monitor, summed up over all its rays.
#[derive(Default)]
struct Footprint {
    energy: f64,
    /// The sum of the places, in meters, times their energy.
    first: Vector3<f64>,
    /// The covariance of the intensity within each wavelength, in m², times its energy.
    scatter: Matrix3<f64>,
    /// The variance of the places of each beamlet over its wavelengths, in m², times its energy.
    color_scatter: f64,
}
impl Footprint {
    /// Returns the centroid of the light, in meters.
    fn centroid(&self) -> Vector3<f64> {
        self.first / self.energy
    }
    /// Returns the covariance of the intensity, in m².
    fn covariance(&self) -> Matrix3<f64> {
        self.scatter / self.energy
    }
}

/// Why the overlap of two paths is not certain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Doubt {
    /// The beams overlap in part, which depends on their shape, or the light of one start point
    /// arrives at different places over both paths.
    Estimated,
    /// The beams are offset in a direction in which the start points have no extent.
    Unmeasured,
}
impl Doubt {
    /// Returns the note of a report on light whose interference is in this doubt.
    pub(super) const fn note(self) -> &'static str {
        match self {
            Self::Estimated => {
                "The beams of several paths overlap only in part, or bring the light of one start \
                 point to different places. How far they interfere is only estimated, as for \
                 Gaussian beams."
            }
            Self::Unmeasured => {
                "The beams of several paths arrive offset in a direction in which the start points \
                 of the source have no extent, so their overlap is unknown and counts as complete. \
                 More start points in that direction tell how far they interfere."
            }
        }
    }
}

/// How far the light of two paths overlaps.
#[derive(Clone, Copy, Debug)]
pub(super) struct Overlap {
    /// The part of the interference that remains, from 0 to 1.
    pub(super) factor: f64,
    /// Why the factor is not certain, if it is not.
    pub(super) doubt: Option<Doubt>,
}

/// The footprints of all light a monitor recorded.
#[derive(Default)]
pub(super) struct Footprints {
    /// The footprint of each bundle and path.
    of_path: BTreeMap<(Uuid, LightPath), Footprint>,
    /// For each bundle and pair of paths, in ascending order, the offsets between the places at which
    /// the light of each start point arrives over both.
    offsets: BTreeMap<(Uuid, LightPath, LightPath), Moments>,
}

impl Footprints {
    /// Returns the part of the interference of two paths that remains because their beams only
    /// partly overlap: the integral of the product of both amplitudes over the monitor, for beams
    /// that are Gaussian with the centroids and covariances of their footprints.
    ///
    /// With the offset δ of the centroids and the mean C̄ of the covariances C₁ and C₂ it is
    /// exp(−δᵀ·C̄⁻¹·δ/8)·√(√(det C₁·det C₂)/det C̄). In a direction in which neither beam has an
    /// extent, as start points on a line leave one, nothing is known about the overlap, and it
    /// counts as complete.
    ///
    /// # Arguments
    ///
    /// * `a`, `b` - a ray of each path, both of the same bundle.
    ///
    /// # Returns
    ///
    /// The overlap. It is 0 if a path brought no energy.
    pub(super) fn overlap(&self, a: &SourceSample, b: &SourceSample) -> Overlap {
        let footprint = |tag: &SourceSample| self.of_path.get(&(tag.bundle, tag.path));
        let pair = (a.bundle, a.path.min(b.path), a.path.max(b.path));
        let (Some(a), Some(b)) = (footprint(a), footprint(b)) else {
            return Overlap {
                factor: 0.0,
                doubt: None,
            };
        };
        let offset = a.centroid() - b.centroid();
        let (of_a, of_b) = (a.covariance(), b.covariance());
        let mean_covariance = (of_a + of_b).scale(0.5);
        let mean = mean_covariance.symmetric_eigen();
        // scales the directions in which the beams have an extent to a mean variance of 1, so that the
        // ones of the other directions do not drown variances of 1e-7 m² in their rounding
        let mut scale = Matrix3::zeros();
        // the projector onto the other directions
        let mut without_extent = Matrix3::zeros();
        for (variance, axis) in mean.eigenvalues.iter().zip(mean.eigenvectors.column_iter()) {
            let along_axis = axis * axis.transpose();
            if *variance > MIN_WIDTH * MIN_WIDTH {
                scale += along_axis / variance.sqrt();
            } else {
                without_extent += along_axis;
            }
        }
        let distance = (scale * offset).norm_squared();
        let unmeasured = (without_extent * offset).norm_squared();
        let determinant = |covariance: &Matrix3<f64>| {
            let scaled = scale * covariance * scale + without_extent;
            scaled.determinant().max(0.0)
        };
        let size = (determinant(&of_a) * determinant(&of_b)).sqrt();
        let factor = ((-distance / 8.0).exp() * size.sqrt()).min(1.0);
        let is_partial = factor < 1.0 - MIN_OVERLAP;
        let is_mismatched = || {
            self.offsets.get(&pair).is_some_and(|offsets| {
                let spread = offsets.scatter().trace() / offsets.energy;
                is_spread_out(spread, &mean_covariance)
            })
        };
        let doubt = if factor < MIN_OVERLAP {
            None
        } else if unmeasured > MIN_WIDTH * MIN_WIDTH {
            Some(Doubt::Unmeasured)
        } else {
            (is_partial || is_mismatched()).then_some(Doubt::Estimated)
        };
        Overlap { factor, doubt }
    }
    /// Returns whether the wavelengths of each start point arrive side by side over the path of a
    /// ray, as behind a grating without its counterpart, instead of at one place.
    pub(super) fn are_colors_apart(&self, tag: &SourceSample) -> bool {
        self.of_path
            .get(&(tag.bundle, tag.path))
            .is_some_and(|light| {
                is_spread_out(light.color_scatter / light.energy, &light.covariance())
            })
    }
}

/// Returns whether places with the variance `spread`, in m² over all directions, are spread out
/// compared to a beam with the given covariance (see [`MAX_SPREAD`]). A beam of no extent tells
/// nothing, so there any measurable spread counts.
fn is_spread_out(spread: f64, beam: &Matrix3<f64>) -> bool {
    spread > (MAX_SPREAD * beam.trace()).max(MIN_WIDTH * MIN_WIDTH)
}

impl From<&[Vec<BeamletSample>]> for Footprints {
    /// Takes the footprints from the rays of all beamlets.
    ///
    /// Each ray counts with the energy it brings, the intensity times the area it stands for, so
    /// the footprint is that of the intensity, however the source placed its rays. The covariance
    /// is that within each wavelength, averaged over all of them: light of one wavelength does not
    /// get wider because another lies beside it.
    fn from(beamlets: &[Vec<BeamletSample>]) -> Self {
        let mut footprints = Self::default();
        let mut of_sample: BTreeMap<(Uuid, LightPath, u32), Moments> = BTreeMap::new();
        for beamlet in beamlets {
            let mut arrivals: BTreeMap<(Uuid, LightPath), Moments> = BTreeMap::new();
            for ray in beamlet.iter().filter(|ray| ray.energy > Energy::zero()) {
                let (tag, energy) = (ray.tag, ray.energy.value);
                let place = ray.position.coords.map(|coordinate| coordinate.value);
                let path = arrivals.entry((tag.bundle, tag.path)).or_default();
                path.add(energy, &place);
                let sample = (tag.bundle, tag.path, tag.sample);
                of_sample.entry(sample).or_default().add(energy, &place);
            }
            for (path, light) in &arrivals {
                let footprint = footprints.of_path.entry(*path).or_default();
                footprint.color_scatter += light.scatter().trace();
            }
            for [((bundle, a), of_a), ((_, b), of_b)] in arrivals.iter().array_combinations() {
                let offsets = footprints.offsets.entry((*bundle, *a, *b)).or_default();
                let weight = (of_a.energy * of_b.energy).sqrt();
                offsets.add(weight, &(of_a.centroid() - of_b.centroid()));
            }
        }
        for ((bundle, path, _), light) in &of_sample {
            let footprint = footprints.of_path.entry((*bundle, *path)).or_default();
            footprint.energy += light.energy;
            footprint.first += light.first;
            footprint.scatter += light.scatter();
        }
        footprints
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        error::OpmResult,
        joule,
        light::{Ray, Rays, SurfaceOutcome},
        millimeter, nanometer,
        nodes::pulse_monitor::time_profile::collect_beamlets,
    };
    use approx::assert_abs_diff_eq;
    use std::f64::consts::PI;
    use uom::si::f64::{Length, Time};

    /// Colors beside each other do not make a beam wider: two wavelengths lie 5 mm apart in both
    /// arms, each a Gaussian of w = 1 mm along x, and the arms are offset by 1 mm. They overlap by
    /// exp(−δ²/(2w²)) = e^(−1/2), as without the distance between the colors. Over the width of both
    /// colors together it would be 0.98. The start points give the variance of the beam to 5e-8.
    ///
    /// An arm without energy overlaps with none.
    #[test]
    fn colors_beside_each_other_do_not_widen_a_beam() -> OpmResult<()> {
        let mut rays = Rays::default();
        let outcomes = [
            (SurfaceOutcome::Transmitted, 0.0, 1.0),
            (SurfaceOutcome::Reflected, 1.0, 0.5),
            (SurfaceOutcome::Passed, 0.0, 0.0),
        ];
        for (outcome, offset, energy) in outcomes {
            for (sample, (nm, aside)) in [(1050.0, 0.0), (1058.0, 5.0)].into_iter().enumerate() {
                for beamlet in 0..=12_u8 {
                    let x = 0.5_f64.mul_add(f64::from(beamlet), -3.0);
                    let mut ray = Ray::new_collimated(
                        millimeter!(x + aside + offset, 0.0, 0.0),
                        nanometer!(nm),
                        joule!(energy * f64::exp(-2.0 * x * x)),
                    )?;
                    let tag = SourceSample::new(Uuid::nil(), beamlet.into(), sample)?;
                    ray.set_start(Time::zero(), Length::zero(), tag);
                    ray.record_surface_outcome(outcome);
                    rays.add_ray(ray);
                }
            }
        }
        let tag_of = |outcome| -> OpmResult<SourceSample> {
            let mut tag = SourceSample::new(Uuid::nil(), 0, 0)?;
            tag.path.record_surface_outcome(outcome);
            Ok(tag)
        };
        let footprints = Footprints::from(&collect_beamlets(&rays).0[..]);
        let transmitted = tag_of(SurfaceOutcome::Transmitted)?;
        let reflected = tag_of(SurfaceOutcome::Reflected)?;
        let dark = tag_of(SurfaceOutcome::Passed)?;
        assert_abs_diff_eq!(
            footprints.overlap(&transmitted, &reflected).factor,
            f64::exp(-0.5),
            epsilon = 1e-7
        );
        assert_eq!(footprints.overlap(&transmitted, &dark).factor, 0.0);
        Ok(())
    }
    /// Two arms that arrive at the same places overlap completely, whatever the size of the beam and
    /// the way it is turned: the factor is 1 up to the rounding of two determinants of numbers of
    /// order one, some tens of 2^(−53), so 1e-14 holds.
    #[test]
    fn arms_at_the_same_places_overlap_completely() -> OpmResult<()> {
        let (mut transmitted, mut reflected) = (
            SourceSample::new(Uuid::nil(), 0, 0)?,
            SourceSample::new(Uuid::nil(), 0, 0)?,
        );
        transmitted
            .path
            .record_surface_outcome(SurfaceOutcome::Transmitted);
        reflected
            .path
            .record_surface_outcome(SurfaceOutcome::Reflected);
        for radius in [0.1, 1.0, 100.0] {
            for turned in [0.0_f64, 0.3, 0.7] {
                let mut rays = Rays::default();
                for outcome in [SurfaceOutcome::Transmitted, SurfaceOutcome::Reflected] {
                    for beamlet in 0..6_u8 {
                        let (y, x) = (f64::from(beamlet) * PI / 3.0).sin_cos();
                        let mut ray = Ray::new_collimated(
                            millimeter!(
                                radius * x * turned.cos() - 150.0,
                                radius * y,
                                radius * x * turned.sin() + 610.0
                            ),
                            nanometer!(1054.0),
                            joule!(1.0),
                        )?;
                        let tag = SourceSample::new(Uuid::nil(), beamlet.into(), 0)?;
                        ray.set_start(Time::zero(), Length::zero(), tag);
                        ray.record_surface_outcome(outcome);
                        rays.add_ray(ray);
                    }
                }
                let footprints = Footprints::from(&collect_beamlets(&rays).0[..]);
                let overlap = footprints.overlap(&transmitted, &reflected);
                assert_abs_diff_eq!(overlap.factor, 1.0, epsilon = 1e-14);
                assert_eq!(overlap.doubt, None);
            }
        }
        Ok(())
    }
}
