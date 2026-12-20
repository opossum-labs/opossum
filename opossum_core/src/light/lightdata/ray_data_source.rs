//! Builder for the generation of [`LightData`](crate::light::LightData).
//!
//! This module provides a builder for the generation of [`LightData`](crate::light::LightData).
use crate::generic_validators::StaticInRange;
use crate::{
    degree,
    distributions::{
        energy::EnergyDistType,
        position::PosDistType,
        spectral::{SpecDistType, SpectralPhase, central_wavelength},
    },
    error::{OpmResult, OpossumError},
    generic_validators::{AllFinite, AllNormal, AllPositive, PathValid, StaticBounds},
    joule,
    light::Rays,
    meter, nanometer,
    types::SiScalarSchema,
    utils::default_from_name::DefaultFromName,
    validated, validated_type,
};
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{fmt::Display, path::PathBuf};
use strum::EnumIter;
use uom::si::{
    f64::{Angle, Energy, Length},
    length::meter,
};

/// Builder for the generation of [`LightData::Geometric`](crate::light::lightdata::LightData::Geometric).
#[derive(Clone, Serialize, Deserialize, PartialEq, EnumIter, EnsureValidated, JsonSchema)]
pub enum RayDataSource {
    /// Raw [`Rays`] data.
    #[validate(skip)]
    Raw(Rays),
    /// Collimated [`Rays`] data with a given [`PosDistType`], [`EnergyDistType`], and [`SpecDistType`].
    Collimated(CollimatedSrc),
    /// Point source [`Rays`] data with a given [`PosDistType`], [`EnergyDistType`], and [`SpecDistType`].
    /// All rays start on the optical axis and are emitted within a cone. The cone is defined by the
    /// position distribution **after the rays have propagated the given reference length**.
    PointSrc(PointSrc),
    /// A bundle of rays emitted from a 2D black & white image specified by its file path, the actual (x/y) dimenstions of the image as well as the
    /// total energy.
    Image(ImageSrc),
}

impl From<ImageSrc> for RayDataSource {
    fn from(value: ImageSrc) -> Self {
        Self::Image(value)
    }
}

impl From<PointSrc> for RayDataSource {
    fn from(value: PointSrc) -> Self {
        Self::PointSrc(value)
    }
}

impl From<CollimatedSrc> for RayDataSource {
    fn from(value: CollimatedSrc) -> Self {
        Self::Collimated(value)
    }
}

impl From<Rays> for RayDataSource {
    fn from(value: Rays) -> Self {
        Self::Raw(value)
    }
}

impl DefaultFromName for RayDataSource {}

/// Represents a collimated source, holding he distributions of the rays for ray tracing,
/// storing distributions related to position, energy, and spectrum.
///
/// # Fields
///
/// * `pos` - Position distribution (`PosDistType`) describing spatial distribution.
/// * `energy` - Energy distribution (`EnergyDistType`) describing energy values of the rays.
/// * `spect` - Spectral distribution (`SpecDistType`) defining wavelength properties.
#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, EnsureValidated, JsonSchema)]
#[allow(clippy::struct_field_names)]
pub struct CollimatedSrc {
    pos_dist: PosDistType,
    energy_dist: EnergyDistType,
    spect_dist: SpecDistType,
    /// When each wavelength starts; all at once if missing.
    #[serde(default, skip_serializing_if = "SpectralPhase::is_zero")]
    spectral_phase: SpectralPhase,
}

impl CollimatedSrc {
    /// Creates a new `CollimatedSrc` with specified position, energy, and spectral distributions.
    ///
    /// # Parameters
    ///
    /// * `pos` - Position distribution.
    /// * `energy` - Energy distribution.
    /// * `spect` - Spectral distribution.
    ///
    /// # Returns
    ///
    /// A new instance of `CollimatedSrc`.
    #[must_use]
    pub fn new(
        pos_dist: PosDistType,
        energy_dist: EnergyDistType,
        spect_dist: SpecDistType,
    ) -> Self {
        Self {
            pos_dist,
            energy_dist,
            spect_dist,
            spectral_phase: SpectralPhase::default(),
        }
    }

    /// Returns a reference to the position distribution.
    #[must_use]
    pub const fn pos_dist(&self) -> &PosDistType {
        &self.pos_dist
    }

    /// Returns a reference to the energy distribution.
    #[must_use]
    pub const fn energy_dist(&self) -> &EnergyDistType {
        &self.energy_dist
    }

    /// Returns a reference to the spectral distribution.
    #[must_use]
    pub const fn spect_dist(&self) -> &SpecDistType {
        &self.spect_dist
    }

    /// Returns a reference to the spectral phase.
    #[must_use]
    pub const fn spectral_phase(&self) -> &SpectralPhase {
        &self.spectral_phase
    }

    /// Returns a mutable reference to the position distribution.
    pub const fn pos_dist_mut(&mut self) -> &mut PosDistType {
        &mut self.pos_dist
    }

    /// Returns a mutable reference to the energy distribution.
    pub const fn energy_dist_mut(&mut self) -> &mut EnergyDistType {
        &mut self.energy_dist
    }

    /// Returns a mutable reference to the spectral distribution.
    pub const fn spect_dist_mut(&mut self) -> &mut SpecDistType {
        &mut self.spect_dist
    }

    /// Sets the position distribution.
    ///
    /// # Parameters
    ///
    /// * `pos` - New position distribution.
    ///
    /// # Side Effects
    ///
    /// Overwrites the current position distribution.
    pub const fn set_pos_dist(&mut self, pos_dist: PosDistType) {
        self.pos_dist = pos_dist;
    }

    /// Sets the energy distribution.
    ///
    /// # Parameters
    ///
    /// * `energy` - New energy distribution.
    ///
    /// # Side Effects
    ///
    /// Overwrites the current energy distribution.
    pub const fn set_energy_dist(&mut self, energy_dist: EnergyDistType) {
        self.energy_dist = energy_dist;
    }

