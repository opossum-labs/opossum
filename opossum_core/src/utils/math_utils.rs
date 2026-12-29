//! various simple helper functions (e.g. number format conversion)

use nalgebra::{Point2, Point3};
use num_traits::AsPrimitive;
use uom::si::f64::Length;

/// Converts any integer primitive to an `f64`.
///
/// This generic function centralizes the `as` cast to avoid repeating
/// `#[allow(clippy::cast_precision_loss)]` for each integer type.
///
/// # Note on Precision
/// This cast may lose precision if the source integer type has more than 53 bits
/// of precision (e.g., a `u64` or `i64` with a large value).
#[must_use]
#[inline]
#[allow(clippy::cast_precision_loss)]
pub fn to_f64<T>(value: T) -> f64
where
    T: AsPrimitive<f64>,
{
    value.as_()
}

/// Safely converts an `f64` value to a `usize`.
///
/// This function returns `Some(value)` if the `f64` is non-negative, finite, and
/// fits within the bounds of `usize`. Otherwise, it returns `None`.
/// This avoids unexpected truncation or panics from a direct `as` cast.
#[must_use]
#[inline]
pub fn try_f64_to_usize(value: f64) -> Option<usize> {
    #[allow(clippy::cast_precision_loss)]
    if value.is_sign_positive() && value.is_finite() && value <= usize::MAX as f64 {
        // This cast is now safe due to the checks above.
        #[allow(clippy::cast_possible_truncation)]
        #[allow(clippy::cast_sign_loss)]
        Some(value as usize)
    } else {
        None
    }
}

/// Safely converts an `f64` value to a `u8`.
///
/// This function returns `Some(value)` if the `f64` is non-negative, finite, and
/// fits within the bounds of `usize`. Otherwise, it returns `None`.
/// This avoids unexpected truncation or panics from a direct `as` cast.
#[must_use]
#[inline]
pub fn try_f64_to_u8(value: f64) -> Option<u8> {
    #[allow(clippy::cast_precision_loss)]
    if value.is_sign_positive() && value.is_finite() && value <= f64::from(u8::MAX) {
        // This cast is now safe due to the checks above.
        #[allow(clippy::cast_possible_truncation)]
        #[allow(clippy::cast_sign_loss)]
        Some(value as u8)
    } else {
        None
    }
}

/// Calculates the 2D Euclidean distance between two nalgebra points.
#[must_use]
pub fn distance_2d_point(point1: &Point2<Length>, point2: &Point2<Length>) -> Length {
    let dx = point1.x - point2.x;
    let dy = point1.y - point2.y;
    (dx * dx + dy * dy).sqrt()
}

