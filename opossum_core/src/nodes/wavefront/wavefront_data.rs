use crate::{
    error::{OpmResult, OpossumError},
    light::Rays,
    millimeter, nanometer,
    nodes::wavefront::zernike::{Basis2D, DecompositionResult, fit_wavefront_points},
    types::SiScalarSchema,
    utils::{geom_transformation::Isometry, to_f64},
};
use approx::relative_eq;
use log::warn;
use nalgebra::{DVector, MatrixXx3, Point2, Vector2};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use uom::si::{
    f64::Length,
    length::{millimeter, nanometer},
};

/// Lower validity threshold for the RMS-based Strehl ratio estimate (Mahajan approximation).
///
/// Below this value, `S = exp(-(2π · RMS)²)` becomes increasingly inaccurate because the actual
/// Strehl ratio depends strongly on the specific aberration distribution.
pub const STREHL_VALIDITY_THRESHOLD: f64 = 0.6;

/// This [`WaveFrontData`] struct holds a vector of wavefront-error maps.
/// The vector of [`WaveFrontMap`] is necessary, e.g., to store the wavefront data for each spectral component of a pulse.

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct WaveFrontData {
    /// vector of [`WaveFrontMap`]. May contain only a single [`WaveFrontMap`] if only calculated for a single wavelength
    pub wavefront_error_maps: Vec<WaveFrontMap>,
}
impl WaveFrontData {
    /// Creates [`WaveFrontData`] from a bundle of rays, supporting both center-wavelength
    /// approximations and full spectral analysis.
    ///
    /// /// Returns the wavefront of the bundle of [`Rays`] at the center wavelength or at each band of the spectrum with a defined resolution.
    /// This function calculates the wavefront of a ray bundle as multiple of its wavelength with reference to the ray that is closest to the optical axis.
    ///
    ///
    /// # Attributes
    /// - `center_wavelength_flag`: flag to define if the center wavelength should be used for calculation or if a wavefront for all spectral components should be analyzed
    ///
    /// # Errors
    /// This function errors for the moment if `center_wavelength_flag` is set to false
    ///
    /// # Panics
    /// This method panics if the usize `to_f64()`conversion fails. This is not expected.
    pub fn from_rays(
        rays: &Rays,
        center_wavelength_flag: bool,
        average_flag: bool,
        monitor_isometry: &Isometry,
        remove_tilt: bool,
    ) -> OpmResult<Self> {
        if center_wavelength_flag {
            let center_wavelength = rays.get_center_wavelength().ok_or_else(|| {
                OpossumError::Other("Cannot determine center wavelength of empty ray bundle".into())
            })?;
            let wvls = rays.get_unique_wavelengths(true)?;

            if average_flag {
                warn!(
                    "Averaging wavefronts over the spectrum is not yet implemented. Using the center wavelength only is an approximation that assumes all wavefronts are similar in shape. This may not be accurate for broad spectra or systems with significant chromatic aberrations."
                );
                Err(OpossumError::Other(
                    "Averaging wavefronts over the spectrum is not yet implemented".into(),
                ))
            } else {
                // Find the closest available wavelength to the center wavelength
                let closest_wvl = wvls.iter().copied().fold(wvls[0], |a, b| {
                    if (b - center_wavelength).abs() < (a - center_wavelength).abs() {
                        b
                    } else {
                        a
                    }
                });

                let mut rays_at_closest_wvl = Rays::default();
                for ray in rays {
                    if relative_eq!(
                        ray.wavelength().value,
                        closest_wvl.value,
                        epsilon = 10. * f64::EPSILON
                    ) {
                        rays_at_closest_wvl.add_ray(ray.clone());
                    }
                }

                let mut map =
                    WaveFrontMap::from_rays(&rays_at_closest_wvl, closest_wvl, monitor_isometry)?;
                if remove_tilt {
                    map.remove_tilt()?;
                }
                Ok(Self {
                    wavefront_error_maps: vec![map],
                })
            }
        } else {
            let (rays_sorted_by_spectrum, wvls) = rays.split_ray_bundle_by_wavelength(
                Length::new::<nanometer>(10. * f64::EPSILON),
                true,
            )?;

            let mut wf_error_maps = Vec::with_capacity(rays_sorted_by_spectrum.len());
            for (bundle, &wvl) in rays_sorted_by_spectrum.iter().zip(wvls.iter()) {
                if !bundle.is_empty() {
                    let mut map = WaveFrontMap::from_rays(bundle, wvl, monitor_isometry)?;
                    if remove_tilt {
                        map.remove_tilt()?;
                    }
                    wf_error_maps.push(map);
                }
            }

            Ok(Self {
                wavefront_error_maps: wf_error_maps,
            })
        }
    }
}
/// A struct which holds the necessary data to describe the wavefront as well as some statistical values:
/// - `wavelength`: the wavelength that was used to calculate this wavefront map in units of a specific wavelength
/// - `ptv`: the peak-to-valley value of the wavefront map in units of milli-lambda
/// - `rms`: the root-mean-square value of the wavefront map in units of milli-lambda
/// - `x`: the x axis of the wavefront map
/// - `y`: the y axis of the wavefront map
/// - `wf_map`: the wavefront map
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct WaveFrontMap {
    #[schemars(with = "SiScalarSchema")]
    wavelength: Length,
    ptv: f64,
    rms: f64,
    x: Vec<f64>,
    y: Vec<f64>,
    opd: Vec<f64>,
}