    /// Sets the spectral distribution.
    ///
    /// # Parameters
    ///
    /// * `spect` - New spectral distribution.
    ///
    /// # Side Effects
    ///
    /// Overwrites the current spectral distribution.
    pub fn set_spect_dist(&mut self, spect_dist: SpecDistType) {
        self.spect_dist = spect_dist;
    }

    /// Sets the spectral phase, which tells when each wavelength starts.
    ///
    /// # Parameters
    ///
    /// * `spectral_phase` - New spectral phase.
    pub const fn set_spectral_phase(&mut self, spectral_phase: SpectralPhase) {
        self.spectral_phase = spectral_phase;
    }
}

/// Represents a point source for ray tracing,
/// storing various distributions related to position, energy, and spectrum,
/// along with a reference length.
///
/// # Fields
///
/// * `pos` - Position distribution (`PosDistType`) determining how points are spatially distributed.
/// * `energy` - Energy distribution (`EnergyDistType`) describing energy values for the rays.
/// * `spect` - Spectral distribution (`SpecDistType`) defining wavelength properties of the rays.
/// * `reference_length` - A length scale used as a reference in calculations (`Length`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, EnsureValidated, JsonSchema)]
pub struct PointSrc {
    pos_dist: PosDistType,
    energy_dist: EnergyDistType,
    spect_dist: SpecDistType,
    #[schemars(with = "SiScalarSchema")]
    reference_length: validated_type!(Length, AllPositive && AllNormal),
    /// When each wavelength starts; all at once if missing.
    #[serde(default, skip_serializing_if = "SpectralPhase::is_zero")]
    spectral_phase: SpectralPhase,
}

impl PointSrc {
    /// Creates a new `PointSrc` with specified distributions and reference length.
    ///
    /// # Parameters
    ///
    /// * `pos` - Position distribution.
    /// * `energy` - Energy distribution.
    /// * `spect` - Spectral distribution.
    /// * `reference_length` - Reference length scale.
    ///
    /// # Returns
    ///
    /// A new instance of `PointSrc`.
    ///
    /// # Errors
    /// Returns an error if the validation of the reference length fails
    pub fn new(
        pos_dist: PosDistType,
        energy_dist: EnergyDistType,
        spect_dist: SpecDistType,
        reference_length: Length,
    ) -> OpmResult<Self> {
        Ok(Self {
            pos_dist,
            energy_dist,
            spect_dist,
            reference_length: validated!(reference_length, AllPositive && AllNormal)?,
            spectral_phase: SpectralPhase::default(),
        })
    }

    /// Returns a reference to the position distribution.
    #[must_use]
    pub const fn pos_dist(&self) -> &PosDistType {
        &self.pos_dist
    }

    /// Returns a reference to the energy distribution.
    #[must_use]
    pub const fn energy_dist(&self) -> &EnergyDistType {
        &self.energy_dist
    }

    /// Returns a reference to the spectral distribution.
    #[must_use]
    pub const fn spect_dist(&self) -> &SpecDistType {
        &self.spect_dist
    }

    /// Returns a reference to the spectral phase.
    #[must_use]
    pub const fn spectral_phase(&self) -> &SpectralPhase {
        &self.spectral_phase
    }

    /// Returns a reference to the reference length.
    #[must_use]
    pub const fn reference_length(&self) -> &Length {
        self.reference_length.get()
    }

    /// Returns a mutable reference to the position distribution.
    pub const fn pos_dist_mut(&mut self) -> &mut PosDistType {
        &mut self.pos_dist
    }

    /// Returns a mutable reference to the energy distribution.
    pub const fn energy_dist_mut(&mut self) -> &mut EnergyDistType {
        &mut self.energy_dist
    }

    /// Returns a mutable reference to the spectral distribution.
    pub const fn spect_dist_mut(&mut self) -> &mut SpecDistType {
        &mut self.spect_dist
    }

    /// Returns a mutable reference to the reference length.
    pub const fn reference_length_mut(
        &mut self,
    ) -> &mut validated_type!(Length, AllPositive && AllNormal) {
        &mut self.reference_length
    }

    /// Sets the position distribution.
    ///
    /// # Parameters
    ///
    /// * `pos` - New position distribution.
    ///
    /// # Side Effects
    ///
    /// Overwrites the current position distribution.
    pub const fn set_pos_dist(&mut self, pos_dist: PosDistType) {
        self.pos_dist = pos_dist;
    }

    /// Sets the energy distribution.
    ///
    /// # Parameters
    ///
    /// * `energy` - New energy distribution.
    ///
    /// # Side Effects
    ///
    /// Overwrites the current energy distribution.
    pub const fn set_energy_dist(&mut self, energy_dist: EnergyDistType) {
        self.energy_dist = energy_dist;
    }

    /// Sets the spectral distribution.
    ///
    /// # Parameters
    ///
    /// * `spect` - New spectral distribution.
    ///
    /// # Side Effects
    ///
    /// Overwrites the current spectral distribution.
    pub fn set_spect_dist(&mut self, spect_dist: SpecDistType) {
        self.spect_dist = spect_dist;
    }

    /// Sets the spectral phase.
    ///
    /// # Parameters
    ///
    /// * `spectral_phase` - New spectral phase.
    pub const fn set_spectral_phase(&mut self, spectral_phase: SpectralPhase) {
        self.spectral_phase = spectral_phase;
    }

    /// Sets the reference length.
    ///
    /// # Parameters
    ///
    /// * `ref_length` - New reference length.
    ///
    /// # Side Effects
    ///
    /// Overwrites the current reference length.
    ///
    /// # Errors
    /// Returns an error ofthe validation of the reference length fails
    pub fn set_reference_length(&mut self, ref_length: Length) -> OpmResult<()> {
        self.reference_length.set(ref_length)?;
        Ok(())
    }
}

impl Default for PointSrc {
    fn default() -> Self {
        Self {
            pos_dist: PosDistType::default(),
            energy_dist: EnergyDistType::default(),
            spect_dist: SpecDistType::default(),
            reference_length: validated!(meter!(1.), AllPositive && AllNormal).unwrap(),
            spectral_phase: SpectralPhase::default(),
        }
    }
}

