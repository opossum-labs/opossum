//! Spectroscopic properties of a laser medium: what an amplifier model needs beyond n and α.
use std::path::Path;

use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{
    area::{square_centimeter, square_meter},
    f64::{Area, Length, RadiantExposure, Time, VolumetricNumberDensity},
    length::{micrometer, nanometer},
};

use crate::{
    error::{OpmResult, OpossumError},
    generic_validators::{AllNormal, AllPositive},
    light::{Spectrum, spectrum::read_two_columns},
    types::SiScalarSchema,
    utils::physical_constants::{planck_constant, speed_of_light_in_vacuum},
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
}

impl AsRef<Spectrum> for CrossSection {
    /// The table as a [`Spectrum`] of wavelengths in µm and cross sections in m².
    fn as_ref(&self) -> &Spectrum {
        &self.table
    }
}

/// The spectroscopic properties of a laser medium.
///
/// An amplifier model computes its gain from them as g(λ) = σ_e(λ)·N₂ − σ_a(λ)·(N_tot − N₂). A
/// medium without reabsorption has an absorption cross section of zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, EnsureValidated, JsonSchema)]
pub struct SpectroscopicProperties {
    /// Emission cross section σ_e.
    emission_cross_section: CrossSection,
    /// Absorption cross section σ_a.
    absorption_cross_section: CrossSection,
    /// Density N_tot of the active ions, set by the doping of the crystal.
    #[schemars(with = "SiScalarSchema")]
    dopant_density: validated_type!(VolumetricNumberDensity, AllPositive && AllNormal),
    /// Fluorescence lifetime τ_f of the upper laser level. No model reads it while the decay of the
    /// inversion is not modeled, which τ_f ≫ pulse and pass spacing allows.
    #[schemars(with = "SiScalarSchema")]
    fluorescence_lifetime: validated_type!(Time, AllPositive && AllNormal),
}

impl SpectroscopicProperties {
    /// Creates spectroscopic properties.
    ///
    /// # Arguments
    ///
    /// * `emission_cross_section` - σ_e over the wavelength.
    /// * `absorption_cross_section` - σ_a over the wavelength.
    /// * `dopant_density` - the density N_tot of the active ions.
    /// * `fluorescence_lifetime` - the lifetime τ_f of the upper laser level.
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
    /// Returns the emission cross section σ_e.
    #[must_use]
    pub const fn emission_cross_section(&self) -> &CrossSection {
        &self.emission_cross_section
    }
    /// Returns the absorption cross section σ_a.
    #[must_use]
    pub const fn absorption_cross_section(&self) -> &CrossSection {
        &self.absorption_cross_section
    }
    /// Returns the density N_tot of the active ions.
    #[must_use]
    pub const fn dopant_density(&self) -> VolumetricNumberDensity {
        *self.dopant_density.get()
    }
    /// Returns the fluorescence lifetime τ_f.
    #[must_use]
    pub const fn fluorescence_lifetime(&self) -> Time {
        *self.fluorescence_lifetime.get()
    }
    /// Returns the saturation fluence F_sat = hν/(σ_e + σ_a) at a wavelength. After a fluence F
    /// has passed a point, the distance of the inversion there from transparency has fallen by the
    /// factor exp(−F/F_sat).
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
        let sigma = self.emission_cross_section.at(wavelength)?
            + self.absorption_cross_section.at(wavelength)?;
        if sigma <= Area::new::<square_meter>(0.0) {
            return Err(OpossumError::Other(format!(
                "both cross sections are zero at {:.1} nm, so the medium does not saturate there",
                wavelength.get::<nanometer>()
            )));
        }
        Ok(planck_constant() * speed_of_light_in_vacuum() / wavelength / sigma)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::nanometer;
    use approx::assert_relative_eq;
    use uom::si::{
        radiant_exposure::joule_per_square_meter, time::microsecond,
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

    /// Reads one of the Ti:sapphire tables, all from Moulton's measurement (see the head of the
    /// files for the source and how they were read).
    fn ti_sapphire(table: &str) -> OpmResult<CrossSection> {
        CrossSection::from_csv(Path::new(&format!(
            "files_for_testing/spectroscopy/ti_sapphire_{table}.csv"
        )))
    }

    /// Ti:sapphire in π polarization, with Moulton's dopant density of 3.3·10¹⁹ cm⁻³ and lifetime
    /// of 3.15 µs.
    ///
    /// Moulton's peak gain cross section is 3.9·10⁻¹⁹ cm² (also Sorokin 2004, Table 2), at the vertex
    /// 793.5 nm of the plotted curve, so the table peaks at its point 794 nm. Averaging over ±5 nm
    /// lowers the peak: both sides fall by about 0.0026·10⁻¹⁹ cm² per nm, at a mean distance of 2.5 nm
    /// from the vertex, so by 1.7·10⁻³; the axis calibration adds 2·10⁻⁴. F_sat there, by hand from
    /// the source values, is hc/(794 nm · 3.9·10⁻¹⁹ cm²) = 0.6414926 J/cm², off by the same amount.
    /// Both stay within 2·10⁻³; a wrong unit or another source's peak is off by percent at least.
    #[test]
    fn ti_sapphire_saturates_as_its_sources_say() -> OpmResult<()> {
        use uom::si::radiant_exposure::joule_per_square_centimeter;
        let ti_sapphire = SpectroscopicProperties::new(
            ti_sapphire("pi_emission")?,
            ti_sapphire("pi_absorption")?,
            VolumetricNumberDensity::new::<per_cubic_meter>(3.3e25),
            Time::new::<microsecond>(3.15),
        )?;
        let emission = ti_sapphire.emission_cross_section();
        assert_relative_eq!(peak_in_nm(emission).unwrap(), 794.0, max_relative = 1e-14);
        let peak = nanometer!(794.0);
        assert_relative_eq!(
            emission.at(peak)?.get::<square_centimeter>(),
            3.9e-19,
            max_relative = 2e-3
        );
        assert_eq!(ti_sapphire.absorption_cross_section().at(peak)?.value, 0.0);
        assert_relative_eq!(
            ti_sapphire
                .saturation_fluence(peak)?
                .get::<joule_per_square_centimeter>(),
            0.641_492_6,
            max_relative = 2e-3
        );
        Ok(())
    }

    /// Ti:sapphire interacts more strongly with π- than with σ-polarized light, as Moulton (1986,
    /// Figs. 1 and 2) finds: the σ tables stay below the π tables wherever there is light to absorb
    /// or emit. The ratio of the emission rises from about 0.33 at 700 nm to 0.6 at 1000 nm, so σ is
    /// no scaled copy of π.
    #[test]
    fn sigma_polarized_ti_sapphire_interacts_less_than_pi() -> OpmResult<()> {
        let (pi, sigma) = (ti_sapphire("pi_emission")?, ti_sapphire("sigma_emission")?);
        for nm in (650..=1050).step_by(2) {
            let wavelength = nanometer!(f64::from(nm));
            assert!(sigma.at(wavelength)? < pi.at(wavelength)?, "{nm} nm");
        }
        let ratio = |nm: f64| -> OpmResult<f64> {
            Ok((sigma.at(nanometer!(nm))? / pi.at(nanometer!(nm))?).value)
        };
        assert!(ratio(1000.0)? > 1.5 * ratio(700.0)?);
        let (pi, sigma) = (
            ti_sapphire("pi_absorption")?,
            ti_sapphire("sigma_absorption")?,
        );
        for nm in (420..=620).step_by(2) {
            let wavelength = nanometer!(f64::from(nm));
            assert!(sigma.at(wavelength)? < pi.at(wavelength)?, "{nm} nm");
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