impl Default for WaveFrontMap {
    fn default() -> Self {
        Self {
            wavelength: nanometer!(1054.),
            ptv: 0.0,
            rms: 0.0,
            x: vec![0.0],
            y: vec![0.],
            opd: vec![0.0],
        }
    }
}

impl WaveFrontMap {
    /// Creates a new [`WaveFrontMap`]
    /// # Attributes
    /// - `wf_dat`: wavefront data as Matrix with 3 columns and dynamix number of rows. Columns are used as 1:x, 2:y, 3:z
    /// - `wavelength`: wavelength that is used for this `WavefrontErrorMap`
    ///
    /// # Returns
    /// This method returns a [`WaveFrontMap`] struct
    ///
    /// # Errors
    /// This method will return an error if the wavefront data is empty or if `calc_wavefront_statistics()` fails.
    pub fn new(wf_dat: &MatrixXx3<f64>, wavelength: Length) -> OpmResult<Self> {
        if wf_dat.is_empty() {
            Err(OpossumError::Other("Empty wavefront-data vector!".into()))
        } else {
            let len_wf_dat = wf_dat.len();
            let mut x = Vec::<f64>::with_capacity(len_wf_dat);
            let mut y = Vec::<f64>::with_capacity(len_wf_dat);
            let mut wf_map = Vec::<f64>::with_capacity(len_wf_dat);
            for row in wf_dat.row_iter() {
                x.push(row[0]);
                y.push(row[1]);
                wf_map.push(row[2]);
            }
            let mut wf_map = Self {
                wavelength,
                ptv: f64::NAN,
                rms: f64::NAN,
                x,
                y,
                opd: wf_map,
            };
            wf_map.calc_wavefront_statistics()?;
            Ok(wf_map)
        }
    }
    /// Generates a [`WaveFrontMap`] directly from a ray bundle for a specific wavelength.
    ///
    /// This function projects the ray positions onto the monitor plane (X/Y) and calculates
    /// the optical path difference relative to the chief ray. Because rays have already
    /// intersected the detector surface, their `path_length` inherently accounts for
    /// the surface geometry (e.g., flat or spherical).
    ///     
    /// # Attributes
    /// - `wavelength`: wave length that is used for this wavefront calculation
    ///
    /// # Errors
    /// This function returns an error if the given ray bundle is empty.
    pub fn from_rays(
        rays: &Rays,
        wavelength: Length,
        monitor_isometry: &Isometry,
    ) -> OpmResult<Self> {
        let wvl_nm = wavelength.get::<nanometer>();
        let nr_of_valid_rays = rays.nr_of_rays(true);

        if nr_of_valid_rays == 0 {
            return Err(OpossumError::Other("Empty ray bundle!".into()));
        }

        let mut wf_dat = MatrixXx3::from_element(nr_of_valid_rays, 0.);
        let mut min_radius = f64::INFINITY;
        let mut path_length_at_center = 0.;

        for (i, ray) in rays.iter().filter(|r| r.valid()).enumerate() {
            // Transform position into the local monitor frame
            let pos_in_monitor_frame = monitor_isometry.inverse_transform_point(&ray.position());
            let position = Vector2::new(
                pos_in_monitor_frame.x.get::<millimeter>(),
                pos_in_monitor_frame.y.get::<millimeter>(),
            );

            wf_dat[(i, 0)] = position.x;
            wf_dat[(i, 1)] = position.y;
            // The wavefront error has the negative sign of the optical path difference
            wf_dat[(i, 2)] = -ray.path_length().get::<nanometer>();

            // Find the chief ray (closest to the optical axis)
            let radius = position.y.mul_add(position.y, position.x * position.x);
            if radius < min_radius {
                min_radius = radius;
                path_length_at_center = wf_dat[(i, 2)];
            }
        }

        // Subtract the chief ray's path length to get relative OPD, then convert to fractions of wavelength
        for mut row in wf_dat.row_iter_mut() {
            row[2] -= path_length_at_center;
            row[2] /= wvl_nm;
        }
        Self::new(&wf_dat, wavelength)
    }

