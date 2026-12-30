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
/// How many times longer than its spectrum allows at least a pulse has to last, in a medium whose gain
/// line is far wider than that spectrum.
///
/// Measured against a solver of the electric field, in one to eight passes at gains up to 2.5: the
/// shift of the mean wavelength then errs by less than 5 % and the energy by less than 0.4 %.
pub const MIN_STRETCH: f64 = 10.0;
/// By which share the interference of light that came over several paths may change the fluence of a
/// pass, for an energy within 1 %.
///
/// The energy behind the medium errs by no more than the fluence in front of it: the stronger the
/// light, the less a saturating medium amplifies it.
pub const MAX_INTERFERENCE: f64 = 0.01;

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
    /// Light that came over several paths interferes in the medium.
    Interference {
        /// The number of the pass.
        pass: usize,
        /// The share by which the fluence may be higher or lower than the energies add up to.
        share: f64,
    },
    /// A pulse is so short that its colors do not pass one after the other.
    ShortPulse {
        /// The number of the pass.
        pass: usize,
        /// How many times longer the pulse lasts than its spectrum allows at least.
        stretch: f64,
        /// How many times it should.
        needed: f64,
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
            Self::Interference { pass, share } => write!(
                f,
                "in pass {pass}, the same light arrives over several paths at once and interferes. \
                 The energies of the paths are added up instead, so the fluence may be off by up to \
                 {:.0} %. Bring the paths together behind the medium, or let them differ by at least \
                 three times the shortest duration the spectrum allows.",
                100.0 * share
            ),
            Self::ShortPulse {
                pass,
                stretch,
                needed,
            } => write!(
                f,
                "in pass {pass}, a pulse lasts only {stretch:.1} times as long as its spectrum allows \
                 at least. Below {needed:.0}, its colors share the inversion instead of finding it one \
                 after the other. The energy may come out too low, and a chirp shifts the spectrum too \
                 much. Stretch the pulse, for example with a larger group delay dispersion (GDD)."
            ),
        }
    }
}
