#![warn(missing_docs)]
//! Gain computed from the spectroscopy of the medium: an absolute population of excited ions and
//! cross sections over the wavelength.
//!
//! Where [`MonochromaticSmallSignalGain`](super::MonochromaticSmallSignalGain) carries one gain
//! coefficient, this model takes the emission and absorption cross sections, the dopant density
//! from the [`SpectroscopicProperties`] of the material, and an absolute density `N₂` of excited
//! ions. A ray of the wavelength `λ` gains per length
//!
//! `g(λ) = σ_e(λ)·N₂ − σ_a(λ)·(N_tot − N₂)`,
//!
//! so rays of different color gain differently (gain narrowing), and an unpumped medium with
//! reabsorption attenuates.
//!
//! **How strongly the medium is inverted** is stated as one number for the whole pump shape, an
//! [`InversionLevel`]: the small-signal gain of one pass along the crystal axis, or the energy
//! stored in the medium. From it the model derives the density `N₂,max` of excited ions where the
//! pump reaches its peak; `N₂ = N₂,max · β` in every cell, with `β` the normalized shape of the
//! pump. A level that would need more excited ions than the medium is doped with, or fewer than
//! none, is an error.
//!
//! **The light depletes the medium.** What a pass extracts is missing for the light behind it and
//! for later passes; what the ions absorb excites them. How the rays of a pass share the ions is
//! described in `depletion`. The depletion can be turned off, and the model then gives the
//! small-signal gain at any energy, to compare the two. The ghosts of a ghost focus analysis never
//! deplete the medium and gain from the inversion the pump left. Where the medium amplifies, that is
//! the most they can find; where it absorbs, the main beam bleaches it, and they may find more.
//!
//! **The excited ions decay.** The level states the inversion the first light finds. Whenever light
//! arrives later than any before, by `Δt`, the share `exp(−Δt/τ_f)` of the excited ions is left
//! everywhere in the medium, with the fluorescence lifetime `τ_f` of the material. That holds between
//! two passes and within one. With the depletion turned off nothing decays.

use super::{
    depletion::{Interaction, Pass},
    extraction::Extraction,
    inversion_field::{CellIndex, Inversion, InversionField},
    inversion_summary::{AxisSummary, InversionSummary},
    medium_grid::MediumGrid,
    pass_warning::{MIN_RAYS_PER_CELL, PassWarning},
    population::Population,
    pump_source::{AnalyticPump, PumpSource},
    scenario::PumpConfig,
};
use crate::{
    absorption::absorption_model::AbsorptionModel,
    error::{OpmResult, OpossumError},
    generic_validators::{AllFinite, AllNormal, AllPositive},
    geometry::body::Body,
    light::{Rays, Spectrum},
    material::{Material, SpectroscopicProperties, spectroscopic::CrossSections},
    utils::{default_from_name::DefaultFromName, physical_constants::photon_energy, to_f64},
    validated,
};
use num_traits::Zero;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{f64::consts::FRAC_PI_4, fmt::Display};
use strum::EnumIter;
use uom::si::{
    energy::joule,
    f64::{Area, Energy, Length, Volume, VolumetricNumberDensity},
    length::nanometer,
    volumetric_number_density::per_cubic_meter,
};
use utoipa::ToSchema;

/// How strongly the medium is inverted, stated as one number for the whole pump shape.
///
/// See the [module documentation](self) for how the density of excited ions follows from it.
#[derive(Serialize, Deserialize, ToSchema, Debug, Clone, Copy, PartialEq, EnumIter, JsonSchema)]
pub enum InversionLevel {
    /// The small-signal gain `G₀` of one pass along the crystal axis at the reference wavelength:
    /// through the middle of the aperture, along the local z axis, from the front to the rear face.
    /// It follows from `ln G₀ = (σ_e + σ_a)·N₂,max·∫β ds − σ_a·N_tot·L`.
    AxialGain(f64),
    /// The energy stored in the excited ions of the whole medium, `E = hν·N₂,max·∫β dV`, with `hν`
    /// the photon energy at the reference wavelength.
    StoredEnergy {
        /// The stored energy.
        #[schema(value_type = f64)]
        #[schemars(with = "f64")]
        energy: Energy,
    },
}
impl Display for InversionLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AxialGain(_) => write!(f, "Axial gain"),
            Self::StoredEnergy { .. } => write!(f, "Stored energy"),
        }
    }
}
impl DefaultFromName for InversionLevel {}
impl InversionLevel {
    /// Return the level of the same kind as this one that states the inversion of the given
    /// summary, so that a user can change the kind and keep the inversion.
    ///
    /// # Arguments
    ///
    /// * `summary` - what the inversion amounts to now, if that is known.
    ///
    /// # Returns
    ///
    /// The level. Without an inversion to restate, which is also the case in a medium without
    /// excited ions, it is a gain of one or no stored energy.
    #[must_use]
    pub fn restating(self, summary: Option<&InversionSummary>) -> Self {
        let inverted = summary.filter(|s| s.peak_density > VolumetricNumberDensity::zero());
        match self {
            Self::AxialGain(_) => {
                Self::AxialGain(inverted.and_then(|s| s.axis).map_or(1.0, |axis| axis.gain))
            }
            Self::StoredEnergy { .. } => Self::StoredEnergy {
                energy: inverted.map_or_else(Energy::zero, |s| s.stored_energy),
            },
        }
    }
}

/// Deserialization shim for [`SpectralGain`].
///
/// It lets the values read from an `.opm` file run through the very same validation as ones passed
/// to [`SpectralGain::new`]. Same pattern as [`ConstGain`](super::ConstGain).
#[derive(Deserialize, JsonSchema)]
struct NonValidatedSpectralGain {
    level: InversionLevel,
    #[schemars(with = "Option<f64>")]
    reference_wavelength: Option<Length>,
    #[serde(default)]
    grid: MediumGrid,
    fluence_step: f64,
    depletion: bool,
    // Older files lack it, and it changes no result.
    #[serde(default)]
    inversion_maps: bool,
}
impl TryFrom<NonValidatedSpectralGain> for SpectralGain {
    type Error = String;
    fn try_from(helper: NonValidatedSpectralGain) -> Result<Self, Self::Error> {
        Self::new(
            helper.level,
            helper.reference_wavelength,
            helper.grid.cells(),
        )
        .and_then(|model| model.with_fluence_step(helper.fluence_step))
        .map(|model| {
            model
                .with_depletion(helper.depletion)
                .with_inversion_maps(helper.inversion_maps)
        })
        .map_err(|e| e.to_string())
    }
}

/// Parameters of a gain computed from the spectroscopy of the medium.
///
/// See the [module documentation](self) for what the model does.
#[derive(Serialize, Deserialize, ToSchema, Debug, Clone, Copy, PartialEq, JsonSchema)]
#[serde(try_from = "NonValidatedSpectralGain")]
pub struct SpectralGain {
    level: InversionLevel,
    #[schema(value_type = Option<f64>)]
    #[schemars(with = "Option<f64>")]
    reference_wavelength: Option<Length>,
    grid: MediumGrid,
    fluence_step: f64,
    depletion: bool,
    inversion_maps: bool,
}

impl Default for SpectralGain {
    /// A neutral spectral gain: a gain of one along the crystal axis at the peak of the emission
    /// cross section, on the default grid, in a medium the light depletes. On that grid, the fluence
    /// step of 1 % keeps the energy within about half a percent in one pass and 1.3 % over many.
    ///
    /// For a medium without reabsorption at that wavelength this means no excited ions, so picking
    /// the model changes no result until a level is dialed in.
    fn default() -> Self {
        Self {
            level: InversionLevel::AxialGain(1.0),
            reference_wavelength: None,
            grid: MediumGrid::default(),
            fluence_step: 0.01,
            depletion: true,
            inversion_maps: false,
        }
    }
}