    /// Calculate the `PtV` and `RMS` values of this [`WaveFrontMap`].
    ///
    /// Note: RMS calculation is performed from wavefront data - avg. OPD !!! (compatible with ZEMAX)
    ///
    /// # Errors
    ///
    /// This function returns an error if the wavefront map is empty or contains non-finite values.
    pub fn calc_wavefront_statistics(&mut self) -> OpmResult<()> {
        let wf_map = &self.opd;
        if wf_map.is_empty() {
            return Err(OpossumError::Other("Empty wavefront-data vector!".into()));
        }
        let min_val = wf_map.iter().copied().reduce(f64::min);
        let max_val = wf_map.iter().copied().reduce(f64::max);

        let (Some(min), Some(max)) = (min_val, max_val) else {
            return Err(OpossumError::Other(
                "undefined wavefront data. cannot calculate PtV & RMS".into(),
            ));
        };
        let ptv = max - min;
        let Some(avg) = Some(wf_map.iter().sum::<f64>() / to_f64(wf_map.len())) else {
            return Err(OpossumError::Other(
                "undefined wavefront data. cannot calculate mean values".into(),
            ));
        };
        let rms = f64::sqrt(
            self.opd.iter().map(|l| (l - avg) * (l - avg)).sum::<f64>() / to_f64(wf_map.len()),
        );
        self.ptv = ptv;
        self.rms = rms;
        Ok(())
    }

    /// Removes the tilt from the wavefront map by fitting a 2D plane using a least-squares
    /// approach and subtracting it from the optical path differences.
    ///
    /// At least 3 valid wavefront points are needed to calculate the tilt. Otherwise the wavefront is unmodified.
    ///
    /// # Errors
    ///
    /// This function returns an error if the internal SVD (single value decomposition) calculation fails.
    pub fn remove_tilt(&mut self) -> OpmResult<()> {
        let n = self.x.len();

        // We need at least 3 points to define a plane
        if n < 3 {
            return Ok(());
        }

        // Build the design matrix M and the observation vector Z
        let mut m = MatrixXx3::zeros(n);
        let mut z = DVector::zeros(n);

        for i in 0..n {
            m[(i, 0)] = self.x[i];
            m[(i, 1)] = self.y[i];
            m[(i, 2)] = 1.0;
            z[i] = self.opd[i];
        }

        // Solve the least-squares problem using Singular Value Decomposition (SVD)
        let svd = m.svd(true, true);
        let params = svd
            .solve(&z, 1e-7)
            .map_err(|e| OpossumError::Other(format!("SVD failed to calculate tilt plane: {e}")))?;

        let tilt_x = params[0];
        let tilt_y = params[1];

        // Subtract the pure tilt from the data
        for i in 0..n {
            self.opd[i] -= f64::mul_add(tilt_y, self.y[i], tilt_x * self.x[i]);
        }

        // Recalculate PtV and RMS since the data has changed
        self.calc_wavefront_statistics()?;

        Ok(())
    }

