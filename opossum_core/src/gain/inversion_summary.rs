#![warn(missing_docs)]
//! The quantities that follow from how strongly a medium is inverted.
use crate::properties::Proptype;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::f64::{Energy, Length, RadiantExposure, ReciprocalLength, VolumetricNumberDensity};
use utoipa::ToSchema;

/// What the inversion of a medium amounts to before light passes it.
///
/// A model with an absolute population takes one number, such as an axial gain or a stored energy.
/// This states all the others that follow from it, so that a user can judge whether the operating
/// point is plausible. All values are in SI units when serialized.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema, JsonSchema)]
pub struct InversionSummary {
    /// The wavelength the gains and the photon energy refer to, in m.
    #[schema(value_type = f64)]
    #[schemars(with = "f64")]
    pub reference_wavelength: Length,
    /// The density `N₂,max` of excited ions where the pump reaches its peak, in 1/m³.
    #[schema(value_type = f64)]
    #[schemars(with = "f64")]
    pub peak_density: VolumetricNumberDensity,
    /// The share `N₂,max / N_tot` of the dopant ions excited there, between 0 and 1.
    pub peak_fraction: f64,
    /// The small-signal gain coefficient there, in 1/m; negative if the medium absorbs.
    #[schema(value_type = f64)]
    #[schemars(with = "f64")]
    pub peak_gain_coefficient: ReciprocalLength,
    /// The saturation fluence `hν/(σ_e + σ_a)`, in J/m².
    #[schema(value_type = f64)]
    #[schemars(with = "f64")]
    pub saturation_fluence: RadiantExposure,
    /// The energy `hν·N₂` stored in the whole medium, in J.
    #[schema(value_type = f64)]
    #[schemars(with = "f64")]
    pub stored_energy: Energy,
    /// What one pass along the crystal axis finds, or `None` if that axis misses the medium, as in
    /// a medium with a central bore.
    pub axis: Option<AxisSummary>,
}
impl From<InversionSummary> for Proptype {
    fn from(value: InversionSummary) -> Self {
        Self::InversionSummary(value)
    }
}

/// What one pass along the crystal axis of an inverted medium finds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema, JsonSchema)]
pub struct AxisSummary {
    /// The small-signal energy gain factor of the pass; below one if the medium absorbs.
    pub gain: f64,
    /// The energy `hν·∫N₂ ds` stored along the axis per area, in J/m².
    #[schema(value_type = f64)]
    #[schemars(with = "f64")]
    pub stored_fluence: RadiantExposure,
}
