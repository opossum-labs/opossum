//! Spectral distribution loaded from a CSV file.
use super::SpectralDistribution;
use crate::{
    error::{OpmResult, OpossumError},
    generic_validators::PathValid,
    light::Spectrum,
    micrometer, validated, validated_type,
};
use kahan::KahanSummator;
use opm_macros_lib::EnsureValidated;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uom::si::f64::Length;

#[derive(Deserialize)]
struct NonValidatedSpectrumFile {
    pub f_path: PathBuf,
}

/// Struct to store a path to read a spectrum from file.
#[derive(Clone, Serialize, PartialEq, EnsureValidated, Debug, Eq, JsonSchema)]
pub struct SpectrumFile {
    #[schemars(with = "PathBuf")]
    f_path: validated_type!(PathBuf, PathValid),
}

impl<'de> serde::Deserialize<'de> for SpectrumFile {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // deserialize non validated struct
        let helper = NonValidatedSpectrumFile::deserialize(deserializer)?;

        // get correct validators from default
        Self::new(helper.f_path).map_err(serde::de::Error::custom)
    }
}

impl SpectrumFile {
    /// Create a new [`SpectrumFile`].
    ///
    /// # Errors
    /// Returns an error if path validation fails.
    pub fn new(f_path: PathBuf) -> OpmResult<Self> {
        let mut spec_file = Self::default();
        spec_file.set_f_path(f_path)?;
        Ok(spec_file)
    }

    /// Return the path to a spectrum file if defined.
    #[must_use]
    pub const fn f_path(&self) -> &PathBuf {
        self.f_path.get()
    }

    /// Set the path to the spectrum file.
    ///
    /// # Errors
    /// Returns an error if validation fails.
    pub fn set_f_path(&mut self, f_path: PathBuf) -> OpmResult<()> {
        self.f_path.set(f_path)?;
        Ok(())
    }
}

impl Default for SpectrumFile {
    fn default() -> Self {
        Self {
            f_path: validated!(
                PathBuf::from("empty.csv"),
                PathValid::new(Some(vec!["csv"]))
            )
            .unwrap(),
        }
    }
}

impl SpectralDistribution for SpectrumFile {
    fn generate(&self) -> OpmResult<Vec<(Length, f64)>> {
        let spectrum = Spectrum::from_csv(self.f_path())?;
        let data = spectrum.data();
        let sum: f64 = data.iter().map(|(_, val)| *val).kahan_sum().sum();
        if sum <= 0.0 || !sum.is_finite() {
            return Err(OpossumError::Spectrum(
                "Spectrum loaded from file must have a positive finite total weight".into(),
            ));
        }
        Ok(data
            .iter()
            .map(|(lambda_um, val)| (micrometer!(*lambda_um), *val / sum))
            .collect())
    }
}

impl From<SpectrumFile> for super::SpecDistType {
    fn from(spec_file: SpectrumFile) -> Self {
        Self::FromFile(spec_file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{distributions::spectral::SpecDistType, nanometer};
    use approx::assert_abs_diff_eq;
    use std::io::Write;
    use uom::si::length::nanometer;

    #[test]
    fn spectrum_file_new_and_path() -> OpmResult<()> {
        assert!(SpectrumFile::new("path.csv".into()).is_ok());
        assert!(SpectrumFile::new("path.txt".into()).is_err());

        let s = SpectrumFile::default();
        assert_eq!(s.f_path(), "empty.csv");

        let s = SpectrumFile::new("path.csv".into())?;
        assert_eq!(s.f_path(), "path.csv");
        Ok(())
    }

    #[test]
    fn spectrum_file_deserialize() -> OpmResult<()> {
        let s = SpectrumFile::default();
        let serialized =
            ron::ser::to_string_pretty(&s, ron::ser::PrettyConfig::new().new_line("\n")).map_err(
                |e| OpossumError::Spectrum(format!("failed to serialize spectrum: {e}")),
            )?;
        assert!(ron::from_str::<SpectrumFile>(&serialized).is_ok());
        Ok(())
    }

    #[test]
    fn spectrum_file_generate_normalizes() -> OpmResult<()> {
        let sf = SpectrumFile::new("./files_for_testing/spectrum/spec_to_csv_test_01.csv".into())?;
        let generated = sf.generate()?;
        assert!(!generated.is_empty());
        let sum: f64 = generated.iter().map(|(_, weight)| *weight).sum();
        assert_abs_diff_eq!(sum, 1.0, epsilon = 1e-12);
        Ok(())
    }

    #[test]
    fn spectrum_file_generate_rejects_all_zero() -> OpmResult<()> {
        let path = std::env::temp_dir().join("opossum_spec_file_all_zero_test.csv");
        let mut file = std::fs::File::create(&path).unwrap();
        writeln!(file, "500.0;0.0\n600.0;0.0").unwrap();
        drop(file);

        let sf = SpectrumFile::new(path.clone())?;
        let res = sf.generate();
        let _ = std::fs::remove_file(&path);
        assert!(res.is_err());
        Ok(())
    }

    #[test]
    fn spectrum_file_generate_rejects_negative() -> OpmResult<()> {
        let path = std::env::temp_dir().join("opossum_spec_file_negative_test.csv");
        let mut file = std::fs::File::create(&path).unwrap();
        writeln!(file, "500.0;10.0\n600.0;-5.0").unwrap();
        drop(file);

        let sf = SpectrumFile::new(path.clone())?;
        let res = sf.generate();
        let _ = std::fs::remove_file(&path);
        assert!(res.is_err());
        Ok(())
    }

    #[test]
    fn spectrum_file_generate_exact_weights() -> OpmResult<()> {
        let path = std::env::temp_dir().join("opossum_spec_file_exact_weights_test.csv");
        let mut file = std::fs::File::create(&path).unwrap();
        writeln!(file, "500.0;25.0\n1000.0;75.0").unwrap();
        drop(file);

        let sf = SpectrumFile::new(path.clone())?;
        let generated = sf.generate()?;
        let _ = std::fs::remove_file(&path);

        assert_eq!(generated.len(), 2);
        assert_abs_diff_eq!(generated[0].0.get::<nanometer>(), 500.0, epsilon = 1e-9);
        assert_abs_diff_eq!(generated[0].1, 0.25, epsilon = 1e-12);
        assert_abs_diff_eq!(generated[1].0.get::<nanometer>(), 1000.0, epsilon = 1e-9);
        assert_abs_diff_eq!(generated[1].1, 0.75, epsilon = 1e-12);

        let sdt: SpecDistType = sf.into();
        assert!(matches!(sdt, SpecDistType::FromFile(_)));
        assert_eq!(format!("{sdt}"), "From File");
        let _ = nanometer!(500.0);
        Ok(())
    }
}