    /// Returns the wavelength of this [`WaveFrontMap`].
    #[must_use]
    pub const fn wavelength(&self) -> Length {
        self.wavelength
    }

    /// Returns the rms of this [`WaveFrontMap`].
    #[must_use]
    pub const fn rms(&self) -> f64 {
        self.rms
    }

    /// Returns the ptv of this [`WaveFrontMap`].
    #[must_use]
    pub const fn ptv(&self) -> f64 {
        self.ptv
    }

    /// Returns the estimated Strehl ratio calculated from the wavefront RMS using the
    /// Mahajan (exponential Maréchal) approximation:
    ///
    /// $S \approx \exp\!\left(-(2\pi \cdot \sigma_{\text{RMS}})^2\right)$
    ///
    /// where $\sigma_{\text{RMS}}$ is the wavefront RMS error in waves ($\lambda$).
    /// This estimate is only reliable for values above [`STREHL_VALIDITY_THRESHOLD`].
    #[must_use]
    pub fn strehl_ratio(&self) -> f64 {
        let phase_rms = TAU * self.rms;
        (-(phase_rms * phase_rms)).exp()
    }
    /// Calculates the maximum radial distance of all points from the origin in millimeters.
    #[must_use]
    pub fn max_radius(&self) -> Length {
        let mut max_radius_sq = 0.0f64;
        for (&x, &y) in self.x.iter().zip(self.y.iter()) {
            let r_sq = x.mul_add(x, y * y);
            if r_sq > max_radius_sq {
                max_radius_sq = r_sq;
            }
        }
        millimeter!(max_radius_sq.sqrt())
    }
    /// Decomposes the discrete wavefront points into an arbitrary 2D basis system.
    ///
    /// # Errors
    /// Returns an error if the map is empty, has fewer points than basis modes, or SVD fails.
    pub fn decompose<B: Basis2D>(&self, basis: &B) -> OpmResult<DecompositionResult> {
        let n = self.x.len();
        if n == 0 {
            return Err(OpossumError::Other("Empty wavefront map.".into()));
        }

        let mut points = Vec::with_capacity(n);
        for (&x, &y) in self.x.iter().zip(self.y.iter()) {
            points.push(Point2::new(x, y));
        }

        fit_wavefront_points(&points, &self.opd, basis)
    }

    /// Returns the x coordinates of the wavefront error data in mm.
    #[must_use]
    pub fn x(&self) -> &[f64] {
        &self.x
    }

    /// Returns the y coordinates of the wavefront error data in mm.
    #[must_use]
    pub fn y(&self) -> &[f64] {
        &self.y
    }

    /// Returns the optical path difference (OPD) error data in waves.
    #[must_use]
    pub fn opd(&self) -> &[f64] {
        &self.opd
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::propagation_strategy::MissedSurfaceStrategy,
        core_optics::surface_effect::Refraction,
        degree,
        error::OpmResult,
        geometry::{Face, Geometry, SurfaceGeometry, SurfaceShape},
        joule,
        light::{Ray, Rays, rays::ReflectedPart},
        millimeter, nanometer,
        nodes::{WaveFrontData, WaveFrontMap, wavefront::zernike::ZernikeNoll},
        refractive_index::refr_index_vaccuum,
        utils::geom_transformation::Isometry,
    };
    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use nalgebra::{MatrixXx3, Point3, Vector3};
    use uom::si::f64::Length;

