//! Builder for the generation of energy spectra.
//!
//! This module provides a builder for the generation of energy spectra to be used in `LightData::Energy`.
//! Using this builder allows easier serialization / deserialization in OPM files.
//!
//! Non-raw spectra reuse [`SpecDistType`] from `distributions::spectral` and pair it with a
//! `total_energy` (and a `spectral_resolution` for discretizing [`SpecDistType::LaserLines`] onto
//! a [`Spectrum`] grid).
pub use crate::distributions::spectral::SpectrumFile;
use crate::{
    distributions::spectral::{SpecDistType, SpectralDistribution},
    error::{OpmResult, OpossumError},
    generic_validators::{AllNormal, AllPositive},
    joule,
    light::Spectrum,
    nanometer,
    types::SiScalarSchema,
    utils::default_from_name::DefaultFromName,
    validated, validated_type,
};
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt::Display;
use strum::EnumIter;
use uom::{
    fmt::DisplayStyle::Abbreviation,
    si::{
        energy::joule,
        f64::{Energy, Length},
        length::{micrometer, nanometer},
    },
};

/// Builder for the generation of energy spectra.
#[derive(Clone, Serialize, Deserialize, PartialEq, EnumIter, EnsureValidated, JsonSchema)]
pub enum EnergyDataBuilder {
    /// Build a spectrum from raw data.
    Raw(Spectrum),
    /// Build a spectrum from a normalized [`SpecDistType`] scaled by total energy.
    SpectralDist(EnergySpectralDist),
}

impl EnergyDataBuilder {
    /// Build the spectrum from the builder.
    ///
    /// # Errors
    /// This function will return an error if the concrete implementation of the builder fails.
    pub fn build(&self) -> OpmResult<Spectrum> {
        match self {
            Self::Raw(s) => Ok(s.clone()),
            Self::SpectralDist(d) => d.build(),
        }
    }

    /// Returns a reference to the [`EnergySpectralDist`], if this builder uses one.
    #[must_use]
    pub const fn spectral_dist(&self) -> Option<&EnergySpectralDist> {
        match self {
            Self::SpectralDist(d) => Some(d),
            Self::Raw(_) => None,
        }
    }

    /// Convenience constructor for a laser-line energy spectrum.
    ///
    /// # Errors
    /// Returns an error if the laser lines, total energy, or spectral resolution are invalid.
    pub fn from_laser_lines(
        lines: Vec<(Length, Energy)>,
        spectral_resolution: Length,
    ) -> OpmResult<Self> {
        if lines.is_empty() {
            return Err(OpossumError::Spectrum(
                "laser lines must not be empty".into(),
            ));
        }
        let mut total_energy = joule!(0.0);
        let mut weights = Vec::with_capacity(lines.len());
        for (wvl, energy) in lines {
            if !energy.is_finite() || energy.get::<joule>() < 0.0 {
                return Err(OpossumError::Spectrum(
                    "laser line energy must be finite and non-negative".into(),
                ));
            }
            total_energy += energy;
            weights.push((wvl, energy.get::<joule>()));
        }
        let laser_lines = crate::distributions::spectral::LaserLines::new(weights)?;
        let dist = EnergySpectralDist::new(laser_lines.into(), total_energy, spectral_resolution)?;
        Ok(Self::SpectralDist(dist))
    }
}

/// Parameters pairing a normalized [`SpecDistType`] with total energy and spectral resolution
/// for building an energy [`Spectrum`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, EnsureValidated, JsonSchema)]
pub struct EnergySpectralDist {
    spect_dist: SpecDistType,
    #[schemars(with = "SiScalarSchema")]
    total_energy: validated_type!(Energy, AllNormal && AllPositive),
    #[schemars(with = "SiScalarSchema")]
    spectral_resolution: validated_type!(Length, AllNormal && AllPositive),
}