impl SpectralGain {
    /// Create a new [`SpectralGain`] in a medium the light depletes, at the default fluence step.
    ///
    /// # Arguments
    ///
    /// * `level` - how strongly the medium is inverted.
    /// * `reference_wavelength` - the wavelength the level refers to, or `None` for the peak of
    ///   the emission cross section of the material.
    /// * `grid` - how many cells the medium is resolved into along the body's x, y and z axis.
    ///
    /// # Errors
    ///
    /// This function returns an error if the axial gain is not positive and finite, the stored
    /// energy is negative or not finite, the reference wavelength is not positive and finite, or a
    /// grid count is zero.
    pub fn new(
        level: InversionLevel,
        reference_wavelength: Option<Length>,
        grid: CellIndex,
    ) -> OpmResult<Self> {
        Self::default().with_inversion(level, reference_wavelength, grid)
    }
    /// Return this model with another inversion, and with all other settings as they are.
    ///
    /// # Arguments
    ///
    /// * `level`, `reference_wavelength`, `grid` - as for [`SpectralGain::new`].
    ///
    /// # Errors
    ///
    /// This function returns an error in the cases of [`SpectralGain::new`].
    pub fn with_inversion(
        self,
        level: InversionLevel,
        reference_wavelength: Option<Length>,
        grid: CellIndex,
    ) -> OpmResult<Self> {
        match level {
            InversionLevel::AxialGain(gain) => {
                validated!(gain, AllPositive && AllNormal)?;
            }
            InversionLevel::StoredEnergy { energy } => {
                validated!(energy, AllPositive && AllFinite)?;
            }
        }
        if let Some(wavelength) = reference_wavelength {
            validated!(wavelength, AllPositive && AllNormal)?;
        }
        Ok(Self {
            level,
            reference_wavelength,
            grid: MediumGrid::new(grid)?,
            ..self
        })
    }
    /// Return this model with another fluence step.
    ///
    /// # Arguments
    ///
    /// * `fluence_step` - how much light a cell sees before the medium is brought up to date, as a
    ///   share of the saturation fluence. The error of the extracted energy and the computing time
    ///   follow it: half the step, half the error, twice the time.
    ///
    /// # Errors
    ///
    /// This function returns an error if the fluence step does not lie between 0 and 1.
    pub fn with_fluence_step(self, fluence_step: f64) -> OpmResult<Self> {
        if !(fluence_step > 0.0 && fluence_step < 1.0) {
            return Err(OpossumError::Other(format!(
                "the fluence step must lie between 0 and 1 but is {fluence_step}"
            )));
        }
        Ok(Self {
            fluence_step,
            ..self
        })
    }
    /// Return this model with the depletion of the medium turned on or off.
    ///
    /// # Arguments
    ///
    /// * `depletion` - whether the light depletes the medium. If not, every pass finds the medium
    ///   as the pump left it.
    #[must_use]
    pub const fn with_depletion(self, depletion: bool) -> Self {
        Self { depletion, ..self }
    }
    /// Return this model with the maps of the inversion turned on or off.
    ///
    /// # Arguments
    ///
    /// * `inversion_maps` - whether the report of an analysis shows how the inversion is
    ///   distributed, before the first and after the last pass. This changes no result.
    #[must_use]
    pub const fn with_inversion_maps(self, inversion_maps: bool) -> Self {
        Self {
            inversion_maps,
            ..self
        }
    }
    /// Return how strongly the medium is inverted.
    #[must_use]
    pub const fn level(&self) -> InversionLevel {
        self.level
    }
    /// Return the wavelength the level refers to, or `None` for the peak of the emission cross
    /// section of the material.
    #[must_use]
    pub const fn reference_wavelength(&self) -> Option<Length> {
        self.reference_wavelength
    }
    /// Return how much light a cell sees before the medium is brought up to date, as a share of the
    /// saturation fluence.
    #[must_use]
    pub const fn fluence_step(&self) -> f64 {
        self.fluence_step
    }
    /// Return whether the light depletes the medium.
    #[must_use]
    pub const fn depletion(&self) -> bool {
        self.depletion
    }
    /// Return whether the report of an analysis shows maps of the inversion.
    #[must_use]
    pub const fn inversion_maps(&self) -> bool {
        self.inversion_maps
    }
    /// Return how many rays a beam needs on this grid for an energy within 1 %, if it fills a round
    /// aperture.
    ///
    /// Every cell the beam covers needs [`MIN_RAYS_PER_CELL`] rays that start at different points; the
    /// circle covers π/4 of the grid. A narrower beam needs fewer, in proportion to its area.
    ///
    /// # Returns
    ///
    /// The number of rays, or `None` if the light does not deplete the medium: any number is exact
    /// then.
    #[must_use]
    pub fn rays_for_round_beam(&self) -> Option<f64> {
        let (nx, ny, _) = self.grid();
        self.depletion
            .then(|| (MIN_RAYS_PER_CELL * to_f64(nx) * to_f64(ny) * FRAC_PI_4).ceil())
    }
    /// Return how many cells the medium is resolved into along the body's x, y and z axis.
    ///
    /// The shape of any pump, also a uniform one, is sampled onto it.
    #[must_use]
    pub const fn grid(&self) -> CellIndex {
        self.grid.cells()
    }
    /// Return the given material at the wavelength the level refers to.
    ///
    /// # Errors
    ///
    /// This function returns an error if no reference wavelength is set and the emission cross
    /// section of the material is zero everywhere, if the reference wavelength lies outside a cross
    /// section, or if both are zero there.
    fn reference_in<'a>(&self, material: LaserMaterial<'a>) -> OpmResult<Reference<'a>> {
        let name = material.name;
        let wavelength = self
            .reference_wavelength
            .or_else(|| {
                let emission = material.spectroscopy.emission_cross_section();
                emission.peak_wavelength()
            })
            .ok_or_else(|| {
                OpossumError::Other(format!(
                    "the emission cross section of material '{name}' is zero everywhere, so it \
                     has no peak to refer the inversion to"
                ))
            })?;
        let sections = material.cross_sections(wavelength)?;
        if sections.total() <= Area::zero() {
            return Err(OpossumError::Other(format!(
                "both cross sections of material '{name}' are zero at {:.1} nm, so no inversion \
                 can be referred to that wavelength",
                wavelength.get::<nanometer>()
            )));
        }
        Ok(Reference {
            material,
            wavelength,
            sections,
        })
    }
    /// Return the density of excited ions where the pump shape reaches `β = 1`.
    ///
    /// # Arguments
    ///
    /// * `shape` - the normalized pump shape `β`, laid out over the body.
    /// * `body` - the medium.
    /// * `reference` - its material at the wavelength the level refers to.
    ///
    /// # Errors
    ///
    /// This function returns an error if the pump does not reach what the level refers to (the
    /// crystal axis or the medium), or if the level would need fewer excited ions than none or more
    /// than the medium is doped with. The last message states the largest level possible.
    fn peak_density(
        &self,
        shape: &InversionField,
        body: &dyn Body,
        reference: &Reference<'_>,
    ) -> OpmResult<VolumetricNumberDensity> {
        let name = reference.material.name;
        let doped = reference.material.spectroscopy.dopant_density();
        match self.level {
            InversionLevel::AxialGain(gain) => {
                let (beta_length, length) = shape.along_axis(body)?;
                if beta_length <= Length::zero() {
                    return Err(OpossumError::Other(
                        "the pump does not reach the crystal axis, so an axial gain cannot set the \
                         inversion; state the stored energy instead"
                            .into(),
                    ));
                }
                let sections = reference.sections;
                let unpumped = sections.gain_exponent(Length::zero(), length, doped);
                let peak = VolumetricNumberDensity::new::<per_cubic_meter>(
                    ((gain.ln() - unpumped) / (sections.total() * beta_length)).value,
                );
                if peak < VolumetricNumberDensity::zero() {
                    return Err(OpossumError::Other(format!(
                        "an axial gain of {gain} is less than the unpumped medium transmits along \
                         its axis, {:.6}",
                        unpumped.exp()
                    )));
                }
                if peak > doped {
                    return Err(OpossumError::Other(format!(
                        "an axial gain of {gain} needs {:.0} % of the dopant ions of material \
                         '{name}' excited; with all of them excited the gain along the axis is \
                         {:.4}",
                        100.0 * (peak / doped).value,
                        sections.gain_exponent(beta_length, length, doped).exp()
                    )));
                }
                Ok(peak)
            }
            InversionLevel::StoredEnergy { energy } => {
                let photon = photon_energy(reference.wavelength);
                let volume = shape.volume_integral();
                if volume <= Volume::zero() {
                    return Err(OpossumError::Other(
                        "the pump excites no part of the medium, so no energy can be stored in it"
                            .into(),
                    ));
                }
                let peak = VolumetricNumberDensity::new::<per_cubic_meter>(
                    ((energy / photon) / volume).value,
                );
                if peak > doped {
                    return Err(OpossumError::Other(format!(
                        "a stored energy of {:.4} J needs {:.0} % of the dopant ions of material \
                         '{name}' excited; with all of them excited the medium stores {:.4} J",
                        energy.get::<joule>(),
                        100.0 * (peak / doped).value,
                        (photon * doped * volume).get::<joule>()
                    )));
                }
                Ok(peak)
            }
        }
    }
    /// Lay out the model's grid over the medium, fill it with the pump shape and derive from the
    /// inversion level what that shape amounts to.
    ///
    /// An unpumped medium holds no excited ions, whatever the level says.
    ///
    /// # Arguments
    ///
    /// * `body` - the medium.
    /// * `config` - the operating point, whose pump shapes the inversion.
    /// * `lay_grid` - lays an unpumped grid of the given size over the medium.
    ///
    /// # Returns
    ///
    /// The normalized pump shape `β` and the summary of the inversion. That states the density of
    /// excited ions where `β = 1`.
    ///
    /// # Errors
    ///
    /// This function returns an error if the medium has no spectroscopic properties, the level
    /// cannot refer to them (see [`Self::reference_in`]) or cannot be reached (see
    /// [`Self::peak_density`]), or the grid cannot be laid over the medium.
    fn populate(
        &self,
        body: &dyn Body,
        config: &PumpConfig,
        lay_grid: &dyn Fn(CellIndex) -> OpmResult<InversionField>,
    ) -> OpmResult<(InversionField, InversionSummary)> {
        let reference = self.reference_in(LaserMaterial::of(body.material())?)?;
        let mut shape = lay_grid(self.grid())?;
        let pump = match config.pump() {
            PumpSource::Unpumped => None,
            // a uniform pump is the shaped one that is flat both ways
            PumpSource::Const => Some(AnalyticPump::default()),
            PumpSource::Analytic(pump) => Some(pump),
        };
        let peak = if let Some(pump) = pump {
            pump.deposit_shape(&mut shape)?;
            self.peak_density(&shape, body, &reference)?
        } else {
            VolumetricNumberDensity::zero()
        };
        let summary = reference.summarize(&shape, body, peak)?;
        Ok((shape, summary))
    }
}

