//! Spectroscopic properties of a laser medium: what an amplifier model needs beyond n and α.
use std::path::Path;

use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{
    angular_velocity::radian_per_second,
    area::{square_centimeter, square_meter},
    f64::{
        AngularVelocity, Area, Length, RadiantExposure, ReciprocalLength, Time,
        VolumetricNumberDensity,
    },
    length::{micrometer, nanometer},
};

use crate::{
    error::{OpmResult, OpossumError},
    generic_validators::{AllNormal, AllPositive},
    light::{Spectrum, spectrum::read_two_columns},
    types::SiScalarSchema,
    utils::{
        math_utils::full_width_at_half_maximum,
        physical_constants::{angular_frequency, photon_energy},
    },
    validated, validated_type,
};

/// A cross section over the wavelength, tabulated and interpolated linearly between its points.
///
/// The cross sections hold for one polarization of the light, as rays carry none; for Ti:sapphire
/// that is π. A wavelength outside the table is an error, not an extrapolation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
#[serde(try_from = "CrossSectionFields")]
pub struct CrossSection {
    /// The wavelengths in µm and the cross sections in m².
    table: Spectrum,
}

/// The fields of a [`CrossSection`] as a file states them, before they are checked.
#[derive(Deserialize, JsonSchema)]
struct CrossSectionFields {
    table: Spectrum,
}

impl TryFrom<CrossSectionFields> for CrossSection {
    type Error = OpossumError;
    fn try_from(fields: CrossSectionFields) -> OpmResult<Self> {
        Self::checked(fields.table)
    }
}

impl CrossSection {
    /// Creates a cross section from its points.
    ///
    /// # Arguments
    ///
    /// * `points` - the wavelengths and the cross sections there, by rising wavelength.
    ///
    /// # Errors
    ///
    /// This function returns an error if there are fewer than two points, the wavelengths do not
    /// rise strictly or are not positive and finite, or a cross section is negative or not finite.
    pub fn new(points: &[(Length, Area)]) -> OpmResult<Self> {
        let mut table = Spectrum::default();
        table.set_data(
            points
                .iter()
                .map(|(wavelength, sigma)| {
                    (wavelength.get::<micrometer>(), sigma.get::<square_meter>())
                })
                .collect(),
        )?;
        Self::checked(table)
    }
    /// Takes a table of wavelengths in µm and cross sections in m², if it forms a cross section.
    ///
    /// # Errors
    ///
    /// This function returns an error if the table has fewer than two points or its wavelengths
    /// do not rise strictly. A [`Spectrum`] already refuses negative or non-finite values.
    fn checked(table: Spectrum) -> OpmResult<Self> {
        let wavelengths = table.lambda_vec();
        if wavelengths.len() < 2 {
            return Err(OpossumError::Other(
                "a cross section needs at least two wavelengths".into(),
            ));
        }
        if wavelengths.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(OpossumError::Other(
                "the wavelengths of a cross section must rise strictly".into(),
            ));
        }
        Ok(Self { table })
    }
    /// Reads a cross section from a text file with two columns: the wavelength in nm and the
    /// cross section in cm², the units tables in the literature use.
    ///
    /// Lines starting with `#`, such as a note on the source of the data, are skipped. The other
    /// rules of the format are those of [`Spectrum::from_csv`].
    ///
    /// # Arguments
    ///
    /// * `path` - the file to read.
    ///
    /// # Errors
    ///
    /// This function returns an error if the file cannot be read, or if its values do not form a
    /// cross section (see [`CrossSection::new`]).
    pub fn from_csv(path: &Path) -> OpmResult<Self> {
        let points: Vec<(Length, Area)> = read_two_columns(path)?
            .into_iter()
            .map(|(nm, cm2)| {
                (
                    Length::new::<nanometer>(nm),
                    Area::new::<square_centimeter>(cm2),
                )
            })
            .collect();
        Self::new(&points)
    }
    /// Returns the cross section at a wavelength.
    ///
    /// # Arguments
    ///
    /// * `wavelength` - the wavelength of the light.
    ///
    /// # Errors
    ///
    /// This function returns an error if the wavelength lies outside the table.
    pub fn at(&self, wavelength: Length) -> OpmResult<Area> {
        self.table
            .get_value(&wavelength)
            .map(Area::new::<square_meter>)
            .ok_or_else(|| {
                let range = self.table.range();
                OpossumError::Other(format!(
                    "the cross section is tabulated from {:.1} nm to {:.1} nm, not at {:.1} nm",
                    range.start.get::<nanometer>(),
                    range.end.get::<nanometer>(),
                    wavelength.get::<nanometer>()
                ))
            })
    }
    /// Returns the wavelength of the largest cross section, or `None` if it is zero everywhere.
    ///
    /// An amplifier model takes it as the reference wavelength unless told otherwise.
    #[must_use]
    pub fn peak_wavelength(&self) -> Option<Length> {
        self.table.peak_wavelength()
    }
    /// Returns the full width at half maximum in angular frequency, or `None` if the cross section is
    /// zero everywhere. An end of the table where it is still above half of the maximum counts as a
    /// half of it.
    #[must_use]
    pub(crate) fn line_width(&self) -> Option<AngularVelocity> {
        // The frequency rises as the wavelength falls.
        let points = self.table.data().iter().rev().map(|(wavelength, sigma)| {
            let omega = angular_frequency(Length::new::<micrometer>(*wavelength));
            (omega.value, *sigma)
        });
        full_width_at_half_maximum(&points.collect::<Vec<_>>())
            .map(AngularVelocity::new::<radian_per_second>)
    }
}

