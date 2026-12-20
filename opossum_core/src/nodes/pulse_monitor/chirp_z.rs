#![warn(missing_docs)]
//! The chirp z-transform: a sum over equidistant frequencies at equidistant times, whatever the
//! spacing of both.

use std::sync::Arc;

use nalgebra::Complex;
use num_traits::Zero;
use rustfft::{Fft, FftPlanner};
use uom::si::{angle::radian, f64::Angle};

use crate::utils::to_f64;

/// Computes X_n = Σ_k x_k·e^(−i·θ·k·n) for n = 0, 1, … with Fourier transforms.
///
/// A plain Fourier transform ties the angle θ to its length, so light of sources with different
/// spectra would come out at different times. With k·n = (k² + n² − (n − k)²)/2 the sum is a
/// convolution with the chirp e^(i·θ·m²/2) for any θ (Bluestein's algorithm). It takes of order
/// L·log L steps, L the number of terms and times together, instead of their product.
pub(super) struct ChirpZTransform {
    /// The chirp e^(i·θ·m²/2) for m = 0, 1, …, up to the last term or time.
    chirp: Vec<Complex<f64>>,
    /// The Fourier transform of the chirp from the last term before to the last time after zero,
    /// divided by its length, which the transforms do not normalize.
    kernel: Vec<Complex<f64>>,
    /// The largest number of terms.
    terms: usize,
    /// The number of times.
    times: usize,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
}

impl ChirpZTransform {
    /// Prepares the transform of up to `terms` terms to `times` times.
    ///
    /// # Arguments
    ///
    /// * `planner` - plans the Fourier transforms and keeps them for transforms of the same length.
    /// * `terms` - the largest number of terms.
    /// * `times` - the number of times.
    /// * `angle` - the angle θ by which the phase of a term falls behind that of the one before it,
    ///   from one time to the next.
    pub(super) fn new(
        planner: &mut FftPlanner<f64>,
        terms: usize,
        times: usize,
        angle: Angle,
    ) -> Self {
        let chirp: Vec<Complex<f64>> = (0..terms.max(times))
            .map(|m| Complex::from_polar(1.0, 0.5 * angle.get::<radian>() * to_f64(m).powi(2)))
            .collect();
        // long enough that the ends of the convolution do not overlap, and fast to transform
        let least = terms + times;
        let length = least
            .next_power_of_two()
            .min(3 * least.div_ceil(3).next_power_of_two());
        let forward = planner.plan_fft_forward(length);
        let inverse = planner.plan_fft_inverse(length);
        let mut kernel = vec![Complex::zero(); length];
        for (value, chirp) in kernel.iter_mut().zip(chirp.iter().take(times)) {
            *value = chirp / to_f64(length);
        }
        // the chirp before zero, which is even, wraps around to the end
        let before_zero = chirp.iter().take(terms).skip(1);
        for (value, chirp) in kernel.iter_mut().rev().zip(before_zero) {
            *value = chirp / to_f64(length);
        }
        forward.process(&mut kernel);
        Self {
            chirp,
            kernel,
            terms,
            times,
            forward,
            inverse,
        }
    }
    /// Returns the sum at each time.
    ///
    /// # Arguments
    ///
    /// * `terms` - the terms x_k. Terms beyond the number this transform was prepared for are left
    ///   out.
    pub(super) fn transform(&self, terms: &[Complex<f64>]) -> Vec<Complex<f64>> {
        let mut values = vec![Complex::zero(); self.kernel.len()];
        let terms = terms.iter().take(self.terms).zip(&self.chirp);
        for (value, (term, chirp)) in values.iter_mut().zip(terms) {
            *value = term * chirp.conj();
        }
        self.forward.process(&mut values);
        for (value, kernel) in values.iter_mut().zip(&self.kernel) {
            *value *= kernel;
        }
        self.inverse.process(&mut values);
        values.truncate(self.times);
        for (value, chirp) in values.iter_mut().zip(&self.chirp) {
            *value *= chirp.conj();
        }
        values
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The transform is the sum itself, for fewer and for more times than terms, for angles of either
    /// sign and none that fits a Fourier transform.
    ///
    /// A phase φ is rounded by φ·2^(−53), at most θ·m²/2 in the chirp and θ·k·n in the sum, together
    /// less than 2·θ·m² with m the larger number of both. The three Fourier transforms round each
    /// value some ten times for each of their log₂(L) < 11 stages, less than 400 times in all. Each
    /// rounding counts with at most the sum of all |x_k|.
    #[test]
    fn the_transform_is_the_sum() {
        for (terms, times, angle) in [
            (1, 1, 0.3),
            (1, 40, 0.3),
            (40, 1, 0.3),
            (50, 400, 0.0123),
            (50, 400, -0.0123),
            (300, 70, 0.7),
        ] {
            let x: Vec<Complex<f64>> = (0..terms)
                .map(|k| Complex::from_polar(1.0 + to_f64(k % 7), 1.3 * to_f64(k * k)))
                .collect();
            let angle_of = Angle::new::<radian>(angle);
            let transform = ChirpZTransform::new(&mut FftPlanner::new(), terms, times, angle_of);
            let result = transform.transform(&x);
            assert_eq!(result.len(), times);
            let total: f64 = x.iter().map(|x| x.norm()).sum();
            let largest_phase = 2.0 * f64::abs(angle) * to_f64(terms.max(times)).powi(2);
            let tolerance = (largest_phase + 400.0) * 0.5 * f64::EPSILON * total;
            for (n, value) in result.iter().enumerate() {
                let sum: Complex<f64> = x
                    .iter()
                    .enumerate()
                    .map(|(k, x)| x * Complex::from_polar(1.0, -angle * to_f64(k * n)))
                    .sum();
                let error = (value - sum).norm();
                assert!(error < tolerance, "{terms} to {times}, {n}: {error:e}");
            }
        }
    }
}
