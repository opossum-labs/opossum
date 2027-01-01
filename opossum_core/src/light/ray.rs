#![warn(missing_docs)]
//! Module for handling optical rays
use std::{
    f64::consts::{FRAC_PI_2, PI},
    fmt::Display,
};

use nalgebra::{MatrixXx3, Point3, Rotation3, Unit, Vector3, vector};
use num_traits::{One, ToPrimitive, Zero};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{
    energy::joule,
    f64::{Angle, Energy, Length, Time},
    length::{meter, nanometer},
};
use uuid::Uuid;

use crate::{
    coatings::{Coating, SplittingConfig},
    core_optics::hit_map::rays_hit_map::HitPoint,
    error::{OpmResult, OpossumError},
    geometry::SurfaceHit,
    joule,
    light::{LightPath, RaySource, SurfaceOutcome},
    meter,
    nodes::FilterType,
    percent, radian,
    refractive_index::RefractiveIndexType,
    types::{SiScalarSchema, Vector3Schema},
    utils::{
        geom_transformation::Isometry, math_utils::distance_3d_point,
        physical_constants::speed_of_light_in_vacuum,
    },
};
///Struct that contains all information about an optical ray
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, JsonSchema)]
pub struct Ray {
    /// Current position of the ray in 3D space.
    #[schemars(with = "Vector3Schema")]
    pos: Point3<Length>,
    /// History of positions traversed by the ray.
    #[schemars(with = "Vec<Vector3Schema>")]
    pos_hist: Vec<Point3<Length>>,
    /// Current propagation direction of the ray (as a normalized direction cosine vector).
    #[schemars(with = "Vector3Schema")]
    dir: Vector3<f64>,
    /// Up direction carried while placing nodes. It decides how a node is turned about the ray
    /// and turns with the ray at every surface. Only the optical axis of a positioning run has one.
    #[serde(skip)]
    up_direction: Option<Vector3<f64>>,
    /// Energy carried by the ray.
    #[schemars(with = "SiScalarSchema")]
    e: Energy,
    /// Wavelength of the ray
    #[schemars(with = "SiScalarSchema")]
    wvl: Length,
    /// Number of times the ray has bounced (reflected). Used as stop criterion.
    number_of_bounces: usize,
    /// Indicates whether the ray is allowed to propagate further.
    valid: bool,
    /// Total optical path length traversed by the ray.
    #[schemars(with = "SiScalarSchema")]
    path_length: Length,
    /// Group delay since the ray started: the time its share of a pulse arrives. Unlike the
    /// optical path length it grows with the group index of the medium, and it leaves out the phase
    /// a grating adds across its lines, which does not depend on the frequency at a fixed hit point.
    #[serde(default = "Time::zero")]
    #[schemars(with = "SiScalarSchema")]
    time: Time,
    /// Phase the surfaces added that no path length describes, the same at every wavelength (see
    /// [`refract_at`](Self::refract_at)). Not written to file: every ray starts without one.
    #[serde(skip)]
    surface_phase: Angle,
    /// Refractive index of the medium in which the ray is propagating.
    refractive_index: f64,
    /// Group index of the medium in which the ray is propagating, always set along with
    /// `refractive_index`. Not written to file: a source sets both when it sends out its rays.
    #[serde(skip, default = "f64::one")]
    group_index: f64,
    /// Where this ray stands in the ray tubes of its source, if a fluence map follows them (see
    /// [`RayMesh`](crate::light::RayMesh)). Not written to file.
    #[serde(skip)]
    source: Option<RaySource>,
    /// Where this ray stands among the samples of its source, if a source built it. Not written
    /// to file.
    #[serde(skip)]
    source_sample: Option<SourceSample>,
}

/// The share of their arrival time by which rays that arrive together may differ: each rounding errs
/// by up to 2^(−53) ≈ 1.1e-16 of the time, and some ten of them at each of a hundred surfaces add
/// up to 1e-13. After a path of 100 m this is 3e-20 s, the time light takes for 0.01 nm.
pub(crate) const TIME_ROUNDING: f64 = 1e-13;

/// Where a ray stands among the samples of its source.
///
/// It names the bundle the source sent out, the beamlet, the rays of that bundle that start at one
/// position, the sample in that beamlet, and the path the ray took since.
///
/// A sample is a wavelength of the spectrum or, for a narrowband pulse, a moment of its envelope.
/// Neighboring samples of a beamlet are neighbors in frequency or in time, so a pulse monitor
/// can rebuild the pulse of each beamlet from its rays. The bundle keeps apart the beamlets of
/// two sources whose light meets, the path the arms one beamlet arrives over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceSample {
    /// The bundle of rays the source built the ray in.
    pub bundle: Uuid,
    /// The index of the position the ray starts at.
    pub beamlet: u32,
    /// The index of the sample in its beamlet: of its wavelength, or of its moment in the
    /// envelope of a narrowband pulse.
    pub sample: u32,
    /// The path the ray took since its source.
    pub path: LightPath,
}
impl SourceSample {
    /// Creates a new [`SourceSample`] of a ray that has met no surface yet.
    ///
    /// # Errors
    ///
    /// This function returns an error if an index does not fit into 32 bits.
    pub fn new(bundle: Uuid, beamlet: usize, sample: usize) -> OpmResult<Self> {
        let index = |i: usize| {
            u32::try_from(i).map_err(|_| OpossumError::Other("too many source samples".into()))
        };
        Ok(Self {
            bundle,
            beamlet: index(beamlet)?,
            sample: index(sample)?,
            path: LightPath::default(),
        })
    }
}
impl Ray {
    /// Creates a new [`Ray`] with the specified position, direction, wavelength, and energy.
    ///
    /// The direction vector is normalized and thus stored as [`direction cosine`](`https://en.wikipedia.org/wiki/Direction_cosine`)
    ///
    /// # Errors
    ///
    /// This function returns an error if:
    /// - The given wavelength is <= 0.0, `NaN`, or infinite.
    /// - The given energy is < 0.0, `NaN`, or infinite.
    /// - The direction vector has zero length.
    pub fn new(
        position: Point3<Length>,
        direction: Vector3<f64>,
        wave_length: Length,
        energy: Energy,
    ) -> OpmResult<Self> {
        if wave_length.is_zero() || wave_length.is_sign_negative() || !wave_length.is_finite() {
            return Err(OpossumError::Other("wavelength must be >0".into()));
        }
        if energy.is_sign_negative() || !energy.is_finite() {
            return Err(OpossumError::Other("energy must be >0".into()));
        }
        if direction.norm().is_zero() {
            return Err(OpossumError::Other("length of direction must be >0".into()));
        }
        Ok(Self {
            pos: position,
            pos_hist: Vec::<Point3<Length>>::new(),
            dir: direction.normalize(),
            up_direction: None,
            e: energy,
            wvl: wave_length,
            path_length: Length::zero(),
            time: Time::zero(),
            surface_phase: Angle::zero(),
            refractive_index: 1.0,
            group_index: 1.0,
            number_of_bounces: 0,
            valid: true,
            source: None,
            source_sample: None,
        })
    }

    /// Returns where this [`Ray`] stands among the samples of its source, if a source built it.
    #[must_use]
    pub const fn source_sample(&self) -> Option<SourceSample> {
        self.source_sample
    }
    /// Returns where this [`Ray`] stands in the ray tubes of its source, if its source spans them.
    #[must_use]
    pub const fn source(&self) -> Option<&RaySource> {
        self.source.as_ref()
    }
    /// Sets where this [`Ray`] stands in the ray tubes of its source.
    pub(crate) fn set_source(&mut self, source: RaySource) {
        self.source = Some(source);
    }
    /// Adds a surface this [`Ray`] met to the path it took since its source, if it knows its place
    /// there (see [`LightPath`]). A surface calls it for every ray it meets and every part it
    /// splits off.
    ///
    /// # Arguments
    ///
    /// * `outcome` - what became of the ray there.
    pub(crate) const fn record_surface_outcome(&mut self, outcome: SurfaceOutcome) {
        if let Some(source) = &mut self.source {
            source.record_surface_outcome(outcome);
        }
        if let Some(sample) = &mut self.source_sample {
            sample.path.record_surface_outcome(outcome);
        }
    }

    /// Create a new collimated ray.
    ///
    /// Generate a ray a horizontally polarized ray collinear with the z axis (optical axis).
    ///
    /// # Errors
    /// This function returns an error if
    ///  - the given wavelength is <= 0.0, `NaN` or +inf
    ///  - the given energy is < 0.0, `NaN` or +inf
    pub fn new_collimated(
        position: Point3<Length>,
        wave_length: Length,
        energy: Energy,
    ) -> OpmResult<Self> {
        Self::new(position, Vector3::z(), wave_length, energy)
    }

    /// Clears the position history of this [`Ray`]
    pub fn clear_pos_hist(&mut self) {
        self.pos_hist.clear();
    }

    /// Reduces the number of bounces of this [`Ray`] by 1
    ///
    /// Necessary for ghost focus analysis of reflective optics
    //todo: nicer way around this "hack" would be cool
    pub const fn reduce_bounce_counter(&mut self) {
        self.number_of_bounces -= 1;
    }

    ///Returns the number of positions in the position history, ergo the length of the history vector
    #[must_use]
    pub fn ray_history_len(&self) -> usize {
        self.pos_hist.len()
    }
    /// Create a ray with a position at the global coordinate origin pointing along the positive z-axis.
    ///
    /// # Errors
    ///
    /// This function will return an error if
    ///  - the wavelength is <= 0.0 nm or not finite
    ///  - the energy is < 0.0 or not finite
    pub fn origin_along_z(wave_length: Length, energy: Energy) -> OpmResult<Self> {
        Self::new_collimated(Point3::origin(), wave_length, energy)
    }
    /// Returns the position of this [`Ray`].
    #[must_use]
    pub fn position(&self) -> Point3<Length> {
        self.pos
    }
    /// Returns the direction of this [`Ray`].
    ///
    /// Return the ray direction vector as directional cosine. **Note**: This vector is not necessarily normalized.
    #[must_use]
    pub const fn direction(&self) -> Vector3<f64> {
        self.dir
    }
    /// Sets the direction of this [`Ray`].
    ///
    /// # Errors
    ///
    /// This function will return an error if an invalid direction vector is provided.
    pub fn set_direction(&mut self, dir: Vector3<f64>) -> OpmResult<()> {
        if dir.norm().is_zero() {
            return Err(OpossumError::Other("length of direction must be >0".into()));
        }
        self.dir = dir;
        Ok(())
    }
    /// Turns this [`Ray`] into a new direction, turning the up direction it carries along.
    ///
    /// The up direction follows the smallest rotation that takes the old direction into the new
    /// one. Directions that differ by rounding alone count as the same or as opposite ones, and
    /// for those the up direction stays as it is: a ray sent straight back has no such rotation.
    ///
    /// # Arguments
    ///
    /// * `dir` - the new direction.
    fn turn_to(&mut self, dir: Vector3<f64>) {
        // The sine of the angle below which two directions count as collinear.
        const COLLINEAR: f64 = 1e-9;
        if let Some(up_direction) = self.up_direction.as_mut() {
            let (from, to) = (self.dir.normalize(), dir.normalize());
            let axis = from.cross(&to);
            // `atan2` stays finite where the `acos` of a dot product rounded past 1 does not.
            let angle = axis.norm().atan2(from.dot(&to));
            if let Some(axis) = Unit::try_new(axis, COLLINEAR) {
                *up_direction =
                    Rotation3::from_axis_angle(&axis, angle).transform_vector(up_direction);
            }
        }
        self.dir = dir;
    }
    /// Lets this [`Ray`] carry an up direction while it places nodes.
    ///
    /// # Arguments
    ///
    /// * `up_direction` - the up direction, turned along from now on.
    pub const fn set_up_direction(&mut self, up_direction: Vector3<f64>) {
        self.up_direction = Some(up_direction);
    }
    /// Returns the energy of this [`Ray`].
    #[must_use]
    pub fn energy(&self) -> Energy {
        self.e
    }
    /// Returns the wavelength of this [`Ray`].
    #[must_use]
    pub fn wavelength(&self) -> Length {
        self.wvl
    }
    /// Adds a position to the position history of the ray.
    ///
    /// This is, for example, necessary for adding the position when the ray may be set invalid at an aperture.
    pub fn add_to_pos_hist(&mut self, pos: Point3<Length>) {
        self.pos_hist.push(pos);
    }
    /// Returns the position history of this [`Ray`].
    ///
    /// This function returns a matrix with all positions (end of propagation and intersection points) of a ray path.
    /// **Note**: This function adds to current ray position to the list.
    #[must_use]
    pub fn position_history(&self) -> MatrixXx3<Length> {
        let nr_of_pos = self.pos_hist.len();
        let mut positions = MatrixXx3::<Length>::zeros(nr_of_pos);

        for (idx, pos) in self.pos_hist.iter().enumerate() {
            positions[(idx, 0)] = pos.x;
            positions[(idx, 1)] = pos.y;
            positions[(idx, 2)] = pos.z;
        }
        positions
    }

