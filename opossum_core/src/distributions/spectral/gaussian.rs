use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::f64::Length;

use super::{ContinuousSpectrum, SpectralShape};
use crate::{
    error::OpmResult,
    generic_validators::{AllNormal, AllNotZero, AllPositive, SecondLarger},
    meter, nanometer,
    types::{SiScalarSchema, schema_helper_types::Tuple2Schema},
    utils::{griddata::linspace, math_distribution_functions::gaussian},
    validated, validated_type,
};
use kahan::KahanSummator;
use opm_macros_lib::EnsureValidated;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
pub struct Gaussian {
    #[schemars(with = "Tuple2Schema")]
    wvl_range: validated_type!((Length, Length), SecondLarger && AllPositive && AllNormal),
    #[schemars(with = "usize")]
    num_points: validated_type!(usize, AllNotZero),
    #[schemars(with = "SiScalarSchema")]
    mu: validated_type!(Length, AllPositive && AllNormal),
    #[schemars(with = "SiScalarSchema")]
    fwhm: validated_type!(Length, AllPositive && AllNormal),
    #[schemars(with = "f64")]
    power: validated_type!(f64, AllPositive && AllNormal),
}

impl Gaussian {
    /// Create a new Gaussian distribution generator
    ///
    /// # Attributes
    ///
    /// - `mu`: the mean value  -> Shifts the distribution n to be centered at `mu`
    /// - `fwhm`: the full-with at half maximum of the gaussian
    /// - `power`: the power of the distribution. A standard Gaussian distribution has a power of 1. Larger powers are so called super-Gaussians
    ///
    /// # Errors
    ///
    /// This function will return an error if
    ///   - the mean value are non-finite
    ///   - the fwhm are non-finite, zero or below zero
    ///   - the power are non-finite, zero or below zero
    pub fn new(
        wvl_range: (Length, Length),
        num_points: usize,
        mu: Length,
        fwhm: Length,
        power: f64,
    ) -> OpmResult<Self> {
        let mut spec_gaussian = Self::default();
        spec_gaussian.set_fwhm(fwhm)?;
        spec_gaussian.set_mu(mu)?;
        spec_gaussian.set_num_points(num_points)?;
        spec_gaussian.set_power(power)?;
        spec_gaussian.set_wvl_start(wvl_range.0)?;
        spec_gaussian.set_wvl_end(wvl_range.1)?;
        Ok(spec_gaussian)
    }

    /// Returns the start wavelength of the distribution range.
    ///
    /// This corresponds to the lower bound of the wavelength interval.
    ///
    /// # Returns
    /// A [`Length`] value representing the start of the wavelength range.
    #[must_use]
    pub fn wvl_start(&self) -> Length {
        self.wvl_range.get().0
    }

    /// Sets the start wavelength of the distribution range.
    ///
    /// # Parameters
    /// - `start`: A [`Length`] representing the new lower bound of the wavelength range.
    ///
    /// # Errors
    /// Returns an error on validation fail
    pub fn set_wvl_start(&mut self, start: Length) -> OpmResult<()> {
        self.wvl_range.set((start, self.wvl_end()))?;
        Ok(())
    }

    /// Returns the end wavelength of the distribution range.
    ///
    /// This corresponds to the upper bound of the wavelength interval.
    ///
    /// # Returns
    /// A [`Length`] value representing the end of the wavelength range.
    #[must_use]
    pub fn wvl_end(&self) -> Length {
        self.wvl_range.get().1
    }

    /// Sets the end wavelength of the distribution range.
    ///
    /// # Parameters
    /// - `end`: A [`Length`] representing the new upper bound of the wavelength range.
    ///
    /// # Errors
    /// Returns an error on validation fail
    pub fn set_wvl_end(&mut self, end: Length) -> OpmResult<()> {
        self.wvl_range.set((self.wvl_start(), end))?;
        Ok(())
    }

    /// Returns the number of discrete wavelength points used in the distribution.
    ///
    /// # Returns
    /// A `usize` indicating how many spectral samples are generated.
    #[must_use]
    pub const fn num_points(&self) -> usize {
        *self.num_points.get()
    }

    /// Sets the number of discrete wavelength points in the distribution.
    ///
    /// # Parameters
    /// - `num_points`: The number of spectral samples to generate.
    ///
    /// # Errors
    /// Returns an error on validation fail
    pub fn set_num_points(&mut self, num_points: usize) -> OpmResult<()> {
        self.num_points.set(num_points)?;
        Ok(())
    }