#[derive(Copy, Clone, PartialEq, Debug, Eq)]
struct AngleBounds;

impl StaticBounds<Angle> for AngleBounds {
    fn min() -> Angle {
        degree!(0.0)
    }
    fn max() -> Angle {
        degree!(180.0)
    }
    fn inclusive() -> bool {
        false
    }
}
type ValidatedAngle = validated_type!(Angle, AllFinite && StaticInRange<Angle, AngleBounds>);
/// A ray source that emits rays from an image, with a defined cone angle per pixel.
///
/// `ImageSrc` is used to simulate image-based light sources in optical setups.
/// It emits rays from an image plane, where each pixel launches rays within a
/// defined cone angle. This is particularly useful for visualizing image formation,
/// focus planes, or blur depending on the optical system.
///
/// # Fields
/// - `file_path`: Path to the input image file.
/// - `pixel_size`: Size of each pixel on the image plane (usually in millimeters).
/// - `total_energy`: Total energy emitted by the source.
/// - `wave_length`: Wavelength of emitted light.
/// - `cone_angle`: Angular spread of rays emitted from each pixel.
///
#[derive(Debug, Clone, PartialEq, Serialize, EnsureValidated, JsonSchema)]
pub struct ImageSrc {
    /// path to the image file
    #[schemars(with = "PathBuf")]
    file_path: validated_type!(PathBuf, PathValid),
    /// x & y dimensions of the image
    #[schemars(with = "SiScalarSchema")]
    pixel_size: validated_type!(Length, AllPositive && AllNormal),
    /// total energy
    #[schemars(with = "SiScalarSchema")]
    total_energy: validated_type!(Energy, AllPositive && AllNormal),
    /// wavelength
    #[schemars(with = "SiScalarSchema")]
    wave_length: validated_type!(Length, AllPositive && AllNormal),
    /// cone angle of each point src per pixel
    #[schemars(with = "SiScalarSchema")]
    cone_angle: ValidatedAngle,
}
#[derive(Deserialize)]
struct NonValidatedImageSrc {
    pub file_path: PathBuf,
    pub pixel_size: Length,
    pub total_energy: Energy,
    pub wave_length: Length,
    pub cone_angle: Angle,
}
impl<'de> serde::Deserialize<'de> for ImageSrc {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        //deserialize non validated struct
        let helper = NonValidatedImageSrc::deserialize(deserializer)?;
        //get correct validators from default
        Self::new(
            helper.file_path,
            helper.pixel_size,
            helper.total_energy,
            helper.wave_length,
            helper.cone_angle,
        )
        .map_err(serde::de::Error::custom)
    }
}

// helper function to deserialize the correct StaticInRange validator
fn default_cone_angle() -> ValidatedAngle {
    validated!(
        degree!(5.0),
        AllFinite && StaticInRange::<Angle, AngleBounds>::default()
    )
    .unwrap()
}

// helper function to deserialize the correct PathValid validator
fn default_file_path() -> validated_type!(PathBuf, PathValid) {
    validated!(
        PathBuf::from("empty.jpg"),
        PathValid::new(Some(vec!["jpg", "bmp", "png"]))
    )
    .unwrap()
}

impl ImageSrc {
    /// Creates a new [`ImageSrc`] instance with the given configuration.
    ///
    /// # Parameters
    /// - `file_path`: Path to the source image.
    /// - `pixel_size`: Physical size of one image pixel.
    /// - `total_energy`: Total emitted energy.
    /// - `wave_length`: Wavelength of the emitted light.
    /// - `cone_angle`: Cone angle (angular divergence) of rays per pixel.
    ///
    /// # Returns
    /// A new [`ImageSrc`] instance.
    ///
    /// # Errors
    /// Returns in error if any of the input arguments are invalid
    pub fn new(
        file_path: PathBuf,
        pixel_size: Length,
        total_energy: Energy,
        wave_length: Length,
        cone_angle: Angle,
    ) -> OpmResult<Self> {
        let mut img_src = Self::default();
        img_src.set_file_path(file_path)?;
        img_src.set_pixel_size(pixel_size)?;
        img_src.set_energy(total_energy)?;
        img_src.set_wavelength(wave_length)?;
        img_src.set_cone_angle(cone_angle)?;
        Ok(img_src)
    }

    /// Returns a reference to the file path of the image source.
    #[must_use]
    pub const fn file_path(&self) -> &PathBuf {
        self.file_path.get()
    }

    /// Sets a new file path for the image source.
    ///
    /// # Parameters
    /// - `f_path`: New path to the image.
    ///
    /// # Errors
    /// Returns an error if validation fails
    pub fn set_file_path(&mut self, f_path: PathBuf) -> OpmResult<()> {
        self.file_path.set(f_path)?;
        Ok(())
    }

    /// Returns the pixel size in physical units.
    #[must_use]
    pub fn pixel_size(&self) -> Length {
        *self.pixel_size.get()
    }

    /// Sets the pixel size.
    ///
    /// # Parameters
    /// - `pixel_size`: New physical size of one pixel.
    ///
    /// # Errors
    /// Returns an error if validation fails
    pub fn set_pixel_size(&mut self, pixel_size: Length) -> OpmResult<()> {
        self.pixel_size.set(pixel_size)?;
        Ok(())
    }

    /// Returns the total energy of the source.
    #[must_use]
    pub fn energy(&self) -> Energy {
        *self.total_energy.get()
    }

    /// Sets the total energy emitted by the source.
    ///
    /// # Parameters
    /// - `energy`: New total energy.
    ///
    /// # Errors
    /// Returns an error if validation fails
    pub fn set_energy(&mut self, energy: Energy) -> OpmResult<()> {
        self.total_energy.set(energy)?;
        Ok(())
    }

    /// Returns the wavelength of the emitted rays.
    #[must_use]
    pub fn wavelength(&self) -> Length {
        *self.wave_length.get()
    }