/// The material filling a medium, with the spectroscopic properties the model computes from.
#[derive(Clone, Copy)]
struct LaserMaterial<'a> {
    /// Its name, for the error messages.
    name: &'a str,
    spectroscopy: &'a SpectroscopicProperties,
}
impl<'a> LaserMaterial<'a> {
    /// Return the given material of a medium as a laser material.
    ///
    /// # Errors
    ///
    /// This function returns an error if the medium holds no single material or its material has no
    /// spectroscopic properties.
    fn of(material: Option<&'a Material>) -> OpmResult<Self> {
        let material = material.ok_or_else(|| {
            OpossumError::Other("the medium holds no single material to amplify in".into())
        })?;
        let name = material.name();
        let spectroscopy = material.spectroscopic.as_ref().ok_or_else(|| {
            OpossumError::Other(format!(
                "material '{name}' has no spectroscopic properties, which the spectral gain needs"
            ))
        })?;
        Ok(Self { name, spectroscopy })
    }
    /// Return the cross sections at a wavelength.
    ///
    /// # Errors
    ///
    /// This function returns an error, naming the material, if the wavelength lies outside either
    /// table.
    fn cross_sections(&self, wavelength: Length) -> OpmResult<CrossSections> {
        self.spectroscopy
            .cross_sections(wavelength)
            .map_err(|e| OpossumError::Other(format!("material '{}': {e}", self.name)))
    }
}

/// A laser material at the wavelength its inversion refers to.
struct Reference<'a> {
    material: LaserMaterial<'a>,
    wavelength: Length,
    /// The cross sections at that wavelength. They are not both zero.
    sections: CrossSections,
}
impl Reference<'_> {
    /// State what the inversion of a medium of this material amounts to.
    ///
    /// # Arguments
    ///
    /// * `shape` - the normalized pump shape `β`, laid out over the body.
    /// * `body` - the medium.
    /// * `peak` - the density of excited ions where `β = 1`.
    ///
    /// # Errors
    ///
    /// This function returns an error if the material does not saturate at the reference wavelength.
    fn summarize(
        &self,
        shape: &InversionField,
        body: &dyn Body,
        peak: VolumetricNumberDensity,
    ) -> OpmResult<InversionSummary> {
        let Self {
            material: LaserMaterial { spectroscopy, .. },
            wavelength,
            sections,
        } = *self;
        let doped = spectroscopy.dopant_density();
        let peak_fraction = (peak / doped).value;
        let photon = photon_energy(wavelength);
        // The only error here is an axis that misses the medium, which leaves the rest defined.
        let axis = shape
            .along_axis(body)
            .ok()
            .map(|(beta_length, length)| AxisSummary {
                gain: sections
                    .gain_exponent(peak_fraction * beta_length, length, doped)
                    .exp(),
                stored_fluence: photon * peak * beta_length,
            });
        Ok(InversionSummary {
            reference_wavelength: wavelength,
            peak_density: peak,
            peak_fraction,
            peak_gain_coefficient: sections.gain_coefficient(peak_fraction, doped),
            saturation_fluence: spectroscopy.saturation_fluence(wavelength)?,
            stored_energy: photon * peak * shape.volume_integral(),
            axis,
        })
    }
}

impl From<SpectralGain> for super::GainModel {
    fn from(value: SpectralGain) -> Self {
        Self::SpectralGain(value)
    }
}