impl EnergySpectralDist {
    /// Creates a new [`EnergySpectralDist`].
    ///
    /// # Errors
    /// Returns an error if `total_energy` or `spectral_resolution` fail validation.
    pub fn new(
        spect_dist: SpecDistType,
        total_energy: Energy,
        spectral_resolution: Length,
    ) -> OpmResult<Self> {
        let mut dist = Self::default();
        dist.set_spect_dist(spect_dist);
        dist.set_total_energy(total_energy)?;
        dist.set_spectral_resolution(spectral_resolution)?;
        Ok(dist)
    }

    /// Returns a reference to the underlying [`SpecDistType`].
    #[must_use]
    pub const fn spect_dist(&self) -> &SpecDistType {
        &self.spect_dist
    }

    /// Sets the underlying [`SpecDistType`].
    pub fn set_spect_dist(&mut self, spect_dist: SpecDistType) {
        self.spect_dist = spect_dist;
    }

    /// Returns the total energy.
    #[must_use]
    pub const fn total_energy(&self) -> &Energy {
        self.total_energy.get()
    }

    /// Sets the total energy.
    ///
    /// # Errors
    /// Returns an error if validation fails.
    pub fn set_total_energy(&mut self, total_energy: Energy) -> OpmResult<()> {
        self.total_energy.set(total_energy)?;
        Ok(())
    }

    /// Returns the spectral resolution used to discretize discrete distributions (`LaserLines`).
    #[must_use]
    pub const fn spectral_resolution(&self) -> &Length {
        self.spectral_resolution.get()
    }

    /// Sets the spectral resolution used to discretize discrete distributions (`LaserLines`).
    ///
    /// # Errors
    /// Returns an error if validation fails.
    pub fn set_spectral_resolution(&mut self, spectral_resolution: Length) -> OpmResult<()> {
        self.spectral_resolution.set(spectral_resolution)?;
        Ok(())
    }

    /// Builds a [`Spectrum`] by scaling the normalized [`SpecDistType`] by `total_energy`.
    ///
    /// # Errors
    /// Returns an error if generating the spectral distribution or constructing the spectrum fails.
    pub fn build(&self) -> OpmResult<Spectrum> {
        let total_j = self.total_energy.get().get::<joule>();
        match &self.spect_dist {
            SpecDistType::LaserLines(lines) => {
                let weighted: Vec<(Length, Energy)> = lines
                    .generate()?
                    .into_iter()
                    .map(|(wvl, weight)| (wvl, joule!(weight * total_j)))
                    .collect();
                Spectrum::from_laser_lines(&weighted, *self.spectral_resolution.get())
            }
            SpecDistType::Gaussian(g) => {
                let data: Vec<(f64, f64)> = g
                    .generate()?
                    .into_iter()
                    .map(|(wvl, weight)| (wvl.get::<micrometer>(), weight))
                    .collect();
                let mut spectrum = Spectrum::default();
                spectrum.set_data(data)?;
                let integrated = spectrum.total_energy();
                if integrated > 0.0 {
                    let scale = total_j / integrated;
                    let scaled = spectrum
                        .data()
                        .iter()
                        .map(|(wvl, val)| (*wvl, *val * scale))
                        .collect();
                    spectrum.set_data(scaled)?;
                }
                Ok(spectrum)
            }
            SpecDistType::FromFile(f) => {
                let data: Vec<(f64, f64)> = f
                    .generate()?
                    .into_iter()
                    .map(|(wvl, weight)| (wvl.get::<micrometer>(), weight))
                    .collect();
                let mut spectrum = Spectrum::default();
                spectrum.set_data(data)?;
                let integrated = spectrum.total_energy();
                if integrated > 0.0 {
                    let scale = total_j / integrated;
                    let scaled = spectrum
                        .data()
                        .iter()
                        .map(|(wvl, val)| (*wvl, *val * scale))
                        .collect();
                    spectrum.set_data(scaled)?;
                }
                Ok(spectrum)
            }
        }
    }
}

impl Default for EnergySpectralDist {
    fn default() -> Self {
        Self {
            spect_dist: SpecDistType::default(),
            total_energy: validated!(joule!(1.0), AllNormal && AllPositive).unwrap(),
            spectral_resolution: validated!(nanometer!(0.1), AllNormal && AllPositive).unwrap(),
        }
    }
}

impl DefaultFromName for EnergyDataBuilder {}