    /// Sets the wavelength of the emitted rays.
    ///
    /// # Parameters
    /// - `wavelength`: New wavelength.
    ///
    /// # Errors
    /// Returns an error if validation fails
    pub fn set_wavelength(&mut self, wavelength: Length) -> OpmResult<()> {
        self.wave_length.set(wavelength)?;
        Ok(())
    }

    /// Returns the cone angle of the rays emitted from each pixel.
    #[must_use]
    pub fn cone_angle(&self) -> Angle {
        *self.cone_angle.get()
    }

    /// Sets the cone angle for the rays emitted from each pixel.
    ///
    /// # Parameters
    /// - `cone_angle`: New angular spread of rays.
    ///
    /// # Errors
    /// Returns an error if validation fails
    pub fn set_cone_angle(&mut self, cone_angle: Angle) -> OpmResult<()> {
        self.cone_angle.set(cone_angle)?;
        Ok(())
    }
}

impl Default for ImageSrc {
    /// Returns a default [`ImageSrc`] instance with placeholder values:
    ///
    /// - `file_path`: Empty [`PathBuf`].
    /// - `pixel_size`: 1 mm.
    /// - `total_energy`: 1 joule.
    /// - `wave_length`: 550 nm.
    /// - `cone_angle`: 5 degrees.
    ///
    /// These defaults are useful as initial placeholders for user interfaces
    /// or tests, but they should be replaced with actual data for simulations.
    fn default() -> Self {
        Self {
            file_path: default_file_path(),
            pixel_size: validated!(nanometer!(5860.), AllPositive && AllNormal).unwrap(),
            total_energy: validated!(joule!(0.1), AllPositive && AllNormal).unwrap(),
            wave_length: validated!(nanometer!(1054.0), AllPositive && AllNormal).unwrap(),
            cone_angle: default_cone_angle(),
        }
    }
}

impl Default for RayDataSource {
    fn default() -> Self {
        Self::Collimated(CollimatedSrc::default())
    }
}
impl RayDataSource {
    /// Returns whether the rays of this source sample a distribution of its energy, as the rays
    /// of all but raw sources do: each gets the value of the distribution where it lies, and an
    /// analysis spreads the energy over the area each ray stands for (see
    /// [`Rays::spread_energy_over_cells`]). Raw rays carry the energies they were given.
    #[must_use]
    pub const fn samples_its_energy(&self) -> bool {
        !matches!(self, Self::Raw(_))
    }
    /// Create [`Rays`] from the builder definition.
    ///
    /// # Errors
    /// This function will return an error if the concrete implementation of the builder fails.
    pub fn build(self) -> OpmResult<Rays> {
        match self {
            Self::Raw(rays) => Ok(rays),
            Self::Collimated(collimated_src) => {
                let rays = Rays::new_collimated_with_spectrum(
                    collimated_src.spect_dist().generate(),
                    collimated_src.spectral_phase(),
                    collimated_src.energy_dist().generate(),
                    collimated_src.pos_dist().generate(),
                )?;
                Ok(rays)
            }
            Self::PointSrc(point_src) => {
                let rays = Rays::new_point_src_with_spectrum(
                    point_src.spect_dist().generate(),
                    point_src.spectral_phase(),
                    point_src.energy_dist().generate(),
                    point_src.pos_dist().generate(),
                    *point_src.reference_length(),
                )?;
                Ok(rays)
            }
            Self::Image(image_src) => Ok(Rays::from_image(
                image_src.file_path.get(),
                *image_src.pixel_size.get(),
                *image_src.total_energy.get(),
                *image_src.wave_length.get(),
                *image_src.cone_angle.get(),
            )?),
        }
    }

    /// Returns the wavelengths this source emits, without building its rays.
    ///
    /// # Returns
    ///
    /// The wavelengths its spectrum is sampled at, the one wavelength of an image, or the distinct
    /// wavelengths of the valid raw rays.
    ///
    /// # Errors
    ///
    /// This function returns an error if the spectrum cannot be sampled.
    pub fn wavelengths(&self) -> OpmResult<Vec<Length>> {
        let spectrum = match self {
            Self::Collimated(collimated_src) => collimated_src.spect_dist(),
            Self::PointSrc(point_src) => point_src.spect_dist(),
            Self::Image(image_src) => return Ok(vec![image_src.wavelength()]),
            Self::Raw(rays) => return rays.get_unique_wavelengths(true),
        };
        Ok(spectrum
            .generate()
            .generate()?
            .into_iter()
            .map(|(wavelength, _)| wavelength)
            .collect())
    }

    /// Returns the energy-weighted mean wavelength of the rays this source builds, without
    /// building them.
    ///
    /// It is the wavelength a source without an alignment wavelength places its optical axis at
    /// (see [`Rays::central_wavelength`]).
    ///
    /// # Returns
    ///
    /// The mean of the spectrum's samples weighted by their shares, the one wavelength of an
    /// image, or the central wavelength of raw rays.
    ///
    /// # Errors
    ///
    /// This function returns an error if the spectrum cannot be sampled, or if raw rays hold no
    /// ray.
    pub fn central_wavelength(&self) -> OpmResult<Length> {
        let spectrum = match self {
            Self::Collimated(collimated_src) => collimated_src.spect_dist(),
            Self::PointSrc(point_src) => point_src.spect_dist(),
            Self::Image(image_src) => return Ok(image_src.wavelength()),
            Self::Raw(rays) => {
                return rays.central_wavelength().ok_or_else(|| {
                    OpossumError::Other("raw rays without a ray have no central wavelength".into())
                });
            }
        };
        Ok(central_wavelength(&spectrum.generate().generate()?))
    }