    /// Returns the position history of this [`Ray`] including its current position.
    ///
    /// This function returns a matrix with all positions (end of propagation and intersection points) of a ray path.
    #[must_use]
    pub fn position_history_with_current(&self) -> MatrixXx3<Length> {
        let nr_of_pos = self.pos_hist.len() + 1;
        let mut positions = MatrixXx3::<Length>::zeros(nr_of_pos);

        for (idx, pos) in self.pos_hist.iter().enumerate() {
            positions[(idx, 0)] = pos.x;
            positions[(idx, 1)] = pos.y;
            positions[(idx, 2)] = pos.z;
        }
        positions[(nr_of_pos - 1, 0)] = self.pos.x;
        positions[(nr_of_pos - 1, 1)] = self.pos.y;
        positions[(nr_of_pos - 1, 2)] = self.pos.z;
        positions
    }

    /// Returns the position history of this [`Ray`] starting from and ending at a specific index.
    ///
    /// This function returns a matrix with all positions (end of propagation and intersection points) of a ray path.
    /// **Note**: This function adds to current ray position to the list.
    #[must_use]
    pub fn position_history_from_to(
        &self,
        start_idx: usize,
        end_idx: usize,
    ) -> Option<MatrixXx3<Length>> {
        if start_idx > self.pos_hist.len() {
            return None;
        }

        if start_idx > end_idx {
            return None;
        }

        let end_idx = if end_idx > self.pos_hist.len() {
            self.pos_hist.len()
        } else {
            end_idx
        };

        let nr_of_pos = end_idx - start_idx + 1;
        let mut positions = MatrixXx3::<Length>::zeros(nr_of_pos);

        if end_idx == self.pos_hist.len() {
            for (idx, hist_idx) in (start_idx..self.pos_hist.len()).enumerate() {
                positions[(idx, 0)] = self.pos_hist[hist_idx].x;
                positions[(idx, 1)] = self.pos_hist[hist_idx].y;
                positions[(idx, 2)] = self.pos_hist[hist_idx].z;
            }
            positions[(nr_of_pos - 1, 0)] = self.pos.x;
            positions[(nr_of_pos - 1, 1)] = self.pos.y;
            positions[(nr_of_pos - 1, 2)] = self.pos.z;
        } else {
            for (idx, hist_idx) in (start_idx..=end_idx).enumerate() {
                positions[(idx, 0)] = self.pos_hist[hist_idx].x;
                positions[(idx, 1)] = self.pos_hist[hist_idx].y;
                positions[(idx, 2)] = self.pos_hist[hist_idx].z;
            }
        }
        Some(positions)
    }

    /// Returns the path length of this [`Ray`].
    ///
    /// Return the geometric path length of the ray.
    #[must_use]
    pub fn path_length(&self) -> Length {
        self.path_length
    }
    /// Returns the refractive index of this [`Ray`].
    #[must_use]
    pub const fn refractive_index(&self) -> f64 {
        self.refractive_index
    }
    /// Puts this [`Ray`] into a medium: it takes the refractive index and the group index the medium
    /// has at its wavelength.
    ///
    /// # Arguments
    ///
    /// * `medium` - the refractive index model of the medium.
    ///
    /// # Errors
    ///
    /// This function returns an error if the model gives no valid index at the wavelength of the ray
    /// (see [`RefractiveIndexType::get_group_index`]). The ray stays unchanged then.
    pub fn set_refractive_index(&mut self, medium: &RefractiveIndexType) -> OpmResult<()> {
        (self.refractive_index, self.group_index) = self.indices_in(medium)?;
        Ok(())
    }
    /// Returns the refractive index and the group index of a medium at the wavelength of this ray.
    ///
    /// # Arguments
    ///
    /// * `medium` - the refractive index model of the medium.
    ///
    /// # Errors
    ///
    /// This function returns an error if the model gives no valid index at this wavelength (see
    /// [`RefractiveIndexType::get_group_index`]).
    fn indices_in(&self, medium: &RefractiveIndexType) -> OpmResult<(f64, f64)> {
        Ok((
            medium.get_refractive_index(self.wvl)?,
            medium.get_group_index(self.wvl)?,
        ))
    }
    /// Propagate a ray freely along its direction by the given length.
    ///
    /// This function also respects the refractive index stored in the ray while calculating the optical path length.
    ///
    /// # Errors
    /// This functions returns an error if
    ///   - the initial ray direction vector is zero. (This should not happen at all.)
    ///   - the propagation length is not finite.
    pub fn propagate(&mut self, length: Length) -> OpmResult<()> {
        if self.dir.is_zero() {
            return Err(OpossumError::Other(
                "cannot propagate since length of direction vector must be >0".into(),
            ));
        }
        if !length.is_finite() {
            return Err(OpossumError::Other(
                "propagation length must be finite".into(),
            ));
        }
        self.pos_hist.push(self.pos);
        self.pos += vector![
            length * self.dir.x,
            length * self.dir.y,
            length * self.dir.z
        ];
        self.add_path(length * self.dir.norm());
        Ok(())
    }
    /// Adds a path through the medium of this ray: its optical path length grows with the
    /// refractive index, its time with the group index.
    ///
    /// # Arguments
    ///
    /// * `length` - the geometric length of the path.
    fn add_path(&mut self, length: Length) {
        self.path_length += self.refractive_index * length;
        self.time += self.group_index * length / speed_of_light_in_vacuum();
    }
    /// Let this ray start anew at a point, such as on a line parallel to its own: it forgets the
    /// positions it passed, so its drawn path begins there. Its direction, its up direction, its
    /// optical path length and its time stay.
    ///
    /// # Arguments
    ///
    /// * `point` - where the ray starts anew.
    pub(crate) fn restart_at(&mut self, point: Point3<Length>) {
        self.pos_hist.clear();
        self.pos = point;
    }
    /// Sets where in its pulse this ray starts, as its source gives it.
    ///
    /// # Arguments
    ///
    /// * `time` - the moment the ray starts at.
    /// * `optical_path` - the optical path that carries its phase at the source (see
    ///   [`SpectralPhase::optical_path`](crate::distributions::spectral::SpectralPhase::optical_path)).
    /// * `source_sample` - where the ray stands among the samples of its source.
    pub(crate) const fn set_start(
        &mut self,
        time: Time,
        optical_path: Length,
        source_sample: SourceSample,
    ) {
        self.time = time;
        self.path_length = optical_path;
        self.source_sample = Some(source_sample);
    }
    /// Returns the time of this ray: its start time at the source plus its group delay since.
    #[must_use]
    pub const fn time(&self) -> Time {
        self.time
    }
    /// Returns the group index of the medium in which the ray is propagating.
    #[must_use]
    pub(crate) const fn group_index(&self) -> f64 {
        self.group_index
    }
    /// Returns the phase the surfaces added to this ray, beside that of its optical path.
    #[must_use]
    pub const fn surface_phase(&self) -> Angle {
        self.surface_phase
    }
    /// Create an [`Isometry`] from this [`Ray`].
    ///
    /// This function creates an [`Isometry`] with its position based on the ray position and the
    /// orientation (rotation) based on the ray direction and the up direction the ray carries.
    ///
    /// # Errors
    ///
    /// This function returns an error if the ray carries no up direction.
    pub fn to_isometry(&self) -> OpmResult<Isometry> {
        let up_direction = self.up_direction.ok_or_else(|| {
            OpossumError::Analysis(
                "the optical axis carries no up direction to place a node by".into(),
            )
        })?;
        Ok(Isometry::new_from_view(
            self.position(),
            self.direction(),
            up_direction,
        ))
    }

