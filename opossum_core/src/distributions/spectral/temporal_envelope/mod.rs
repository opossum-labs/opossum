//! Envelopes in time of a narrowband pulse.
use std::fmt::Display;

use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::EnumIter;
use uom::si::f64::Time;

use crate::utils::default_from_name::DefaultFromName;

pub mod temp_flat_top;
pub mod temp_gaussian;
pub use temp_flat_top::TempFlatTop;
pub use temp_gaussian::TempGaussian;

/// The envelope in time of a narrowband pulse.
#[derive(
    Debug, Clone, PartialEq, Serialize, Deserialize, EnumIter, EnsureValidated, JsonSchema,
)]
pub enum TemporalEnvelope {
    /// A Gaussian or super-Gaussian envelope; see [`TempGaussian`].
    Gaussian(TempGaussian),
    /// A flat envelope; see [`TempFlatTop`].
    FlatTop(TempFlatTop),
}

impl TemporalEnvelope {
    /// Returns the samples of this envelope: their times and their shares of the energy, which
    /// add up to 1.
    #[must_use]
    pub fn samples(&self) -> Vec<(Time, f64)> {
        match self {
            Self::Gaussian(gaussian) => gaussian.samples(),
            Self::FlatTop(flat_top) => flat_top.samples(),
        }
    }
}

impl Default for TemporalEnvelope {
    fn default() -> Self {
        Self::Gaussian(TempGaussian::default())
    }
}

impl DefaultFromName for TemporalEnvelope {}

impl Display for TemporalEnvelope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Gaussian(_) => "Gaussian",
            Self::FlatTop(_) => "Flat top",
        };
        write!(f, "{name}")
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use strum::IntoEnumIterator;

    #[test]
    fn the_shares_of_every_envelope_add_up_to_one() {
        for envelope in TemporalEnvelope::iter() {
            let total: f64 = envelope.samples().iter().map(|(_, share)| share).sum();
            assert!((total - 1.0).abs() < 1e-14, "{envelope:?}: {total}");
        }
    }
    #[test]
    fn every_variant_is_found_by_its_name() {
        for variant in TemporalEnvelope::iter() {
            assert_eq!(
                TemporalEnvelope::default_from_name(&variant.to_string()),
                Some(variant)
            );
        }
    }
    /// A file cannot carry an envelope of negative duration or without samples.
    #[test]
    fn a_hand_edited_file_cannot_smuggle_past_the_validation() {
        for ron in [
            "Gaussian((fwhm: -1e-10, power: 1.0, num_points: 5))",
            "FlatTop((duration: 1e-10, num_points: 0))",
        ] {
            assert!(ron::from_str::<TemporalEnvelope>(ron).is_err(), "{ron}");
        }
        assert!(
            ron::from_str::<TemporalEnvelope>("FlatTop((duration: 1e-10, num_points: 3))").is_ok()
        );
    }
}
