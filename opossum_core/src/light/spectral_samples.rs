#![warn(missing_docs)]
//! What the samples of a pulse tell about it.
//!
//! In a ray model, a pulse is a set of samples: rays of one angular frequency each, with the time they
//! arrive at and their energy.
use crate::utils::{math_utils::weighted_standard_deviation, to_f64};
use uom::si::{
    angular_velocity::radian_per_second,
    f64::{AngularVelocity, Energy, Time},
    time::second,
};

/// The spread of a frequency grid, a relative deviation of a sample from its grid frequency
/// beyond which the samples are not on one grid.
const GRID_TOLERANCE: f64 = 1e-6;

/// Returns the RMS widths `σ_t` and `σ_ω` of a pulse: the energy-weighted spreads of the arrival time
/// and of the angular frequency of its samples.
///
/// Rays know the group delay only. So `σ_t` is zero if all frequencies arrive at once, although no
/// pulse is shorter than its spectrum allows; for a Gaussian one, that is `1/(2·σ_ω)`.
///
/// # Arguments
///
/// * `samples` - the arrival time, the angular frequency and the energy of each sample.
///
/// # Returns
///
/// The widths, or `NaN` if the samples carry no energy.
pub(crate) fn rms_widths(
    samples: &(impl Iterator<Item = (Time, AngularVelocity, Energy)> + Clone),
) -> (Time, AngularVelocity) {
    let times = samples.clone().map(|(time, _, e)| (time.value, e.value));
    let omegas = samples.clone().map(|(_, omega, e)| (omega.value, e.value));
    (
        Time::new::<second>(weighted_standard_deviation(&times)),
        AngularVelocity::new::<radian_per_second>(weighted_standard_deviation(&omegas)),
    )
}

/// Returns the spacing of the equidistant frequency grid that the samples of a continuous spectrum
/// lie on. Laser lines in general lie on none.
///
/// # Arguments
///
/// * `samples` - the place of each sample in its spectrum, and its angular frequency. Samples may be
///   missing, and several may have the same place.
///
/// # Returns
///
/// The spacing, negative if the frequency falls from place to place, or `None` if there is no such
/// grid, or only one place or one frequency.
pub(crate) fn frequency_spacing(
    samples: &(impl Iterator<Item = (u32, AngularVelocity)> + Clone),
) -> Option<AngularVelocity> {
    let (first_place, first) = samples.clone().min_by_key(|(place, _)| *place)?;
    let (last_place, last) = samples.clone().max_by_key(|(place, _)| *place)?;
    let spacing = (last - first) / to_f64(last_place - first_place);
    let on_grid = samples.clone().all(|(place, omega)| {
        let grid = first + spacing * to_f64(place - first_place);
        (omega - grid).abs() <= spacing.abs() * GRID_TOLERANCE
    });
    (on_grid && spacing.value.is_normal()).then_some(spacing)
}