impl Default for EnergyDataBuilder {
    fn default() -> Self {
        Self::SpectralDist(EnergySpectralDist::default())
    }
}

impl std::fmt::Debug for EnergyDataBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Raw(s) => write!(f, "Raw({s:?})"),
            Self::SpectralDist(d) => write!(
                f,
                "SpectralDist({:?}, energy: {:.3}, resolution: {:.3})",
                d.spect_dist(),
                d.total_energy().into_format_args(joule, Abbreviation),
                d.spectral_resolution()
                    .into_format_args(nanometer, Abbreviation)
            ),
        }
    }
}

impl Display for EnergyDataBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Raw(_) => write!(f, "Raw"),
            Self::SpectralDist(_) => write!(f, "Spectral Distribution"),
        }
    }
}

impl From<EnergySpectralDist> for EnergyDataBuilder {
    fn from(value: EnergySpectralDist) -> Self {
        Self::SpectralDist(value)
    }
}

impl From<SpectrumFile> for EnergyDataBuilder {
    fn from(value: SpectrumFile) -> Self {
        Self::SpectralDist(EnergySpectralDist {
            spect_dist: value.into(),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::distributions::spectral::Gaussian;
    use approx::assert_abs_diff_eq;

    #[test]
    fn energy_data_builder_from_raw() -> OpmResult<()> {
        let s = Spectrum::new(nanometer!(500.0)..nanometer!(550.0), nanometer!(1.0))?;
        let edb: EnergyDataBuilder = s.into();
        assert!(matches!(edb, EnergyDataBuilder::Raw(_)));
        assert_eq!(format!("{edb}"), "Raw");
        Ok(())
    }

    #[test]
    fn energy_data_builder_from_file() -> OpmResult<()> {
        let sf = SpectrumFile::new("./files_for_testing/spectrum/spec_to_csv_test_01.csv".into())?;
        let edb: EnergyDataBuilder = sf.into();
        assert!(matches!(edb, EnergyDataBuilder::SpectralDist(_)));
        let spectrum = edb.build()?;
        assert_abs_diff_eq!(spectrum.total_energy(), 1.0, epsilon = 1e-9);
        Ok(())
    }

    #[test]
    fn energy_data_builder_from_laser_lines() -> OpmResult<()> {
        let edb = EnergyDataBuilder::from_laser_lines(
            vec![
                (nanometer!(532.0), joule!(0.5)),
                (nanometer!(1064.0), joule!(1.5)),
            ],
            nanometer!(1.0),
        )?;
        let spectrum = edb.build()?;
        assert_abs_diff_eq!(spectrum.total_energy(), 2.0, epsilon = 1e-9);
        assert_eq!(format!("{edb}"), "Spectral Distribution");
        Ok(())
    }

    #[test]
    fn energy_data_builder_from_gaussian() -> OpmResult<()> {
        let g = Gaussian::new(
            (nanometer!(1000.0), nanometer!(1100.0)),
            21,
            nanometer!(1050.0),
            nanometer!(20.0),
            1.0,
        )?;
        let edb = EnergyDataBuilder::SpectralDist(EnergySpectralDist::new(
            g.into(),
            joule!(3.5),
            nanometer!(1.0),
        )?);
        let spectrum = edb.build()?;
        assert_eq!(spectrum.data().len(), 21);
        assert_abs_diff_eq!(spectrum.total_energy(), 3.5, epsilon = 1e-9);
        Ok(())
    }

    #[test]
    fn energy_data_builder_validation_errors() {
        assert!(EnergyDataBuilder::from_laser_lines(vec![], nanometer!(1.0)).is_err());
        assert!(
            EnergyDataBuilder::from_laser_lines(
                vec![(nanometer!(532.0), joule!(-1.0))],
                nanometer!(1.0)
            )
            .is_err()
        );
        assert!(
            EnergySpectralDist::new(SpecDistType::default(), joule!(0.0), nanometer!(0.1)).is_err()
        );
        assert!(
            EnergySpectralDist::new(SpecDistType::default(), joule!(1.0), nanometer!(0.0)).is_err()
        );
    }
}