impl AsRef<Spectrum> for CrossSection {
    /// The table as a [`Spectrum`] of wavelengths in µm and cross sections in m².
    fn as_ref(&self) -> &Spectrum {
        &self.table
    }
}

/// The cross sections of a laser medium at one wavelength.
///
/// With the share `b` of the dopant ions excited, the medium gains `g = (σ_e·b − σ_a·(1 − b))·N_tot`
/// per length. All gains of a model follow from this one place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CrossSections {
    /// The emission cross section `σ_e` of an excited ion.
    pub emission: Area,
    /// The absorption cross section `σ_a` of an ion that is not excited.
    pub absorption: Area,
}

impl CrossSections {
    /// Returns `σ_e + σ_a`: by how much the gain grows with each excited ion.
    pub fn total(&self) -> Area {
        self.emission + self.absorption
    }
    /// Returns the gain per length, negative where the medium absorbs.
    ///
    /// # Arguments
    ///
    /// * `excited` - the share `b` of the dopant ions that is excited.
    /// * `dopant_density` - the density `N_tot` of all dopant ions.
    pub fn gain_coefficient(
        &self,
        excited: f64,
        dopant_density: VolumetricNumberDensity,
    ) -> ReciprocalLength {
        (self.emission * excited - self.absorption * (1.0 - excited)) * dopant_density
    }
    /// Returns the integral `∫ g ds` of the gain along a line, the logarithm of its small-signal gain.
    ///
    /// # Arguments
    ///
    /// * `excited` - the integral `∫ b ds` of the share of excited ions along the line.
    /// * `length` - the length of the line in the medium.
    /// * `dopant_density` - the density `N_tot` of all dopant ions.
    pub fn gain_exponent(
        &self,
        excited: Length,
        length: Length,
        dopant_density: VolumetricNumberDensity,
    ) -> f64 {
        (self.total() * dopant_density * excited - self.absorption * dopant_density * length).value
    }
}

/// The spectroscopic properties of a laser medium.
///
/// An amplifier model computes its gain from them as `g(λ) = σ_e(λ)·N₂ − σ_a(λ)·(N_tot − N₂)`. A
/// medium without reabsorption has an absorption cross section of zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
pub struct SpectroscopicProperties {
    /// Emission cross section `σ_e`.
    emission_cross_section: CrossSection,
    /// Absorption cross section `σ_a`.
    absorption_cross_section: CrossSection,
    /// Density `N_tot` of the active ions, set by the doping of the crystal.
    #[schemars(with = "SiScalarSchema")]
    dopant_density: validated_type!(VolumetricNumberDensity, AllPositive && AllNormal),
    /// Fluorescence lifetime `τ_f` of the upper laser level, with which the excited ions decay from one
    /// light to the next in a medium the light depletes.
    #[schemars(with = "SiScalarSchema")]
    fluorescence_lifetime: validated_type!(Time, AllPositive && AllNormal),
}