    /// Set the position distribution type for the ray source.
    ///
    /// This function sets the [`PosDistType`] on either a collimated or point source variant
    /// of the builder. It has no effect if the builder is in another variant (e.g., `Raw` or `Image`).
    ///
    /// # Parameters
    /// - `pos_dist_type`: The position distribution type to apply.
    ///
    pub const fn set_pos_dist(&mut self, pos_dist_type: PosDistType) {
        match self {
            Self::Collimated(collimated_src) => {
                collimated_src.set_pos_dist(pos_dist_type);
            }
            Self::PointSrc(point_src) => point_src.set_pos_dist(pos_dist_type),
            _ => {}
        }
    }
    /// Set the energy distribution type for the ray source.
    ///
    /// This function sets the [`EnergyDistType`] on either a collimated or point source variant
    /// of the builder. It has no effect if the builder is in another variant.
    ///
    /// # Parameters
    /// - `energy_dist_type`: The energy distribution type to apply.
    ///
    pub const fn set_energy_dist(&mut self, energy_dist_type: EnergyDistType) {
        match self {
            Self::Collimated(collimated_src) => {
                collimated_src.set_energy_dist(energy_dist_type);
            }
            Self::PointSrc(point_src) => point_src.set_energy_dist(energy_dist_type),
            _ => {}
        }
    }
    /// Set the spectral distribution type for the ray source.
    ///
    /// This function sets the [`SpecDistType`] on either a collimated or point source variant
    /// of the builder. It has no effect if the builder is in another variant.
    ///
    /// # Parameters
    /// - `spect_dist_type`: The spectral distribution type to apply.
    ///
    pub fn set_spectral_dist(&mut self, spect_dist_type: SpecDistType) {
        match self {
            Self::Collimated(collimated_src) => {
                collimated_src.set_spect_dist(spect_dist_type);
            }
            Self::PointSrc(point_src) => point_src.set_spect_dist(spect_dist_type),
            _ => {}
        }
    }
    /// Sets the spectral phase of a collimated or a point source. It has no effect on other sources,
    /// whose rays all start at once or carry their own times.
    ///
    /// # Parameters
    /// - `spectral_phase`: The spectral phase to apply.
    pub const fn set_spectral_phase(&mut self, spectral_phase: SpectralPhase) {
        match self {
            Self::Collimated(collimated_src) => collimated_src.set_spectral_phase(spectral_phase),
            Self::PointSrc(point_src) => point_src.set_spectral_phase(spectral_phase),
            _ => {}
        }
    }

    /// Get the position distribution type, if applicable.
    ///
    /// Returns the [`PosDistType`] used in the ray data builder,
    /// if the variant supports it. Available for collimated and point sources.
    ///
    /// Returns `None` if the builder is a variant without position distribution configuration (e.g., `Raw` or `Image`).
    ///
    /// # Returns
    /// - `Some(PosDistType)` if available.
    /// - `None` otherwise.
    #[must_use]
    pub const fn get_position_distribution_type(&self) -> Option<PosDistType> {
        match self {
            Self::Collimated(collimated_src) => Some(*collimated_src.pos_dist()),
            Self::PointSrc(point_src) => Some(*point_src.pos_dist()),
            Self::Raw(_) | Self::Image(_) => None,
        }
    }
    /// Get the energy distribution type, if applicable.
    ///
    /// Returns the [`EnergyDistType`] used in the ray data builder,
    /// if the variant supports it. Available for collimated and point sources.
    ///
    /// Returns `None` if the builder is a variant without energy distribution configuration (e.g., `Raw` or `Image`).
    ///
    /// # Returns
    /// - `Some(EnergyDistType)` if available.
    /// - `None` otherwise.
    #[must_use]
    pub const fn get_energy_distribution_type(&self) -> Option<EnergyDistType> {
        match self {
            Self::Collimated(collimated_src) => Some(*collimated_src.energy_dist()),
            Self::PointSrc(point_src) => Some(*point_src.energy_dist()),
            Self::Raw(_) | Self::Image(_) => None,
        }
    }

    /// Get the spectral distribution type, if applicable.
    ///
    /// Returns the [`SpecDistType`] used in the ray data builder,
    /// if the variant supports it. Available for collimated and point sources.
    ///
    /// Returns `None` if the builder is using a variant without spectral distribution configuration (e.g., `Raw` or `Image`).
    ///
    /// # Returns
    /// - `Some(SpecDistType)` if available.
    /// - `None` otherwise.
    #[must_use]
    pub fn get_spectral_distribution_type(&self) -> Option<SpecDistType> {
        match self {
            Self::Collimated(collimated_src) => Some(collimated_src.spect_dist().clone()),
            Self::PointSrc(point_src) => Some(point_src.spect_dist().clone()),
            Self::Raw(_) | Self::Image(_) => None,
        }
    }
    /// Returns the spectral phase of a collimated or a point source, or `None` for a source
    /// without one.
    #[must_use]
    pub const fn spectral_phase(&self) -> Option<&SpectralPhase> {
        match self {
            Self::Collimated(collimated_src) => Some(collimated_src.spectral_phase()),
            Self::PointSrc(point_src) => Some(point_src.spectral_phase()),
            Self::Raw(_) | Self::Image(_) => None,
        }
    }
}

impl std::fmt::Debug for RayDataSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Raw(r) => write!(f, "Raw({r})"),
            Self::Collimated(collimated_src) => {
                write!(
                    f,
                    "Collimated({:?}, {:?}, {:?})",
                    collimated_src.pos_dist(),
                    collimated_src.energy_dist(),
                    collimated_src.spect_dist()
                )
            }
            Self::PointSrc(point_src) => {
                write!(
                    f,
                    "PointSrc({:?}, {:?}, {:?}, {}m)",
                    point_src.pos_dist(),
                    point_src.energy_dist(),
                    point_src.spect_dist(),
                    point_src.reference_length().get::<meter>()
                )
            }
            Self::Image(image_src) => {
                write!(
                    f,
                    "Image field({:?}, {:?}, {:?}, {:?}, {:?}",
                    image_src.file_path.get(),
                    image_src.pixel_size.get(),
                    image_src.total_energy.get(),
                    image_src.wave_length.get(),
                    image_src.cone_angle.get()
                )
            }
        }
    }
}

