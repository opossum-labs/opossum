#![warn(missing_docs)]
//! Spot diagram data structures and plotting routines.

use crate::{
    error::{OpmResult, OpossumError},
    joule,
    light::Rays,
    millimeter, nanometer,
    types::SiScalarSchema,
    utils::{filter_data::get_unique_finite_values_sorted, geom_transformation::Isometry, to_f64},
};
use approx::relative_eq;
use kahan::KahanSummator;
use nalgebra::{Point2, distance};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::{
    num_traits::Zero,
    si::{
        energy::joule,
        f64::{Area, Energy, Length},
        length::{millimeter, nanometer},
    },
};

/// A single valid ray hit recorded on a [`SpotDiagram`](super::SpotDiagram) surface in local
/// detector coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotHit {
    /// Local x coordinate on the detector surface.
    pub x: Length,
    /// Local y coordinate on the detector surface.
    pub y: Length,
    /// Energy carried by the ray.
    pub energy: Energy,
    /// Wavelength of the ray.
    pub wavelength: Length,
}

impl SpotHit {
    /// Extracts local detector-frame hits for all valid rays in `rays`.
    #[must_use]
    pub fn from_rays(rays: &Rays, iso: &Isometry) -> Vec<Self> {
        rays.iter()
            .filter(|ray| ray.valid())
            .map(|ray| {
                let local_pos = iso.inverse_transform_point(&ray.position());
                Self {
                    x: local_pos.x,
                    y: local_pos.y,
                    energy: ray.energy(),
                    wavelength: ray.wavelength(),
                }
            })
            .collect()
    }
}

/// Returns the total energy of the recorded spot hits.
#[must_use]
pub(super) fn total_energy(hits: &[SpotHit]) -> Energy {
    let sum: kahan::KahanSum<f64> = hits.iter().map(|h| h.energy.get::<joule>()).kahan_sum();
    joule!(sum.sum())
}

/// Returns the unweighted 2D centroid `(x, y)` of the recorded spot hits.
#[must_use]
pub(super) fn centroid(hits: &[SpotHit]) -> Option<(Length, Length)> {
    if hits.is_empty() {
        return None;
    }
    let len = to_f64(hits.len());
    let (sum_x, sum_y) = hits
        .iter()
        .fold((Length::zero(), Length::zero()), |(sx, sy), hit| {
            (sx + hit.x, sy + hit.y)
        });
    Some((sum_x / len, sum_y / len))
}

/// Returns the energy-weighted 2D centroid `(x, y)` of the recorded spot hits.
#[must_use]
pub(super) fn energy_weighted_centroid(hits: &[SpotHit]) -> Option<(Length, Length)> {
    if hits.is_empty() {
        return None;
    }
    let (sum_x, sum_y, sum_e) = hits.iter().fold(
        (Length::zero(), Length::zero(), 0.0),
        |(sx, sy, se), hit| {
            let energy = hit.energy.get::<joule>();
            (sx + hit.x * energy, sy + hit.y * energy, se + energy)
        },
    );
    Some((sum_x / sum_e, sum_y / sum_e))
}

/// Returns the maximum 2D distance of any hit from the unweighted centroid.
#[must_use]
pub(super) fn beam_radius_geo(hits: &[SpotHit]) -> Option<Length> {
    let (cx, cy) = centroid(hits)?;
    let center = Point2::new(cx.get::<millimeter>(), cy.get::<millimeter>());
    let mut max_dist = 0.0;
    for hit in hits {
        let point = Point2::new(hit.x.get::<millimeter>(), hit.y.get::<millimeter>());
        let dist = distance(&point, &center);
        if dist > max_dist {
            max_dist = dist;
        }
    }
    Some(millimeter!(max_dist))
}

/// Returns the energy-weighted RMS beam radius around the energy-weighted centroid.
#[must_use]
pub(super) fn energy_weighted_beam_radius_rms(hits: &[SpotHit]) -> Option<Length> {
    let (cx, cy) = energy_weighted_centroid(hits)?;
    let mut sum_dist_sq = Area::zero();
    for hit in hits {
        let dx = cx - hit.x;
        let dy = cy - hit.y;
        sum_dist_sq += (dx * dx + dy * dy) * hit.energy.get::<joule>();
    }
    sum_dist_sq /= total_energy(hits).get::<joule>();
    Some(sum_dist_sq.sqrt())
}

/// A single spectral series containing 2D spot coordinates at a specific wavelength.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct WavelengthSpotSeries {
    /// Nominal wavelength for this spectral bin.
    #[schemars(with = "SiScalarSchema")]
    pub wavelength: Length,
    /// 2D positions (x, y) of ray hits on the detector surface.
    #[schemars(with = "Vec<(SiScalarSchema, SiScalarSchema)>")]
    pub spots: Vec<(Length, Length)>,
}

impl WavelengthSpotSeries {
    /// Creates a new spectral spot series.
    #[must_use]
    pub fn new(wavelength: Length, spots: Vec<(Length, Length)>) -> Self {
        Self { wavelength, spots }
    }
}

/// Compact 2D spot diagram data binned by wavelength.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct SpotDiagramData {
    /// Spectral series containing ray spots.
    pub series: Vec<WavelengthSpotSeries>,
}

impl SpotDiagramData {
    /// Creates a new [`SpotDiagramData`].
    #[must_use]
    pub const fn new(series: Vec<WavelengthSpotSeries>) -> Self {
        Self { series }
    }

