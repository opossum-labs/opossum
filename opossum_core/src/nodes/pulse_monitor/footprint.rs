#![warn(missing_docs)]
//! Where the light of each path lies on a pulse monitor, and how far the light of two paths
//! overlaps there.

use std::collections::HashMap;

use nalgebra::{Matrix3, Vector3};
use uuid::Uuid;

use crate::light::{LightPath, Rays, SourceSample};

/// The RMS width, in meters, below which a beam has no measured extent. It is about a wavelength:
/// no beam is narrower, so hit points closer together count as one.
const MIN_WIDTH: f64 = 1e-6;

/// The light of one bundle over one path on the monitor: its centroid, in meters, and the
/// covariance of its intensity, in m². Both are plain numbers, which the linear algebra needs.
struct Footprint {
    centroid: Vector3<f64>,
    covariance: Matrix3<f64>,
}

/// The sum of energies and of energies times places of some rays.
#[derive(Default)]
struct Moments {
    energy: f64,
    first: Vector3<f64>,
}
impl Moments {
    /// Adds a ray that brought `energy` to `place`.
    fn add(&mut self, energy: f64, place: &Vector3<f64>) {
        self.energy += energy;
        self.first += energy * place;
    }
    /// Returns the energy-weighted mean of the places. The energy must not be zero.
    fn centroid(&self) -> Vector3<f64> {
        self.first / self.energy
    }
}

/// The footprints of all light a monitor recorded, one for each bundle and path.
pub(super) struct Footprints(HashMap<(Uuid, LightPath), Footprint>);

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
    /// The overlap, from 0 to 1. It is 0 if a path brought no energy.
    pub(super) fn overlap(&self, a: &SourceSample, b: &SourceSample) -> f64 {
        let footprint = |tag: &SourceSample| self.0.get(&(tag.bundle, tag.path));
        let (Some(a), Some(b)) = (footprint(a), footprint(b)) else {
            return 0.0;
        };
        let offset = a.centroid - b.centroid;
        let mean = (a.covariance + b.covariance).scale(0.5).symmetric_eigen();
        // the projector onto the directions in which the beams have an extent
        let mut extent = Matrix3::zeros();
        let (mut distance, mut mean_determinant) = (0.0, 1.0);
        for (variance, axis) in mean.eigenvalues.iter().zip(mean.eigenvectors.column_iter()) {
            if *variance > MIN_WIDTH * MIN_WIDTH {
                extent += axis * axis.transpose();
                distance += offset.dot(&axis).powi(2) / variance;
                mean_determinant *= variance;
            }
        }
        let determinant = |covariance: &Matrix3<f64>| {
            let within = extent * covariance * extent + Matrix3::identity() - extent;
            within.determinant().max(0.0)
        };
        let size = (determinant(&a.covariance) * determinant(&b.covariance)).sqrt();
        ((-distance / 8.0).exp() * (size / mean_determinant).sqrt()).min(1.0)
    }
}

impl From<&Rays> for Footprints {
    /// Takes the footprints from the valid rays that know their place in a source.
    ///
    /// Each ray counts with the energy it brings, the intensity times the area it stands for, so
    /// the footprint is that of the intensity, however the source placed its rays. The covariance
    /// is that within each wavelength, averaged over all of them: light of one wavelength does not
    /// get wider because another lies beside it.
    fn from(rays: &Rays) -> Self {
        let lit: Vec<(SourceSample, f64, Vector3<f64>)> = rays
            .iter()
            .filter(|ray| ray.valid() && ray.energy().value > 0.0)
            .filter_map(|ray| {
                let place = ray.position().coords.map(|coordinate| coordinate.value);
                Some((ray.source_sample()?, ray.energy().value, place))
            })
            .collect();
        let mut of_path: HashMap<(Uuid, LightPath), Moments> = HashMap::new();
        let mut of_sample: HashMap<(Uuid, LightPath, u32), Moments> = HashMap::new();
        for (tag, energy, place) in &lit {
            let path = of_path.entry((tag.bundle, tag.path)).or_default();
            path.add(*energy, place);
            let sample = (tag.bundle, tag.path, tag.sample);
            of_sample.entry(sample).or_default().add(*energy, place);
        }
        let mut footprints: HashMap<_, _> = of_path
            .iter()
            .map(|(path, moments)| {
                let footprint = Footprint {
                    centroid: moments.centroid(),
                    covariance: Matrix3::zeros(),
                };
                (*path, footprint)
            })
            .collect();
        for (tag, energy, place) in &lit {
            let path = (tag.bundle, tag.path);
            if let Some(footprint) = footprints.get_mut(&path)
                && let Some(moments) = of_path.get(&path)
                && let Some(sample) = of_sample.get(&(tag.bundle, tag.path, tag.sample))
            {
                let aside = place - sample.centroid();
                footprint.covariance += aside * aside.transpose() * (energy / moments.energy);
            }
        }
        Self(footprints)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        error::OpmResult,
        joule,
        light::{Ray, SurfaceOutcome},
        millimeter, nanometer,
    };
    use approx::assert_abs_diff_eq;
    use num_traits::Zero;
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
        let footprints = Footprints::from(&rays);
        let transmitted = tag_of(SurfaceOutcome::Transmitted)?;
        let reflected = tag_of(SurfaceOutcome::Reflected)?;
        let dark = tag_of(SurfaceOutcome::Passed)?;
        assert_abs_diff_eq!(
            footprints.overlap(&transmitted, &reflected),
            f64::exp(-0.5),
            epsilon = 1e-7
        );
        assert_eq!(footprints.overlap(&transmitted, &dark), 0.0);
        Ok(())
    }
}