    /// Returns the full width at half maximum (FWHM) of the Gaussian distribution.
    ///
    /// This controls the width of the spectral peak.
    ///
    /// # Returns
    /// A [`Length`] value representing the FWHM.
    #[must_use]
    pub const fn fwhm(&self) -> Length {
        *self.fwhm.get()
    }

    /// Sets the full width at half maximum (FWHM) of the Gaussian distribution.
    ///
    /// # Parameters
    /// - `fwhm`: A [`Length`] specifying the width of the spectral peak.
    ///
    /// # Errors
    /// Returns an error on validation fail
    pub fn set_fwhm(&mut self, fwhm: Length) -> OpmResult<()> {
        self.fwhm.set(fwhm)?;
        Ok(())
    }

    /// Returns the mean (center wavelength) of the Gaussian distribution.
    ///
    /// # Returns
    /// A [`Length`] value representing the center wavelength (`μ`).
    #[must_use]
    pub const fn mu(&self) -> Length {
        *self.mu.get()
    }

    /// Sets the mean (center wavelength) of the Gaussian distribution.
    ///
    /// # Parameters
    /// - `mu`: A [`Length`] representing the new center wavelength.
    ///
    /// # Errors
    /// Returns an error on validation fail
    pub fn set_mu(&mut self, mu: Length) -> OpmResult<()> {
        self.mu.set(mu)?;
        Ok(())
    }

    /// Returns the total power of the spectral distribution.
    ///
    /// # Returns
    /// A `f64` value representing the power (intensity scaling factor).
    #[must_use]
    pub const fn power(&self) -> f64 {
        *self.power.get()
    }

    /// Sets the total power of the spectral distribution.
    ///
    /// # Parameters
    /// - `power`: A `f64` value representing the new power level.
    ///
    /// # Errors
    /// Returns an error on validation fail
    pub fn set_power(&mut self, power: f64) -> OpmResult<()> {
        self.power.set(power)?;
        Ok(())
    }

    /// Samples the spectrum at equal steps of angular frequency, in ascending wavelength from the
    /// start to the end of the range.
    ///
    /// Equal steps of ω let a pulse be rebuilt from its samples as a field, which needs one
    /// frequency grid. The Gaussian is a density over λ, so each sample carries the energy of its
    /// ω cell: the density times |dλ/dω| ∝ λ².
    ///
    /// # Errors
    ///
    /// This function returns an error if the wavenumbers of the range are not finite.
    pub fn samples(&self) -> OpmResult<Vec<(Length, f64)>> {
        let (start, end) = (self.wvl_start().value, self.wvl_end().value);
        let wavenumbers = linspace(1.0 / start, 1.0 / end, self.num_points())?;
        // The way over 1/λ may round an end out of the range.
        let wvls: Vec<f64> = wavenumbers
            .iter()
            .map(|k| (1.0 / k).clamp(start, end))
            .collect();
        let density = gaussian(&wvls, self.mu().value, self.fwhm().value, self.power());
        let cell_energies: Vec<f64> = density
            .iter()
            .zip(&wvls)
            .map(|(density, wvl)| density * wvl * wvl)
            .collect();
        let sum: f64 = cell_energies.iter().kahan_sum().sum();
        Ok(cell_energies
            .iter()
            .zip(&wvls)
            .map(|(energy, wvl)| (meter!(*wvl), energy / sum))
            .collect())
    }
}

impl Default for Gaussian {
    fn default() -> Self {
        Self {
            wvl_range: validated!(
                (nanometer!(1000.), nanometer!(1100.)),
                SecondLarger && AllPositive && AllNormal
            )
            .unwrap(),
            num_points: validated!(50_usize, AllNotZero).unwrap(),
            mu: validated!(nanometer!(1054.), AllPositive && AllNormal).unwrap(),
            fwhm: validated!(nanometer!(10.), AllPositive && AllNormal).unwrap(),
            power: validated!(1., AllPositive && AllNormal).unwrap(),
        }
    }
}