    /// Extracts spot diagram data from pre-recorded local hits, grouped into wavelength bins.
    ///
    /// # Errors
    /// Returns an error if hit wavelengths contain non-finite values.
    pub fn from_hits(hits: &[SpotHit], wavelength_bin_width: Length) -> OpmResult<Self> {
        if hits.is_empty() {
            return Ok(Self::default());
        }

        let wavelengths_nm: Vec<f64> = hits
            .iter()
            .map(|hit| hit.wavelength.get::<nanometer>())
            .collect();
        let unique_wavelengths = get_unique_finite_values_sorted(&wavelengths_nm)?;
        let Some(&first_wvl_nm) = unique_wavelengths.first() else {
            return Ok(Self::default());
        };
        let start_wvl = nanometer!(first_wvl_nm);
        if unique_wavelengths.len() == 1 {
            let spots = hits.iter().map(|hit| (hit.x, hit.y)).collect();
            return Ok(Self {
                series: vec![WavelengthSpotSeries::new(start_wvl, spots)],
            });
        }

        let start_wvl_f64 = (start_wvl - wavelength_bin_width / 2.0).get::<nanometer>();
        let bin_size = wavelength_bin_width.get::<nanometer>();

        let mut bins = Vec::<f64>::with_capacity(unique_wavelengths.len());
        let mut series = Vec::<WavelengthSpotSeries>::with_capacity(unique_wavelengths.len());
        for hit in hits {
            let bin = ((hit.wavelength.get::<nanometer>() - start_wvl_f64) / bin_size).floor();
            let at = bins.partition_point(|&other| other < bin);
            if bins.get(at).is_some_and(|&other| relative_eq!(other, bin))
                && let Some(entry) = series.get_mut(at)
            {
                entry.spots.push((hit.x, hit.y));
            } else {
                bins.insert(at, bin);
                series.insert(
                    at,
                    WavelengthSpotSeries::new(
                        start_wvl + bin * wavelength_bin_width,
                        vec![(hit.x, hit.y)],
                    ),
                );
            }
        }

        Ok(Self { series })
    }

    /// Extracts spot diagram data from a ray bundle, grouped into wavelength bins.
    ///
    /// # Errors
    /// Returns an error if ray splitting by wavelength fails or all rays are invalid.
    pub fn from_rays(rays: &Rays, iso: &Isometry, wavelength_bin_width: Length) -> OpmResult<Self> {
        if rays.is_empty() {
            return Ok(Self::default());
        }

        let hits = SpotHit::from_rays(rays, iso);
        if hits.is_empty() {
            return Err(OpossumError::Other(
                "No valid rays in this bundle! Cannot create spot diagram.".into(),
            ));
        }

        Self::from_hits(&hits, wavelength_bin_width)
    }

    /// Returns the total number of ray spots across all spectral bins.
    #[must_use]
    pub fn total_spots(&self) -> usize {
        self.series.iter().map(|s| s.spots.len()).sum()
    }

    /// Returns `true` if no spots are contained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.series.is_empty() || self.total_spots() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{distributions::position::Hexapolar, joule, millimeter, nanometer};
    use uom::si::length::nanometer as Nm;

    #[test]
    fn spot_data_creation_and_bounds() -> OpmResult<()> {
        let rays = Rays::new_uniform_collimated(
            nanometer!(800.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(1.0), 2)?,
        )?;

        let iso = Isometry::identity();
        let data = SpotDiagramData::from_rays(&rays, &iso, nanometer!(1.0))?;

        assert_eq!(data.series.len(), 1);
        assert!(data.total_spots() > 0);
        assert!(!data.is_empty());
        assert_eq!(data.series[0].wavelength.get::<Nm>(), 800.0);
        Ok(())
    }

    #[test]
    fn spot_hits_filter_invalid_and_bin_wavelengths() -> OpmResult<()> {
        use crate::light::Ray;
        use approx::assert_relative_eq;
        use uom::si::length::millimeter as Mm;

        let mut rays = Rays::default();
        rays.add_ray(Ray::new_collimated(
            millimeter!(1.0, 2.0, 0.0),
            nanometer!(500.0),
            joule!(1.0),
        )?);
        rays.add_ray(Ray::new_collimated(
            millimeter!(3.0, 4.0, 0.0),
            nanometer!(500.05),
            joule!(2.0),
        )?);
        rays.add_ray(Ray::new_collimated(
            millimeter!(-1.0, 0.0, 0.0),
            nanometer!(600.0),
            joule!(1.0),
        )?);
        let mut invalid =
            Ray::new_collimated(millimeter!(99.0, 99.0, 0.0), nanometer!(700.0), joule!(5.0))?;
        invalid.set_invalid();
        rays.add_ray(invalid);

        let iso = Isometry::new_translation(millimeter!(1.0, 0.0, 0.0))?;
        let hits = SpotHit::from_rays(&rays, &iso);
        assert_eq!(hits.len(), 3);
        assert_relative_eq!(hits[0].x.get::<Mm>(), 0.0);
        assert_relative_eq!(hits[0].y.get::<Mm>(), 2.0);
        assert_relative_eq!(total_energy(&hits).get::<joule>(), 4.0);

        let data = SpotDiagramData::from_hits(&hits, nanometer!(0.2))?;
        assert_eq!(data.series.len(), 2);
        assert_eq!(data.series[0].spots.len(), 2);
        assert_eq!(data.series[1].spots.len(), 1);
        assert_relative_eq!(data.series[0].wavelength.get::<Nm>(), 500.0);
        assert_relative_eq!(data.series[1].wavelength.get::<Nm>(), 600.0);

        assert!(SpotDiagramData::from_hits(&[], nanometer!(0.2))?.is_empty());
        Ok(())
    }
}