impl SpectroscopicProperties {
    /// Creates spectroscopic properties.
    ///
    /// # Arguments
    ///
    /// * `emission_cross_section` - `σ_e` over the wavelength.
    /// * `absorption_cross_section` - `σ_a` over the wavelength.
    /// * `dopant_density` - the density `N_tot` of the active ions.
    /// * `fluorescence_lifetime` - the lifetime `τ_f` of the upper laser level.
    ///
    /// # Errors
    ///
    /// This function returns an error if the density or the lifetime is not positive and finite.
    pub fn new(
        emission_cross_section: CrossSection,
        absorption_cross_section: CrossSection,
        dopant_density: VolumetricNumberDensity,
        fluorescence_lifetime: Time,
    ) -> OpmResult<Self> {
        Ok(Self {
            emission_cross_section,
            absorption_cross_section,
            dopant_density: validated!(dopant_density, AllPositive && AllNormal)?,
            fluorescence_lifetime: validated!(fluorescence_lifetime, AllPositive && AllNormal)?,
        })
    }
    /// Returns the emission cross section `σ_e`.
    #[must_use]
    pub const fn emission_cross_section(&self) -> &CrossSection {
        &self.emission_cross_section
    }
    /// Returns the absorption cross section `σ_a`.
    #[must_use]
    pub const fn absorption_cross_section(&self) -> &CrossSection {
        &self.absorption_cross_section
    }
    /// Returns the density `N_tot` of the active ions.
    #[must_use]
    pub const fn dopant_density(&self) -> VolumetricNumberDensity {
        *self.dopant_density.get()
    }
    /// Returns the fluorescence lifetime `τ_f`.
    #[must_use]
    pub const fn fluorescence_lifetime(&self) -> Time {
        *self.fluorescence_lifetime.get()
    }
    /// Returns both cross sections at a wavelength.
    ///
    /// # Arguments
    ///
    /// * `wavelength` - the wavelength of the light.
    ///
    /// # Errors
    ///
    /// This function returns an error if the wavelength lies outside either table.
    pub(crate) fn cross_sections(&self, wavelength: Length) -> OpmResult<CrossSections> {
        Ok(CrossSections {
            emission: self.emission_cross_section.at(wavelength)?,
            absorption: self.absorption_cross_section.at(wavelength)?,
        })
    }
    /// Returns the saturation fluence `F_sat = hν/(σ_e + σ_a)` at a wavelength. After a fluence F
    /// has passed a point, the distance of the inversion there from transparency has fallen by the
    /// factor `exp(−F/F_sat)`.
    ///
    /// # Arguments
    ///
    /// * `wavelength` - the wavelength of the light.
    ///
    /// # Errors
    ///
    /// This function returns an error if the wavelength lies outside either table, or if both
    /// cross sections are zero there, so that the medium does not saturate.
    pub fn saturation_fluence(&self, wavelength: Length) -> OpmResult<RadiantExposure> {
        let sigma = self.cross_sections(wavelength)?.total();
        if sigma <= Area::new::<square_meter>(0.0) {
            return Err(OpossumError::Other(format!(
                "both cross sections are zero at {:.1} nm, so the medium does not saturate there",
                wavelength.get::<nanometer>()
            )));
        }
        Ok(photon_energy(wavelength) / sigma)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::nanometer;
    use approx::assert_relative_eq;
    use uom::si::{
        length::meter, radiant_exposure::joule_per_square_meter, time::microsecond,
        volumetric_number_density::per_cubic_meter,
    };

    /// A table of the given wavelengths in nm and cross sections in m².
    fn table(points: &[(f64, f64)]) -> OpmResult<CrossSection> {
        let points: Vec<(Length, Area)> = points
            .iter()
            .map(|(nm, m2)| (nanometer!(*nm), Area::new::<square_meter>(*m2)))
            .collect();
        CrossSection::new(&points)
    }
    /// The peak wavelength in nm; it passes through m and µm, a few units in the last place off.
    fn peak_in_nm(sigma: &CrossSection) -> Option<f64> {
        sigma.peak_wavelength().map(|w| w.get::<nanometer>())
    }
    fn constant(m2: f64) -> OpmResult<CrossSection> {
        table(&[(700.0, m2), (900.0, m2)])
    }
    fn properties(emission: f64, absorption: f64) -> OpmResult<SpectroscopicProperties> {
        SpectroscopicProperties::new(
            constant(emission)?,
            constant(absorption)?,
            VolumetricNumberDensity::new::<per_cubic_meter>(3.3e25),
            Time::new::<microsecond>(3.2),
        )
    }

    /// The wavelength passes from nm through m to the µm of the table, a few units in the last place
    /// off, which moves the interpolated value by about 10⁻¹⁵ of the step between two points.
    #[test]
    fn a_cross_section_is_interpolated_linearly_within_its_table() -> OpmResult<()> {
        let sigma = table(&[(700.0, 1e-23), (800.0, 3e-23), (900.0, 2e-23)])?;
        for (nm, expected) in [
            (800.0, 3e-23),
            (900.0, 2e-23),
            (750.0, 2e-23),
            (875.0, 2.25e-23),
        ] {
            assert_relative_eq!(
                sigma.at(nanometer!(nm))?.value,
                expected,
                max_relative = 1e-14
            );
        }
        Ok(())
    }

    /// No extrapolation: just outside either end is an error that names the table and the
    /// wavelength.
    #[test]
    fn a_wavelength_outside_the_table_is_an_error() -> OpmResult<()> {
        let sigma = constant(1e-23)?;
        for nm in [699.0, 901.0] {
            let message = sigma.at(nanometer!(nm)).unwrap_err().to_string();
            assert!(message.contains("700.0 nm to 900.0 nm"), "{message}");
            assert!(message.contains(&format!("{nm:.1} nm")), "{message}");
        }
        Ok(())
    }

    #[test]
    fn a_table_needs_two_rising_wavelengths() {
        assert!(table(&[(800.0, 1e-23)]).is_err());
        assert!(table(&[(800.0, 1e-23), (800.0, 2e-23)]).is_err());
        assert!(table(&[(900.0, 1e-23), (800.0, 2e-23)]).is_err());
        assert!(table(&[(800.0, -1e-23), (900.0, 2e-23)]).is_err());
    }

    #[test]
    fn the_peak_is_the_largest_cross_section() -> OpmResult<()> {
        let sigma = table(&[(700.0, 1e-23), (795.0, 4e-23), (900.0, 2e-23)])?;
        assert_relative_eq!(peak_in_nm(&sigma).unwrap(), 795.0, max_relative = 1e-14);
        assert_eq!(constant(0.0)?.peak_wavelength(), None);
        Ok(())
    }

    /// The file holds nm and cm²; the comment line is skipped. The value at a point of the table is
    /// off only by the rounding of the wavelength (see above), so 10⁻¹⁴ holds; a wrong unit is off
    /// by a power of ten.
    #[test]
    fn a_csv_file_is_read_in_nanometers_and_square_centimeters() -> OpmResult<()> {
        let sigma = CrossSection::from_csv(Path::new(
            "files_for_testing/spectroscopy/cross_section.csv",
        ))?;
        assert_eq!(sigma.as_ref().data().len(), 3);
        assert_relative_eq!(
            sigma.at(nanometer!(795.0))?.value,
            4.1e-23,
            max_relative = 1e-14
        );
        assert_relative_eq!(peak_in_nm(&sigma).unwrap(), 795.0, max_relative = 1e-14);
        Ok(())
    }

    #[test]
    fn a_csv_file_with_falling_wavelengths_is_refused() {
        let result = CrossSection::from_csv(Path::new(
            "files_for_testing/spectroscopy/cross_section_falling.csv",
        ));
        assert!(result.unwrap_err().to_string().contains("rise strictly"));
    }

    /// F_sat = hc/(λ·(σ_e + σ_a)) with σ_e = 3·10⁻²³ m², σ_a = 10⁻²³ m² at 800 nm, computed by hand
    /// with the exact constants: 6207.643303590403 J/m². The code rounds at most five times, which
    /// stays below 8 ε.
    #[test]
    fn the_saturation_fluence_follows_from_both_cross_sections() -> OpmResult<()> {
        let fluence = properties(3e-23, 1e-23)?.saturation_fluence(nanometer!(800.0))?;
        assert_relative_eq!(
            fluence.get::<joule_per_square_meter>(),
            6207.643_303_590_403,
            max_relative = 8.0 * f64::EPSILON
        );
        Ok(())
    }

    /// With σ_e = 3·10⁻²³ m², σ_a = 10⁻²³ m² and 3.3·10²⁵ ions per m³, a medium gains 990 per m with
    /// all ions excited, absorbs 330 per m with none, and is transparent with σ_a/(σ_e + σ_a) = 1/4 of
    /// them. Along a line of 2 m the exponent is that coefficient times 2 m for the mean share. Each
    /// value is rounded a few times at terms of up to 1000: 10⁻¹².
    #[test]
    fn the_gain_follows_from_the_share_of_excited_ions() -> OpmResult<()> {
        let medium = properties(3e-23, 1e-23)?;
        let (sections, doped) = (
            medium.cross_sections(nanometer!(800.0))?,
            medium.dopant_density(),
        );
        assert_relative_eq!(sections.total().value, 4e-23, max_relative = 1e-14);
        let line = Length::new::<meter>(2.0);
        for (share, expected) in [(1.0, 990.0), (0.25, 0.0), (0.0, -330.0)] {
            let coefficient = sections.gain_coefficient(share, doped).value;
            assert_relative_eq!(coefficient, expected, epsilon = 1e-12, max_relative = 1e-14);
            let exponent = sections.gain_exponent(share * line, line, doped);
            assert_relative_eq!(
                exponent,
                2.0 * expected,
                epsilon = 1e-12,
                max_relative = 1e-14
            );
        }
        Ok(())
    }

    /// Reads one of the two Ti:sapphire tables (π, 475–1100 nm in steps of 1 nm), written by
    /// `doc/book/src/reference/data/ti_sapphire/fit_ti_sapphire.py`; the head of the files and the
    /// handbook page "Ti:sapphire data" name the sources.
    fn ti_sapphire(table: &str) -> OpmResult<CrossSection> {
        CrossSection::from_csv(Path::new(&format!(
            "files_for_testing/spectroscopy/ti_sapphire_{table}.csv"
        )))
    }
    /// The sum of Gaussian bands in wavenumber, each given by amplitude, center (cm⁻¹) and full
    /// width at half maximum (cm⁻¹), at a wavelength in nm.
    fn bands(bands: &[(f64, f64, f64)], nm: f64) -> f64 {
        let nu = 1e7 / nm;
        bands
            .iter()
            .map(|(amplitude, center, fwhm)| {
                amplitude * (-4.0 * std::f64::consts::LN_2 * ((nu - center) / fwhm).powi(2)).exp()
            })
            .sum()
    }

    /// The tables hold the bands they are made of, evaluated here independently of the script.
    ///
    /// Absorption: the bands of Moulton et al. (2019, Table 3), scaled to 9.3·10⁻²⁰ cm² at 490 nm.
    /// The parameters are exact, so only the seven digits of the table limit the result: 10⁻⁶.
    /// Emission: the fitted bands as the file head and the handbook state them, rounded to 10⁻²³ cm²
    /// and 0.005 cm⁻¹. Propagated through the bands, that rounding moves the cross section by at most
    /// 7.6·10⁻⁵ between 600 and 1100 nm (most at 600 nm, from the width of the second band): 10⁻⁴.
    /// A wrong band, unit or normalization is off by percent. The absorption table starts at 475 nm,
    /// below which crystals absorb more than the bands.
    #[test]
    fn the_ti_sapphire_tables_hold_their_bands() -> OpmResult<()> {
        let absorption = ti_sapphire("absorption")?;
        let moulton = [(1.0, 20461.0, 3068.0), (0.499, 17962.0, 2262.0)];
        for nm in [475.0, 490.0, 532.0, 650.0, 800.0, 1100.0] {
            assert_relative_eq!(
                absorption.at(nanometer!(nm))?.get::<square_centimeter>(),
                9.3e-20 * bands(&moulton, nm) / bands(&moulton, 490.0),
                max_relative = 1e-6
            );
        }
        assert!(absorption.at(nanometer!(474.0)).is_err());
        let emission = ti_sapphire("emission")?;
        let fitted = [
            (19.517e-20, 12098.50, 3051.39),
            (8.110e-20, 13463.19, 2167.64),
        ];
        for nm in [600.0, 794.0, 900.0, 1000.0, 1053.0, 1100.0] {
            assert_relative_eq!(
                emission.at(nanometer!(nm))?.get::<square_centimeter>(),
                bands(&fitted, nm),
                max_relative = 1e-4
            );
        }
        Ok(())
    }

    /// Ti:sapphire in π polarization with 0.1 wt% Ti₂O₃ on Aggarwal's scale, 3.33·10¹⁹ Ti³⁺/cm³
    /// (Moulton et al. 2019), and Moulton's lifetime of 3.15 µs (1986).
    ///
    /// Stuart et al. (1995) state σ_e = 2.6·10⁻²⁰ cm² and F_sat = 7.3 J/cm² at 1053 nm; their two
    /// digits allow ±0.05, so 1.9·10⁻² and 6.8·10⁻³. The model as the handoff of the fit states it
    /// was computed independently; its bands come from the unrounded Stuart values and differ from
    /// the fitted ones by at most 0.2 % in σ_e (700–1100 nm), so 3·10⁻³; its absorption uses the same
    /// exact bands, given to five digits, so 10⁻⁵. The table peaks at its point 794 nm, nearest to the
    /// maximum of the bands at 794.2 nm.
    #[test]
    fn ti_sapphire_saturates_as_its_sources_say() -> OpmResult<()> {
        use uom::si::radiant_exposure::joule_per_square_centimeter;
        let ti_sapphire = SpectroscopicProperties::new(
            ti_sapphire("emission")?,
            ti_sapphire("absorption")?,
            VolumetricNumberDensity::new::<per_cubic_meter>(3.33e25),
            Time::new::<microsecond>(3.15),
        )?;
        let emission = ti_sapphire.emission_cross_section();
        let absorption = ti_sapphire.absorption_cross_section();
        let cm2 = |sigma: &CrossSection, nm: f64| -> OpmResult<f64> {
            Ok(sigma.at(nanometer!(nm))?.get::<square_centimeter>())
        };
        assert_relative_eq!(peak_in_nm(emission).unwrap(), 794.0, max_relative = 1e-14);
        assert_relative_eq!(cm2(emission, 1053.0)?, 2.6e-20, max_relative = 1.9e-2);
        assert_relative_eq!(
            ti_sapphire
                .saturation_fluence(nanometer!(1053.0))?
                .get::<joule_per_square_centimeter>(),
            7.3,
            max_relative = 6.8e-3
        );
        for (nm, expected) in [
            (795.0, 2.3383e-19),
            (1000.0, 5.2665e-20),
            (1030.0, 3.5649e-20),
            (1064.0, 2.2265e-20),
            (1100.0, 1.3197e-20),
        ] {
            assert_relative_eq!(cm2(emission, nm)?, expected, max_relative = 3e-3);
        }
        for (nm, expected) in [(490.0, 9.3e-20), (527.0, 7.3768e-20), (532.0, 7.1609e-20)] {
            assert_relative_eq!(cm2(absorption, nm)?, expected, max_relative = 1e-5);
        }
        Ok(())
    }

    #[test]
    fn a_medium_without_cross_section_does_not_saturate() -> OpmResult<()> {
        let message = properties(0.0, 0.0)?
            .saturation_fluence(nanometer!(800.0))
            .unwrap_err()
            .to_string();
        assert!(message.contains("does not saturate"), "{message}");
        Ok(())
    }

    #[test]
    fn density_and_lifetime_must_be_positive_and_finite() -> OpmResult<()> {
        let density = VolumetricNumberDensity::new::<per_cubic_meter>;
        let lifetime = Time::new::<microsecond>;
        for (n, tau) in [
            (0.0, 3.2),
            (-1e25, 3.2),
            (f64::INFINITY, 3.2),
            (3.3e25, 0.0),
            (3.3e25, f64::NAN),
        ] {
            assert!(
                SpectroscopicProperties::new(
                    constant(1e-23)?,
                    constant(0.0)?,
                    density(n),
                    lifetime(tau)
                )
                .is_err(),
                "{n} {tau}"
            );
        }
        Ok(())
    }

    #[test]
    fn serde_roundtrip() -> OpmResult<()> {
        let original = properties(3e-23, 1e-23)?;
        let read: SpectroscopicProperties =
            ron::from_str(&ron::to_string(&original).unwrap()).unwrap();
        assert_eq!(read, original);
        Ok(())
    }

    /// A hand-edited file runs through the same checks as the constructor.
    #[test]
    fn a_hand_edited_file_cannot_smuggle_past_the_validation() -> OpmResult<()> {
        let written = ron::to_string(&properties(3e-23, 1e-23)?).unwrap();
        let falling = written.replacen("(0.9,", "(0.5,", 1);
        assert_ne!(falling, written);
        assert!(ron::from_str::<SpectroscopicProperties>(&falling).is_err());
        let no_ions = written.replacen("3.3e25", "0.0", 1);
        assert_ne!(no_ions, written);
        assert!(ron::from_str::<SpectroscopicProperties>(&no_ions).is_err());
        Ok(())
    }
}
