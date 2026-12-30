#![warn(missing_docs)]
//! What the passes through an amplifier did to the light and to the medium.
use crate::properties::Proptype;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::f64::Energy;

/// What one pass through an amplifier did to the light and to the medium.
///
/// The energies are those in the medium: behind the face the light enters by and in front of the one
/// it leaves by, so what the faces reflect is not part of them. Light that does not cross the medium
/// takes no part. All values are in SI units when serialized.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PassSummary {
    /// The energy of the light where it enters the medium, in J.
    #[schemars(with = "f64")]
    pub energy_in: Energy,
    /// The energy of the light where it leaves the medium, in J.
    #[schemars(with = "f64")]
    pub energy_out: Energy,
    /// The small-signal gain the pass found: at the reference wavelength of the inversion, along the
    /// line through the center of the light, without the absorption of the host. `None` without
    /// light, or if that line misses the medium. Behind passes that depleted the center more than
    /// its surroundings, the light as a whole may gain more than this.
    pub small_signal_gain: Option<f64>,
    /// The energy the light took from the ions, in J; negative if they absorbed more than they
    /// emitted. It is what the light gained and what the host absorbed of it on the way.
    #[schemars(with = "f64")]
    pub extracted: Energy,
    /// The energy stored in the medium behind the pass, in J, counted like that of the
    /// [`InversionSummary`](super::InversionSummary). Since the last pass it has fallen by what this
    /// one took and by the decay of the excited ions meanwhile.
    #[schemars(with = "f64")]
    pub stored_energy_left: Energy,
    /// How reliable the pass is, or `None` without light or if the light does not deplete the medium:
    /// every ray then finds the inversion of the pump, whatever the others do.
    pub reliability: Option<PassReliability>,
}

/// The numbers that tell how reliable the computation of a pass is that depletes the medium.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PassReliability {
    /// The number of rays that share a cell, as the light meets it on average. With too few, the
    /// energy comes out too low (see [`MIN_RAYS_PER_CELL`](super::pass_warning::MIN_RAYS_PER_CELL)).
    pub rays_per_cell: f64,
    /// The number of cells across the radius of the beam, where it is narrower. With too few, the
    /// energy comes out too high (see
    /// [`MIN_CELLS_PER_RADIUS`](super::pass_warning::MIN_CELLS_PER_RADIUS)).
    pub cells_per_radius: f64,
    /// The number of slices the light passed in, between which the medium was brought up to date.
    pub slices: usize,
    /// The photons the light gained less the ions the medium lost, as a share of the photons and the
    /// excited ions there were before. More than rounding here is an error of the program.
    pub photon_balance: f64,
}

impl PassSummary {
    /// Return the factor the energy of the light grew by, or `None` without light.
    #[must_use]
    pub fn gain(&self) -> Option<f64> {
        let gain = (self.energy_out / self.energy_in).value;
        gain.is_finite().then_some(gain)
    }
}

/// The passes through an amplifier in an analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AmplifierPasses {
    /// The energy stored in the medium before the first pass, in J.
    #[schemars(with = "f64")]
    pub stored_energy: Energy,
    /// The passes in the order they were computed.
    pub passes: Vec<PassSummary>,
}
impl From<AmplifierPasses> for Proptype {
    fn from(value: AmplifierPasses) -> Self {
        Self::AmplifierPasses(value)
    }
}