    /// Refract a ray on a paraxial surface of a given focal length.
    ///
    /// Modify the ray direction in order to simulate a perfect lens. **Note**: This function also
    /// modifies the path length and the time of a ray in order to return correct values for the
    /// wavefront and the arrival of a pulse. At the distance r from the axis, a ray loses the path
    /// `√(r² + f²) − |f|` in a focusing lens, which is thinner there, and gains it in a defocusing one.
    ///
    /// # Arguments
    ///
    /// * `focal_length` - the focal length, negative for a defocusing lens.
    /// * `iso` - the frame of the lens, its axis along z.
    ///
    /// # Errors
    ///
    /// This function will return an error if the given focal length is zero or not finite
    pub fn refract_paraxial(&mut self, focal_length: Length, iso: &Isometry) -> OpmResult<()> {
        if focal_length.is_zero() || !focal_length.is_finite() {
            return Err(OpossumError::Other(
                "focal length must be != 0.0 & finite".into(),
            ));
        }
        //to origin of paraxial surface
        self.pos = iso.inverse_transform_point(&self.pos);
        let mut dir = iso.inverse_transform_vector_f64(&self.dir);
        let optical_power = 1.0 / focal_length;
        dir /= dir.z.abs();
        dir.x -= (optical_power * self.pos.x).value;
        dir.y -= (optical_power * self.pos.y).value;

        // correct path length and time alike: an ideal lens has no dispersion
        let r_square = self
            .pos
            .x
            .value
            .mul_add(self.pos.x.value, self.pos.y.value * self.pos.y.value);
        let f_square = (focal_length * focal_length).value;
        let detour = meter!((r_square + f_square).sqrt()) - focal_length.abs();
        let correction = if focal_length.is_sign_positive() {
            -detour
        } else {
            detour
        };
        self.path_length += correction;
        self.time += correction / speed_of_light_in_vacuum();
        //back to original position
        self.pos = iso.transform_point(&self.pos);
        self.turn_to(iso.transform_vector_f64(&dir).normalize());
        Ok(())
    }
    /// Diffract this [`Ray`] at a hit on a periodic surface, e.g., a grating.
    ///
    /// The ray is diffracted according to the periodic structure, the diffraction order, its
    /// wavelength and its incoming k-vector. The calculation follows the description of:
    /// <https://doc.comsol.com/5.5/doc/com.comsol.help.roptics/roptics_ug_optics.6.58.html>
    ///
    /// The diffracted ray carries the share of the energy the coating reflects; this ray keeps
    /// none.
    ///
    /// # Arguments
    ///
    /// * `hit` - where the ray meets the surface (see
    ///   [`Geometry::intersect`](crate::geometry::Geometry::intersect)). The phase of the
    ///   structure is measured along the x axis of the face, from its vertex.
    /// * `n2` - the refractive index behind the surface.
    /// * `coating` - the coating of the surface, whose reflectivity is the diffraction efficiency.
    /// * `grating_vector` - the grating vector, in the plane of the surface.
    /// * `diffraction_order` - the diffraction order.
    ///
    /// # Returns
    ///
    /// The diffracted ray, or `None` if the diffraction order is not supported; this ray is
    /// invalidated then. And the [`HitPoint`] the surface records for the arriving light, if any,
    /// whether the order is supported or not.
    ///
    /// # Errors
    ///
    /// This function returns an error if the refractive index is invalid or the coating states no
    /// reflectivity for the ray.
    ///
    /// # Panics
    ///
    /// This function panics if the diffraction order cannot be converted to f64.
    pub fn diffract_at(
        &mut self,
        hit: &SurfaceHit,
        n2: f64,
        coating: &dyn Coating,
        grating_vector: Vector3<f64>,
        diffraction_order: &i32,
    ) -> OpmResult<(Option<Self>, Option<HitPoint>)> {
        if n2 < 1.0 || !n2.is_finite() {
            return Err(OpossumError::Other(
                "the refractive index must be >=1.0 and finite".into(),
            ));
        }
        let hit_point = hit.recorded_hit_point(self.energy())?;
        let surface_normal = hit.normal();
        // get correctly normalized k vector of ray
        let ray_dir_norm = self.dir.norm();
        let k0_n = 2. * PI * self.refractive_index / self.wavelength().value;
        let k_vec = self.dir * k0_n / ray_dir_norm;

        //split k vetor into components parallel and perpendicular to the surface
        let k_para = surface_normal.cross(&(k_vec.cross(&surface_normal)));
        let k_perp = surface_normal * k_vec.dot(&surface_normal);

        //outgoing vector in-plane
        let k_para_out = k_para + diffraction_order.to_f64().unwrap() * grating_vector;

        //new ratio of the perpendicular part to the full k vector
        let k_perp_norm_out = k0_n.mul_add(k0_n, -k_para_out.norm().powi(2)).sqrt();

        //first add gemometrical path length
        self.add_path(distance_3d_point(&self.pos, &hit.point()));
        //then add additional phase shift due to lateral displacement from the grating origin; it
        //does not depend on the frequency at this hit, so it adds no group delay
        let dist_from_origin = hit.local_point().x.value;
        self.path_length += diffraction_order.to_f64().unwrap() * grating_vector.norm() / 2. / PI
            * dist_from_origin
            * self.wavelength();

        self.pos_hist.push(self.pos);
        self.pos = hit.point();
        if k_perp_norm_out.is_finite() {
            let reflectivity = coating.calc_reflectivity(self, surface_normal, n2)?;
            let k_perp_out = -k_perp.normalize() * k_perp_norm_out;
            self.turn_to((k_perp_out + k_para_out).normalize());
            self.scale_energy(reflectivity.value)?;
            //currently only reflection
            let mut reflected_ray = self.clone();
            reflected_ray.number_of_bounces += 1;
            self.e = joule!(0.);
            Ok((Some(reflected_ray), hit_point))
        } else {
            // diffraction order is not supported
            self.set_invalid();
            Ok((None, hit_point))
        }
    }
    /// Refract this [`Ray`] at a hit on a surface using Snellius' law.
    ///
    /// The ray moves to the hit and changes its direction. The coating splits off a reflected ray;
    /// if the ray is totally reflected instead, it is turned into the reflected direction and no
    /// further ray is split off.
    ///
    /// A reflected ray that is split off gains a surface phase of π/2, so an interferometer keeps
    /// the energy: at a lossless surface the reflections from both sides are together π ahead of
    /// the transmissions, whatever share is reflected. It is not the phase of a real coating. A
    /// totally reflected ray gains none: its phase depends on its polarization, which a ray does
    /// not know.
    ///
    /// # Arguments
    ///
    /// * `hit` - where the ray meets the surface (see
    ///   [`Geometry::intersect`](crate::geometry::Geometry::intersect)).
    /// * `coating` - the coating determining the energies of the refracted and the reflected ray.
    /// * `medium_behind` - the refractive index model of the medium behind the surface. `None` keeps
    ///   the refractive index of the ray.
    ///
    /// # Returns
    ///
    /// The reflected [`Ray`] (if any) and the [`HitPoint`] the surface records (if any), in the
    /// frame of the face.
    ///
    /// # Errors
    ///
    /// This function returns an error if the medium behind the surface has no valid index at the
    /// wavelength of the ray (see [`RefractiveIndexType::get_group_index`]), or if the coating
    /// states no reflectivity for the ray.
    pub fn refract_at(
        &mut self,
        hit: &SurfaceHit,
        coating: &dyn Coating,
        medium_behind: Option<&RefractiveIndexType>,
    ) -> OpmResult<(Option<Self>, Option<HitPoint>)> {
        let (n_refri_2, group_index_2) = medium_behind.map_or_else(
            || Ok((self.refractive_index, self.group_index)),
            |medium| self.indices_in(medium),
        )?;
        // Snell's law in vector form (src: https://www.starkeffects.com/snells-law-vector.shtml)
        // mu=n_1 / n_2
        // s1: incoming direction (normalized??)
        // n: surface normal (must be normalized)
        // s2: refracted dir
        //
        // s2 = mu * [ n x ( -n x s1) ] - n* sqrt(1 - mu^2 * (n x s1) dot (n x s1))
        let mu = self.refractive_index / n_refri_2;
        let s1 = self.dir.normalize();
        let n = hit.normal();
        let dis = (mu * mu).mul_add(-n.cross(&s1).dot(&n.cross(&s1)), 1.0);
        let reflected_dir = s1 - 2.0 * (s1.dot(&n)) * n;
        self.add_path(distance_3d_point(&self.pos, &hit.point()));
        self.pos_hist.push(self.pos);
        self.pos = hit.point();
        // check, if total reflection
        if !dis.is_sign_positive() {
            self.number_of_bounces += 1;
            self.turn_to(reflected_dir);
            return Ok((None, None));
        }
        let mut reflected_ray = self.clone();
        // handle energy (due to coating)
        let reflectivity = coating.calc_reflectivity(self, n, n_refri_2)?;
        let input_energy = self.energy();
        let refract_dir = mu * (n.cross(&(-1.0 * n.cross(&s1))))
            - n * f64::sqrt((mu * mu).mul_add(-n.cross(&s1).dot(&n.cross(&s1)), 1.0));
        self.turn_to(refract_dir);
        self.e = input_energy * (percent!(100.0) - reflectivity);
        reflected_ray.turn_to(reflected_dir);
        reflected_ray.e = input_energy * reflectivity;
        reflected_ray.surface_phase += radian!(FRAC_PI_2);
        reflected_ray.number_of_bounces += 1;
        self.refractive_index = n_refri_2;
        self.group_index = group_index_2;
        Ok((Some(reflected_ray), hit.recorded_hit_point(input_energy)?))
    }
    /// Attenuate a ray's energy by a given filter.
    ///
    /// This function attenuates the ray's energy by the given [`FilterType`]. For [`FilterType::Constant`] the energy is simply multiplied by the
    /// given transmission factor.
    /// # Errors
    ///
    /// This function will return an error if the transmission factor for the [`FilterType::Constant`] is not within the interval `(0.0..=1.0)`
    pub fn filter_energy(&mut self, filter: &FilterType) -> OpmResult<()> {
        let transmission = match filter {
            FilterType::Constant(t) => *t.transmission(),
            FilterType::Spectrum(s) => {
                let transmission = s.get_value(&self.wavelength());
                if let Some(t) = transmission {
                    t.into()
                } else {
                    return Err(OpossumError::Other(
                        "wavelength of ray outside filter spectrum".into(),
                    ));
                }
            }
        };
        self.scale_energy(transmission.value)
    }
    /// Scale the energy of this [`Ray`] by a given factor.
    ///
    /// Unlike [`filter_energy`](Ray::filter_energy), which attenuates by a transmission and can
    /// therefore only ever remove energy, this takes any non-negative factor: it is what an active
    /// medium needs, where a ray leaves with more energy than it entered with.
    ///
    /// # Arguments
    ///
    /// * `factor` - the factor the ray's energy is multiplied by. A factor of 1.0 leaves it
    ///   unchanged.
    ///
    /// # Errors
    ///
    /// This function returns an error if the given factor is not finite or negative. A negative
    /// factor has no physical meaning - there is no such thing as negative energy in a beam - and is
    /// rejected rather than silently producing one.
    pub fn scale_energy(&mut self, factor: f64) -> OpmResult<()> {
        if !factor.is_finite() || factor < 0.0 {
            return Err(OpossumError::Other(format!(
                "energy scaling factor must be finite and non-negative but is {factor}"
            )));
        }
        self.e *= factor;
        Ok(())
    }
    /// Multiply the energy of the ray by what a medium does to it along a path.
    ///
    /// # Arguments
    ///
    /// * `factor` - the net factor of the gain and the absorption, as for [`Ray::scale_energy`].
    /// * `path` - the length of the path through the medium, for the error message.
    ///
    /// # Errors
    ///
    /// This function returns an error if the factor is not finite or negative.
    pub(crate) fn scale_energy_along(&mut self, factor: f64, path: Length) -> OpmResult<()> {
        if !factor.is_finite() {
            return Err(OpossumError::Analysis(format!(
                "the net medium factor over a path of {} mm through the medium is {factor}, which \
                 is not finite",
                path.get::<uom::si::length::millimeter>()
            )));
        }
        self.scale_energy(factor)
    }
    /// Split a ray with the given energy splitting ratio.
    ///
    /// This function modifies the energy of the existing ray and generates a new split ray. The splitting strategy is determined by the
    /// given [`SplittingConfig`]:
    ///
    /// ## [`SplittingConfig::Ratio`]
    ///
    /// The splitting ratio must be within the range `(0.0..=1.0)`. A ratio of 1.0 means that all energy remains in the initial beam
    /// and the split beam has an energy of zero. A ratio of 0.0 corresponds to a fully reflected beam.
    ///
    /// ## [`SplittingConfig::Spectrum`]
    ///
    /// The splitting ratio is determined by the wavelength
    /// of the ray and the given transmission / reflection spectrum. This [`Spectrum`](crate::light::Spectrum) must contain values in the range (0.0..=1.0). A spectrum value
    /// of 1.0 means that all energy remains in the initial beam and the split beam has an energy of zero. A spectrum value of 0.0 corresponds to
    /// a fully reflected beam.
    ///
    /// **Note**: This function only copies the initial ray and modifies the energies. The split ray has the same position and direction as the
    /// original ray.
    ///
    /// # Errors
    ///
    /// This function will return an error if `splitting_ratio` is outside the interval [0.0..1.0] or the wavelength of the ray is outside the given
    /// spectrum.
    pub fn split(&mut self, config: &SplittingConfig) -> OpmResult<Self> {
        let splitting_ratio = config.transmission(self.wvl)?;
        let mut split_ray = self.clone();
        self.e *= splitting_ratio.value;
        split_ray.e *= 1.0 - splitting_ratio.value;
        Ok(split_ray)
    }
    /// Returns the validity of this [`Ray`].
    ///
    /// The `valid` status denotes, if a [`Ray`] should be further propagated thorugh a system. A [`Ray`] is set to invalid if e.g.
    /// its energy is below a given energy threshold or missed an optical surface.
    #[must_use]
    pub const fn valid(&self) -> bool {
        self.valid
    }
    /// Invalidates this [`Ray`].
    pub const fn set_invalid(&mut self) {
        self.valid = false;
    }
    /// Get [`Ray`] translated and rotated by given [`Isometry`]
    #[must_use]
    pub fn transformed_ray(&self, isometry: &Isometry) -> Self {
        let transformed_position = isometry.transform_point(&self.pos);
        let transformed_dir = isometry.transform_vector_f64(&self.dir);
        let mut new_ray = self.clone();
        new_ray.pos = transformed_position;
        new_ray.dir = transformed_dir;
        new_ray
    }
    /// Get [`Ray`] inverse translated and rotated by given [`Isometry`]
    #[must_use]
    pub fn inverse_transformed_ray(&self, isometry: &Isometry) -> Self {
        let transformed_position = isometry.inverse_transform_point(&self.pos);
        let transformed_dir = isometry.inverse_transform_vector_f64(&self.dir);
        let mut new_ray = self.clone();
        new_ray.pos = transformed_position;
        new_ray.dir = transformed_dir;
        new_ray
    }
    /// Returns the number of bounces of this [`Ray`].
    #[must_use]
    pub const fn number_of_bounces(&self) -> usize {
        self.number_of_bounces
    }
    /// define the up-direction of a ray which is needed to create an isometry from this ray.
    /// This function should only be used during the node positioning process, and only for source nodes
    #[must_use]
    pub fn define_up_direction(&self) -> Vector3<f64> {
        let dir = self.dir.normalize();
        if dir.cross(&Vector3::x()).norm() < f64::EPSILON
            || dir.cross(&Vector3::z()).norm() < f64::EPSILON
        {
            //ray is parallel to the x-axis or the z-axis
            //set up direction to y()
            Vector3::y()
        } else if dir.cross(&Vector3::y()).norm() < f64::EPSILON {
            //set up direction to x()
            Vector3::x()
        } else {
            //arbitrarily project y-axis onto the plane that is define by the propagation direction
            let y_vec = Vector3::y();
            let proj_y = y_vec - y_vec.dot(&dir) * dir;
            proj_y.normalize()
        }
    }
}
impl Display for Ray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let m = Length::format_args(meter, uom::fmt::DisplayStyle::Abbreviation);
        let nm = Length::format_args(nanometer, uom::fmt::DisplayStyle::Abbreviation);
        let e = Energy::format_args(joule, uom::fmt::DisplayStyle::Abbreviation);
        write!(
            f,
            "pos: ({}, {}, {}), dir: ({}, {}, {}), energy: {:.6}, wavelength: {:.4}, valid: {}",
            m.with(self.pos[0]),
            m.with(self.pos[1]),
            m.with(self.pos[2]),
            self.dir[0],
            self.dir[1],
            self.dir[2],
            e.with(self.e),
            nm.with(self.wavelength()),
            self.valid
        )
    }
}
#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        coatings::{CoatingConstantR, IdealAR},
        degree,
        geometry::{Face, Geometry, SurfaceGeometry, SurfaceShape},
        joule,
        light::Spectrum,
        millimeter, nanometer,
        nodes::ideal_filter::{EdgeFilter, EdgeFilterType, FilterConst},
        percent,
        refractive_index::{RefrIndexConst, RefrIndexSellmeier1},
    };
    use approx::{abs_diff_eq, assert_abs_diff_eq, assert_relative_eq, relative_eq};
    use itertools::izip;
    use std::path::PathBuf;
    use uom::si::{energy::joule, length::millimeter};
    #[test]
    fn new() -> OpmResult<()> {
        let pos = millimeter!(1.0, 2.0, 3.0);
        let dir = vector![0.0, 0.0, 2.0];
        let e = joule!(1.0);
        let wvl = nanometer!(1053.0);
        let ray = Ray::new(pos, dir, wvl, e)?;

        assert_eq!(ray.pos, pos);
        assert_eq!(ray.position(), pos);
        assert_eq!(ray.dir, Vector3::z());
        assert_eq!(ray.wvl, wvl);
        assert_eq!(ray.wavelength(), wvl);
        assert_eq!(ray.e, e);
        assert_eq!(ray.energy(), e);
        assert_eq!(ray.path_length, Length::zero());
        assert_eq!(ray.refractive_index, 1.0);
        assert_eq!(ray.pos_hist.len(), 0);
        assert!(ray.valid);
        assert_eq!(ray.number_of_bounces, 0);
        assert!(Ray::new(pos, dir, nanometer!(0.0), e).is_err());
        assert!(Ray::new(pos, dir, nanometer!(-10.0), e).is_err());
        assert!(Ray::new(pos, dir, nanometer!(f64::NAN), e).is_err());
        assert!(Ray::new(pos, dir, nanometer!(f64::INFINITY), e).is_err());
        assert!(Ray::new(pos, dir, nanometer!(f64::NEG_INFINITY), e).is_err());
        assert!(Ray::new(pos, dir, wvl, joule!(-0.1)).is_err());
        assert!(Ray::new(pos, dir, wvl, joule!(f64::NAN)).is_err());
        assert!(Ray::new(pos, dir, wvl, joule!(f64::INFINITY)).is_err());
        assert!(Ray::new(pos, Vector3::zero(), wvl, e).is_err());
        Ok(())
    }
    #[test]
    fn new_collimated() -> OpmResult<()> {
        let pos = millimeter!(1.0, 2.0, 0.0);
        let wvl = nanometer!(1053.0);
        let e = joule!(1.0);
        let ray = Ray::new_collimated(pos, wvl, e)?;
        assert_eq!(ray.pos, pos);
        assert_eq!(ray.dir, Vector3::z());
        assert_eq!(ray.wvl, wvl);
        assert_eq!(ray.e, e);
        assert_eq!(ray.path_length, Length::zero());
        assert_eq!(ray.pos_hist.len(), 0);
        assert!(ray.valid);
        assert!(Ray::new_collimated(pos, nanometer!(0.0), e).is_err());
        assert!(Ray::new_collimated(pos, nanometer!(-10.0), e).is_err());
        assert!(Ray::new_collimated(pos, nanometer!(f64::NAN), e).is_err());
        assert!(Ray::new_collimated(pos, nanometer!(f64::INFINITY), e).is_err());
        assert!(Ray::new_collimated(pos, nanometer!(f64::NEG_INFINITY), e).is_err());
        assert!(Ray::new_collimated(pos, wvl, joule!(0.0)).is_ok());
        assert!(Ray::new_collimated(pos, wvl, joule!(-0.1)).is_err());
        assert!(Ray::new_collimated(pos, wvl, joule!(f64::NAN)).is_err());
        assert!(Ray::new_collimated(pos, wvl, joule!(f64::INFINITY)).is_err());
        assert!(Ray::new_collimated(pos, wvl, joule!(f64::NEG_INFINITY)).is_err());
        Ok(())
    }
    #[test]
    fn valid() -> OpmResult<()> {
        let pos = millimeter!(1.0, 2.0, 0.0);
        let wvl = nanometer!(1053.0);
        let e = joule!(1.0);
        let mut ray = Ray::new_collimated(pos, wvl, e)?;
        assert!(ray.valid());
        ray.valid = false;
        assert!(!ray.valid());
        Ok(())
    }
    #[test]
    fn set_valid() -> OpmResult<()> {
        let pos = millimeter!(1.0, 2.0, 0.0);
        let wvl = nanometer!(1053.0);
        let e = joule!(1.0);
        let mut ray = Ray::new_collimated(pos, wvl, e)?;
        ray.set_invalid();
        assert!(!ray.valid());
        Ok(())
    }
    #[test]
    fn refractive_index() -> OpmResult<()> {
        let wvl = nanometer!(1053.0);
        let energy = joule!(1.0);
        let mut ray = Ray::origin_along_z(wvl, energy)?;
        ray.refractive_index = 2.0;
        assert_eq!(ray.refractive_index(), 2.0);
        Ok(())
    }
    /// A ray takes the index its medium has at its own wavelength: in N-BK7 (300 nm to 2500 nm),
    /// 1.51078 at 800 nm and 1.50663 at 1064 nm, both rounded to five digits.
    #[test]
    fn a_ray_takes_the_refractive_index_at_its_wavelength() -> OpmResult<()> {
        let glass = RefractiveIndexType::from(RefrIndexSellmeier1::default());
        for (wavelength, index) in [(800.0, 1.51078), (1064.0, 1.50663)] {
            let mut ray = Ray::origin_along_z(nanometer!(wavelength), joule!(1.0))?;
            ray.set_refractive_index(&glass)?;
            assert_abs_diff_eq!(ray.refractive_index(), index, epsilon = 5e-6);
        }
        Ok(())
    }
    /// A medium without an index at the wavelength of the ray is an error, and the ray stays as it
    /// was: N-BK7 is defined from 300 nm to 2500 nm, the ray has 3000 nm.
    #[test]
    fn a_medium_undefined_at_the_wavelength_leaves_the_ray_unchanged() -> OpmResult<()> {
        let glass = RefractiveIndexType::from(RefrIndexSellmeier1::default());
        let mut ray = Ray::origin_along_z(nanometer!(3000.0), joule!(1.0))?;
        ray.set_refractive_index(&RefrIndexConst::new(2.0)?.into())?;
        let before = ray.clone();
        assert!(ray.set_refractive_index(&glass).is_err());
        assert_eq!(ray, before);

        let hit = Geometry::from(Face::new(
            SurfaceShape::Plane,
            Isometry::new_along_z(millimeter!(10.0))?,
        ))
        .intersect(SurfaceGeometry::FACE, &ray)
        .ok_or_else(|| OpossumError::Other("the ray missed the plane".into()))?;
        assert!(ray.refract_at(&hit, &IdealAR, Some(&glass)).is_err());
        assert_eq!(ray, before);
        Ok(())
    }
    #[test]
    fn set_direction() -> OpmResult<()> {
        let mut ray = Ray::origin_along_z(nanometer!(1000.0), joule!(1.0))?;
        assert!(ray.set_direction(Vector3::zero()).is_err());
        let new_dir = vector![0.0, 1.0, 0.0];
        ray.set_direction(new_dir)?;
        assert_eq!(ray.direction(), new_dir);
        Ok(())
    }
    #[test]
    fn display() -> OpmResult<()> {
        let ray = Ray::origin_along_z(nanometer!(1001.0), joule!(1.0))?;
        assert_eq!(
            format!("{}", ray),
            "pos: (0 m, 0 m, 0 m), dir: (0, 0, 1), energy: 1.000000 J, wavelength: 1001.0000 nm, valid: true"
        );
        Ok(())
    }
    #[test]
    fn propagate() -> OpmResult<()> {
        let wvl = nanometer!(1053.0);
        let energy = joule!(1.0);
        let mut ray = Ray::origin_along_z(wvl, energy)?;
        assert!(ray.propagate(millimeter!(f64::INFINITY)).is_err());
        assert!(ray.propagate(millimeter!(f64::NEG_INFINITY)).is_err());
        assert!(ray.propagate(millimeter!(f64::NAN)).is_err());
        assert!(ray.propagate(millimeter!(1.0)).is_ok());
        assert_eq!(ray.pos_hist, vec![millimeter!(0., 0., 0.)]);
        ray.propagate(millimeter!(1.0))?;
        assert_eq!(
            ray.pos_hist,
            vec![millimeter!(0., 0., 0.), millimeter!(0., 0., 1.0)]
        );
        assert_eq!(ray.wavelength(), wvl);
        assert_eq!(ray.energy(), energy);
        assert_eq!(ray.number_of_bounces(), 0);
        assert_eq!(ray.dir, Vector3::z());
        assert_eq!(ray.position(), millimeter!(0., 0., 2.0));
        assert_eq!(ray.path_length(), millimeter!(2.0));
        ray.propagate(millimeter!(2.0))?;

        assert_eq!(ray.position(), millimeter!(0., 0., 4.0));
        assert_eq!(
            ray.pos_hist,
            vec![
                millimeter!(0., 0., 0.),
                millimeter!(0., 0., 1.0),
                millimeter!(0., 0., 2.0)
            ]
        );
        ray.propagate(millimeter!(-5.0))?;

        assert_eq!(ray.position(), millimeter!(0., 0., -1.0));
        assert_eq!(
            ray.pos_hist,
            vec![
                millimeter!(0., 0., 0.),
                millimeter!(0., 0., 1.0),
                millimeter!(0., 0., 2.0),
                millimeter!(0., 0., 4.0)
            ]
        );
        let mut ray = Ray::new(millimeter!(0., 0., 0.), vector![0.0, 1.0, 1.0], wvl, energy)?;
        ray.propagate(millimeter!(1.0))?;
        assert_eq!(
            ray.position(),
            millimeter!(0., 1. / f64::sqrt(2.0), 1. / f64::sqrt(2.0))
        );
        ray.propagate(millimeter!(2.0))?;

        assert_eq!(
            ray.position(),
            millimeter!(0., 3. / f64::sqrt(2.0), 3. / f64::sqrt(2.0))
        );
        Ok(())
    }
    #[test]
    fn propagate_with_refractive_index() -> OpmResult<()> {
        let wvl = nanometer!(1053.0);
        let energy = joule!(1.0);
        let mut ray = Ray::new(millimeter!(0., 0., 0.), Vector3::z(), wvl, energy)?;
        ray.set_refractive_index(&RefrIndexConst::new(2.0)?.into())?;
        ray.propagate(millimeter!(1.0))?;
        assert_eq!(ray.wavelength(), wvl);
        assert_eq!(ray.energy(), energy);
        assert_eq!(ray.dir, Vector3::z());
        assert_eq!(ray.number_of_bounces(), 0);
        assert_eq!(ray.position(), millimeter!(0., 0., 1.));
        assert_eq!(ray.path_length(), millimeter!(2.0));
        Ok(())
    }
    #[test]
    fn refract_paraxial_wrong_params() -> OpmResult<()> {
        let wvl = nanometer!(1053.0);
        let e = joule!(1.0);
        let mut ray = Ray::new_collimated(millimeter!(0., 0., 0.), wvl, e)?;
        assert!(
            ray.refract_paraxial(millimeter!(0.0), &Isometry::identity())
                .is_err()
        );
        assert!(
            ray.refract_paraxial(millimeter!(f64::NAN), &Isometry::identity())
                .is_err()
        );
        assert!(
            ray.refract_paraxial(millimeter!(f64::INFINITY), &Isometry::identity())
                .is_err()
        );
        assert!(
            ray.refract_paraxial(millimeter!(f64::NEG_INFINITY), &Isometry::identity())
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn refract_paraxial_on_axis() -> OpmResult<()> {
        let wvl = nanometer!(1053.0);
        let e = joule!(1.0);
        let pos: Point3<Length> = Point3::origin();
        let ray = Ray::new_collimated(pos, wvl, e)?;
        let ray_dir = ray.dir;
        let mut refracted_ray = ray.clone();
        refracted_ray.refract_paraxial(millimeter!(100.0), &Isometry::identity())?;
        assert_eq!(refracted_ray.pos, pos);
        assert_eq!(refracted_ray.dir, ray.dir);
        assert_eq!(refracted_ray.e, e);
        assert_eq!(refracted_ray.wvl, wvl);
        assert_eq!(refracted_ray.number_of_bounces(), ray.number_of_bounces());
        assert_eq!(refracted_ray.path_length, Length::zero());

        let mut refracted_ray = ray.clone();
        refracted_ray.refract_paraxial(millimeter!(-100.0), &Isometry::identity())?;
        assert_eq!(refracted_ray.pos, pos);
        assert_eq!(refracted_ray.dir, ray_dir);
        assert_eq!(refracted_ray.e, e);
        assert_eq!(refracted_ray.wvl, wvl);
        assert_eq!(refracted_ray.number_of_bounces(), ray.number_of_bounces());
        assert_eq!(refracted_ray.path_length, Length::zero());
        Ok(())
    }
    #[test]
    fn refract_paraxial_collimated() -> OpmResult<()> {
        let wvl = nanometer!(1053.0);
        let e = joule!(1.0);
        let pos = millimeter!(1., 2., 0.);

        let mut ray = Ray::new_collimated(pos, wvl, e)?;
        ray.refract_paraxial(millimeter!(100.0), &Isometry::identity())?;
        assert_eq!(ray.pos, pos);
        let test_ray_dir = vector![-1.0, -2.0, 100.0].normalize();
        assert_abs_diff_eq!(ray.dir.x, test_ray_dir.x);
        assert_abs_diff_eq!(ray.dir.y, test_ray_dir.y);
        assert_abs_diff_eq!(ray.dir.z, test_ray_dir.z);

        let mut ray = Ray::new_collimated(pos, wvl, e)?;
        ray.refract_paraxial(millimeter!(-100.0), &Isometry::identity())?;
        assert_eq!(ray.pos, pos);
        let test_ray_dir = vector![1.0, 2.0, 100.0].normalize();
        assert_abs_diff_eq!(ray.dir.x, test_ray_dir.x);
        assert_abs_diff_eq!(ray.dir.y, test_ray_dir.y);
        assert_abs_diff_eq!(ray.dir.z, test_ray_dir.z);

        let pos = millimeter!(0., 10., 0.);
        let mut ray = Ray::new_collimated(pos, wvl, e)?;
        ray.refract_paraxial(millimeter!(10.0), &Isometry::identity())?;
        assert_abs_diff_eq!(
            ray.path_length.get::<millimeter>(),
            -(f64::sqrt(200.0) - 10.0),
            epsilon = 10.0 * f64::EPSILON
        );
        let pos = millimeter!(0., 100., 0.);
        let mut ray = Ray::new_collimated(pos, wvl, e)?;
        ray.refract_paraxial(millimeter!(100.0), &Isometry::identity())?;
        assert_eq!(ray.pos, pos);
        let test_ray_dir = vector![0.0, -100.0, 100.0].normalize();
        assert_abs_diff_eq!(ray.dir, test_ray_dir);
        Ok(())
    }
    #[test]
    fn refract_paraxial_recollimate() -> OpmResult<()> {
        let wvl = nanometer!(1053.0);
        let e = joule!(1.0);
        let pos = millimeter!(0., 100., 100.);
        let dir = vector![0.0, 1.0, 1.0];
        let mut ray = Ray::new(pos, dir, wvl, e)?;

        ray.refract_paraxial(millimeter!(100.0), &Isometry::identity())?;
        assert_eq!(ray.pos, pos);
        assert_eq!(ray.dir, Vector3::z());

        let dir = vector![0.0, -1.0, 1.0];
        let mut ray = Ray::new(pos, dir, wvl, e)?;
        ray.refract_paraxial(millimeter!(-100.0), &Isometry::identity())?;
        assert_eq!(ray.pos, pos);
        assert_eq!(ray.dir, Vector3::z());
        Ok(())
    }
    /// Refract a ray where it hits an unbounded plane with its vertex at the given frame, into a
    /// medium with the constant index `n2` or, for `None`, into the one it comes from.
    fn refract_on_plane(
        ray: &mut Ray,
        frame: Isometry,
        coating: &dyn Coating,
        n2: Option<f64>,
    ) -> OpmResult<(Option<Ray>, Option<HitPoint>)> {
        let hit = Geometry::from(Face::new(SurfaceShape::Plane, frame))
            .intersect(SurfaceGeometry::FACE, ray)
            .ok_or_else(|| OpossumError::Other("the ray missed the plane".into()))?;
        let medium_behind = n2
            .map(|n2| RefrIndexConst::new(n2).map(RefractiveIndexType::from))
            .transpose()?;
        ray.refract_at(&hit, coating, medium_behind.as_ref())
    }
    #[test]
    fn refract_on_surface_collimated() -> OpmResult<()> {
        let position = Point3::origin();
        let wvl = nanometer!(1054.0);
        let e = joule!(1.0);
        let reflectivity = percent!(20.0);
        let mut ray = Ray::new_collimated(position, wvl, e)?;
        let plane_z_pos = millimeter!(10.0);
        let isometry = Isometry::new(
            Point3::new(Length::zero(), Length::zero(), plane_z_pos),
            degree!(0.0, 0.0, 0.0),
        )?;
        let coating = CoatingConstantR::new(reflectivity)?;
        let (reflected_ray, _hitpoint) = refract_on_plane(&mut ray, isometry, &coating, Some(1.5))?;

        let reflected_ray = reflected_ray.unwrap();
        // refracted ray
        assert_eq!(ray.pos, millimeter!(0., 0., 10.));
        assert_eq!(ray.refractive_index, 1.5);
        assert_eq!(ray.dir, Vector3::z());
        assert_eq!(ray.pos_hist, vec![millimeter!(0., 0., 0.)]);
        assert_eq!(ray.path_length(), plane_z_pos);
        assert_eq!(ray.number_of_bounces(), 0);
        assert_eq!(ray.energy(), (percent!(100.0) - reflectivity) * e);

        // reflected ray
        assert_eq!(reflected_ray.pos, millimeter!(0., 0., 10.));
        assert_eq!(reflected_ray.refractive_index, 1.0);
        assert_eq!(reflected_ray.dir, -1.0 * Vector3::z());
        assert_eq!(reflected_ray.pos_hist, vec![millimeter!(0., 0., 0.)]);
        assert_eq!(reflected_ray.path_length(), plane_z_pos);
        assert_eq!(reflected_ray.number_of_bounces(), 1);
        assert_eq!(reflected_ray.energy(), reflectivity * e);

        let position = millimeter!(0., 1., 0.);
        let mut ray = Ray::new_collimated(position, wvl, e)?;
        refract_on_plane(&mut ray, isometry, &coating, Some(1.5))?;
        assert_eq!(ray.pos, millimeter!(0., 1., 10.));
        assert_eq!(ray.dir, Vector3::z());
        assert_eq!(ray.path_length, plane_z_pos);
        assert_eq!(ray.number_of_bounces(), 0);
        Ok(())
    }
    /// A hit on a curved face is recorded at its position across the face's own axis: a ray along
    /// the axis of a turned lens, 3 mm and -4 mm off it, is recorded at (3, -4) mm.
    #[test]
    fn a_hit_on_a_curved_face_is_recorded_across_its_axis() -> OpmResult<()> {
        use crate::{
            apertures::{CircleShape, Outline},
            geometry::{Extruded, Geometry},
            material::Material,
        };
        let node_frame = Isometry::new(millimeter!(1.0, -2.0, 30.0), degree!(10.0, 5.0, 0.0))?;
        let mut lens = Geometry::singlet(
            millimeter!(50.0),
            millimeter!(f64::INFINITY),
            millimeter!(5.0),
            Outline::new(CircleShape::new(millimeter!(10.0))?, None)?,
            Material::default(),
        )?;
        let mut ray = Ray::new(
            node_frame.transform_point(&millimeter!(3.0, -4.0, -20.0)),
            node_frame.transform_vector_f64(&Vector3::z()),
            nanometer!(1053.0),
            joule!(1.0),
        )?;
        lens.move_by(&node_frame);
        let surface_hit = lens
            .intersect(Extruded::FRONT, &ray)
            .ok_or_else(|| OpossumError::Other("the ray missed the lens".into()))?;
        let (_, hit) = ray.refract_at(
            &surface_hit,
            &IdealAR,
            Some(&RefrIndexConst::new(1.5)?.into()),
        )?;
        let Some(hit) = hit else {
            return Err(OpossumError::Other("the ray left no energy hit".into()));
        };
        assert_abs_diff_eq!(hit.position().x.get::<millimeter>(), 3.0, epsilon = 1e-9);
        assert_abs_diff_eq!(hit.position().y.get::<millimeter>(), -4.0, epsilon = 1e-9);
        Ok(())
    }
    /// A grating adds the phase of where it is hit across its lines, measured along the x axis of
    /// its own face: a ray along the axis of a turned grating with 500 lines/mm, 3 mm off it in x,
    /// travels 20 mm and gains 500/mm · 3 mm = 1500 wavelengths in first order.
    #[test]
    fn a_grating_adds_the_phase_of_the_hit_across_its_lines() -> OpmResult<()> {
        let frame = Isometry::new(millimeter!(1.0, -2.0, 30.0), degree!(10.0, 5.0, 20.0))?;
        let grating = Geometry::from(Face::new(SurfaceShape::Plane, frame));
        let lines_per_meter = 5.0e5;
        let grating_vector = frame.transform_vector_f64(&Vector3::x()) * 2.0 * PI * lines_per_meter;
        let wavelength = nanometer!(1053.0);
        let mut ray = Ray::new(
            frame.transform_point(&millimeter!(3.0, -4.0, -20.0)),
            frame.transform_vector_f64(&Vector3::z()),
            wavelength,
            joule!(1.0),
        )?;
        let hit = grating
            .intersect(SurfaceGeometry::FACE, &ray)
            .ok_or_else(|| OpossumError::Other("the ray missed the grating".into()))?;
        let (diffracted, _) = ray.diffract_at(
            &hit,
            1.0,
            &CoatingConstantR::new(percent!(100.))?,
            grating_vector,
            &1,
        )?;
        let diffracted = diffracted
            .ok_or_else(|| OpossumError::Other("the first order is not supported".into()))?;
        let phase = lines_per_meter * 0.003 * wavelength.get::<millimeter>();
        assert_abs_diff_eq!(
            diffracted.path_length().get::<millimeter>(),
            20.0 + phase,
            epsilon = 1e-9
        );
        Ok(())
    }
    #[test]
    fn refract_on_surface_same_index() -> OpmResult<()> {
        let position = Point3::origin();
        let direction = vector![0.0, 1.0, 1.0];
        let wvl = nanometer!(1054.0);
        let e = joule!(1.0);
        let mut ray = Ray::new(position, direction, wvl, e)?;
        let refractive_index = 2.0;
        ray.set_refractive_index(&RefrIndexConst::new(refractive_index)?.into())?;
        let plane_z_pos = millimeter!(10.0);
        let isometry = Isometry::new(
            Point3::new(Length::zero(), Length::zero(), plane_z_pos),
            degree!(0.0, 0.0, 0.0),
        )?;
        refract_on_plane(&mut ray, isometry, &IdealAR, None)?;
        assert_eq!(ray.pos, millimeter!(0., 10., 10.));
        assert_eq!(ray.dir[0], 0.0);
        assert_abs_diff_eq!(ray.dir[1], direction.normalize()[1]);
        assert_abs_diff_eq!(ray.dir[2], direction.normalize()[2]);
        assert_abs_diff_eq!(
            ray.path_length.value,
            refractive_index * 2.0_f64.sqrt() * plane_z_pos.value
        );
        Ok(())
    }
    /// A ray running away from a plane does not hit it.
    #[test]
    fn refract_on_surface_non_intersecting() -> OpmResult<()> {
        let ray = Ray::new(
            millimeter!(0., 0., 0.),
            vector![0.0, 0.0, -1.0],
            nanometer!(1054.0),
            joule!(1.0),
        )?;
        let plane = Geometry::from(Face::new(
            SurfaceShape::Plane,
            Isometry::new_along_z(millimeter!(10.0))?,
        ));
        assert!(plane.intersect(SurfaceGeometry::FACE, &ray).is_none());
        Ok(())
    }
    #[test]
    fn refract_on_surface_non_collimated() -> OpmResult<()> {
        let position = Point3::origin();
        let direction = vector![0.0, 1.0, 1.0];
        let wvl = nanometer!(1054.0);
        let e = joule!(1.0);
        let mut ray = Ray::new(position, direction, wvl, e)?;
        let plane_z_pos = millimeter!(10.0);
        let isometry = Isometry::new(
            Point3::new(Length::zero(), Length::zero(), plane_z_pos),
            degree!(0.0, 0.0, 0.0),
        )?;
        let coating = IdealAR;
        refract_on_plane(&mut ray, isometry, &coating, Some(1.0))?;
        assert_eq!(ray.pos, millimeter!(0., 10., 10.));
        assert_eq!(ray.dir[0], 0.0);
        assert_abs_diff_eq!(ray.dir[1], direction.normalize()[1]);
        assert_abs_diff_eq!(ray.dir[2], direction.normalize()[2]);
        assert_abs_diff_eq!(ray.path_length.value, 2.0_f64.sqrt() * plane_z_pos.value);
        let mut ray = Ray::new(position, direction, wvl, e)?;
        refract_on_plane(&mut ray, isometry, &coating, Some(1.5))?;
        assert_eq!(ray.number_of_bounces(), 0);
        assert_eq!(ray.pos, millimeter!(0., 10., 10.));
        assert_eq!(ray.dir[0], 0.0);
        assert_abs_diff_eq!(ray.dir[1], 0.4714045207910317);
        assert_abs_diff_eq!(ray.dir[2], 0.8819171036881969);
        let direction = vector![1.0, 0.0, 1.0];
        let mut ray = Ray::new(position, direction, wvl, e)?;
        refract_on_plane(&mut ray, isometry, &coating, Some(1.5))?;
        assert_eq!(ray.pos, millimeter!(10., 0., 10.));
        assert_eq!(ray.dir[0], 0.4714045207910317);
        assert_abs_diff_eq!(ray.dir[1], 0.0);
        assert_abs_diff_eq!(ray.dir[2], 0.8819171036881969);
        Ok(())
    }
    #[test]
    fn refract_on_surface_total_reflection() -> OpmResult<()> {
        let position = millimeter!(0., 0., 0.);
        let direction = vector![0.0, 2.0, 1.0];
        let wvl = nanometer!(1054.0);
        let e = joule!(1.0);
        let mut ray = Ray::new(position, direction, wvl, e)?;
        ray.set_refractive_index(&RefrIndexConst::new(1.5)?.into())?;
        let isometry = Isometry::new(
            Point3::new(Length::zero(), Length::zero(), millimeter!(10.0)),
            degree!(0.0, 0.0, 0.0),
        )?;
        let (reflected, _hitpoint) = refract_on_plane(&mut ray, isometry, &IdealAR, Some(1.0))?;
        assert!(reflected.is_none());
        assert_eq!(ray.pos, millimeter!(0., 20., 10.));
        let test_reflect = vector![0.0, 2.0, -1.0].normalize();
        assert_abs_diff_eq!(ray.dir[0], test_reflect[0]);
        assert_abs_diff_eq!(ray.dir[1], test_reflect[1]);
        assert_abs_diff_eq!(ray.dir[2], test_reflect[2]);
        Ok(())
    }
    #[test]
    fn scale_energy() -> OpmResult<()> {
        let mut ray =
            Ray::new_collimated(millimeter!(0., 0., 0.), nanometer!(1054.0), joule!(1.0))?;
        // an active medium hands back more energy than went in - which `filter_energy` cannot express
        ray.scale_energy(2.5)?;
        assert_eq!(ray.e, joule!(2.5));
        ray.scale_energy(0.4)?;
        assert_eq!(ray.e, joule!(1.0));
        Ok(())
    }
    #[test]
    fn scale_energy_rejects_impossible_factors() -> OpmResult<()> {
        let mut ray =
            Ray::new_collimated(millimeter!(0., 0., 0.), nanometer!(1054.0), joule!(1.0))?;
        for factor in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(ray.scale_energy(factor).is_err());
            // a rejected factor must leave the ray untouched rather than half-applied
            assert_eq!(ray.e, joule!(1.0));
        }
        Ok(())
    }
    #[test]
    fn filter_energy() -> OpmResult<()> {
        let position = millimeter!(0., 1., 0.);
        let wvl = nanometer!(1054.0);
        let mut ray = Ray::new_collimated(position, wvl, joule!(1.0))?;
        ray.filter_energy(&FilterType::Constant(FilterConst::new(percent!(30.0))?))?;
        assert_eq!(ray.pos, millimeter!(0., 1., 0.));
        assert_eq!(ray.dir, Vector3::z());
        assert_eq!(ray.wvl, wvl);
        assert_eq!(ray.e, joule!(0.3));
        Ok(())
    }
    #[test]
    fn filter_spectrum() -> OpmResult<()> {
        let position = millimeter!(0., 1., 0.);
        let e_1j = joule!(1.0);
        let mut ray = Ray::new_collimated(position, nanometer!(502.0), e_1j)?;
        let mut spec_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        spec_path.push("files_for_testing/spectrum/test_filter.csv");
        let s = Spectrum::from_csv(&spec_path)?;
        let filter = FilterType::Spectrum(s);
        ray.filter_energy(&filter)?;
        assert_eq!(ray.e, e_1j);
        assert_eq!(ray.pos, ray.pos);
        assert_eq!(ray.dir, ray.dir);
        assert_eq!(ray.wvl, ray.wvl);
        assert_eq!(ray.path_length, ray.path_length);
        assert_eq!(ray.pos_hist, ray.pos_hist);
        let mut ray = Ray::new_collimated(position, nanometer!(500.0), e_1j)?;
        ray.filter_energy(&filter)?;
        assert_eq!(ray.energy(), joule!(0.0));
        let mut ray = Ray::new_collimated(position, nanometer!(501.5), e_1j)?;
        ray.filter_energy(&filter)?;
        assert!(abs_diff_eq!(
            ray.energy().get::<joule>(),
            0.5,
            epsilon = 300.0 * f64::EPSILON
        ));
        let mut ray = Ray::new_collimated(position, nanometer!(506.0), e_1j)?;
        assert!(ray.filter_energy(&filter).is_err());
        Ok(())
    }
    #[test]
    fn split_by_ratio() -> OpmResult<()> {
        let mut ray =
            Ray::new_collimated(millimeter!(0., 0., 0.), nanometer!(1054.0), joule!(1.0))?;
        assert!(ray.split(&SplittingConfig::Ratio(percent!(100.1))).is_err());
        assert!(ray.split(&SplittingConfig::Ratio(percent!(-0.1))).is_err());
        let split_ray = ray.split(&SplittingConfig::Ratio(percent!(10.0)))?;
        assert_eq!(ray.energy(), joule!(0.1));
        assert_eq!(split_ray.energy(), joule!(0.9));
        assert_eq!(ray.position(), split_ray.position());
        assert_eq!(ray.dir, split_ray.dir);
        assert_eq!(ray.wavelength(), split_ray.wavelength());
        Ok(())
    }
    /// A ray built by hand has no source sample; a ray split off keeps the one of its ray, so a
    /// pulse monitor behind a splitter still knows where each ray stands in its source.
    #[test]
    fn a_split_ray_keeps_its_source_sample() -> OpmResult<()> {
        let mut ray =
            Ray::new_collimated(millimeter!(0., 0., 0.), nanometer!(1054.0), joule!(1.0))?;
        assert!(ray.source_sample().is_none());
        let tag = SourceSample::new(Uuid::new_v4(), 2, 3)?;
        ray.set_start(Time::zero(), Length::zero(), tag);
        let split_ray = ray.split(&SplittingConfig::Ratio(percent!(10.0)))?;
        assert_eq!(ray.source_sample(), Some(tag));
        assert_eq!(split_ray.source_sample(), Some(tag));
        Ok(())
    }
    #[test]
    fn split_by_spectrum() -> OpmResult<()> {
        let mut ray =
            Ray::new_collimated(millimeter!(0., 0., 0.), nanometer!(1000.0), joule!(1.0))?;
        let spectrum: Spectrum = EdgeFilter::new(
            EdgeFilterType::ShortPass,
            nanometer!(1000.0),
            percent!(0.0)..percent!(100.0),
            None,
            nanometer!(500.0)..nanometer!(1500.0),
            nanometer!(1.0),
        )?
        .into();

        let splitting_config = SplittingConfig::Spectrum(spectrum);
        let split_ray = ray.split(&splitting_config)?;
        assert_eq!(ray.energy(), joule!(1.0));
        assert_eq!(split_ray.energy(), joule!(0.0));
        let mut ray =
            Ray::new_collimated(millimeter!(0., 0., 0.), nanometer!(1001.0), joule!(1.0))?;
        let split_ray = ray.split(&splitting_config)?;
        assert_eq!(ray.energy(), Energy::zero());
        assert_eq!(split_ray.energy(), joule!(1.0));
        let mut ray = Ray::new_collimated(millimeter!(0., 0., 0.), nanometer!(999.0), joule!(1.0))?;
        let split_ray = ray.split(&splitting_config)?;
        assert_eq!(ray.energy(), joule!(1.0));
        assert_eq!(split_ray.energy(), Energy::zero());
        Ok(())
    }
    #[test]
    fn split_by_spectrum_fail() -> OpmResult<()> {
        let mut ray =
            Ray::new_collimated(millimeter!(0., 0., 0.), nanometer!(1501.0), joule!(1.0))?;
        let spectrum: Spectrum = EdgeFilter::new(
            EdgeFilterType::ShortPass,
            nanometer!(1000.0),
            percent!(0.0)..percent!(100.0),
            None,
            nanometer!(500.0)..nanometer!(1500.0),
            nanometer!(1.0),
        )?
        .into();
        assert!(ray.split(&SplittingConfig::Spectrum(spectrum)).is_err());
        Ok(())
    }
    #[test]
    fn position_history() -> OpmResult<()> {
        let dir = vector![0., 1., 2.];
        let mut ray = Ray::new(millimeter!(0., 0., 0.), dir, nanometer!(1053.), joule!(1.))?;
        ray.propagate(millimeter!(1.))?;
        ray.propagate(millimeter!(2.))?;
        let norm_dir = dir.normalize();
        let pos_hist_comp = MatrixXx3::from_vec(
            [
                0.,
                0.,
                0.,
                0.,
                1. * norm_dir[1],
                3. * norm_dir[1],
                0.0,
                1. * norm_dir[2],
                3. * norm_dir[2],
            ]
            .iter()
            .map(|x| millimeter!(*x))
            .collect::<Vec<Length>>(),
        );
        let pos_hist = ray.position_history();
        for (row, row_calc) in izip!(pos_hist_comp.row_iter(), pos_hist.row_iter()) {
            assert_abs_diff_eq!(row[0].value, row_calc[0].value);
            assert_abs_diff_eq!(row[1].value, row_calc[1].value);
            assert_abs_diff_eq!(row[2].value, row_calc[2].value);
        }
        Ok(())
    }
    #[test]
    fn transformed_ray_trans() -> OpmResult<()> {
        let ray = Ray::origin_along_z(nanometer!(1053.), joule!(1.))?;
        let iso = Isometry::new_along_z(meter!(1.0))?;
        let new_ray = ray.transformed_ray(&iso);
        assert_eq!(new_ray.pos, meter!(0.0, 0.0, 1.0));
        assert_eq!(new_ray.dir, ray.dir);
        assert_eq!(new_ray.wvl, ray.wvl);
        assert_eq!(new_ray.e, ray.e);
        Ok(())
    }
    #[test]
    fn transformed_ray_rot() -> OpmResult<()> {
        let ray = Ray::origin_along_z(nanometer!(1053.), joule!(1.))?;
        let iso = Isometry::new(meter!(0.0, 0.0, 0.0), degree!(0.0, 90.0, 0.0))?;
        let new_ray = ray.transformed_ray(&iso);
        assert_eq!(new_ray.pos, ray.pos);
        assert_relative_eq!(new_ray.dir, vector![1.0, 0.0, 0.0]);
        assert_eq!(new_ray.wvl, ray.wvl);
        assert_eq!(new_ray.e, ray.e);
        Ok(())
    }
    #[test]
    fn transformed_ray_rot_trans() -> OpmResult<()> {
        let ray = Ray::new_collimated(meter!(1., 1., 1.), nanometer!(1053.), joule!(1.))?;
        let iso = Isometry::new(meter!(0.0, 1.0, 0.0), degree!(0.0, 0.0, 90.0))?;
        let new_ray = ray.transformed_ray(&iso);
        assert_relative_eq!(new_ray.pos.x.value, -1.0, epsilon = 2.0 * f64::EPSILON);
        assert_relative_eq!(new_ray.pos.y.value, 2.0);
        assert_relative_eq!(new_ray.pos.z.value, 1.0);
        assert_relative_eq!(new_ray.dir, Vector3::z());
        assert_eq!(new_ray.wvl, ray.wvl);
        assert_eq!(new_ray.e, ray.e);
        Ok(())
    }
    #[test]
    fn inversetransformed_ray_trans() -> OpmResult<()> {
        let ray = Ray::origin_along_z(nanometer!(1053.), joule!(1.))?;
        let iso = Isometry::new_along_z(meter!(1.0))?;
        let new_ray = ray.inverse_transformed_ray(&iso);
        assert_eq!(new_ray.pos, meter!(0.0, 0.0, -1.0));
        assert_eq!(new_ray.dir, ray.dir);
        assert_eq!(new_ray.wvl, ray.wvl);
        assert_eq!(new_ray.e, ray.e);
        Ok(())
    }
    #[test]
    fn inverse_transformed_ray_rot() -> OpmResult<()> {
        let ray = Ray::origin_along_z(nanometer!(1053.), joule!(1.))?;
        let iso = Isometry::new(meter!(0.0, 0.0, 0.0), degree!(0.0, 90.0, 0.0))?;
        let new_ray = ray.inverse_transformed_ray(&iso);
        assert_eq!(new_ray.pos, ray.pos);
        assert_relative_eq!(new_ray.dir, vector![-1.0, 0.0, 0.0]);
        assert_eq!(new_ray.wvl, ray.wvl);
        assert_eq!(new_ray.e, ray.e);
        Ok(())
    }
    #[test]
    fn inverse_transformed_ray_rot_trans() -> OpmResult<()> {
        let ray = Ray::new_collimated(meter!(-1., 2., 1.), nanometer!(1053.), joule!(1.))?;
        let iso = Isometry::new(meter!(0.0, 1.0, 0.0), degree!(0.0, 0.0, 90.0))?;
        let new_ray = ray.inverse_transformed_ray(&iso);
        assert_relative_eq!(new_ray.pos.x.value, 1.0, epsilon = 5.0 * f64::EPSILON);
        assert_relative_eq!(new_ray.pos.y.value, 1.0);
        assert_relative_eq!(new_ray.pos.z.value, 1.0);
        assert_relative_eq!(new_ray.dir, vector![0.0, 0.0, 1.0]);
        assert_eq!(new_ray.wvl, ray.wvl);
        assert_eq!(new_ray.e, ray.e);
        Ok(())
    }
    #[test]
    fn define_up_direction_test() -> OpmResult<()> {
        assert_relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::x(),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::y()
        );
        assert_relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::y(),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::x()
        );
        assert_relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::z(),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::y()
        );
        assert_relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::new(0., 1., 1.),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::new(0., 1., -1.).normalize()
        );
        assert_relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::new(1., 0., 1.),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::y()
        );
        assert_relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::new(1., 1., 0.),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::new(-1., 1., 0.).normalize()
        );
        assert_relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::new(-1., 0., 3.),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::y()
        );
        assert!(relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::new(1., 1., 1.),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::new(-1., 2., -1.).normalize(),
            epsilon = f64::EPSILON * 10.
        ));
        assert!(relative_eq!(
            Ray::new(
                meter!(0., 0., 0.),
                Vector3::new(-1., -1., -1.),
                nanometer!(1000.),
                joule!(1.)
            )?
            .define_up_direction(),
            Vector3::new(-1., 2., -1.).normalize(),
            epsilon = f64::EPSILON * 10.
        ));
        Ok(())
    }
    /// The up direction a ray carries turns with it by the smallest rotation: up from y to -z when
    /// the ray turns from z to y, back to y when it turns back, and unchanged when the ray turns
    /// about the up direction itself or is sent straight back. A ray without one gets none.
    #[test]
    fn turn_to_turns_the_up_direction_along() -> OpmResult<()> {
        let mut ray = Ray::new(
            meter!(0., 0., 0.),
            Vector3::z(),
            nanometer!(1000.),
            joule!(1.),
        )?;
        ray.turn_to(Vector3::y());
        assert_eq!(ray.up_direction, None);

        let mut ray = Ray::new(
            meter!(0., 0., 0.),
            Vector3::z(),
            nanometer!(1000.),
            joule!(1.),
        )?;
        ray.set_up_direction(Vector3::y());
        let mut assert_turned = |dir: Vector3<f64>, up_direction: Vector3<f64>| {
            ray.turn_to(dir);
            assert_relative_eq!(ray.up_direction.unwrap(), up_direction);
        };
        assert_turned(Vector3::y(), -Vector3::z());
        assert_turned(Vector3::z(), Vector3::y());
        assert_turned(Vector3::x(), Vector3::y());
        assert_turned(-Vector3::x(), Vector3::y());
        Ok(())
    }
    /// Directions that differ by rounding alone - a ray through the center of a ball lens meets
    /// every face head on - leave the up direction as it was, whether the ray goes on or is sent
    /// back. Their dot product rounds past 1, which used to turn the up direction into NaN.
    #[test]
    fn turn_to_keeps_the_up_direction_through_rounding_noise() -> OpmResult<()> {
        let from = vector![
            -0.1830127018922193,
            -0.18301270189221933,
            -0.9659258262890684
        ];
        let up = vector![
            -0.03406905672867731,
            0.9831105486902831,
            -0.17981364916910095
        ];
        for to in [
            vector![
                -0.18301270189223545,
                -0.18301270189222718,
                -0.9659258262890638
            ],
            vector![0.18301270189230562, 0.1830127018922614, 0.9659258262890438],
        ] {
            let mut ray = Ray::new(meter!(0., 0., 0.), from, nanometer!(1000.), joule!(1.))?;
            ray.dir = from;
            ray.set_up_direction(up);
            ray.turn_to(to);
            assert_relative_eq!(ray.up_direction.unwrap(), up, epsilon = 1e-9);
        }
        Ok(())
    }
    /// A ray places a node looking along the ray, its y axis towards the up direction the ray
    /// carries. Without one there is nothing to turn the node by.
    #[test]
    fn to_isometry_turns_the_node_by_the_carried_up_direction() -> OpmResult<()> {
        let mut ray = Ray::new(
            meter!(0., 0., 0.),
            Vector3::z(),
            nanometer!(1000.),
            joule!(1.),
        )?;
        assert!(ray.to_isometry().is_err());
        ray.set_up_direction(-Vector3::x());
        let isometry = ray.to_isometry()?;
        assert_relative_eq!(isometry.transform_vector_f64(&Vector3::z()), Vector3::z());
        assert_relative_eq!(isometry.transform_vector_f64(&Vector3::y()), -Vector3::x());
        Ok(())
    }

    #[test]
    fn position_history_with_current() -> OpmResult<()> {
        let ray = Ray::new(
            meter!(1., 2., 3.),
            Vector3::new(0., 0., 1.),
            nanometer!(1000.),
            joule!(1.),
        )?;
        assert_eq!(ray.position_history_with_current().column(0).len(), 1);
        let hist = ray.position_history_with_current();
        assert_relative_eq!(hist[(0, 0)].value, 1.);
        assert_relative_eq!(hist[(0, 1)].value, 2.);
        assert_relative_eq!(hist[(0, 2)].value, 3.);
        Ok(())
    }

    #[test]
    fn position_history_from_to() -> OpmResult<()> {
        let mut ray = Ray::new(
            meter!(1., 2., 3.),
            Vector3::new(1., 1., 1.),
            nanometer!(1000.),
            joule!(1.),
        )?;
        ray.propagate(meter!(f64::sqrt(3.)))?;
        ray.propagate(meter!(f64::sqrt(3.)))?;

        assert!(ray.position_history_from_to(0, 0).is_some());
        assert!(ray.position_history_from_to(4, 5).is_none());
        assert!(ray.position_history_from_to(1, 0).is_none());
        assert!(ray.position_history_from_to(2, 1).is_none());

        let hist = ray.position_history_from_to(0, 2).unwrap();
        assert_relative_eq!(hist[(0, 0)].value, 1.);
        assert_relative_eq!(hist[(0, 1)].value, 2.);
        assert_relative_eq!(hist[(0, 2)].value, 3.);
        assert_relative_eq!(hist[(1, 0)].value, 2.);
        assert_relative_eq!(hist[(1, 1)].value, 3.);
        assert_relative_eq!(hist[(1, 2)].value, 4.);
        assert_relative_eq!(hist[(2, 0)].value, 3.);
        assert_relative_eq!(hist[(2, 1)].value, 4.);
        assert_relative_eq!(hist[(2, 2)].value, 5.);
        Ok(())
    }

    /// The time light takes over an optical path, in seconds.
    fn seconds_over(optical_path: Length) -> f64 {
        (optical_path / speed_of_light_in_vacuum()).value
    }
    /// The speed of light in vacuum in m/s, for formulas written in plain numbers.
    fn c() -> f64 {
        speed_of_light_in_vacuum().value
    }
    /// 1 m of vacuum takes 1 m over the speed of light, here written as its defined SI value so the
    /// test also pins [`speed_of_light_in_vacuum`].
    #[test]
    fn a_ray_in_vacuum_arrives_after_its_length_over_c() -> OpmResult<()> {
        let mut ray = Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
        assert_eq!(ray.time, Time::zero());
        ray.propagate(meter!(1.0))?;
        assert_relative_eq!(
            ray.time.value,
            1.0 / 299_792_458.0,
            epsilon = 0.0,
            max_relative = 1e-15
        );
        Ok(())
    }
    /// 10 mm of air, 20 mm of glass with n = 1.5, 10 mm of air: the glass counts 1.5 times.
    #[test]
    fn a_glass_block_delays_by_its_refractive_index() -> OpmResult<()> {
        let mut ray = Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
        refract_on_plane(
            &mut ray,
            Isometry::new_along_z(millimeter!(10.0))?,
            &IdealAR,
            Some(1.5),
        )?;
        refract_on_plane(
            &mut ray,
            Isometry::new_along_z(millimeter!(30.0))?,
            &IdealAR,
            Some(1.0),
        )?;
        ray.propagate(millimeter!(10.0))?;
        assert_relative_eq!(
            ray.time.value,
            seconds_over(millimeter!(10.0 + 1.5 * 20.0 + 10.0)),
            epsilon = 0.0,
            max_relative = 1e-14
        );
        Ok(())
    }
    /// Sends a ray at `wavelength` through a block of N-BK7 with its front face at the start of the
    /// ray, and returns the ray behind it, back in vacuum.
    fn through_bk7(wavelength: Length, thickness: Length) -> OpmResult<Ray> {
        let mut ray = Ray::origin_along_z(wavelength, joule!(1.0))?;
        ray.set_refractive_index(&RefrIndexSellmeier1::default().into())?;
        refract_on_plane(
            &mut ray,
            Isometry::new_along_z(thickness)?,
            &IdealAR,
            Some(1.0),
        )?;
        Ok(ray)
    }
    /// Glass with dispersion delays the phase by n and the pulse by the group index: 20 mm of N-BK7
    /// at 800 nm have the optical path 20 mm · 1.51078 and the time 20 mm · 1.52665 / c, the
    /// indices rounded to five digits.
    ///
    /// Behind the glass, the ray is back in vacuum: 10 mm more add 10 mm to both.
    #[test]
    fn dispersive_glass_delays_the_time_by_its_group_index() -> OpmResult<()> {
        let mut ray = through_bk7(nanometer!(800.0), millimeter!(20.0))?;
        for vacuum in [0.0, 10.0] {
            ray.propagate(millimeter!(vacuum))?;
            let millimeters_of_light = (ray.time * speed_of_light_in_vacuum()).get::<millimeter>();
            assert_abs_diff_eq!(
                ray.path_length.get::<millimeter>(),
                20.0f64.mul_add(1.51078, vacuum),
                epsilon = 20.0 * 5e-6
            );
            assert_abs_diff_eq!(
                millimeters_of_light,
                20.0f64.mul_add(1.52665, vacuum),
                epsilon = 20.0 * 5e-6
            );
        }
        Ok(())
    }
    /// The times behind 100 mm of N-BK7 hold the group velocity dispersion of the glass, 44.65
    /// fs²/mm at 800 nm (λ³/(2πc²)·d²n/dλ², rounded to four digits). With n in place of the group
    /// index it would be 22.5 fs²/mm.
    #[test]
    fn the_time_through_glass_has_its_group_velocity_dispersion() -> OpmResult<()> {
        let gdd = derivative_over_omega(|w| Ok(through_bk7(w, millimeter!(100.0))?.time.value))?;
        assert_abs_diff_eq!(gdd / 1e-30 / 100.0, 44.65, epsilon = 5e-3);
        Ok(())
    }
    /// Each reflection that splits the light adds π/2 to the surface phase of the reflected part,
    /// also where the coating reflects all of it, as a mirror does. The transmitted part and a
    /// totally reflected ray keep theirs. The phase is kept apart from the optical path and the
    /// time, which are the same for both parts.
    #[test]
    fn a_reflection_adds_a_quarter_wave_to_the_surface_phase() -> OpmResult<()> {
        let quarter = radian!(FRAC_PI_2);
        let face = Isometry::new_along_z(millimeter!(10.0))?;
        for reflectivity in [0.0, 50.0, 100.0] {
            let coating = CoatingConstantR::new(percent!(reflectivity))?;
            let mut transmitted = Ray::origin_along_z(nanometer!(1054.0), joule!(1.0))?;
            transmitted.surface_phase = quarter;
            let (reflected, _) = refract_on_plane(&mut transmitted, face, &coating, Some(1.5))?;
            let reflected =
                reflected.ok_or_else(|| OpossumError::Other("no reflected ray".into()))?;
            assert_eq!(transmitted.surface_phase(), quarter);
            assert_eq!(reflected.surface_phase(), 2.0 * quarter);
            for ray in [&transmitted, &reflected] {
                assert_eq!(ray.path_length(), millimeter!(10.0));
                assert_eq!(ray.time(), millimeter!(10.0) / speed_of_light_in_vacuum());
            }
        }

        let mut totally = Ray::origin_along_z(nanometer!(1054.0), joule!(1.0))?;
        totally.set_refractive_index(&RefrIndexConst::new(1.5)?.into())?;
        totally.surface_phase = quarter;
        let tilted = Isometry::new(millimeter!(0.0, 0.0, 10.0), degree!(60.0, 0.0, 0.0))?;
        let (split_off, _) = refract_on_plane(&mut totally, tilted, &IdealAR, Some(1.0))?;
        assert!(split_off.is_none(), "the ray should be totally reflected");
        assert_eq!(totally.surface_phase(), quarter);
        Ok(())
    }
    /// A ray reflected inside glass stays in the glass, after a partial or a total reflection alike:
    /// 10 mm further on, its optical path and its time have grown by the two indices of N-BK7 at
    /// 800 nm, 1.51078 and 1.52665 rounded to five digits.
    #[test]
    fn a_ray_reflected_in_glass_keeps_both_indices() -> OpmResult<()> {
        let inside = || -> OpmResult<Ray> {
            let mut ray = Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
            ray.set_refractive_index(&RefrIndexSellmeier1::default().into())?;
            Ok(ray)
        };
        let mut ray = inside()?;
        let half_mirror = CoatingConstantR::new(percent!(50.0))?;
        let face = Isometry::new_along_z(millimeter!(10.0))?;
        let (reflected, _) = refract_on_plane(&mut ray, face, &half_mirror, Some(1.0))?;
        let partially = reflected.ok_or_else(|| OpossumError::Other("no reflected ray".into()))?;

        let mut totally = inside()?;
        let tilted = Isometry::new(millimeter!(0.0, 0.0, 10.0), degree!(60.0, 0.0, 0.0))?;
        let (split_off, _) = refract_on_plane(&mut totally, tilted, &IdealAR, Some(1.0))?;
        assert!(split_off.is_none(), "the ray should be totally reflected");

        for mut reflected in [partially, totally] {
            let (time, path_length) = (reflected.time, reflected.path_length);
            reflected.propagate(millimeter!(10.0))?;
            let grown = (reflected.time - time) * speed_of_light_in_vacuum();
            assert_abs_diff_eq!(
                (reflected.path_length - path_length).get::<millimeter>(),
                15.1078,
                epsilon = 10.0 * 5e-6
            );
            assert_abs_diff_eq!(grown.get::<millimeter>(), 15.2665, epsilon = 10.0 * 5e-6);
        }
        Ok(())
    }
    /// A reflected ray leaves the hit with the time the ray had there, after a partial or a total
    /// reflection alike; a split ray and a restarted ray keep their time too.
    #[test]
    fn rays_split_off_or_restarted_keep_the_time() -> OpmResult<()> {
        let mut ray = Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
        let (reflected, _) = refract_on_plane(
            &mut ray,
            Isometry::new_along_z(millimeter!(10.0))?,
            &CoatingConstantR::new(percent!(50.0))?,
            Some(1.5),
        )?;
        let reflected = reflected.ok_or_else(|| OpossumError::Other("no reflected ray".into()))?;
        let at_hit = seconds_over(millimeter!(10.0));
        assert_relative_eq!(
            reflected.time.value,
            at_hit,
            epsilon = 0.0,
            max_relative = 1e-14
        );
        assert_relative_eq!(ray.time.value, at_hit, epsilon = 0.0, max_relative = 1e-14);

        let split = ray.split(&SplittingConfig::Ratio(percent!(30.0)))?;
        assert_eq!(split.time, ray.time);
        ray.restart_at(millimeter!(5.0, 0.0, 0.0));
        assert_relative_eq!(ray.time.value, at_hit, epsilon = 0.0, max_relative = 1e-14);

        // Totally reflected at a glass-air face tilted by 60°.
        let mut ray = Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
        ray.set_refractive_index(&RefrIndexConst::new(1.5)?.into())?;
        refract_on_plane(
            &mut ray,
            Isometry::new(millimeter!(0.0, 0.0, 10.0), degree!(60.0, 0.0, 0.0))?,
            &IdealAR,
            Some(1.0),
        )?;
        assert!(
            ray.number_of_bounces() > 0,
            "the ray should be totally reflected"
        );
        assert_relative_eq!(
            ray.time.value,
            seconds_over(millimeter!(1.5 * 10.0)),
            epsilon = 0.0,
            max_relative = 1e-14
        );
        Ok(())
    }
    /// Rays that belong to the focal point of an ideal lens leave it collimated and arrive at a plane
    /// behind it at the same time, like a real lens without dispersion.
    ///
    /// The lens stands at z = 0 and the plane at 50 mm. The rays of the focusing lens start in its focal
    /// point, 100 mm in front of it. Those of the defocusing lens run towards its focal point, 100 mm
    /// behind it, and start together on a sphere of 150 mm around it. Along the axis this is 150 mm and
    /// 100 mm of way, and a dozen roundings of 1.1e-16 leave all rays far within 1e-12 of it.
    #[test]
    fn an_ideal_lens_is_isochronous() -> OpmResult<()> {
        for (focal_length, radius, way) in [(100.0, 0.0, 150.0), (-100.0, 150.0, 100.0)] {
            for slope in [0.0, 0.05, 0.1, 0.2] {
                let direction = vector![slope, 0.0, 1.0].normalize();
                let start = direction * -radius;
                let mut ray = Ray::new(
                    millimeter!(start.x, start.y, start.z - focal_length),
                    direction,
                    nanometer!(800.0),
                    joule!(1.0),
                )?;
                ray.propagate(-ray.position().z / ray.direction().z)?;
                ray.refract_paraxial(millimeter!(focal_length), &Isometry::identity())?;
                assert_abs_diff_eq!(ray.direction(), Vector3::z(), epsilon = 1e-12);
                ray.propagate(millimeter!(50.0) / ray.direction().z)?;
                assert_relative_eq!(
                    ray.time.value,
                    seconds_over(millimeter!(way)),
                    epsilon = 0.0,
                    max_relative = 1e-12
                );
                assert_relative_eq!(
                    ray.path_length().value,
                    millimeter!(way).value,
                    epsilon = 0.0,
                    max_relative = 1e-12
                );
            }
        }
        Ok(())
    }
    /// A telescope of two ideal lenses keeps a plane wave plane: rays at all heights arrive behind it at
    /// the same time. The lenses are as far apart as the sum of their focal lengths, which is the way
    /// along the axis. The Galilean telescope widens the beam by 1.5 like the Keplerian one, with a
    /// defocusing first lens. The roundings are those of [`an_ideal_lens_is_isochronous`].
    #[test]
    fn a_telescope_of_ideal_lenses_keeps_a_plane_wave_plane() -> OpmResult<()> {
        let second = millimeter!(300.0);
        for first in [millimeter!(200.0), millimeter!(-200.0)] {
            let distance = first + second;
            let behind = Isometry::new(
                Point3::new(Length::zero(), Length::zero(), distance),
                degree!(0.0, 0.0, 0.0),
            )?;
            for height in [0.0, 5.0, 20.0] {
                let start = millimeter!(0.0, height, 0.0);
                let mut ray = Ray::new_collimated(start, nanometer!(800.0), joule!(1.0))?;
                ray.refract_paraxial(first, &Isometry::identity())?;
                ray.propagate(distance / ray.direction().z)?;
                ray.refract_paraxial(second, &behind)?;
                assert_abs_diff_eq!(ray.direction(), Vector3::z(), epsilon = 1e-12);
                assert_relative_eq!(
                    ray.time.value,
                    seconds_over(distance),
                    epsilon = 0.0,
                    max_relative = 1e-12
                );
            }
        }
        Ok(())
    }
    /// Sends a ray at `wavelength` through a parallel grating pair in order -1, then +1, and on
    /// to a plane normal to the outgoing beam. Gratings in z = 0 and z = -500 mm with 1480 lines/mm,
    /// incidence 30° on the first. Returns the time and the optical path length at that plane.
    fn through_a_grating_pair(wavelength: Length) -> OpmResult<(Time, Length)> {
        let gamma = 30.0_f64.to_radians();
        let grating_vector = Vector3::x() * 2.0 * PI * 1.48e6;
        let mirror = CoatingConstantR::new(percent!(100.))?;
        let incoming = vector![gamma.sin(), 0.0, gamma.cos()];
        let mut ray = Ray::new(
            millimeter!(-100.0 * gamma.tan(), 0.0, -100.0),
            incoming,
            wavelength,
            joule!(1.0),
        )?;
        let mut order = -1;
        for frame in [
            Isometry::identity(),
            Isometry::new_along_z(millimeter!(-500.0))?,
        ] {
            let hit = Geometry::from(Face::new(SurfaceShape::Plane, frame))
                .intersect(SurfaceGeometry::FACE, &ray)
                .ok_or_else(|| OpossumError::Other("the ray missed a grating".into()))?;
            let (diffracted, _) = ray.diffract_at(&hit, 1.0, &mirror, grating_vector, &order)?;
            ray = diffracted
                .ok_or_else(|| OpossumError::Other("the order is not supported".into()))?;
            order = -order;
        }
        assert_relative_eq!(ray.direction(), incoming, epsilon = 1e-12);
        let plane_point = millimeter!(0.0, 0.0, 1000.0);
        let distance = (plane_point - ray.position())
            .map(|c| c.value)
            .dot(&incoming);
        ray.propagate(meter!(distance))?;
        Ok((ray.time, ray.path_length))
    }
    /// The derivative of a delay over the angular frequency at 800 nm, by central differences.
    fn derivative_over_omega(delay: impl Fn(Length) -> OpmResult<f64>) -> OpmResult<f64> {
        let omega = 2.0 * PI * c() / 800e-9;
        let step = omega * 1e-5;
        let at = |w: f64| delay(meter!(2.0 * PI * c() / w));
        Ok((at(omega + step)? - at(omega - step)?) / (2.0 * step))
    }
    /// Treacy: a parallel grating pair has GDD = -m² λ³ G / (2π c² d² cos³θ_d) for one pass, with
    /// G the distance of the gratings, d their period and θ_d the angle of diffraction. The
    /// formula and its convention are checked independently in `saettigung_orakel/treacy_check.py`.
    #[test]
    fn the_time_through_a_grating_pair_has_the_treacy_gdd() -> OpmResult<()> {
        let gdd = derivative_over_omega(|w| Ok(through_a_grating_pair(w)?.0.value))?;
        let (lambda, period, distance) = (800e-9, 1.0 / 1.48e6, 0.5);
        let sin_theta = 30.0_f64.to_radians().sin() - lambda / period;
        let cos_theta = sin_theta.mul_add(-sin_theta, 1.0).sqrt();
        let treacy = -lambda.powi(3) * distance
            / (2.0 * PI * c().powi(2) * period.powi(2) * cos_theta.powi(3));
        assert_relative_eq!(gdd, treacy, epsilon = 0.0, max_relative = 1e-6);
        Ok(())
    }
    /// The optical path length carries the phase a grating adds across its lines; taken as a
    /// delay it misses the Treacy GDD, which is why the time leaves that phase out.
    #[test]
    fn the_optical_path_over_c_is_no_group_delay() -> OpmResult<()> {
        let from_time = derivative_over_omega(|w| Ok(through_a_grating_pair(w)?.0.value))?;
        let from_path = derivative_over_omega(|w| Ok(seconds_over(through_a_grating_pair(w)?.1)))?;
        assert!(
            (from_path / from_time - 1.0).abs() > 0.1,
            "path {from_path:e} s², time {from_time:e} s²"
        );
        Ok(())
    }
    #[test]
    fn the_time_is_written_and_may_be_missing_in_a_file() -> OpmResult<()> {
        let mut ray = Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
        let unmoved = ron::to_string(&ray).map_err(|e| OpossumError::Other(e.to_string()))?;
        let without_time = unmoved.replace("time:0.0,", "");
        assert_ne!(
            without_time, unmoved,
            "the time should be written: {unmoved}"
        );
        let read: Ray =
            ron::from_str(&without_time).map_err(|e| OpossumError::Other(e.to_string()))?;
        assert_eq!(read, ray);

        ray.propagate(meter!(1.0))?;
        let moved = ron::to_string(&ray).map_err(|e| OpossumError::Other(e.to_string()))?;
        let read: Ray = ron::from_str(&moved).map_err(|e| OpossumError::Other(e.to_string()))?;
        assert_eq!(read.time, ray.time);
        Ok(())
    }
}