/// Calculates the 3D Euclidean distance between two nalgebra points.
#[must_use]
pub fn distance_3d_point(point1: &Point3<Length>, point2: &Point3<Length>) -> Length {
    let dx = point1.x - point2.x;
    let dy = point1.y - point2.y;
    let dz = point1.z - point2.z;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// The signed area of a triangle: positive if its corners run counterclockwise.
#[must_use]
pub fn signed_area([a, b, c]: [Point2<f64>; 3]) -> f64 {
    (b - a).perp(&(c - a)) / 2.0
}

/// Returns the full width at half maximum of a curve sampled at ascending positions.
///
/// The half-maximum crossings are interpolated linearly between neighboring samples; a curve
/// that is still above half its maximum at an end counts that end as its crossing. Shared by the
/// spectrum and the temporal profile of a pulse.
///
/// # Arguments
///
/// * `data` - the samples as (position, value), sorted by position.
///
/// # Returns
///
/// The width in the unit of the positions, or `None` if there are fewer than two samples or no
/// positive, finite maximum.
#[must_use]
pub fn full_width_at_half_maximum(data: &[(f64, f64)]) -> Option<f64> {
    let max_val = data.iter().map(|(_, val)| *val).fold(0.0f64, f64::max);
    if data.len() < 2 || max_val <= 0.0 || !max_val.is_finite() {
        return None;
    }
    let half_max = 0.5 * max_val;
    let crossing = |(x0, y0): (f64, f64), (x1, y1): (f64, f64)| {
        if (y1 - y0).abs() < f64::EPSILON {
            x0
        } else {
            x0 + (half_max - y0) * (x1 - x0) / (y1 - y0)
        }
    };
    let left_idx = data.iter().position(|(_, val)| *val >= half_max)?;
    let left = match left_idx.checked_sub(1).and_then(|i| data.get(i)) {
        Some(&before) => crossing(before, *data.get(left_idx)?),
        None => data.first()?.0,
    };
    let right_idx = data.iter().rposition(|(_, val)| *val >= half_max)?;
    let right = match data.get(right_idx + 1) {
        Some(&after) => crossing(*data.get(right_idx)?, after),
        None => data.last()?.0,
    };
    (right >= left).then_some(right - left)
}

/// Returns the standard deviation of weighted values: the root of the weighted mean of their
/// squared distances from their weighted mean.
///
/// # Arguments
///
/// * `values` - each value and its weight.
///
/// # Returns
///
/// The deviation in the unit of the values, or `NaN` if the weights add up to zero.
#[must_use]
pub fn weighted_standard_deviation(values: impl Iterator<Item = (f64, f64)> + Clone) -> f64 {
    let total: f64 = values.clone().map(|(_, weight)| weight).sum();
    let mean_of = |f: &dyn Fn(f64) -> f64| {
        let weighted = values.clone().map(|(value, weight)| f(value) * weight);
        weighted.sum::<f64>() / total
    };
    let mean = mean_of(&|value| value);
    mean_of(&|value| (value - mean).powi(2)).sqrt()
}

#[cfg(test)]
mod test {
    use super::*; // Use super to import from the parent module
    use crate::millimeter;
    use approx::assert_abs_diff_eq; // Assuming millimeter! is in crate root

    #[test]
    fn test_to_f64() {
        assert_eq!(to_f64(10_usize), 10.0_f64);
        assert_eq!(to_f64(-20_i32), -20.0_f64);
        assert_eq!(to_f64(30_isize), 30.0_f64);
    }

    #[test]
    fn test_try_f64_to_usize() {
        assert_eq!(try_f64_to_usize(123.45), Some(123));
        assert_eq!(try_f64_to_usize(0.0), Some(0));
        assert_eq!(try_f64_to_usize(-10.0), None); // Negative
        assert_eq!(try_f64_to_usize(f64::NAN), None); // Not a number
        assert_eq!(try_f64_to_usize(f64::INFINITY), None); // Infinite
        // Test boundary
        assert_eq!(try_f64_to_usize(usize::MAX as f64), Some(usize::MAX));
    }

    /// A triangle 0, 2, 4, 2, 0 at x = 0..4 is at half maximum (2) at x = 1 and x = 3, which are
    /// samples; the peak 0, 4, 0 has its crossings interpolated halfway to its neighbors.
    #[test]
    fn full_width_at_half_maximum_interpolates_the_crossings() {
        let triangle = [(0.0, 0.0), (1.0, 2.0), (2.0, 4.0), (3.0, 2.0), (4.0, 0.0)];
        assert_abs_diff_eq!(full_width_at_half_maximum(&triangle).unwrap(), 2.0);
        let peak = [(0.0, 0.0), (1.0, 4.0), (2.0, 0.0)];
        assert_abs_diff_eq!(full_width_at_half_maximum(&peak).unwrap(), 1.0);
    }
    /// A curve still above half maximum at its ends counts the ends as crossings.
    #[test]
    fn full_width_at_half_maximum_stops_at_the_ends() {
        let plateau = [(0.0, 3.0), (1.0, 4.0), (2.0, 3.0)];
        assert_abs_diff_eq!(full_width_at_half_maximum(&plateau).unwrap(), 2.0);
    }
    #[test]
    fn full_width_at_half_maximum_needs_two_samples_and_a_positive_maximum() {
        assert!(full_width_at_half_maximum(&[]).is_none());
        assert!(full_width_at_half_maximum(&[(0.0, 1.0)]).is_none());
        assert!(full_width_at_half_maximum(&[(0.0, 0.0), (1.0, 0.0)]).is_none());
        assert!(full_width_at_half_maximum(&[(0.0, 1.0), (1.0, f64::INFINITY)]).is_none());
    }

    /// The values 1 and 3 with the weights 3 and 1 have the mean 1.5 and the variance
    /// (3·0.5² + 1·1.5²)/4 = 0.75, all exact in floating point. The scale of the weights does not
    /// count, and without any weight there is no deviation.
    #[test]
    fn weighted_standard_deviation_weighs_the_mean_and_the_distances() {
        let deviation = |weights: [f64; 2]| {
            weighted_standard_deviation([1.0, 3.0].into_iter().zip(weights.into_iter()))
        };
        assert_eq!(deviation([3.0, 1.0]), 0.75_f64.sqrt());
        assert_eq!(deviation([0.75, 0.25]), 0.75_f64.sqrt());
        assert!(deviation([0.0, 0.0]).is_nan());
    }

    #[test]
    fn distance() {
        let p1 = millimeter!(0.0, 0.0);
        assert_eq!(
            distance_2d_point(&p1, &millimeter!(0.0, 0.0)),
            millimeter!(0.0)
        );
        assert_eq!(
            distance_2d_point(&p1, &millimeter!(1.0, 0.0)),
            millimeter!(1.0)
        );
        assert_eq!(
            distance_2d_point(&p1, &millimeter!(-1.0, 0.0)),
            millimeter!(1.0)
        );
        assert_abs_diff_eq!(
            distance_2d_point(&p1, &millimeter!(1.0, 1.0)).value,
            millimeter!(f64::sqrt(2.0)).value
        );
    }

    #[test]
    fn distance_3d() {
        let p1 = millimeter!(0.0, 0.0, 0.0);
        assert_eq!(
            distance_3d_point(&p1, &millimeter!(0.0, 0.0, 0.0)),
            millimeter!(0.0)
        );
        assert_eq!(
            distance_3d_point(&p1, &millimeter!(0.0, 0.0, 1.0)),
            millimeter!(1.0)
        );
        assert_eq!(
            distance_3d_point(&p1, &millimeter!(0.0, 0.0, -1.0)),
            millimeter!(1.0)
        );
        assert_abs_diff_eq!(
            distance_3d_point(&p1, &millimeter!(1.0, 1.0, 1.0)).value,
            millimeter!(f64::sqrt(3.0)).value
        );
    }
}
