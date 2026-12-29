//! Spectral distribution functions
use std::fmt::Display;

use crate::{error::OpmResult, utils::default_from_name::DefaultFromName};
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::EnumIter;
use uom::si::f64::Length;

pub mod from_file;
pub mod gaussian;
pub mod laser_lines;
pub use from_file::SpectrumFile;
pub use gaussian::Gaussian;
pub use laser_lines::LaserLines;

pub trait SpectralDistribution {
    /// Creates a spectral distribution as `(wavelength, weight)` pairs.
    /// # Errors
    /// This function only propagates errors of the contained functions
    fn generate(&self) -> OpmResult<Vec<(Length, f64)>>;
}

#[derive(
    Debug, Clone, PartialEq, Serialize, Deserialize, EnumIter, EnsureValidated, JsonSchema,
)]
/// Enum representing different types of spectral distributions
pub enum SpecDistType {
    Gaussian(gaussian::Gaussian),
    LaserLines(laser_lines::LaserLines),
    FromFile(from_file::SpectrumFile),
}
impl SpecDistType {
    /// Generates the spectral distribution
    /// # Errors
    /// This function only propagates errors of the contained functions
    #[must_use]
    pub fn generate(&self) -> &dyn SpectralDistribution {
        match self {
            Self::Gaussian(g) => g,
            Self::LaserLines(l) => l,
            Self::FromFile(f) => f,
        }
    }
}
impl DefaultFromName for SpecDistType {}

impl Default for SpecDistType {
    fn default() -> Self {
        Self::LaserLines(LaserLines::default())
    }
}

impl Display for SpecDistType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dist_string = match self {
            Self::LaserLines(_) => "Laser Lines",
            Self::Gaussian(_) => "Gaussian",
            Self::FromFile(_) => "From File",
        };
        write!(f, "{dist_string}")
    }
}
