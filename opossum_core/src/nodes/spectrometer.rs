#![warn(missing_docs)]
use opm_macros_lib::OpmNode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::length::{meter, nanometer};

use crate::{
    analyzers::{
        AnalyzerKind, energy::AnalysisEnergy, ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    core_optics::{
        NodeAttr, NodeAttrExt, OpticNode, OpticNodeExt, SurfacePorts,
        observable::{MetricDimension, ObservableDescriptor},
        optic_node::APERTURE_LIMIT_NOTE,
    },
    error::OpmResult,
    geometry::{
        Geometry, SurfaceShape,
        body::{OPTIC_SHAPE, default_square_optic_shape},
    },
    light::{LightData, Rays, Spectrum},
    nodes::NodeRegistration,
    properties::{Properties, Proptype, validator::Validator},
    reporting::node_report::{NodeReport, NodeReportResult},
};
use std::fmt::{Debug, Display};

#[non_exhaustive]
#[derive(Debug, Default, Eq, PartialEq, Clone, Copy, Serialize, Deserialize, JsonSchema)]
/// Type of the [`Spectrometer`]. This is currently not used.
pub enum SpectrometerType {
    /// an ideal energy meter
    #[default]
    Ideal,
    /// Ocean Optics HR2000
    HR2000,
}
impl Display for SpectrometerType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HR2000 => write!(f, "Ocean Optics HR2000"),
            Self::Ideal => write!(f, "ideal spectrometer"),
        }
    }
}
impl From<SpectrometerType> for Proptype {
    fn from(value: SpectrometerType) -> Self {
        Self::SpectrometerType(value)
    }
}

inventory::submit! {
    NodeRegistration::new::<Spectrometer>("spectrometer", "ideal spectrometer")
}
/// An (ideal) spectrometer
///
/// It normally measures / displays the spectrum of the incoming light.
///
/// ## Optical Ports
///   - Inputs
///     - `in1`
///   - Outputs
///     - `out1`
///
/// ## Properties
///   - `name`
///   - `spectrometer type`
///   - `optic shape`: the window the light is recorded within, a 25 mm square by default; light
///     outside it passes unrecorded
///
/// During analysis, the output port contains a replica of the input port similar to a [`Dummy`](crate::nodes::Dummy) node. This way,
/// different dectector nodes can be "stacked" or used somewhere within the optical setup.
#[derive(OpmNode, Clone)]
#[opm_node("lightseagreen")]
pub struct Spectrometer {
    light_data: Option<LightData>,
    node_attr: NodeAttr,
    apodization_warning: bool,
}