    #[test]
    fn wavefront_map_from_rays() -> OpmResult<()> {
        assert!(
            WaveFrontMap::from_rays(&Rays::default(), nanometer!(1000.), &Isometry::identity())
                .is_err()
        );

        let mut rays = Rays::new_hexapolar_point_source(
            Point3::origin(),
            degree!(90.),
            1,
            nanometer!(1000.),
            joule!(1.),
        )?;

        let mut plane = Geometry::from(Face::new(
            SurfaceShape::Plane,
            Isometry::new_along_z(millimeter!(10.0))?,
        ));
        let vacuum = refr_index_vaccuum();
        let mut refract = |rays: &mut Rays| {
            plane.interact_with_rays(
                SurfaceGeometry::FACE,
                rays,
                &Refraction(Some(&vacuum)),
                ReflectedPart::Ghost,
                MissedSurfaceStrategy::Stop,
            )
        };
        refract(&mut rays)?;
        let wf_map = WaveFrontMap::from_rays(&rays, nanometer!(1000.), &Isometry::identity())?;

        for (i, val) in wf_map.opd.into_iter().enumerate() {
            if i != 0 {
                assert_relative_eq!(
                    val,
                    &(10000. * (1. - f64::sqrt(2.))),
                    epsilon = 100000. * f64::EPSILON
                );
            } else {
                assert_abs_diff_eq!(val, &0.0)
            }
        }
        let mut rays = Rays::new_hexapolar_point_source(
            Point3::origin(),
            degree!(90.),
            1,
            nanometer!(500.),
            joule!(1.),
        )?;
        refract(&mut rays)?;
        let wf_map = WaveFrontMap::from_rays(&rays, nanometer!(500.), &Isometry::identity())?;
        for (i, val) in wf_map.opd.into_iter().enumerate() {
            if i != 0 {
                assert_relative_eq!(
                    val,
                    &(20000. * (1. - f64::sqrt(2.))),
                    epsilon = 100000. * f64::EPSILON
                );
            } else {
                assert_abs_diff_eq!(val, &0.0)
            }
        }
        Ok(())
    }
    fn propagate(rays: &mut Rays, distance: Length) -> OpmResult<()> {
        for ray in rays {
            if ray.valid() {
                ray.propagate(distance)?;
            }
        }
        Ok(())
    }
    #[test]
    fn wavefront_data_from_rays() -> OpmResult<()> {
        //empty rays vector
        assert!(
            WaveFrontData::from_rays(&Rays::default(), true, false, &Isometry::identity(), false)
                .is_err()
        );

        let mut rays = Rays::new_hexapolar_point_source(
            Point3::origin(),
            degree!(90.),
            5,
            nanometer!(1000.),
            joule!(1.),
        )?;
        propagate(&mut rays, millimeter!(1.0))?;
        let wf_data = WaveFrontData::from_rays(&rays, true, false, &Isometry::identity(), false)?;
        assert!(wf_data.wavefront_error_maps.len() == 1);
        rays.add_ray(Ray::new(
            Point3::origin(),
            Vector3::y(),
            nanometer!(1005.),
            joule!(1.),
        )?);
        let wf_data = WaveFrontData::from_rays(&rays, false, false, &Isometry::identity(), false)?;

        assert!(wf_data.wavefront_error_maps.len() == 2);
        rays.add_ray(Ray::new(
            Point3::origin(),
            Vector3::y(),
            nanometer!(1007.),
            joule!(1.),
        )?);
        let wf_data = WaveFrontData::from_rays(&rays, false, false, &Isometry::identity(), false)?;

        assert!(wf_data.wavefront_error_maps.len() == 3);
        Ok(())
    }
    #[test]
    fn test_wavefront_statistics_math() -> OpmResult<()> {
        // Create a matrix with fixed values: X, Y, Z (OPD)
        // Z values: -1.0, 0.0, 1.0 -> PtV should be 2.0.
        // Mean is 0.0. Variance = ((-1-0)^2 + (0-0)^2 + (1-0)^2) / 3 = 2/3.
        // RMS = sqrt(2/3) ≈ 0.81649658

        let mut wf_dat = MatrixXx3::zeros(3);
        wf_dat[(0, 2)] = -1.0;
        wf_dat[(1, 2)] = 0.0;
        wf_dat[(2, 2)] = 1.0;

        let wvl = nanometer!(1000.0);
        let wf_map = WaveFrontMap::new(&wf_dat, wvl)?;

        assert_eq!(wf_map.ptv(), 2.0);
        assert_relative_eq!(wf_map.rms(), f64::sqrt(2.0 / 3.0), epsilon = 1e-8);
        Ok(())
    }
    #[test]
    fn calc_wavefront_statistics() -> OpmResult<()> {
        let wvl = nanometer!(1000.);
        let en = joule!(1.);

        let mut rays = Rays::from(Ray::new_collimated(Point3::origin(), wvl, en)?);
        let mut ray = Ray::new_collimated(Point3::origin(), wvl, en)?;
        ray.propagate(wvl)?;
        rays.add_ray(ray);
        let wvf_map = WaveFrontMap::from_rays(&rays, wvl, &Isometry::identity())?;
        assert_eq!(wvf_map.ptv, 1.0);
        assert_abs_diff_eq!(wvf_map.rms, 0.5);
        Ok(())
    }
    #[test]
    fn remove_tilt_pure_tilt() -> OpmResult<()> {
        // Test a wave front only consisting of a pure tilt and an offset (piston).
        // Z = 2.0*X - 3.0*Y + 0.5
        let n = 9;
        let mut wf_dat = MatrixXx3::zeros(n);
        let mut idx = 0;
        for x in -1..=1 {
            for y in -1..=1 {
                wf_dat[(idx, 0)] = x as f64;
                wf_dat[(idx, 1)] = y as f64;
                wf_dat[(idx, 2)] = 2.0 * (x as f64) - 3.0 * (y as f64) + 0.5;
                idx += 1;
            }
        }

        let mut wf_map = WaveFrontMap::new(&wf_dat, nanometer!(1000.0))?;

        // Check befote
        // Max @ (1, -1) = 2 - (-3) + 0.5 = 5.5
        // Min @ (-1, 1) = -2 - 3 + 0.5 = -4.5
        // PtV = 5.5 - (-4.5) = 10.0
        assert_relative_eq!(wf_map.ptv(), 10.0, epsilon = 1e-12);

        wf_map.remove_tilt()?;

        // After removal -> PtV should be zero
        assert_relative_eq!(wf_map.ptv(), 0.0, epsilon = 1e-12);
        assert_relative_eq!(wf_map.rms(), 0.0, epsilon = 1e-12);

        Ok(())
    }
    #[test]
    fn remove_tilt_with_aberration() -> OpmResult<()> {
        // Test wavefront with defocus and strong tilt.
        // Z = (X^2 + Y^2) + 5.0*X
        let n = 5;
        let mut wf_dat = MatrixXx3::zeros(n);
        let coords = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 0.0)];

        for (i, &(x, y)) in coords.iter().enumerate() {
            wf_dat[(i, 0)] = x;
            wf_dat[(i, 1)] = y;
            wf_dat[(i, 2)] = (x * x + y * y) + 5.0 * x;
        }

        let mut wf_map = WaveFrontMap::new(&wf_dat, nanometer!(1000.0))?;

        // Before: Values are 1.0, 6.0, 1.0, -4.0, 0.0 -> PtV = 10.0
        assert_relative_eq!(wf_map.ptv(), 10.0, epsilon = 1e-12);

        wf_map.remove_tilt()?;

        // After: only defocus should remain (X^2 + Y^2).
        // Expected values 1.0, 1.0, 1.0, 1.0, 0.0 -> PtV = 1.0
        assert_relative_eq!(wf_map.ptv(), 1.0, epsilon = 1e-12);

        Ok(())
    }
    #[test]
    fn remove_tilt_too_few_points() -> OpmResult<()> {
        // Need at least 3 points
        let mut wf_dat = MatrixXx3::zeros(2);
        wf_dat[(0, 2)] = 1.0;
        wf_dat[(1, 2)] = 5.0;

        let mut wf_map = WaveFrontMap::new(&wf_dat, nanometer!(1000.0))?;
        assert_relative_eq!(wf_map.ptv(), 4.0, epsilon = 1e-8);

        // Should not return an error but simply not modify wave front
        wf_map.remove_tilt()?;

        // PtV still 4.0
        assert_relative_eq!(wf_map.ptv(), 4.0, epsilon = 1e-8);

        Ok(())
    }
    #[test]
    fn test_fit_pure_defocus() -> OpmResult<()> {
        let norm_r = millimeter!(10.0);
        let basis = ZernikeNoll::new(2, norm_r);

        let mut points = Vec::new();
        let mut opd = Vec::new();

        for ix in -5..=5 {
            for iy in -5..=5 {
                let x = ix as f64 * 1.5;
                let y = iy as f64 * 1.5;
                let pt = Point2::new(x, y);
                if pt.coords.norm() <= norm_r.get::<millimeter>() {
                    let val = 2.5 * basis.evaluate(3, &pt); // mode 3 is j=4 (Defocus)
                    points.push(pt);
                    opd.push(val);
                }
            }
        }

        let decomp = fit_wavefront_points(&points, &opd, &basis)?;

        assert_relative_eq!(decomp.residual_rms, 0.0, epsilon = 1e-10);
        assert_relative_eq!(decomp.modes[3].coefficient, 2.5, epsilon = 1e-10);
        for (i, mode) in decomp.modes.iter().enumerate() {
            if i != 3 {
                assert_relative_eq!(mode.coefficient, 0.0, epsilon = 1e-10);
            }
        }
        Ok(())
    }

    #[test]
    fn strehl_ratio_values() -> OpmResult<()> {
        let wvl = nanometer!(1000.0);

        // Flat wavefront (RMS = 0) -> Strehl = 1.0
        let wf_flat = WaveFrontMap::new(&MatrixXx3::zeros(4), wvl)?;
        assert_relative_eq!(wf_flat.strehl_ratio(), 1.0, epsilon = 1e-12);

        // Two-point symmetric wavefront with OPD = ±sigma has RMS = sigma.
        // At lambda/14 (diffraction-limited criterion), S = exp(-(2*pi/14)^2) ≈ 0.8176
        let mut wf_dat = MatrixXx3::zeros(2);
        let sigma_diff_limit = 1.0 / 14.0;
        wf_dat[(0, 2)] = -sigma_diff_limit;
        wf_dat[(1, 2)] = sigma_diff_limit;
        let wf_diff_limit = WaveFrontMap::new(&wf_dat, wvl)?;
        let expected_diff_limit = (-(TAU * sigma_diff_limit).powi(2)).exp();
        assert_relative_eq!(
            wf_diff_limit.strehl_ratio(),
            expected_diff_limit,
            epsilon = 1e-12
        );
        assert!(wf_diff_limit.strehl_ratio() > STREHL_VALIDITY_THRESHOLD);

        // Large aberration (RMS = 0.25 lambda) -> S < 0.6, strictly positive
        wf_dat[(0, 2)] = -0.25;
        wf_dat[(1, 2)] = 0.25;
        let wf_large = WaveFrontMap::new(&wf_dat, wvl)?;
        let expected_large = (-(TAU * 0.25).powi(2)).exp();
        assert_relative_eq!(wf_large.strehl_ratio(), expected_large, epsilon = 1e-12);
        assert!(wf_large.strehl_ratio() > 0.0);
        assert!(wf_large.strehl_ratio() < STREHL_VALIDITY_THRESHOLD);

        Ok(())
    }

    #[test]
    fn strehl_ratio_after_remove_tilt() -> OpmResult<()> {
        let mut wf_dat = MatrixXx3::zeros(3);
        for (idx, (x, opd)) in [(-1.0, -0.5), (0.0, 0.0), (1.0, 0.5)]
            .into_iter()
            .enumerate()
        {
            wf_dat[(idx, 0)] = x;
            wf_dat[(idx, 2)] = opd;
        }
        let mut wf_map = WaveFrontMap::new(&wf_dat, nanometer!(1000.0))?;
        assert!(wf_map.strehl_ratio() < STREHL_VALIDITY_THRESHOLD);

        wf_map.remove_tilt()?;
        assert_relative_eq!(wf_map.strehl_ratio(), 1.0, epsilon = 1e-12);
        Ok(())
    }
}
