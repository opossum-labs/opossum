#![warn(missing_docs)]
//! What makes the result of a pass through a medium unreliable.
use crate::properties::proptype::format_value_with_prefix;
use std::fmt::Display;
use uom::si::{f64::Time, time::second};

/// How many rays a cell needs, on average, for an energy within 1 %.
///
/// Measured with Gaussian beams of 91 to 24 571 rays on grids of 8 × 8 to 64 × 64 cells against the
/// exact energy: 4 rays per cell err by up to 1.2 %, 5 by 0.4 %, a single one by 10 to 60 %.
pub const MIN_RAYS_PER_CELL: f64 = 5.0;
/// How many cells the radius of a beam (1/e²) needs for an energy within 1 % behind one pass.
///
/// Measured as [`MIN_RAYS_PER_CELL`]: the energy errs by 7 % divided by the square of that number.
pub const MIN_CELLS_PER_RADIUS: f64 = 3.0;
/// How many cells the radius of a beam (1/e²) needs for an energy within 1 % behind several passes
/// through the same cells.
///
/// The passes add up their errors. Measured with chains of 4 to 16 passes at gains of 1.5 to 5: the
/// energy errs by up to 25 % divided by the square of that number.
pub const MIN_CELLS_PER_RADIUS_MULTIPASS: f64 = 5.0;

/// A reason why the energy or the inversion a pass leaves may be wrong, although the pass could be
/// computed.
///
/// The passes of a medium are counted from 1, and only those that deplete it. A pass that does not is
/// exact in this respect: each of its rays finds the inversion of the pump.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PassWarning {
    /// Too few rays share the cells of the medium.
    FewRays {
        /// The number of the pass.
        pass: usize,
        /// The number of rays per cell, as the light of the pass meets it on average.
        rays_per_cell: f64,
    },
    /// The cells are too coarse for the beam.
    CoarseCells {
        /// The number of the pass.
        pass: usize,
        /// The number of cells across the radius of the beam, where it is narrower.
        cells_per_radius: f64,
        /// How many of them this pass needs.
        needed: f64,
    },
    /// The pass begins before an earlier one has left the medium.
    Overlap {
        /// The number of the pass.
        pass: usize,
        /// The number of the earlier pass.
        earlier: usize,
        /// How long before the end of the earlier pass this one begins.
        by: Time,
    },
}
impl Display for PassWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FewRays {
                pass,
                rays_per_cell,
            } => write!(
                f,
                "in pass {pass}, only {rays_per_cell:.1} rays share a cell of the medium. Below \
                 {MIN_RAYS_PER_CELL}, the energy comes out too low. Use more rays or a coarser grid."
            ),
            Self::CoarseCells {
                pass,
                cells_per_radius,
                needed,
            } => write!(
                f,
                "in pass {pass}, only {cells_per_radius:.1} cells of the medium cover the radius of \
                 the beam. Below {needed}, the energy comes out too high. Use a finer \
                 grid."
            ),
            Self::Overlap { pass, earlier, by } => write!(
                f,
                "pass {pass} begins {}s before pass {earlier} has left the medium. The passes are \
                 computed one after the other, so the saturation is wrong where they meet.",
                format_value_with_prefix(by.get::<second>()).trim_start()
            ),
        }
    }
}