impl Default for Spectrometer {
    /// create an ideal spectrometer.
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("spectrometer");
        node_attr
            .create_property(
                "spectrometer type",
                "model type of the spectrometer",
                SpectrometerType::Ideal.into(),
            )
            .unwrap();
        node_attr
            .create_property_with_validator(
                OPTIC_SHAPE,
                "window the light is recorded within",
                Validator::OpticShape {
                    may_be_open: true,
                    bored: false,
                },
                default_square_optic_shape().into(),
            )
            .unwrap();
        let mut spect = Self {
            light_data: None,
            node_attr,
            apodization_warning: false,
        };
        spect.create_default_surface_properties().unwrap();
        spect.update_surfaces().unwrap();
        spect
    }
}
impl Spectrometer {
    /// Creates a new [`Spectrometer`] of the given [`SpectrometerType`].
    /// # Attributes
    /// * `name`: name of the  [`Spectrometer`]
    /// * `spectrometer type`: [`SpectrometerType`] of the  [`Spectrometer`]
    ///
    /// # Errors
    ///
    /// This function returns an error if internally the property `spectrometer type` can not be set.
    pub fn new(name: &str, spectrometer_type: SpectrometerType) -> OpmResult<Self> {
        let mut spect = Self::default();
        spect
            .node_attr
            .set_property("spectrometer type", spectrometer_type.into())?;
        spect.node_attr.set_name(name);
        spect.update_surfaces()?;
        Ok(spect)
    }
    /// Returns the meter type of this [`Spectrometer`].
    #[must_use]
    pub fn spectrometer_type(&self) -> SpectrometerType {
        self.node_attr
            .get_property("spectrometer type")
            .ok()
            .and_then(|prop| {
                if let Proptype::SpectrometerType(meter_type) = prop {
                    Some(*meter_type)
                } else {
                    None
                }
            })
            .unwrap_or_default()
    }
    /// Sets the meter type of this [`Spectrometer`].
    ///
    /// # Errors
    /// This function returns an error if
    /// - the property `spectrometer type` type can not be set.
    pub fn set_spectrometer_type(&mut self, meter_type: SpectrometerType) -> OpmResult<()> {
        self.node_attr
            .set_property("spectrometer type", meter_type.into())?;
        Ok(())
    }
    /// Returns the spectrum stored in the lightdata of this [`Spectrometer`].
    ///
    /// Returns `None` if no lightdata is available, Some(Spectrum) otherwise.
    #[must_use]
    pub fn get_spectrum(&self) -> Option<Spectrum> {
        self.light_data
            .as_ref()
            .and_then(|light_data| match light_data {
                LightData::Energy(s) => Some(s.clone()),
                LightData::Geometric(r) => r.to_spectrum().ok(),
                LightData::Fourier => None,
                LightData::GhostFocus(r) => {
                    let mut all_rays = Rays::default();
                    for rays in r {
                        all_rays.merge(rays);
                    }
                    all_rays.to_spectrum().ok()
                }
            })
    }
}
impl OpticNode for Spectrometer {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::detector(
            SurfaceShape::Plane,
            self.cross_section()?,
        )?))
    }

    fn set_apodization_warning(&mut self, apodized: bool) {
        self.apodization_warning = apodized;
    }

    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::SINGLE_SURFACE
    }

    fn node_report(&self, uuid: &str, _analyzer: AnalyzerKind) -> OpmResult<NodeReportResult> {
        let mut props = Properties::default();
        if let Some(spectrum) = self.get_spectrum() {
            props.create("Spectrum", "Output spectrum", spectrum.into())?;
            props.create(
                "Model",
                "Spectrometer model",
                self.spectrometer_type().into(),
            )?;
        }

        let mut report = NodeReport::new(self.node_type(), self.name(), uuid, props);

        if self.apodization_warning {
            report.add_note(crate::reporting::report_note::ReportNote::new(
                crate::reporting::report_note::ReportLevel::Warning,
                APERTURE_LIMIT_NOTE,
            ));
        }

        Ok(NodeReportResult::Report(report))
    }

    fn set_light_data(&mut self, ld: Option<LightData>) {
        self.light_data = ld;
    }

    fn observable_metrics(&self, _analyzer: AnalyzerKind) -> Vec<ObservableDescriptor> {
        vec![
            ObservableDescriptor::new(
                "center wavelength",
                "Spectral center wavelength (first moment)",
                MetricDimension::Length,
            )
            .with_default_target(0.0),
            ObservableDescriptor::new(
                "peak wavelength",
                "Spectral peak wavelength",
                MetricDimension::Length,
            )
            .with_default_target(0.0),
            ObservableDescriptor::new(
                "bandwidth rms",
                "Spectral RMS bandwidth",
                MetricDimension::Length,
            )
            .with_default_target(0.0),
            ObservableDescriptor::new(
                "fwhm",
                "Full width at half maximum (FWHM)",
                MetricDimension::Length,
            )
            .with_default_target(0.0),
            ObservableDescriptor::new(
                "total energy",
                "Total integrated spectral energy",
                MetricDimension::Energy,
            )
            .with_default_target(0.0),
        ]
    }

    fn read_observable(&self, metric_name: &str) -> Option<f64> {
        let spectrum = self.get_spectrum()?;
        let lower = metric_name.to_lowercase();
        match lower.as_str() {
            "center wavelength" | "central wavelength" | "centroid wavelength" => {
                let center = spectrum.center_wavelength();
                if center.value.is_finite() && center.value > 0.0 {
                    Some(center.get::<meter>())
                } else {
                    None
                }
            }
            "peak wavelength" => spectrum.peak_wavelength().map(|l| l.get::<meter>()),
            "bandwidth rms" | "spectral bandwidth rms" | "bandwidth" => {
                spectrum.spectral_bandwidth_rms().map(|l| l.get::<meter>())
            }
            "fwhm" | "bandwidth fwhm" => spectrum.fwhm().map(|l| l.get::<meter>()),
            "total energy" | "energy" => Some(spectrum.total_energy()),
            _ => None,
        }
    }
}
impl Debug for Spectrometer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.light_data.is_none() {
            return write!(f, "no data");
        }

        // Use get_spectrum to cover Energy, Geometric, and GhostFocus light data
        if let Some(spectrum) = self.get_spectrum() {
            let spectrum_range = spectrum.range();
            write!(
                f,
                "Spectrum {:.3} - {:.3} nm (Type: {:?})",
                spectrum_range.start.get::<nanometer>(),
                spectrum_range.end.get::<nanometer>(),
                self.spectrometer_type()
            )
        } else {
            write!(f, "no spectrum data to display")
        }
    }
}
impl AnalysisGhostFocus for Spectrometer {}
impl AnalysisEnergy for Spectrometer {}
impl AnalysisRayTrace for Spectrometer {}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::energy::EnergyConfig,
        core_optics::PortType,
        distributions::{
            energy::UniformDist,
            position::Hexapolar,
            spectral::{
                ContinuousSpectrum, Gaussian, LaserLines, SpectralDistribution, SpectralPhase,
            },
        },
        joule,
        light::{
            LightResult, Rays,
            spectrum_helper::{create_he_ne_spec, create_visible_spec},
        },
        micrometer, millimeter, nanometer,
        nodes::test_helper::helper::*,
    };
    use approx::assert_relative_eq;
    use num_traits::Zero;
    use std::f64::consts::LN_2;
    use uom::si::f64::Length;

    /// Returns a continuous spectrum: a Gaussian, sampled within a range.
    ///
    /// # Arguments
    ///
    /// * `range` - the shortest and the longest wavelength, in nm.
    /// * `samples` - the number of wavelengths.
    /// * `center`, `fwhm` - its center and its full width at half maximum, in nm.
    fn gaussian(
        range: (f64, f64),
        samples: usize,
        center: f64,
        fwhm: f64,
    ) -> OpmResult<ContinuousSpectrum> {
        let range = (nanometer!(range.0), nanometer!(range.1));
        let shape = Gaussian::new(range, samples, nanometer!(center), nanometer!(fwhm), 1.0)?;
        Ok(ContinuousSpectrum::new(shape, SpectralPhase::default()))
    }
    /// Returns laser lines, given by their wavelengths in nm and their shares of the energy.
    fn laser_lines(lines: &[(f64, f64)]) -> OpmResult<LaserLines> {
        LaserLines::new(lines.iter().map(|(w, e)| (nanometer!(*w), *e)).collect())
    }
    /// Returns the rays of a source of 1 J: one for each wavelength at each of its start points.
    ///
    /// # Arguments
    ///
    /// * `spectrum` - its spectrum.
    /// * `rings` - the rings of start points around the one in the middle, 6, 12, 18, … each.
    fn rays_of(spectrum: &dyn SpectralDistribution, rings: u8) -> OpmResult<Rays> {
        Rays::new_collimated_with_spectrum(
            spectrum,
            &UniformDist::new(joule!(1.0))?,
            &Hexapolar::new(millimeter!(1.0), rings)?,
        )
    }
    /// Returns a spectrometer that has recorded the given rays.
    fn spectrometer_behind(rays: Rays) -> Spectrometer {
        let mut spectrometer = Spectrometer::default();
        spectrometer.set_light_data(Some(LightData::Geometric(rays)));
        spectrometer
    }
    /// Returns the value of a spectrum at a wavelength in J/µm, zero outside its range.
    fn value_at(spectrum: &Spectrum, wavelength: Length) -> f64 {
        spectrum.get_value(&wavelength).unwrap_or_default()
    }

    /// The recorded spectrum is the Gaussian of its source at every wavelength, however many rays
    /// carry it.
    ///
    /// The samples lie δk = 3.33e-6/nm apart in 1/λ, and each holds the energy of λ²·δk in
    /// wavelength. Its bar is λ²·δk/(1 − λ·δk) wide, the last one λ²·δk, so the ratio of two bars is
    /// off by at most λ·δk = 2.84e-3 at 852 nm.
    ///
    /// The FWHM is read off straight lines between the bars, which can only widen it. The highest
    /// one lies up to half a step of 2.13 nm beside the peak, which lowers the half maximum by up to
    /// 0.20 % of the peak. The lines run up to 0.084 % above the Gaussian. Where it falls by 1 %
    /// of its height in 0.144 nm, both make up to 0.081 nm together.
    #[test]
    fn records_the_spectrum_of_the_source() -> OpmResult<()> {
        let source = gaussian((748.0, 852.0), 50, 800.0, 40.0)?;
        let shape = |wavelength: Length| {
            let distance = (wavelength - nanometer!(800.0)) / nanometer!(40.0);
            (-4.0 * LN_2 * distance.value.powi(2)).exp()
        };
        let samples = source.generate()?;
        let first = samples[0].0;
        for rings in [0, 20] {
            let spectrometer = spectrometer_behind(rays_of(&source, rings)?);
            let spectrum = spectrometer.get_spectrum().unwrap();
            for &(wavelength, _) in &samples {
                assert_relative_eq!(
                    value_at(&spectrum, wavelength) / value_at(&spectrum, first),
                    shape(wavelength) / shape(first),
                    max_relative = 2.84e-3
                );
            }
            let fwhm = spectrometer.read_observable("fwhm").unwrap() * 1e9;
            assert!((40.0..40.081).contains(&fwhm), "{rings} rings: {fwhm} nm");
        }
        Ok(())
    }
    /// A laser line is a bar of 0.2 nm that holds its energy, and between two lines there is no
    /// light, however many lines and rays there are. So the FWHM of a spectrum whose other lines
    /// stay below half of its highest one is the width of that line.
    ///
    /// The empty bar in front of a line at λ is 0.2²/λ narrower, half of which the FWHM loses: up
    /// to 3.8e-5 nm at 527 nm, a share of 1.9e-4.
    #[test]
    fn records_laser_lines_as_narrow_bars() -> OpmResult<()> {
        let width = nanometer!(0.2);
        for lines in [
            &[(1053.0, 1.0)][..],
            &[(527.0, 0.25), (1053.0, 0.75)],
            &[(800.0, 0.2), (850.0, 0.2), (1000.0, 0.6)],
        ] {
            for rings in [0, 5] {
                let spectrometer = spectrometer_behind(rays_of(&laser_lines(lines)?, rings)?);
                let spectrum = spectrometer.get_spectrum().unwrap();
                for &(wavelength, energy) in lines {
                    let line = nanometer!(wavelength);
                    // 0.2 nm are 2e-4 µm
                    assert_relative_eq!(
                        value_at(&spectrum, line),
                        energy / 2e-4,
                        max_relative = 1e-9
                    );
                    for beside in [line - width, line + width, line + 20.0 * width] {
                        assert_eq!(value_at(&spectrum, beside), 0.0);
                    }
                }
                assert_relative_eq!(
                    spectrometer.read_observable("fwhm").unwrap() * 1e9,
                    0.2,
                    max_relative = 2e-4
                );
            }
        }
        Ok(())
    }
    /// Wavelengths that do not arrive leave a gap and do not change the rest of the spectrum.
    ///
    /// The bar in front of a gap is λ²·δk wide instead of λ²·δk/(1 − λ·δk), so its value may differ
    /// by λ·δk, 2.84e-3 at most (see [`records_the_spectrum_of_the_source`]). Behind a gap, the
    /// spectrum rises from the last missing wavelength on. Rounding may shift that point by some
    /// 2e-16·λ, 1e-13 of the way to the next sample, and no bar is higher than 24 J/µm.
    #[test]
    fn missing_wavelengths_leave_a_gap() -> OpmResult<()> {
        let source = gaussian((748.0, 852.0), 50, 800.0, 40.0)?;
        let mut rays = rays_of(&source, 0)?;
        let complete = spectrometer_behind(rays.clone()).get_spectrum().unwrap();
        let is_missing = |sample: usize| [0, 1, 20, 21, 22, 30, 48, 49].contains(&sample);
        for (sample, ray) in rays.iter_mut().enumerate() {
            if is_missing(sample) {
                ray.set_invalid();
            }
        }
        let spectrum = spectrometer_behind(rays).get_spectrum().unwrap();
        for (sample, (wavelength, _)) in source.generate()?.into_iter().enumerate() {
            let value = value_at(&spectrum, wavelength);
            if is_missing(sample) {
                assert!(value < 2.4e-12, "sample {sample}: {value}");
            } else {
                let expected = value_at(&complete, wavelength);
                assert_relative_eq!(value, expected, max_relative = 2.84e-3);
            }
        }
        Ok(())
    }
    /// The light of two sources adds up, although their wavelengths lie at different places.
    ///
    /// Both spectra are flat, so each source spreads its 1 J evenly over its range and the last
    /// bar: 41.051 nm and 41.449 nm. The bars follow 1 − λ·δk, which changes by less than 1e-4
    /// over the range. Only the last bar lacks that factor, 1.3e-3 for the first source at 820 nm.
    #[test]
    fn adds_up_the_light_of_two_sources() -> OpmResult<()> {
        let flat = 1e6;
        let mut rays = rays_of(&gaussian((780.0, 820.0), 41, 800.0, flat)?, 1)?;
        rays.add_rays(&mut rays_of(
            &gaussian((790.0, 830.0), 30, 800.0, flat)?,
            1,
        )?);
        let spectrum = spectrometer_behind(rays).get_spectrum().unwrap();
        let both = nanometer!(790.0)..nanometer!(820.0);
        let values: Vec<f64> = spectrum
            .iter()
            .filter(|(wavelength, _)| both.contains(&micrometer!(*wavelength)))
            .map(|(_, value)| *value)
            .collect();
        // at least the samples of both sources
        assert!(values.len() >= 30 + 22, "{}", values.len());
        for value in values {
            assert_relative_eq!(value, 1e3 / 41.051 + 1e3 / 41.449, max_relative = 1.4e-3);
        }
        Ok(())
    }
    /// No light gets lost, whatever the spectrum. Three lines at equal steps of frequency, as
    /// those of harmonics, cannot be told from a continuous spectrum, whose next sample would lie
    /// at an infinite wavelength here.
    #[test]
    fn records_all_light() -> OpmResult<()> {
        for spectrum in [
            &gaussian((1004.0, 1104.0), 50, 1054.0, 10.0)? as &dyn SpectralDistribution,
            &laser_lines(&[(1050.0, 0.7), (525.0, 0.2), (350.0, 0.1)])?,
            &laser_lines(&[(1053.0, 0.5), (1053.1, 0.5)])?,
        ] {
            let spectrometer = spectrometer_behind(rays_of(spectrum, 2)?);
            assert_relative_eq!(
                spectrometer.read_observable("total energy").unwrap(),
                1.0,
                max_relative = 1e-9
            );
        }
        Ok(())
    }

    #[test]
    fn debug() -> OpmResult<()> {
        let mut node = Spectrometer::default();
        assert_eq!(format!("{:?}", node), "no data");
        let mut input = LightResult::default();
        input.insert("input_1".into(), LightData::Fourier);
        let _ = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default());
        assert_eq!(format!("{:?}", node), "no spectrum data to display");
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_visible_spec()?);
        input.insert("input_1".into(), input_light.clone());
        AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert_eq!(
            format!("{:?}", node),
            "Spectrum 380.000 - 750.000 nm (Type: Ideal)"
        );
        Ok(())
    }
    #[test]
    fn default() {
        let node = Spectrometer::default();
        assert!(node.light_data.is_none());
        assert_eq!(node.spectrometer_type(), SpectrometerType::Ideal);
        assert_eq!(node.name(), "spectrometer");
        assert_eq!(node.node_type(), "spectrometer");
        assert!(!node.inverted());
        assert_eq!(node.node_color(), "lightseagreen");
    }
    #[test]
    fn new() -> OpmResult<()> {
        let sm = Spectrometer::new("test", SpectrometerType::HR2000)?;
        assert_eq!(sm.name(), "test");
        assert!(sm.light_data.is_none());
        assert_eq!(sm.spectrometer_type(), SpectrometerType::HR2000);
        Ok(())
    }
    #[test]
    fn set_meter_type() -> OpmResult<()> {
        let mut sm = Spectrometer::new("test", SpectrometerType::Ideal)?;
        sm.set_spectrometer_type(SpectrometerType::HR2000)?;
        assert_eq!(sm.spectrometer_type(), SpectrometerType::HR2000);
        Ok(())
    }
    #[test]
    fn ports() {
        let sm = Spectrometer::default();
        assert_eq!(sm.ports().names(&PortType::Input), vec!["input_1"]);
        assert_eq!(sm.ports().names(&PortType::Output), vec!["output_1"]);
    }
    #[test]
    fn ports_inverted() -> OpmResult<()> {
        let mut sm = Spectrometer::default();
        sm.set_inverted(true)?;
        assert_eq!(sm.ports().names(&PortType::Input), vec!["output_1"]);
        assert_eq!(sm.ports().names(&PortType::Output), vec!["input_1"]);
        Ok(())
    }
    #[test]
    fn inverted() -> OpmResult<()> {
        test_inverted::<Spectrometer>()
    }
    #[test]
    fn analyze_empty() -> OpmResult<()> {
        test_analyze_empty::<Spectrometer>()
    }
    #[test]
    fn analyze_wrong() -> OpmResult<()> {
        let mut node = Spectrometer::default();
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("output_1".into(), input_light.clone());
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }
    #[test]
    fn analyze_ok() -> OpmResult<()> {
        let mut node = Spectrometer::default();
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("input_1".into(), input_light.clone());
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.contains_key("output_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("output_1");
        assert_eq!(output, Some(&input_light));
        Ok(())
    }
    #[test]
    fn optic_shape_absent_in_file() -> OpmResult<()> {
        test_optic_shape_absent_in_file::<Spectrometer>()
    }
    #[test]
    fn records_inside_and_passes_all() -> OpmResult<()> {
        test_detector_records_inside_and_passes_all::<Spectrometer>(|spectrometer| {
            spectrometer.light_data.as_ref()
        })
    }
    #[test]
    fn analyze_inverse() -> OpmResult<()> {
        let mut node = Spectrometer::default();
        node.set_inverted(true)?;
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("output_1".into(), input_light.clone());

        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.contains_key("input_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("input_1");
        assert_eq!(output, Some(&input_light));
        Ok(())
    }
    #[test]
    fn report() -> OpmResult<()> {
        let mut sd = Spectrometer::default();
        let NodeReportResult::Report(node_report) = sd.node_report("", AnalyzerKind::Energy)?
        else {
            panic!("Node report should not be `None`");
        };
        assert_eq!(node_report.node_type(), "spectrometer");
        assert_eq!(node_report.name(), "spectrometer");
        let node_props = node_report.properties();
        let nr_of_props = node_props.iter().fold(0, |c, _p| c + 1);
        assert_eq!(nr_of_props, 0);
        sd.light_data = Some(LightData::Geometric(Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(Length::zero(), 1)?,
        )?));
        let NodeReportResult::Report(node_report) = sd.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("Node report should not be `None`");
        };
        let node_props = node_report.properties();
        let nr_of_props = node_props.iter().fold(0, |c, _p| c + 1);
        assert_eq!(nr_of_props, 2);
        assert!(node_props.contains("Spectrum"));
        assert!(node_props.contains("Model"));
        Ok(())
    }
    #[test]
    fn observable_metrics_spectrometer() {
        let spectrometer = Spectrometer::default();
        // Spectrometer metrics are valid across all analyzer kinds
        for kind in [
            AnalyzerKind::Energy,
            AnalyzerKind::RayTrace,
            AnalyzerKind::GhostFocus,
        ] {
            let metrics = spectrometer.observable_metrics(kind);
            assert_eq!(metrics.len(), 5);
            assert_eq!(metrics[0].name, "center wavelength");
            assert_eq!(metrics[0].dimension, MetricDimension::Length);
            assert_eq!(metrics[1].name, "peak wavelength");
            assert_eq!(metrics[1].dimension, MetricDimension::Length);
            assert_eq!(metrics[2].name, "bandwidth rms");
            assert_eq!(metrics[2].dimension, MetricDimension::Length);
            assert_eq!(metrics[3].name, "fwhm");
            assert_eq!(metrics[3].dimension, MetricDimension::Length);
            assert_eq!(metrics[4].name, "total energy");
            assert_eq!(metrics[4].dimension, MetricDimension::Energy);
        }
    }
    #[test]
    fn read_observable_spectrometer() -> OpmResult<()> {
        let mut spectrometer = Spectrometer::default();
        assert_eq!(spectrometer.read_observable("center wavelength"), None);

        // 1. Evaluate with spectral light data (He-Ne laser at 632.8 nm, 1.0 J)
        spectrometer.set_light_data(Some(LightData::Energy(create_he_ne_spec(1.0)?)));

        let center_wvl = spectrometer
            .read_observable("center wavelength")
            .expect("Center wavelength must be measurable");
        approx::assert_relative_eq!(center_wvl, 632.8e-9, epsilon = 1.0e-9);

        let peak_wvl = spectrometer
            .read_observable("peak wavelength")
            .expect("Peak wavelength must be measurable");
        approx::assert_relative_eq!(peak_wvl, 632.8e-9, epsilon = 1.0e-9);

        let energy = spectrometer
            .read_observable("total energy")
            .expect("Total energy must be measurable");
        approx::assert_relative_eq!(energy, 1.0, epsilon = 1.0e-6);

        // Case-insensitivity check
        assert!(spectrometer.read_observable("Center Wavelength").is_some());
        assert!(spectrometer.read_observable("fwhm").is_some());
        assert_eq!(spectrometer.read_observable("invalid_metric"), None);
        Ok(())
    }
}
