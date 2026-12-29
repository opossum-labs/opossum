#![warn(missing_docs)]
//! How finely a gain model resolves the medium.
use super::inversion_field::CellIndex;
use crate::{error::OpmResult, generic_validators::AllNotZero, validated, validated_type};
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A number of cells that is guaranteed to be non-zero.
type ValidatedCellCount = validated_type!(usize, AllNotZero);

/// How many cells the medium is resolved into across the aperture by default.
const DEFAULT_TRANSVERSAL_CELLS: usize = 32;
/// How many cells the medium is resolved into along the optical axis by default.
const DEFAULT_LONGITUDINAL_CELLS: usize = 16;

/// The grid a gain model resolves the medium on, along the body's x, y and z axis.
///
/// It belongs to the gain model rather than to the pump: a pump states only a shape, which can be
/// sampled on any grid, while the model reads, and later depletes, the inversion cell by cell.
#[derive(
    Serialize, Deserialize, ToSchema, Debug, Clone, Copy, PartialEq, Eq, EnsureValidated, JsonSchema,
)]
#[serde(try_from = "NonValidatedMediumGrid")]
pub struct MediumGrid {
    #[schema(value_type = usize)]
    #[schemars(with = "usize")]
    x: ValidatedCellCount,
    #[schema(value_type = usize)]
    #[schemars(with = "usize")]
    y: ValidatedCellCount,
    #[schema(value_type = usize)]
    #[schemars(with = "usize")]
    z: ValidatedCellCount,
}

/// Deserialization shim for [`MediumGrid`], so that a file cannot state a grid without cells.
#[derive(Deserialize, JsonSchema)]
struct NonValidatedMediumGrid {
    x: usize,
    y: usize,
    z: usize,
}

impl TryFrom<NonValidatedMediumGrid> for MediumGrid {
    type Error = String;
    fn try_from(helper: NonValidatedMediumGrid) -> Result<Self, Self::Error> {
        Self::new((helper.x, helper.y, helper.z)).map_err(|e| e.to_string())
    }
}

impl Default for MediumGrid {
    /// A grid of 32 × 32 × 16 cells, fine enough for a smooth pump and quick to lay out.
    fn default() -> Self {
        Self {
            x: validated!(DEFAULT_TRANSVERSAL_CELLS, AllNotZero).unwrap(),
            y: validated!(DEFAULT_TRANSVERSAL_CELLS, AllNotZero).unwrap(),
            z: validated!(DEFAULT_LONGITUDINAL_CELLS, AllNotZero).unwrap(),
        }
    }
}

impl MediumGrid {
    /// Create a grid.
    ///
    /// # Arguments
    ///
    /// * `cells` - the number of cells along the body's x, y and z axis.
    ///
    /// # Errors
    ///
    /// This function returns an error if any of the three counts is zero.
    pub fn new(cells: CellIndex) -> OpmResult<Self> {
        let (x, y, z) = cells;
        Ok(Self {
            x: validated!(x, AllNotZero)?,
            y: validated!(y, AllNotZero)?,
            z: validated!(z, AllNotZero)?,
        })
    }
    /// Return the number of cells along the body's x, y and z axis.
    #[must_use]
    pub const fn cells(&self) -> CellIndex {
        (*self.x.get(), *self.y.get(), *self.z.get())
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_grid_without_cells_is_refused() -> OpmResult<()> {
        for refused in [(0, 4, 4), (4, 0, 4), (4, 4, 0)] {
            assert!(MediumGrid::new(refused).is_err(), "{refused:?}");
        }
        assert_eq!(MediumGrid::new((1, 2, 3))?.cells(), (1, 2, 3));
        assert_eq!(MediumGrid::default().cells(), (32, 32, 16));
        Ok(())
    }

    #[test]
    fn a_grid_in_a_file_is_validated() -> OpmResult<()> {
        let text = ron::to_string(&MediumGrid::new((4, 5, 6))?).unwrap();
        assert_eq!(text, "(x:4,y:5,z:6)");
        assert_eq!(ron::from_str(&text), Ok(MediumGrid::new((4, 5, 6))?));
        assert!(ron::from_str::<MediumGrid>("(x:4,y:0,z:6)").is_err());
        Ok(())
    }
}