impl Extraction for SpectralGain {
    fn name(&self) -> &'static str {
        "Spectral-Gain"
    }
    fn needs_inversion(&self) -> bool {
        // The gain of a beam is what the medium holds where it went.
        true
    }
    fn needs_beam_path(&self) -> bool {
        true
    }
    /// The gain needs both cross sections of the material, as a pass through the medium does.
    fn reason_against_wavelength(&self, body: &dyn Body, wavelength: Length) -> Option<String> {
        let material = LaserMaterial::of(body.material()).ok()?;
        if material.cross_sections(wavelength).is_ok() {
            return None;
        }
        let LaserMaterial { name, spectroscopy } = material;
        let emission = spectroscopy.emission_cross_section().as_ref().range();
        let absorption = spectroscopy.absorption_cross_section().as_ref().range();
        Some(format!(
            "the cross sections of material '{name}' are known from {:.1} nm to {:.1} nm, not at \
             {:.1} nm. Use a spectrum within this range, or another material",
            emission.start.max(absorption.start).get::<nanometer>(),
            emission.end.min(absorption.end).get::<nanometer>(),
            wavelength.get::<nanometer>()
        ))
    }
    /// Populate the medium (see [`SpectralGain::populate`]).
    ///
    /// The result is always [`Inversion::Population`], also for a uniform pump: a uniform medium is
    /// one shape among others. Its cells hold the share of the ions that is excited rather than the
    /// shape of the pump, because the share is also defined in a medium nobody pumped.
    fn build_inversion(
        &self,
        body: &dyn Body,
        config: &PumpConfig,
    ) -> OpmResult<Option<Inversion>> {
        let (mut field, summary) = self.populate(body, config, &|cells| {
            InversionField::from_body(body, cells)
        })?;
        field.rescale(summary.peak_fraction);
        let LaserMaterial { spectroscopy, .. } = LaserMaterial::of(body.material())?;
        let population = Population::new(
            field,
            summary,
            spectroscopy.dopant_density(),
            spectroscopy.fluorescence_lifetime(),
            self.depletion,
            self.inversion_maps,
        );
        Ok(Some(Inversion::Population(Box::new(population))))
    }
    /// Derive the summary from the same populations an analysis runs with.
    fn inversion_summary(
        &self,
        body: &dyn Body,
        config: &PumpConfig,
        lay_grid: &dyn Fn(CellIndex) -> OpmResult<InversionField>,
    ) -> OpmResult<Option<InversionSummary>> {
        let (_, summary) = self.populate(body, config, lay_grid)?;
        Ok(Some(summary))
    }
    fn amplify_rays(
        &self,
        body: &mut dyn Body,
        absorption: &AbsorptionModel,
        rays_bundle: &mut [Rays],
        depletes: bool,
    ) -> OpmResult<Vec<PassWarning>> {
        let Some(population) = body.inversion().and_then(Inversion::as_population) else {
            return Err(OpossumError::Analysis(
                "the spectral gain reads the share of excited ions, which the medium does not hold"
                    .into(),
            ));
        };
        let material = LaserMaterial::of(body.material())?;
        let interaction = |wavelength: Length, path: Length| {
            let sections = material.cross_sections(wavelength)?;
            // A fixed attenuation knows no coefficient either, so it follows from the whole path.
            let transmittance = absorption.transmittance(wavelength, path)?;
            Ok(Interaction {
                sections,
                host_absorption: -transmittance.ln() / path,
            })
        };
        let field = if depletes {
            &population.left
        } else {
            &population.pumped
        };
        let decay = population.decay;
        let doped = material.spectroscopy.dopant_density();
        let pass = Pass::new(body, field, doped, rays_bundle, interaction)?;
        if !depletes {
            pass.run(None, decay)?;
            return Ok(Vec::new());
        }
        // Without depletion every ray finds the inversion of the pump, however few there are.
        let resolution = self
            .depletion
            .then(|| pass.resolution(body, field))
            .flatten();
        let warnings = resolution.map_or_else(Vec::new, |resolution| {
            let emission = material.spectroscopy.emission_cross_section();
            let line_width = emission.line_width();
            pass.warnings(resolution, &population.passes, line_width)
        });
        let sections = material.cross_sections(population.summary.reference_wavelength)?;
        let small_signal_gain = pass.small_signal_gain(body, field, decay, sections);
        let outcome = pass.run(self.depletion.then_some(self.fluence_step), decay)?;
        if let Some(Inversion::Population(population)) = body.inversion_mut() {
            population.add_pass(outcome, small_signal_gain, resolution)?;
            population.warnings.extend_from_slice(&warnings);
        }
        Ok(warnings)
    }
    fn depletes(&self) -> bool {
        self.depletion
    }
    fn amplify_spectrum(&self, _body: &dyn Body, _spectrum: &mut Spectrum) -> OpmResult<()> {
        Err(OpossumError::Analysis(
            "a spectral gain is integrated along the path a beam takes through the medium - an \
             energy flow analysis knows no path. Analyze it as a ray trace, or use a constant gain \
             here."
                .into(),
        ))
    }
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use crate::{
        apertures::{Bore, CircleShape, Outline, RectangleShape},
        degree,
        gain::{
            AnalyticPump, GainModel, LambertBeerProfile, LongitudinalProfile,
            MonochromaticSmallSignalGain, PumpDirection, TransversalProfile,
            inversion_field::cells,
        },
        geometry::{Extruded, Face, SurfaceShape},
        joule,
        light::Ray,
        material::CrossSection,
        millimeter, nanometer, reciprocal_centimeter,
        utils::{geom_transformation::Isometry, super_gaussian::SuperGaussianShape},
    };
    use approx::assert_relative_eq;
    use nalgebra::{Point2, Vector3};
    use std::path::Path;
    use uom::si::{
        area::square_centimeter, f64::Time, time::picosecond,
        volumetric_number_density::per_cubic_centimeter,
    };

    /// h·c with the exact SI constants, in J·m.
    const HC: f64 = 6.626_070_15e-34 * 299_792_458.0;
    /// The fluorescence lifetime of the test medium in ps, so long that only 10⁻¹⁵ of its excited
    /// ions decay within a nanosecond.
    pub(in crate::gain) const LIFETIME: f64 = 1e18;

    /// A cross section with the given values in cm² at the given wavelengths in nm.
    pub(in crate::gain) fn table(points: &[(f64, f64)]) -> OpmResult<CrossSection> {
        let points: Vec<(Length, Area)> = points
            .iter()
            .map(|(nm, cm2)| (nanometer!(*nm), Area::new::<square_centimeter>(*cm2)))
            .collect();
        CrossSection::new(&points)
    }
    /// A material named "test medium" with the given cross sections and dopant density in cm⁻³.
    pub(in crate::gain) fn medium(
        emission: CrossSection,
        absorption: CrossSection,
        per_cm3: f64,
    ) -> OpmResult<Material> {
        let mut material = Material::default();
        material.header.name = "test medium".into();
        material.spectroscopic = Some(SpectroscopicProperties::new(
            emission,
            absorption,
            VolumetricNumberDensity::new::<per_cubic_centimeter>(per_cm3),
            Time::new::<picosecond>(LIFETIME),
        )?);
        Ok(material)
    }
    /// A medium whose cross sections (cm²) are the same at every wavelength from 600 to 1100 nm.
    pub(crate) fn flat(emission: f64, absorption: f64, per_cm3: f64) -> OpmResult<Material> {
        medium(
            table(&[(600.0, emission), (1100.0, emission)])?,
            table(&[(600.0, absorption), (1100.0, absorption)])?,
            per_cm3,
        )
    }
    /// A plane-parallel disk, 5 mm in radius, of the given thickness in mm.
    pub(in crate::gain) fn disk(thickness: f64, material: Material) -> OpmResult<Extruded> {
        Extruded::new(
            Isometry::identity(),
            Face::new(SurfaceShape::Plane, Isometry::identity()),
            Face::new(
                SurfaceShape::Plane,
                Isometry::new_along_z(millimeter!(thickness))?,
            ),
            Outline::new(CircleShape::new(millimeter!(5.0))?, None)?,
            material,
        )
    }
    /// A block of 10 × 10 × 10 mm, which the cells of a grid fill exactly.
    pub(in crate::gain) fn block(material: Material) -> OpmResult<Extruded> {
        Extruded::new(
            Isometry::identity(),
            Face::new(SurfaceShape::Plane, Isometry::identity()),
            Face::new(
                SurfaceShape::Plane,
                Isometry::new_along_z(millimeter!(10.0))?,
            ),
            Outline::new(
                RectangleShape::new(millimeter!(10.0), millimeter!(10.0))?,
                None,
            )?,
            material,
        )
    }
    /// A ray entering the front face at the given offset in mm, along the axis, at a wavelength.
    fn ray(x: f64, nm: f64) -> OpmResult<Ray> {
        Ray::new(
            millimeter!(x, 0.0, 0.0),
            Vector3::z(),
            nanometer!(nm),
            joule!(1.0),
        )
    }
    fn pumped(pump: PumpSource) -> PumpConfig {
        PumpConfig::new(GainModel::None, pump)
    }
    /// An axial gain on a grid of 8 cells per axis, referred to the given wavelength in nm.
    fn axial(gain: f64, nm: Option<f64>) -> OpmResult<SpectralGain> {
        SpectralGain::new(
            InversionLevel::AxialGain(gain),
            nm.map(|nm| nanometer!(nm)),
            (8, 8, 8),
        )
    }
    /// Prepares the body for the model and the pump and returns the exponent the ray gains, in a
    /// medium it does not deplete.
    fn exponent(
        model: &SpectralGain,
        body: &mut Extruded,
        config: &PumpConfig,
        ray: &Ray,
    ) -> OpmResult<f64> {
        let inversion = model.build_inversion(body, config)?;
        *body.inversion_mut() = inversion;
        let frozen = model.with_depletion(false);
        let mut bundle = [Rays::from(ray.clone())];
        let body: &mut dyn Body = body;
        body.propagate_inside(Some(&frozen), &mut bundle, true)?;
        Ok((bundle[0].total_energy() / ray.energy()).value.ln())
    }
    /// The density of excited ions in the most inverted cell of a prepared body, in cm⁻³.
    fn peak_of(body: &Extruded) -> f64 {
        let population = body.inversion().and_then(Inversion::as_population);
        let Some(Population { pumped, .. }) = population else {
            panic!(
                "expected absolute populations, found {:?}",
                body.inversion()
            );
        };
        let LaserMaterial { spectroscopy, .. } =
            LaserMaterial::of(body.material()).expect("the medium amplifies");
        let excited = cells(pumped.dimensions())
            .filter_map(|cell| pumped.population(cell))
            .fold(0.0, f64::max);
        excited * spectroscopy.dopant_density().get::<per_cubic_centimeter>()
    }
    /// The summary of the body for the model and the pump.
    fn summary_of(
        model: &SpectralGain,
        body: &Extruded,
        config: &PumpConfig,
    ) -> OpmResult<InversionSummary> {
        let lay_grid = |cells| InversionField::from_body(body, cells);
        let summary = model.inversion_summary(body, config, &lay_grid)?;
        Ok(summary.expect("a spectral gain has a summary"))
    }
    /// The message of an error.
    fn message<T: std::fmt::Debug>(result: OpmResult<T>) -> String {
        result.unwrap_err().to_string()
    }

    /// The axial gain set as the level is what a ray along the axis at the reference wavelength
    /// gains. The medium reabsorbs, so the density makes up for it:
    /// N₂ = (ln G₀ + σ_a·N_tot·L)/((σ_e + σ_a)·L), here by hand in cm. The derivation and the ray
    /// sum the same cells, so both agree to rounding: 10⁻¹².
    #[test]
    fn the_axial_gain_is_what_the_axis_gains() -> OpmResult<()> {
        let mut body = disk(10.0, flat(3e-19, 1e-20, 3e19)?)?;
        let model = axial(5.0, Some(800.0))?;
        let gain = exponent(
            &model,
            &mut body,
            &pumped(PumpSource::Const),
            &ray(0.0, 800.0)?,
        )?
        .exp();
        assert_relative_eq!(gain, 5.0, max_relative = 1e-12);
        let by_hand = (5.0_f64.ln() + 1e-20 * 3e19 * 1.0) / ((3e-19 + 1e-20) * 1.0);
        assert_relative_eq!(peak_of(&body), by_hand, max_relative = 1e-12);
        Ok(())
    }

    /// Formula 1, G(λ) = exp((σ_e N₂ − σ_a N₁) L), with an emission cross section that is a
    /// parabola in wavenumber ν, so that the gain is a Gaussian in ν:
    /// ln G(ν) = ln G₀ − (ν − ν₀)²/(2 s_g²). A Gaussian spectrum of width s_in leaves as one of
    /// width s_out with 1/s_out² = 1/s_in² + 1/s_g² (gain narrowing), so out/in divided by that
    /// Gaussian is G₀ for every ray. The rays sit on points of the table, so nothing is
    /// interpolated; rounding is left: 10⁻⁹.
    #[test]
    fn a_gaussian_gain_narrows_a_gaussian_spectrum() -> OpmResult<()> {
        let (nu0, s_g, s_in, g0) = (12_500.0_f64, 400.0_f64, 600.0_f64, 100.0_f64);
        let sigma0 = 3e-19;
        // wavenumbers falling, so that the wavelengths rise
        let nus: Vec<f64> = (0..=20).map(|i| 13_500.0 - 100.0 * f64::from(i)).collect();
        let emission: Vec<(f64, f64)> = nus
            .iter()
            .map(|nu| {
                let shape = 1.0 - (nu - nu0).powi(2) / (2.0 * s_g.powi(2) * g0.ln());
                (1e7 / nu, sigma0 * shape)
            })
            .collect();
        let material = medium(
            table(&emission)?,
            table(&[(700.0, 0.0), (900.0, 0.0)])?,
            3e19,
        )?;
        let mut body = disk(10.0, material)?;
        let model = axial(g0, Some(1e7 / nu0))?;
        let s_out = (s_in.powi(-2) + s_g.powi(-2)).powf(-0.5);
        for nu in nus {
            let gain = exponent(
                &model,
                &mut body,
                &pumped(PumpSource::Const),
                &ray(0.0, 1e7 / nu)?,
            )?
            .exp();
            let spectrum_in = (-(nu - nu0).powi(2) / (2.0 * s_in.powi(2))).exp();
            let spectrum_out = (-(nu - nu0).powi(2) / (2.0 * s_out.powi(2))).exp();
            assert_relative_eq!(spectrum_in * gain / spectrum_out, g0, max_relative = 1e-9);
        }
        Ok(())
    }

    /// On a rectangular block the cells fill the body exactly, so a stored energy E sets
    /// N₂ = E/(hν·V), and an axial ray gains exp(σ_e·N₂·L) = exp(σ_e·E/(hν·A)) without
    /// reabsorption. Here σ_e = 3·10⁻¹⁹ cm², E = 0.5 J, A = 1 cm², λ = 800 nm. Rounding: 10⁻¹².
    #[test]
    fn a_stored_energy_sets_the_density_of_a_block() -> OpmResult<()> {
        let mut body = block(flat(3e-19, 0.0, 3e19)?)?;
        let model = SpectralGain::new(
            InversionLevel::StoredEnergy {
                energy: Energy::new::<joule>(0.5),
            },
            Some(nanometer!(800.0)),
            (8, 8, 8),
        )?;
        let photon = HC / 800e-9;
        let exponent = exponent(
            &model,
            &mut body,
            &pumped(PumpSource::Const),
            &ray(0.0, 800.0)?,
        )?;
        assert_relative_eq!(exponent, 3e-19 * 0.5 / photon / 1.0, max_relative = 1e-12);
        Ok(())
    }

    /// Without reabsorption and with a flat pump, the fluence stored along the axis is
    /// F_sto = hν·N₂·L = F_sat·ln G₀ with F_sat = hν/σ_e. Rounding: 10⁻¹².
    #[test]
    fn the_stored_fluence_is_the_saturation_fluence_times_ln_g0() -> OpmResult<()> {
        let mut body = block(flat(3e-19, 0.0, 3e19)?)?;
        exponent(
            &axial(5.0, Some(800.0))?,
            &mut body,
            &pumped(PumpSource::Const),
            &ray(0.0, 800.0)?,
        )?;
        let photon = HC / 800e-9;
        let stored_fluence = photon * peak_of(&body) * 1.0;
        assert_relative_eq!(
            stored_fluence,
            photon / 3e-19 * 5.0_f64.ln(),
            max_relative = 1e-12
        );
        Ok(())
    }

    /// Hand calculation for a medium like Ti:sapphire (σ_e = 2.33·10⁻¹⁹ cm², no reabsorption,
    /// N_tot = 3.33·10¹⁹ cm⁻³), 2 cm thick, G₀ = 5: g₀ = ln 5/(2 cm) = 0.80472 cm⁻¹,
    /// N₂ = g₀/σ_e = 3.4537·10¹⁸ cm⁻³, β_max = N₂/N_tot = 0.10372. Five digits by hand: 10⁻⁴.
    #[test]
    fn a_ti_sapphire_like_disk_matches_the_hand_calculation() -> OpmResult<()> {
        let mut body = disk(20.0, flat(2.33e-19, 0.0, 3.33e19)?)?;
        exponent(
            &axial(5.0, Some(800.0))?,
            &mut body,
            &pumped(PumpSource::Const),
            &ray(0.0, 800.0)?,
        )?;
        assert_relative_eq!(peak_of(&body), 3.4537e18, max_relative = 1e-4);
        assert_relative_eq!(peak_of(&body) / 3.33e19, 0.10372, max_relative = 1e-4);
        assert_relative_eq!(peak_of(&body) * 2.33e-19, 0.80472, max_relative = 1e-4);
        Ok(())
    }

    /// In 2 mm of that medium even full inversion gains only exp(σ_e·N_tot·L) = exp(1.55178) =
    /// 4.7199 along the axis; G₀ = 5 would need ln 5/1.55178 = 104 % of the ions. Below the
    /// unpumped transmission exp(−σ_a·N_tot·L) = exp(−0.3) = 0.740818 no density helps. And a
    /// 1 cm³ block with 3·10¹⁹ ions per cm³ stores at most hν·N_tot·V = 7.4492 J at 800 nm.
    #[test]
    fn an_impossible_level_is_refused_with_what_is_possible() -> OpmResult<()> {
        let uniform = pumped(PumpSource::Const);
        let too_much = message(exponent(
            &axial(5.0, Some(800.0))?,
            &mut disk(2.0, flat(2.33e-19, 0.0, 3.33e19)?)?,
            &uniform,
            &ray(0.0, 800.0)?,
        ));
        assert!(
            too_much.contains("104 %") && too_much.contains("4.7199"),
            "{too_much}"
        );
        let too_little = message(exponent(
            &axial(0.5, Some(800.0))?,
            &mut disk(10.0, flat(3e-19, 1e-20, 3e19)?)?,
            &uniform,
            &ray(0.0, 800.0)?,
        ));
        assert!(too_little.contains("0.740818"), "{too_little}");
        let stored = SpectralGain::new(
            InversionLevel::StoredEnergy {
                energy: Energy::new::<joule>(10.0),
            },
            Some(nanometer!(800.0)),
            (8, 8, 8),
        )?;
        let too_much_energy = message(exponent(
            &stored,
            &mut block(flat(3e-19, 0.0, 3e19)?)?,
            &uniform,
            &ray(0.0, 800.0)?,
        ));
        assert!(too_much_energy.contains("7.4492"), "{too_much_energy}");
        Ok(())
    }

    /// With flat cross sections and no reabsorption the spectral gain is the small-signal gain with
    /// g₀ = σ_e·N₂,max, an independent implementation of the same walk. Same grid, same shaped
    /// pump, an oblique ray: both sum the same cells, so 10⁻¹².
    #[test]
    fn flat_cross_sections_gain_as_the_small_signal_model() -> OpmResult<()> {
        let grid = (17, 17, 8);
        let config = pumped(PumpSource::Analytic(AnalyticPump::new(
            TransversalProfile::SuperGaussian(SuperGaussianShape::new(
                Point2::new(millimeter!(0.0), millimeter!(0.0)),
                Point2::new(millimeter!(2.0), millimeter!(2.0)),
                1.0,
                degree!(0.0),
                false,
            )?),
            LongitudinalProfile::LambertBeer(LambertBeerProfile::new(
                reciprocal_centimeter!(0.5),
                PumpDirection::Forward,
            )?),
        )));
        let oblique = Ray::new(
            millimeter!(1.0, 0.5, 0.0),
            Vector3::new(0.1, 0.05, 1.0),
            nanometer!(800.0),
            joule!(1.0),
        )?;
        let mut body = disk(10.0, flat(3e-19, 0.0, 3e19)?)?;
        let spectral = SpectralGain::new(
            InversionLevel::AxialGain(3.0),
            Some(nanometer!(800.0)),
            grid,
        )?
        .with_depletion(false);
        let inversion = spectral.build_inversion(&body, &config)?;
        *body.inversion_mut() = inversion;
        let g0 = summary_of(&spectral, &body, &config)?.peak_gain_coefficient;
        let small_signal = MonochromaticSmallSignalGain::new(g0)?.with_grid(grid)?;
        let mut other = disk(10.0, flat(3e-19, 0.0, 3e19)?)?;
        let inversion = small_signal.build_inversion(&other, &config)?;
        *other.inversion_mut() = inversion;
        let factor = |model: &dyn Extraction, body: &mut dyn Body| -> OpmResult<f64> {
            let mut bundle = [Rays::from(oblique.clone())];
            body.propagate_inside(Some(model), &mut bundle, true)?;
            Ok((bundle[0].total_energy() / oblique.energy()).value)
        };
        assert_relative_eq!(
            factor(&spectral, &mut body)?,
            factor(&small_signal, &mut other)?,
            max_relative = 1e-12
        );
        Ok(())
    }

    /// Ti:sapphire from the test tables, 2 cm, G₀ = 5 at the peak of the emission (794 nm). At
    /// 1053 nm the gain is 5^(σ_e(1053)/σ_e(794)) up to the reabsorption, which moves the exponent
    /// by σ_a(794)·N_tot·L ≈ 6·10⁻⁷ at most: 2·10⁻⁶.
    #[test]
    fn ti_sapphire_gains_less_at_1053_nm_as_its_cross_sections_say() -> OpmResult<()> {
        let tables = Path::new("files_for_testing/spectroscopy");
        let emission = CrossSection::from_csv(&tables.join("ti_sapphire_emission.csv"))?;
        let ratio = (emission.at(nanometer!(1053.0))? / emission.at(nanometer!(794.0))?).value;
        let material = medium(
            emission,
            CrossSection::from_csv(&tables.join("ti_sapphire_absorption.csv"))?,
            3.33e19,
        )?;
        let mut body = disk(20.0, material)?;
        let gain = exponent(
            &axial(5.0, None)?,
            &mut body,
            &pumped(PumpSource::Const),
            &ray(0.0, 1053.0)?,
        )?
        .exp();
        assert_relative_eq!(gain, 5.0_f64.powf(ratio), max_relative = 2e-6);
        Ok(())
    }

    /// Unpumped, no ion is excited whatever the level says; the medium only reabsorbs,
    /// exp(−σ_a·N_tot·L) = exp(−10⁻²⁰·3·10¹⁹·1) = exp(−0.3). Rounding: 10⁻¹².
    #[test]
    fn an_unpumped_medium_only_reabsorbs() -> OpmResult<()> {
        let mut body = disk(10.0, flat(3e-19, 1e-20, 3e19)?)?;
        let exponent = exponent(
            &axial(5.0, Some(800.0))?,
            &mut body,
            &pumped(PumpSource::Unpumped),
            &ray(0.0, 800.0)?,
        )?;
        assert_relative_eq!(exponent, -0.3, max_relative = 1e-12);
        assert_relative_eq!(peak_of(&body), 0.0);
        Ok(())
    }

    /// One ray outside the tables makes the whole pass fail, also behind one the tables cover, and
    /// the message names the material.
    #[test]
    fn a_wavelength_outside_the_tables_names_the_material() -> OpmResult<()> {
        let mut disk = disk(10.0, flat(3e-19, 0.0, 3e19)?)?;
        let model = axial(2.0, Some(800.0))?;
        let inversion = model.build_inversion(&disk, &pumped(PumpSource::Const))?;
        *disk.inversion_mut() = inversion;
        let mut bundle = [Rays::from(vec![ray(0.0, 800.0)?, ray(0.0, 1200.0)?])];
        let body: &mut dyn Body = &mut disk;
        let error = message(body.propagate_inside(Some(&model), &mut bundle, true));
        assert!(
            error.contains("test medium") && error.contains("1200.0 nm"),
            "{error}"
        );
        Ok(())
    }

    /// A wavelength can be amplified where both cross sections are known, here from 700 nm to 1100 nm,
    /// both ends included. What the model says before an analysis is what becomes of a ray, and
    /// the reason names the material, that range and the wavelength. A medium without any data gives no
    /// reason, as no wavelength would help it.
    #[test]
    fn a_wavelength_needs_both_cross_sections() -> OpmResult<()> {
        let material = medium(
            table(&[(600.0, 3e-19), (1100.0, 3e-19)])?,
            table(&[(700.0, 1e-20), (1200.0, 1e-20)])?,
            3e19,
        )?;
        let mut body = disk(10.0, material)?;
        let model = axial(2.0, Some(800.0))?;
        for (nm, known) in [
            (650.0, false),
            (699.9, false),
            (700.0, true),
            (900.0, true),
            (1100.0, true),
            (1100.1, false),
            (1150.0, false),
        ] {
            let reason = model.reason_against_wavelength(&body, nanometer!(nm));
            assert_eq!(reason.is_none(), known, "{nm} nm: {reason:?}");
            let pass = exponent(
                &model,
                &mut body,
                &pumped(PumpSource::Const),
                &ray(0.0, nm)?,
            );
            assert_eq!(pass.is_ok(), known, "{nm} nm: {pass:?}");
            if let Some(reason) = reason {
                let expected = format!(
                    "'test medium' are known from 700.0 nm to 1100.0 nm, not at {nm:.1} nm"
                );
                assert!(reason.contains(&expected), "{reason}");
            }
        }
        let passive = disk(10.0, Material::default())?;
        assert_eq!(
            model.reason_against_wavelength(&passive, nanometer!(800.0)),
            None
        );
        Ok(())
    }

    #[test]
    fn a_material_without_spectroscopy_is_refused() -> OpmResult<()> {
        let mut body = disk(10.0, Material::default())?;
        let error = message(exponent(
            &SpectralGain::default(),
            &mut body,
            &pumped(PumpSource::Const),
            &ray(0.0, 800.0)?,
        ));
        assert!(error.contains("has no spectroscopic properties"), "{error}");
        Ok(())
    }

    /// The default is a gain of one at the peak of the emission; without reabsorption that is no
    /// excited ion and no gain at all.
    #[test]
    fn the_default_is_neutral() -> OpmResult<()> {
        let mut body = disk(10.0, flat(3e-19, 0.0, 3e19)?)?;
        let model = SpectralGain::default();
        assert_eq!(model.grid(), (32, 32, 16));
        assert_eq!(model.reference_wavelength(), None);
        let exponent = exponent(
            &model,
            &mut body,
            &pumped(PumpSource::Const),
            &ray(0.0, 800.0)?,
        )?;
        assert_eq!(exponent, 0.0);
        Ok(())
    }

    #[test]
    fn invalid_parameters_are_refused() {
        let level = InversionLevel::AxialGain;
        assert!(SpectralGain::new(level(0.0), None, (8, 8, 8)).is_err());
        assert!(SpectralGain::new(level(-2.0), None, (8, 8, 8)).is_err());
        assert!(SpectralGain::new(level(f64::NAN), None, (8, 8, 8)).is_err());
        assert!(SpectralGain::new(level(f64::INFINITY), None, (8, 8, 8)).is_err());
        let energy = |j: f64| InversionLevel::StoredEnergy {
            energy: Energy::new::<joule>(j),
        };
        assert!(SpectralGain::new(energy(-1.0), None, (8, 8, 8)).is_err());
        assert!(SpectralGain::new(energy(f64::INFINITY), None, (8, 8, 8)).is_err());
        assert!(SpectralGain::new(energy(0.0), None, (8, 8, 8)).is_ok());
        assert!(SpectralGain::new(level(2.0), Some(nanometer!(0.0)), (8, 8, 8)).is_err());
        assert!(SpectralGain::new(level(2.0), Some(nanometer!(-800.0)), (8, 8, 8)).is_err());
        assert!(SpectralGain::new(level(2.0), None, (8, 0, 8)).is_err());
    }

    #[test]
    fn serde_roundtrip_and_a_hand_edited_file() -> OpmResult<()> {
        let model = SpectralGain::new(
            InversionLevel::StoredEnergy {
                energy: Energy::new::<joule>(0.25),
            },
            Some(nanometer!(800.0)),
            (4, 5, 6),
        )?;
        let text = ron::to_string(&model).unwrap();
        assert_eq!(ron::from_str::<SpectralGain>(&text).unwrap(), model);
        let zero_grid = text.replace("y:5", "y:0");
        assert_ne!(zero_grid, text);
        assert!(ron::from_str::<SpectralGain>(&zero_grid).is_err());
        Ok(())
    }

    #[test]
    fn an_energy_flow_is_refused_and_the_name_is_stable() -> OpmResult<()> {
        let model = SpectralGain::default();
        assert_eq!(model.name(), "Spectral-Gain");
        assert!(model.needs_inversion());
        let body = disk(10.0, flat(3e-19, 0.0, 3e19)?)?;
        let mut spectrum = Spectrum::default();
        assert!(model.amplify_spectrum(&body, &mut spectrum).is_err());
        assert_eq!(GainModel::from(model).to_string(), "Spectral-Gain");
        Ok(())
    }

    /// The summary of a uniformly pumped block of 1 cm³ by hand, in cm: σ_e = 3·10⁻¹⁹,
    /// σ_a = 10⁻²⁰, N_tot = 3·10¹⁹, λ = 800 nm, G₀ = 5. The reabsorption takes the exponent 0.3,
    /// so N₂ = (ln 5 + 0.3)/3.1·10⁻¹⁹. The energy that follows, set as the level instead, gives the
    /// same summary. The cells fill the block exactly, so rounding is left: 10⁻¹².
    #[test]
    fn the_summary_of_a_block_matches_the_hand_calculation() -> OpmResult<()> {
        let body = block(flat(3e-19, 1e-20, 3e19)?)?;
        let config = pumped(PumpSource::Const);
        let from_gain = summary_of(&axial(5.0, Some(800.0))?, &body, &config)?;
        let from_energy = SpectralGain::new(
            InversionLevel::StoredEnergy {
                energy: from_gain.stored_energy,
            },
            Some(nanometer!(800.0)),
            (8, 8, 8),
        )?;
        let from_energy = summary_of(&from_energy, &body, &config)?;
        let photon = HC / 800e-9;
        let density = (5.0_f64.ln() + 0.3) / 3.1e-19;
        for summary in [from_gain, from_energy] {
            let axis = summary.axis.unwrap();
            // per cm² and per cm to the SI units of the summary
            for (value, by_hand) in [
                (summary.reference_wavelength.value, 800e-9),
                (summary.peak_density.value, density * 1e6),
                (summary.peak_fraction, density / 3e19),
                (summary.peak_gain_coefficient.value, 5.0_f64.ln() * 1e2),
                (summary.saturation_fluence.value, photon / 3.1e-19 * 1e4),
                (summary.stored_energy.value, photon * density),
                (axis.gain, 5.0),
                (axis.stored_fluence.value, photon * density * 1e4),
            ] {
                assert_relative_eq!(value, by_hand, epsilon = 0.0, max_relative = 1e-12);
            }
        }
        Ok(())
    }

    /// Picking a kind of level by its name and restating the inversion with it keeps the inversion:
    /// from G₀ = 5 to the stored energy and back. The two summaries differ by rounding: 10⁻¹².
    /// Without excited ions, or without a summary, the level is the neutral one of its kind.
    #[test]
    fn a_level_of_the_other_kind_restates_the_same_inversion() -> OpmResult<()> {
        let body = block(flat(3e-19, 1e-20, 3e19)?)?;
        let gain = InversionLevel::default_from_name("Axial gain").unwrap();
        let energy = InversionLevel::default_from_name("Stored energy").unwrap();
        let summary_of = |level, pump| -> OpmResult<InversionSummary> {
            let model = SpectralGain::new(level, Some(nanometer!(800.0)), (8, 8, 8))?;
            summary_of(&model, &body, &pumped(pump))
        };
        let start = summary_of(InversionLevel::AxialGain(5.0), PumpSource::Const)?;
        let as_energy = energy.restating(Some(&start));
        assert_eq!(
            as_energy,
            InversionLevel::StoredEnergy {
                energy: start.stored_energy
            }
        );
        let InversionLevel::AxialGain(back) =
            gain.restating(Some(&summary_of(as_energy, PumpSource::Const)?))
        else {
            panic!("an axial gain must stay one");
        };
        assert_relative_eq!(back, 5.0, max_relative = 1e-12);

        let empty = summary_of(InversionLevel::AxialGain(5.0), PumpSource::Unpumped)?;
        for nothing in [None, Some(&empty)] {
            assert_eq!(gain.restating(nothing), InversionLevel::AxialGain(1.0));
            assert_eq!(
                energy.restating(nothing),
                InversionLevel::StoredEnergy {
                    energy: Energy::zero()
                }
            );
        }
        Ok(())
    }

    /// A pump beside the crystal axis: the summary's axial gain is what a ray along the axis gains
    /// in an analysis, below what the peak of the pump would give, and the energy is the one set.
    /// The summary and the analysis sum the same cells: 10⁻¹².
    #[test]
    fn the_summary_of_a_shaped_pump_tells_the_axis_from_the_peak() -> OpmResult<()> {
        let grid = (9, 9, 4);
        let config = pumped(PumpSource::Analytic(AnalyticPump::new(
            TransversalProfile::SuperGaussian(SuperGaussianShape::new(
                Point2::new(millimeter!(2.0), millimeter!(0.0)),
                Point2::new(millimeter!(2.0), millimeter!(2.0)),
                1.0,
                degree!(0.0),
                false,
            )?),
            LongitudinalProfile::LambertBeer(LambertBeerProfile::new(
                reciprocal_centimeter!(0.5),
                PumpDirection::Forward,
            )?),
        )));
        let mut body = block(flat(3e-19, 1e-20, 3e19)?)?;
        let model = SpectralGain::new(
            InversionLevel::StoredEnergy {
                energy: Energy::new::<joule>(0.2),
            },
            Some(nanometer!(800.0)),
            grid,
        )?;
        let summary = summary_of(&model, &body, &config)?;
        assert_relative_eq!(summary.stored_energy.value, 0.2, max_relative = 1e-12);
        let gain = summary.axis.unwrap().gain;
        let traced = exponent(&model, &mut body, &config, &ray(0.0, 800.0)?)?.exp();
        assert_relative_eq!(gain, traced, max_relative = 1e-12);
        let peak_exponent = (summary.peak_gain_coefficient * millimeter!(10.0)).value;
        assert!(gain < peak_exponent.exp(), "{summary:?}");
        Ok(())
    }

    /// Unpumped, nothing is stored whatever the level says, and the axis transmits
    /// exp(−σ_a·N_tot·L) = exp(−0.3) at the coefficient −0.3 cm⁻¹ = −30 m⁻¹. Rounding: 10⁻¹².
    #[test]
    fn the_summary_of_an_unpumped_medium_states_its_absorption() -> OpmResult<()> {
        let body = block(flat(3e-19, 1e-20, 3e19)?)?;
        let model = axial(5.0, Some(800.0))?;
        let summary = summary_of(&model, &body, &pumped(PumpSource::Unpumped))?;
        let axis = summary.axis.unwrap();
        assert_eq!(summary.peak_fraction, 0.0);
        assert_eq!(summary.stored_energy, Energy::zero());
        assert_eq!(axis.stored_fluence.value, 0.0);
        assert_relative_eq!(axis.gain, (-0.3_f64).exp(), max_relative = 1e-12);
        assert_relative_eq!(
            summary.peak_gain_coefficient.value,
            -30.0,
            max_relative = 1e-12
        );
        Ok(())
    }

    /// A central bore leaves no medium on the crystal axis. A stored energy still sets the
    /// inversion, so the summary states everything but what the axis finds.
    #[test]
    fn the_summary_of_a_bored_medium_has_no_axis() -> OpmResult<()> {
        let bore = Bore::new(
            CircleShape::new(millimeter!(2.0))?,
            millimeter!(0.0, 0.0),
            degree!(0.0),
        );
        let body = Extruded::new(
            Isometry::identity(),
            Face::new(SurfaceShape::Plane, Isometry::identity()),
            Face::new(
                SurfaceShape::Plane,
                Isometry::new_along_z(millimeter!(10.0))?,
            ),
            Outline::new(
                RectangleShape::new(millimeter!(10.0), millimeter!(10.0))?,
                Some(bore),
            )?,
            flat(3e-19, 0.0, 3e19)?,
        )?;
        let model = SpectralGain::new(
            InversionLevel::StoredEnergy {
                energy: Energy::new::<joule>(0.5),
            },
            None,
            (8, 8, 8),
        )?;
        let summary = summary_of(&model, &body, &pumped(PumpSource::Const))?;
        assert_eq!(summary.axis, None);
        assert_relative_eq!(summary.stored_energy.value, 0.5, max_relative = 1e-12);
        Ok(())
    }
}