impl Display for RayDataSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Raw(r) => write!(f, "Raw({r})"),
            Self::Collimated(_) => {
                write!(f, "Collimated")
            }
            Self::PointSrc(_) => {
                write!(f, "Point source")
            }
            Self::Image(_) => {
                write!(f, "Image")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        distributions::{
            energy::General2DGaussian,
            position::Hexapolar,
            spectral::{
                Gaussian, LaserLines, NarrowbandPulse,
                temporal_envelope::{TempFlatTop, TempGaussian, TemporalEnvelope},
            },
        },
        generic_validators::{AllNormal, AllPositive, Validate},
        light::Ray,
        millimeter,
    };
    use approx::assert_relative_eq;
    use uom::si::{f64::Time, length::nanometer, time::picosecond};

    /// A spectral phase set on a collimated source reaches its rays: each starts with the group
    /// delay of its wavelength.
    #[test]
    fn a_collimated_source_sends_out_its_spectral_phase() -> OpmResult<()> {
        let lines = LaserLines::new(vec![(nanometer!(1050.0), 1.0), (nanometer!(1058.0), 1.0)])?;
        let mut source = CollimatedSrc::default();
        source.set_spect_dist(lines.into());
        let ps = Time::new::<picosecond>(1.0);
        let phase = SpectralPhase::new(ps * ps * 0.5, ps * ps * ps * 0.0)?;
        source.set_spectral_phase(phase.clone());
        let source = RayDataSource::from(source);
        let reference = source.central_wavelength()?;
        let rays = source.build()?;
        assert!(rays.nr_of_rays(true) > 0);
        for ray in rays.iter() {
            let delay = phase.group_delay(ray.wavelength(), reference);
            assert!(delay.value != 0.0);
            assert_eq!(ray.time(), delay);
        }
        Ok(())
    }
    fn get_length(src: &PointSrc) -> Length {
        *src.reference_length()
    }

    #[test]
    fn default_reference_length_is_valid_and_one_meter() {
        let src = PointSrc::default();
        let len = get_length(&src);

        assert_eq!(len, meter!(1.0));

        assert!(
            AllPositive::validate(&AllPositive, &len).is_ok(),
            "Default must be positive"
        );
        assert!(
            AllNormal::validate(&AllNormal, &len).is_ok(),
            "Default must be finite & normal"
        );

        let validated_value = validated!(len, AllPositive && AllNormal);
        assert!(
            validated_value.is_ok(),
            "Default length must satisfy AllPositive && AllNormal"
        );
    }

    #[test]
    fn set_reference_length_to_valid_positive_value_succeeds() {
        let mut src = PointSrc::default();

        let res = src.set_reference_length(meter!(2.5));

        assert!(
            res.is_ok(),
            "Setting a positive, finite length should succeed"
        );
        assert_eq!(get_length(&src), meter!(2.5));
    }

    #[test]
    fn set_reference_length_to_zero_fails_if_zero_is_not_allowed() {
        let mut src = PointSrc::default();

        let res = src.set_reference_length(meter!(0.0));
        assert!(
            res.is_err(),
            "Zero length should be rejected by AllNormal validator"
        );
    }

    #[test]
    fn set_reference_length_to_negative_value_fails() {
        let mut src = PointSrc::default();

        let res = src.set_reference_length(meter!(-1.0));
        assert!(res.is_err(), "Negative length should be rejected");

        if let Err(OpossumError::Other(msg)) = res {
            assert!(
                msg.contains("positive") || msg.contains("negative"),
                "Error message should mention positivity: {}",
                msg
            );
        }
    }

    #[test]
    fn set_reference_length_to_nan_or_infinite_fails() {
        let mut src = PointSrc::default();

        // NaN
        let res_nan = src.set_reference_length(meter!(f64::NAN));
        assert!(res_nan.is_err(), "NaN should be rejected by AllNormal");

        // +Inf
        let res_inf = src.set_reference_length(meter!(f64::INFINITY));
        assert!(res_inf.is_err(), "Infinity should be rejected by AllNormal");

        // -Inf
        let res_neg_inf = src.set_reference_length(meter!(f64::NEG_INFINITY));
        assert!(res_neg_inf.is_err(), "Negative infinity should be rejected");
    }

    #[test]
    fn validator_combination_is_stable() {
        let value = meter!(1.0);
        let v = validated!(value, AllPositive && AllNormal);
        assert!(
            v.is_ok(),
            "Validator combination for reference_length should remain AllPositive && AllNormal"
        );
    }

    /// An image shines its one wavelength; raw rays count only the wavelengths of valid rays.
    #[test]
    fn the_wavelengths_of_an_image_and_of_raw_rays() -> OpmResult<()> {
        let image = RayDataSource::Image(ImageSrc::default());
        assert_eq!(image.wavelengths()?, vec![ImageSrc::default().wavelength()]);

        let mut rays = Rays::default();
        for nm in [1000.0, 500.0, 1000.0, 700.0] {
            rays.add_ray(crate::light::Ray::new_collimated(
                meter!(0.0, 0.0, 0.0),
                nanometer!(nm),
                joule!(1.0),
            )?);
        }
        let mut stopped = crate::light::Ray::new_collimated(
            meter!(0.0, 0.0, 0.0),
            nanometer!(300.0),
            joule!(1.0),
        )?;
        stopped.set_invalid();
        rays.add_ray(stopped);
        assert_eq!(
            RayDataSource::Raw(rays).wavelengths()?,
            vec![nanometer!(500.0), nanometer!(700.0), nanometer!(1000.0)]
        );
        Ok(())
    }

    /// Read from the spectrum, the central wavelength of a collimated or point source is the one
    /// its built rays have, also where the energy is spread unevenly over the cross section.
    #[test]
    fn the_central_wavelength_is_that_of_the_built_rays() -> OpmResult<()> {
        let gaussian = Gaussian::new(
            (nanometer!(1000.0), nanometer!(1100.0)),
            50,
            nanometer!(1030.0),
            nanometer!(20.0),
            1.0,
        )?;
        let lines = LaserLines::new(vec![(nanometer!(500.0), 1.0), (nanometer!(800.0), 3.0)])?;
        let energy = EnergyDistType::General2DGaussian(General2DGaussian::default());
        for spectrum in [SpecDistType::from(gaussian), lines.into()] {
            let pos_dist = PosDistType::from(Hexapolar::new(millimeter!(1.0), 3)?);
            let collimated = RayDataSource::Collimated(CollimatedSrc::new(
                pos_dist,
                energy.clone(),
                spectrum.clone(),
            ));
            let point = RayDataSource::PointSrc(PointSrc::new(
                pos_dist,
                energy.clone(),
                spectrum,
                meter!(1.0),
            )?);
            for source in [collimated, point] {
                let built = source.clone().build()?.central_wavelength();
                assert_relative_eq!(
                    source.central_wavelength()?.get::<nanometer>(),
                    built.map_or(f64::NAN, |wavelength| wavelength.get::<nanometer>()),
                    epsilon = 1e-9
                );
            }
        }
        Ok(())
    }

    /// An image has its one wavelength; raw rays have theirs, and none without a ray.
    #[test]
    fn the_central_wavelength_of_an_image_and_of_raw_rays() -> OpmResult<()> {
        let image = RayDataSource::Image(ImageSrc::default());
        assert_eq!(
            image.central_wavelength()?,
            ImageSrc::default().wavelength()
        );

        let mut rays = Rays::default();
        for (nm, energy) in [(1000.0, 1.0), (500.0, 3.0)] {
            rays.add_ray(crate::light::Ray::new_collimated(
                meter!(0.0, 0.0, 0.0),
                nanometer!(nm),
                joule!(energy),
            )?);
        }
        assert_relative_eq!(
            RayDataSource::Raw(rays)
                .central_wavelength()?
                .get::<nanometer>(),
            625.0,
            epsilon = 1e-9
        );
        assert!(
            RayDataSource::Raw(Rays::default())
                .central_wavelength()
                .is_err()
        );
        Ok(())
    }

    /// A spectral phase of `gdd` ps² and no third order.
    fn phase(gdd: f64) -> OpmResult<SpectralPhase> {
        let ps = Time::new::<picosecond>(1.0);
        SpectralPhase::new(ps * ps * gdd, ps * ps * ps * 0.0)
    }
    /// A Gaussian spectrum of 9 wavelengths around 800 nm.
    fn broad_spectrum() -> OpmResult<SpecDistType> {
        Ok(SpecDistType::from(Gaussian::new(
            (nanometer!(760.0), nanometer!(840.0)),
            9,
            nanometer!(800.0),
            nanometer!(30.0),
            1.0,
        )?))
    }
    /// A collimated and a point source with 7 positions, the given spectrum and spectral phase.
    fn sources_with(
        spectrum: &SpecDistType,
        spectral_phase: &SpectralPhase,
    ) -> OpmResult<[RayDataSource; 2]> {
        let pos_dist = PosDistType::from(Hexapolar::new(millimeter!(1.0), 1)?);
        let energy = EnergyDistType::General2DGaussian(General2DGaussian::default());
        let mut collimated = CollimatedSrc::new(pos_dist, energy.clone(), spectrum.clone());
        collimated.spectral_phase = spectral_phase.clone();
        let mut point = PointSrc::new(pos_dist, energy, spectrum.clone(), meter!(1.0))?;
        point.spectral_phase = spectral_phase.clone();
        Ok([collimated.into(), point.into()])
    }
    /// A collimated and a point source take a spectral phase and keep it when their spectrum changes;
    /// an image has none.
    #[test]
    fn a_source_with_a_spectrum_takes_a_spectral_phase() -> OpmResult<()> {
        let ps = Time::new::<picosecond>(1.0);
        let phase = SpectralPhase::new(ps * ps * 0.2, ps * ps * ps * 0.01)?;
        for mut source in sources_with(&SpecDistType::default(), &SpectralPhase::default())? {
            assert_eq!(source.spectral_phase(), Some(&SpectralPhase::default()));
            source.set_spectral_phase(phase.clone());
            assert_eq!(source.spectral_phase(), Some(&phase));
            source.set_spectral_dist(broad_spectrum()?);
            assert_eq!(source.spectral_phase(), Some(&phase));
        }
        let mut image = RayDataSource::from(ImageSrc::default());
        image.set_spectral_phase(phase);
        assert_eq!(image.spectral_phase(), None);
        Ok(())
    }
    /// Without a phase every ray starts at time zero and with no optical path, as before sources
    /// had a phase.
    #[test]
    fn a_source_without_a_phase_starts_all_rays_at_once() -> OpmResult<()> {
        for source in sources_with(&broad_spectrum()?, &SpectralPhase::default())? {
            let rays = source.build()?;
            assert_eq!(rays.iter().count(), 7 * 9);
            assert!(rays.iter().all(|ray| ray.time().value == 0.0));
            assert!(rays.iter().all(|ray| ray.path_length().value == 0.0));
        }
        Ok(())
    }
    /// A narrowband pulse repeats every ray of its line at each time of its envelope and splits
    /// its energy among them.
    #[test]
    fn a_narrowband_pulse_multiplies_the_rays_and_keeps_the_energy() -> OpmResult<()> {
        let line = SpecDistType::from(LaserLines::new(vec![(nanometer!(1064.0), 1.0)])?);
        let envelopes = [
            TemporalEnvelope::Gaussian(TempGaussian::new(Time::new::<picosecond>(200.0), 1.0, 7)?),
            TemporalEnvelope::FlatTop(TempFlatTop::new(Time::new::<picosecond>(300.0), 4)?),
        ];
        for (envelope, n) in envelopes.iter().zip([7, 4]) {
            let pulse =
                SpecDistType::from(NarrowbandPulse::new(nanometer!(1064.0), envelope.clone())?);
            let pulses = sources_with(&pulse, &SpectralPhase::default())?;
            let lines = sources_with(&line, &SpectralPhase::default())?;
            for (pulse, line) in pulses.into_iter().zip(lines) {
                let (rays, line) = (pulse.build()?, line.build()?);
                assert_eq!(rays.iter().count(), n * line.iter().count());
                assert_relative_eq!(
                    rays.total_energy().value,
                    line.total_energy().value,
                    max_relative = 1e-12
                );
                for (ray, (time, _)) in rays.iter().zip(envelope.samples().iter().cycle()) {
                    assert_eq!(ray.time(), *time);
                }
            }
        }
        Ok(())
    }
    /// A spectral phase adds no rays; each wavelength starts at its group delay relative to the
    /// central wavelength, so the RMS duration is |GDD| times the RMS bandwidth in angular
    /// frequency.
    #[test]
    fn a_spectral_phase_gives_each_wavelength_its_group_delay() -> OpmResult<()> {
        let gdd = 5e-24;
        let phase = phase(5.0)?;
        let spectrum = broad_spectrum()?;
        let sources = sources_with(&spectrum, &phase)?;
        let without = sources_with(&spectrum, &SpectralPhase::default())?;
        for (source, without) in sources.into_iter().zip(without) {
            let reference = source.central_wavelength()?;
            let rays = source.build()?;
            assert_eq!(rays.iter().count(), without.build()?.iter().count());
            for ray in rays.iter() {
                assert_eq!(ray.time(), phase.group_delay(ray.wavelength(), reference));
            }
            let longest = rays
                .iter()
                .max_by(|a, b| a.wavelength().value.total_cmp(&b.wavelength().value))
                .ok_or_else(|| OpossumError::Other("no ray".into()))?;
            assert!(rays.iter().all(|ray| longest.time() <= ray.time()));

            let energy = rays.total_energy().value;
            let mean = |f: &dyn Fn(&Ray) -> f64| {
                rays.iter()
                    .map(|ray| f(ray) * ray.energy().value)
                    .sum::<f64>()
                    / energy
            };
            let omega =
                |ray: &Ray| 2.0 * std::f64::consts::PI * 299_792_458.0 / ray.wavelength().value;
            let (t0, w0) = (mean(&|ray| ray.time().value), mean(&omega));
            let rms_t = mean(&|ray| (ray.time().value - t0).powi(2)).sqrt();
            let rms_w = mean(&|ray| (omega(ray) - w0).powi(2)).sqrt();
            assert_relative_eq!(rms_t, gdd * rms_w, epsilon = 0.0, max_relative = 1e-9);
        }
        Ok(())
    }
    /// The phase φ = ω·L/c a source gives its rays through their optical path L has the group
    /// delay as its slope: for a pure GDD the group delay is linear in ω, so the slope between two
    /// neighboring wavelengths equals the mean of their start times.
    #[test]
    fn a_spectral_phase_gives_each_wavelength_the_phase_of_its_group_delay() -> OpmResult<()> {
        for source in sources_with(&broad_spectrum()?, &phase(5.0)?)? {
            let rays = source.build()?;
            let phase_of = |ray: &Ray| {
                let omega = 2.0 * std::f64::consts::PI * 299_792_458.0 / ray.wavelength().value;
                (omega, omega * ray.path_length().value / 299_792_458.0)
            };
            let first_position: Vec<&Ray> = rays.iter().take(9).collect();
            assert!(
                first_position
                    .iter()
                    .any(|ray| ray.path_length().value != 0.0)
            );
            for pair in first_position.windows(2) {
                let ((w1, phi1), (w2, phi2)) = (phase_of(pair[0]), phase_of(pair[1]));
                assert_relative_eq!(
                    (phi2 - phi1) / (w2 - w1),
                    0.5 * (pair[0].time().value + pair[1].time().value),
                    epsilon = 0.0,
                    max_relative = 1e-6
                );
            }
        }
        Ok(())
    }
    /// Each ray knows the bundle its source built, its beamlet, the position it starts at, and its
    /// sample in that beamlet: the index of its wavelength or, for a narrowband pulse, of its
    /// moment in the envelope. The sources build the rays of a position one after the other,
    /// sample by sample.
    #[test]
    fn each_ray_knows_its_beamlet_and_its_sample() -> OpmResult<()> {
        let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 4)?;
        let pulse = SpecDistType::from(NarrowbandPulse::new(
            nanometer!(1064.0),
            TemporalEnvelope::FlatTop(envelope),
        )?);
        for (spectrum, samples) in [(broad_spectrum()?, 9), (pulse, 4)] {
            for source in sources_with(&spectrum, &SpectralPhase::default())? {
                let rays = source.build()?;
                assert_eq!(rays.iter().count(), 7 * samples);
                let bundle = rays
                    .iter()
                    .next()
                    .and_then(Ray::source_sample)
                    .map(|t| t.bundle);
                for (index, ray) in rays.iter().enumerate() {
                    let tag = ray
                        .source_sample()
                        .ok_or_else(|| OpossumError::Other("no source sample".into()))?;
                    assert_eq!(Some(tag.bundle), bundle);
                    assert_eq!(
                        (tag.beamlet as usize, tag.sample as usize),
                        (index / samples, index % samples)
                    );
                }
            }
        }
        Ok(())
    }
    /// A source without a phase writes none, so existing files stay as they are; a phase and a
    /// narrowband pulse are kept.
    #[test]
    fn the_pulse_is_kept_in_a_file_and_absent_means_no_phase() -> OpmResult<()> {
        let to_ron = |src: &CollimatedSrc| {
            ron::to_string(src).map_err(|e| OpossumError::Other(e.to_string()))
        };
        let from_ron = |ron: &str| {
            ron::from_str::<CollimatedSrc>(ron).map_err(|e| OpossumError::Other(e.to_string()))
        };
        let plain = CollimatedSrc::default();
        let written = to_ron(&plain)?;
        assert!(!written.contains("spectral_phase"), "{written}");
        assert_eq!(from_ron(&written)?, plain);

        let mut chirped = CollimatedSrc::default();
        chirped.spectral_phase = phase(2.0)?;
        assert_eq!(from_ron(&to_ron(&chirped)?)?, chirped);

        let mut pulsed = CollimatedSrc::default();
        pulsed.spect_dist = NarrowbandPulse::default().into();
        assert_eq!(from_ron(&to_ron(&pulsed)?)?, pulsed);
        Ok(())
    }
}