impl From<Gaussian> for SpectralShape {
    fn from(g: Gaussian) -> Self {
        Self::Gaussian(g)
    }
}
impl From<Gaussian> for super::SpecDistType {
    /// Returns a continuous spectrum of this shape without a spectral phase.
    fn from(g: Gaussian) -> Self {
        ContinuousSpectrum::from(SpectralShape::from(g)).into()
    }
}
#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        distributions::spectral::{SpecDistType, SpectralPhase, central_wavelength},
        nanometer,
    };
    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use uom::si::{f64::Length, length::nanometer};

    #[test]
    fn new() {
        assert!(
            Gaussian::new(
                (nanometer!(1000.0), nanometer!(2000.0)),
                10,
                nanometer!(1500.0),
                nanometer!(100.0),
                1.0
            )
            .is_ok()
        );
        let test_values = vec![0.0, -0.1, f64::INFINITY, f64::NAN, f64::NEG_INFINITY];
        for value in &test_values {
            assert!(
                Gaussian::new(
                    (nanometer!(1000.0), nanometer!(2000.0)),
                    10,
                    nanometer!(1500.0),
                    nanometer!(100.0),
                    *value
                )
                .is_err()
            );
        }
        let wvl_values: Vec<Length> = test_values.iter().map(|v| nanometer!(*v)).collect();
        for value in &wvl_values {
            assert!(
                Gaussian::new(
                    (*value, nanometer!(2000.0)),
                    10,
                    nanometer!(1500.0),
                    nanometer!(100.0),
                    1.0
                )
                .is_err()
            );
            assert!(
                Gaussian::new(
                    (nanometer!(2000.0), *value),
                    10,
                    nanometer!(1500.0),
                    nanometer!(100.0),
                    1.0
                )
                .is_err()
            );
            assert!(
                Gaussian::new(
                    (nanometer!(1000.0), nanometer!(2000.0)),
                    10,
                    *value,
                    nanometer!(100.0),
                    1.0
                )
                .is_err()
            );
            assert!(
                Gaussian::new(
                    (nanometer!(1000.0), nanometer!(2000.0)),
                    10,
                    nanometer!(1500.0),
                    *value,
                    1.0
                )
                .is_err()
            );
        }
        // invalid wavelength range
        assert!(
            Gaussian::new(
                (nanometer!(500.0), nanometer!(500.0)),
                500,
                nanometer!(750.0),
                nanometer!(10.0),
                1.0
            )
            .is_err()
        );
        assert!(
            Gaussian::new(
                (nanometer!(1000.0), nanometer!(999.0)),
                10,
                nanometer!(1500.0),
                nanometer!(100.0),
                1.0
            )
            .is_err()
        );
        assert!(
            Gaussian::new(
                (nanometer!(1000.0), nanometer!(2000.0)),
                0,
                nanometer!(1500.0),
                nanometer!(100.0),
                1.0
            )
            .is_err()
        );
    }
    /// The samples span the range in ascending wavelength, at equal steps of 1/λ and so of ω, and
    /// their shares add up to 1.
    #[test]
    fn the_samples_are_equidistant_in_frequency() -> OpmResult<()> {
        let gauss = Gaussian::new(
            (nanometer!(1000.0), nanometer!(2000.0)),
            11,
            nanometer!(1500.0),
            nanometer!(500.0),
            1.0,
        )?;
        let values = gauss.samples()?;
        assert_eq!(values.len(), 11);
        assert_abs_diff_eq!(values[0].0.get::<nanometer>(), 1000.0, epsilon = 1e-9);
        assert_abs_diff_eq!(values[10].0.get::<nanometer>(), 2000.0, epsilon = 1e-9);
        // 1/λ falls from 1/1000 nm to 1/2000 nm in 10 equal steps of 1/20000 nm.
        for pair in values.windows(2) {
            let step = 1.0 / pair[0].0.get::<nanometer>() - 1.0 / pair[1].0.get::<nanometer>();
            assert_relative_eq!(step, 1.0 / 20000.0, max_relative = 1e-9);
        }
        let v_sum: f64 = values.iter().map(|v| v.1).sum();
        assert_abs_diff_eq!(v_sum, 1.0, epsilon = 1e-12);
        Ok(())
    }
    /// No sample leaves the range, not even by rounding, so a table that ends where the range does
    /// holds all of them. The way over 1/λ alone rounds about every tenth end out of its range.
    #[test]
    fn no_sample_is_rounded_out_of_the_range() -> OpmResult<()> {
        for start in 300..900 {
            let range = (
                nanometer!(f64::from(start)),
                nanometer!(f64::from(start + 137)),
            );
            for points in [2, 50, 101] {
                let samples =
                    Gaussian::new(range, points, range.0, nanometer!(50.0), 1.0)?.samples()?;
                for (wavelength, _) in samples {
                    assert!(
                        range.0 <= wavelength && wavelength <= range.1,
                        "{wavelength:?} in {range:?}"
                    );
                }
            }
        }
        Ok(())
    }
    /// The Gaussian is a density over λ. The energy of an equal ω cell is that density times
    /// |dλ/dω| ∝ λ², so each share over λ² follows exp(−4·ln2·((λ−μ)/FWHM)²), written out here.
    #[test]
    fn each_share_is_the_energy_of_an_equal_frequency_cell() -> OpmResult<()> {
        let g = Gaussian::new(
            (nanometer!(1000.0), nanometer!(2000.0)),
            21,
            nanometer!(1500.0),
            nanometer!(300.0),
            1.0,
        )?;
        let values = g.samples()?;
        let ratio = |(wavelength, share): &(Length, f64)| {
            let nm = wavelength.get::<nanometer>();
            let density = f64::exp(-4.0 * f64::ln(2.0) * ((nm - 1500.0) / 300.0).powi(2));
            share / (nm * nm * density)
        };
        let first = ratio(&values[0]);
        for value in &values {
            assert_relative_eq!(ratio(value), first, max_relative = 1e-9);
        }
        Ok(())
    }
    /// The central wavelength, the energy-weighted mean of the samples, is the center μ of the
    /// Gaussian over λ, although the samples sit at equal steps of ω and no sample needs to lie at
    /// μ. Without the factor λ² it would lie about 2σ²/μ too short: 1.1 nm for the broad spectrum.
    #[test]
    fn the_central_wavelength_is_the_center_of_the_gaussian() -> OpmResult<()> {
        let cases = [
            ((1000.0, 1100.0), 50, 1054.0, 10.0),
            ((700.0, 900.0), 41, 800.0, 50.0),
        ];
        for ((start, end), points, mu, fwhm) in cases {
            let g = Gaussian::new(
                (nanometer!(start), nanometer!(end)),
                points,
                nanometer!(mu),
                nanometer!(fwhm),
                1.0,
            )?;
            let center = central_wavelength(&g.samples()?);
            assert_abs_diff_eq!(center.get::<nanometer>(), mu, epsilon = 1e-3);
        }
        Ok(())
    }
    /// A single sample sits at the start of the range and carries the whole spectrum.
    #[test]
    fn a_single_sample_is_the_start_of_the_range() -> OpmResult<()> {
        let g = Gaussian::new(
            (nanometer!(1000.0), nanometer!(2000.0)),
            1,
            nanometer!(1500.0),
            nanometer!(300.0),
            1.0,
        )?;
        let values = g.samples()?;
        assert_eq!(values.len(), 1);
        assert_abs_diff_eq!(values[0].0.get::<nanometer>(), 1000.0, epsilon = 1e-9);
        assert_abs_diff_eq!(values[0].1, 1.0);
        Ok(())
    }
    #[test]
    fn test_default() {
        let g = Gaussian::default();
        assert_abs_diff_eq!(g.wvl_start().get::<nanometer>(), 1000.0);
        assert_abs_diff_eq!(g.wvl_end().get::<nanometer>(), 1100.0);
        assert_eq!(g.num_points(), 50);
        assert_abs_diff_eq!(g.mu().get::<nanometer>(), 1054.0, epsilon = 1e-12);
        assert_abs_diff_eq!(g.fwhm().get::<nanometer>(), 10.0, epsilon = 1e-12);
        assert_abs_diff_eq!(g.power(), 1.0);
    }

    #[test]
    fn test_getters_setters() {
        let mut g = Gaussian::default();

        // Test Wavelength Range
        assert!(g.set_wvl_start(nanometer!(900.0)).is_ok());
        assert_abs_diff_eq!(g.wvl_start().get::<nanometer>(), 900.0);
        assert!(g.set_wvl_end(nanometer!(1200.0)).is_ok());
        assert_abs_diff_eq!(g.wvl_end().get::<nanometer>(), 1200.0);

        // Validation check: start >= end must fail
        assert!(g.set_wvl_start(nanometer!(1300.0)).is_err());

        // Test Num Points
        assert!(g.set_num_points(100).is_ok());
        assert_eq!(g.num_points(), 100);
        assert!(g.set_num_points(0).is_err());

        // Test Mu
        assert!(g.set_mu(nanometer!(1000.0)).is_ok());
        assert_abs_diff_eq!(g.mu().get::<nanometer>(), 1000.0);
        assert!(g.set_mu(nanometer!(-1.0)).is_err());

        // Test FWHM
        assert!(g.set_fwhm(nanometer!(20.0)).is_ok());
        assert_abs_diff_eq!(g.fwhm().get::<nanometer>(), 20.0, epsilon = 1e-12);
        assert!(g.set_fwhm(nanometer!(0.0)).is_err());

        // Test Power
        assert!(g.set_power(2.0).is_ok());
        assert_abs_diff_eq!(g.power(), 2.0);
        assert!(g.set_power(-0.5).is_err());
    }

    #[test]
    fn test_conversions() {
        let g = Gaussian::default();
        let spec_type: SpecDistType = g.clone().into();
        let spectrum = ContinuousSpectrum::new(g, SpectralPhase::default());
        assert_eq!(spec_type, SpecDistType::Continuous(spectrum));
    }
}
