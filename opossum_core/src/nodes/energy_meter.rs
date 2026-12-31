#![warn(missing_docs)]
//! An ideal detector node measuring total optical energy or power.

use std::fmt::{Debug, Display};

use opm_macros_lib::OpmNode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::{
    fmt::DisplayStyle::Abbreviation,
    si::{energy::joule, f64::Energy},
};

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
    joule,
    light::{Rays, Spectrum},
    nodes::NodeRegistration,
    properties::{Properties, Proptype, validator::Validator},
    reporting::{
        node_report::{NodeReport, NodeReportResult},
        report_note::{ReportLevel, ReportNote},
    },
};

#[non_exhaustive]
#[derive(Debug, Default, Eq, PartialEq, Clone, Copy, Serialize, Deserialize, JsonSchema)]
/// Type of the [`EnergyMeter`]. This is currently not used.
pub enum Metertype {
    /// An ideal energy meter measuring integrated pulse energy.
    #[default]
    IdealEnergyMeter,
    /// An ideal power meter measuring continuous-wave power (currently not used).
    IdealPowerMeter,
}

impl Metertype {
    /// Returns the string slice representation of this [`Metertype`].
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IdealEnergyMeter => "ideal energy meter",
            Self::IdealPowerMeter => "ideal power meter",
        }
    }
}

impl Display for Metertype {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl From<Metertype> for Proptype {
    fn from(value: Metertype) -> Self {
        Self::MeterType(value)
    }
}

inventory::submit! {
    NodeRegistration::new::<EnergyMeter>("energy meter", "ideal energy meter")
}

/// An (ideal) energy / power meter.
///
/// It measures the total energy of incoming light regardless of wavelength, spatial position,
/// angle, or polarization.
///
/// ## Optical Ports
///   - Inputs
///     - `input_1`
///   - Outputs
///     - `output_1`
///
/// ## Properties
///   - `name`
///   - `inverted`
///   - `meter type`
///   - `optic shape`: the window the light is recorded within, a 25 mm square by default; light
///     outside it passes unrecorded
///
/// During analysis, the output port forwards an exact replica of the input beam (similar to
/// a [`Dummy`](crate::nodes::Dummy) node). This allows detector nodes to be stacked or placed
/// transparently inside an optical setup without disturbing subsequent propagation.
#[derive(OpmNode, Clone)]
#[opm_node("whitesmoke")]
pub struct EnergyMeter {
    energy: Option<Energy>,
    node_attr: NodeAttr,
    apodization_warning: bool,
}

impl Default for EnergyMeter {
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("energy meter");
        node_attr
            .create_property(
                "meter type",
                "model type of the meter",
                Metertype::default().into(),
            )
            .expect("Hardcoded property creation must not fail");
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
            .expect("Hardcoded property creation must not fail");
        let mut em = Self {
            energy: None,
            node_attr,
            apodization_warning: false,
        };
        em.create_default_surface_properties()
            .expect("Hardcoded property creation must not fail");
        em.update_surfaces()
            .expect("Updating surfaces on default energy meter must not fail");
        em
    }
}

impl EnergyMeter {
    /// Creates a new [`EnergyMeter`] of the given [`Metertype`].
    ///
    /// # Parameters
    /// * `name`: Name of the [`EnergyMeter`].
    /// * `meter_type`: Specific [`Metertype`] of the [`EnergyMeter`].
    ///
    /// # Errors
    ///
    /// Returns an error if the property `meter type` cannot be set.
    pub fn new(name: &str, meter_type: Metertype) -> OpmResult<Self> {
        let mut energy_meter = Self::default();
        energy_meter.node_attr.set_name(name);
        energy_meter.set_meter_type(meter_type)?;
        Ok(energy_meter)
    }

    /// Returns the configured [`Metertype`] of this [`EnergyMeter`].
    #[must_use]
    pub fn meter_type(&self) -> Metertype {
        self.node_attr
            .get_property("meter type")
            .ok()
            .and_then(|prop| match prop {
                Proptype::MeterType(meter_type) => Some(*meter_type),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Sets the [`Metertype`] of this [`EnergyMeter`].
    ///
    /// # Errors
    ///
    /// Returns an error if the property `meter type` cannot be updated.
    pub fn set_meter_type(&mut self, meter_type: Metertype) -> OpmResult<()> {
        self.node_attr
            .set_property("meter type", meter_type.into())?;
        Ok(())
    }

    /// Returns `true` if an apodization warning occurred during light propagation.
    #[must_use]
    pub const fn has_apodization_warning(&self) -> bool {
        self.apodization_warning
    }

    /// Returns the total energy measured by this [`EnergyMeter`].
    ///
    /// Returns `None` if no light data has been captured.
    #[must_use]
    pub const fn get_energy(&self) -> Option<Energy> {
        self.energy
    }
}

impl OpticNode for EnergyMeter {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::detector(
            SurfaceShape::Plane,
            self.cross_section()?,
        )?))
    }
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::SINGLE_SURFACE
    }

    fn node_report(&self, uuid: &str, _analyzer: AnalyzerKind) -> OpmResult<NodeReportResult> {
        let mut props = Properties::default();

        // Single source of truth: using get_energy()
        if let Some(e) = self.get_energy() {
            props.create("Energy", "Output energy", e.into())?;
        } else {
            props.create("Energy", "Output energy", "no data".into())?;
        }
        props.create("Model", "type of meter", self.meter_type().into())?;

        let mut report = NodeReport::new(self.node_type(), self.name(), uuid, props);

        if self.apodization_warning {
            report.add_note(ReportNote::new(ReportLevel::Warning, APERTURE_LIMIT_NOTE));
        }
        Ok(NodeReportResult::Report(report))
    }

    fn set_apodization_warning(&mut self, apodized: bool) {
        self.apodization_warning = apodized;
    }

    fn record_spectrum(&mut self, spectrum: &Spectrum) {
        self.energy = Some(joule!(spectrum.total_energy()));
    }

    fn record_rays(&mut self, rays: &Rays) {
        self.energy = Some(rays.total_energy());
    }

    fn record_ghost_rays(&mut self, rays: &[Rays]) {
        self.energy = Some(
            rays.iter()
                .fold(joule!(0.0), |acc, bundle| acc + bundle.total_energy()),
        );
    }

    fn clear_recorded_data(&mut self) {
        self.energy = None;
    }
    fn observable_metrics(&self, _analyzer: AnalyzerKind) -> Vec<ObservableDescriptor> {
        vec![
            ObservableDescriptor::new("Energy", "Optical Energy", MetricDimension::Energy)
                .with_default_target(0.0),
        ]
    }

    fn read_observable(&self, metric_name: &str) -> Option<f64> {
        match metric_name {
            // Return raw scalar value in fundamental SI base unit (Joules)
            "Energy" | "energy" => self.get_energy().map(|e| e.value),
            _ => None,
        }
    }
}

impl Debug for EnergyMeter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.energy {
            Some(energy) => write!(
                f,
                "Energy: {} (Type: {:?})",
                energy.into_format_args(joule, Abbreviation),
                self.meter_type()
            ),
            None => write!(f, "no data"),
        }
    }
}

impl AnalysisGhostFocus for EnergyMeter {}
impl AnalysisEnergy for EnergyMeter {}
impl AnalysisRayTrace for EnergyMeter {}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::{RayTraceConfig, energy::EnergyConfig},
        core_optics::{PortType, node_attr::NodePositioning},
        light::{LightRays, LightSpectra, Ray, Rays, spectrum_helper::create_he_ne_spec},
        millimeter, nanometer,
        nodes::test_helper::helper::*,
        utils::geom_transformation::Isometry,
    };

    #[test]
    fn default() {
        let node = EnergyMeter::default();
        assert!(node.energy.is_none());
        assert_eq!(node.meter_type(), Metertype::IdealEnergyMeter);
        assert_eq!(node.name(), "energy meter");
        assert_eq!(node.node_type(), "energy meter");
        assert!(!node.inverted());
        assert_eq!(node.node_color(), "whitesmoke");
    }

    #[test]
    fn new() -> OpmResult<()> {
        let meter = EnergyMeter::new("test", Metertype::IdealPowerMeter)?;
        assert!(meter.energy.is_none());
        assert_eq!(meter.meter_type(), Metertype::IdealPowerMeter);
        assert_eq!(meter.name(), "test");
        Ok(())
    }

    #[test]
    fn inverted() -> OpmResult<()> {
        test_inverted::<EnergyMeter>()
    }

    #[test]
    fn set_meter_type() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        meter.set_meter_type(Metertype::IdealPowerMeter)?;
        assert_eq!(meter.meter_type(), Metertype::IdealPowerMeter);
        Ok(())
    }

    #[test]
    fn ports() {
        let meter = EnergyMeter::default();
        assert_eq!(meter.ports().names(&PortType::Input), vec!["input_1"]);
        assert_eq!(meter.ports().names(&PortType::Output), vec!["output_1"]);
    }

    #[test]
    fn ports_inverted() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        meter.set_inverted(true)?;
        assert_eq!(meter.ports().names(&PortType::Input), vec!["output_1"]);
        assert_eq!(meter.ports().names(&PortType::Output), vec!["input_1"]);
        Ok(())
    }

    #[test]
    fn analyze_empty() -> OpmResult<()> {
        test_analyze_empty::<EnergyMeter>()
    }

    #[test]
    fn analyze_wrong() -> OpmResult<()> {
        let mut node = EnergyMeter::default();
        let mut input = LightSpectra::default();
        let input_light = create_he_ne_spec(1.0)?;
        input.insert("output_1".into(), input_light);
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }

    #[test]
    fn analyze_ok() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        let mut input = LightSpectra::default();
        let input_data = create_he_ne_spec(1.0)?;
        input.insert("input_1".into(), input_data.clone());
        let result = AnalysisEnergy::analyze(&mut meter, input, &EnergyConfig::default())?;
        assert_eq!(result.get("output_1"), Some(&input_data));
        assert_eq!(meter.get_energy(), Some(joule!(1.0)));
        Ok(())
    }

    #[test]
    fn analyze_raytrace() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        meter.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;

        let ray = Ray::new_collimated(millimeter!(0.0, 0.0, 0.0), nanometer!(1064.0), joule!(2.5))?;
        let rays = Rays::from(ray);

        let mut input = LightRays::default();
        input.insert("input_1".into(), rays);

        let result = AnalysisRayTrace::analyze(&mut meter, input, &RayTraceConfig::default())?;
        assert!(result.contains_key("output_1"));
        assert_eq!(meter.get_energy(), Some(joule!(2.5)));
        Ok(())
    }

    #[test]
    fn optic_shape_absent_in_file() -> OpmResult<()> {
        test_optic_shape_absent_in_file::<EnergyMeter>()
    }
    #[test]
    fn records_inside_and_passes_all() -> OpmResult<()> {
        test_detector_records_inside_and_passes_all::<EnergyMeter>(|meter, expected, _| {
            assert_eq!(meter.get_energy(), Some(joule!(expected.len() as f64)));
        })
    }

    #[test]
    fn analyze_inverted() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        let mut input = LightSpectra::default();
        meter.set_inverted(true)?;
        let input_data = create_he_ne_spec(1.0)?;
        input.insert("output_1".into(), input_data.clone());
        let result = AnalysisEnergy::analyze(&mut meter, input, &EnergyConfig::default())?;
        assert_eq!(result.get("input_1"), Some(&input_data));
        Ok(())
    }

    #[test]
    fn reset_data() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        meter.record_spectrum(&create_he_ne_spec(1.0)?);
        meter.set_apodization_warning(true);

        assert!(meter.get_energy().is_some());
        assert!(meter.has_apodization_warning());

        meter.reset_data();

        assert!(!meter.has_apodization_warning());
        assert_eq!(meter.get_energy(), None);
        Ok(())
    }

    #[test]
    fn debug() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        assert_eq!(format!("{meter:?}"), "no data");
        let mut input = LightSpectra::default();
        let input_data = create_he_ne_spec(1.0)?;
        input.insert("input_1".into(), input_data);
        AnalysisEnergy::analyze(&mut meter, input, &EnergyConfig::default())?;
        assert_eq!(format!("{meter:?}"), "Energy: 1 J (Type: IdealEnergyMeter)");
        Ok(())
    }

    #[test]
    fn report() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        let NodeReportResult::Report(report) = meter.node_report("123", AnalyzerKind::Energy)?
        else {
            panic!("Report should not be `None`");
        };
        assert_eq!(report.name(), "energy meter");
        assert_eq!(report.node_type(), "energy meter");
        assert!(report.properties().contains("Energy"));
        assert!(report.properties().contains("Model"));
        if let Ok(Proptype::String(s)) = report.properties().get("Energy") {
            assert_eq!(s, "no data");
        } else {
            panic!("could not read Energy property");
        }
        if let Ok(Proptype::MeterType(t)) = report.properties().get("Model") {
            assert_eq!(t, &Metertype::IdealEnergyMeter);
        } else {
            panic!("could not read Model property");
        }

        let mut input = LightSpectra::default();
        let input_data = create_he_ne_spec(1.0)?;
        input.insert("input_1".into(), input_data);
        AnalysisEnergy::analyze(&mut meter, input, &EnergyConfig::default())?;
        meter.set_apodization_warning(true);

        let NodeReportResult::Report(report) = meter.node_report("123", AnalyzerKind::RayTrace)?
        else {
            panic!("Report should not be `None`");
        };
        if let Ok(Proptype::Energy(e)) = report.properties().get("Energy") {
            assert_eq!(e, &joule!(1.0));
        } else {
            panic!("could not read Energy property");
        }
        assert_eq!(report.notes().len(), 1);
        assert_eq!(report.notes()[0].level, ReportLevel::Warning);
        Ok(())
    }
    #[test]
    fn observable_metrics_energy_meter() {
        let meter = EnergyMeter::default();
        // EnergyMeter provides Energy metrics across all analyzer kinds
        for kind in [
            AnalyzerKind::Energy,
            AnalyzerKind::RayTrace,
            AnalyzerKind::GhostFocus,
        ] {
            let metrics = meter.observable_metrics(kind);
            assert_eq!(metrics.len(), 1);
            assert_eq!(metrics[0].name, "Energy");
            assert_eq!(metrics[0].dimension, MetricDimension::Energy);
        }
    }

    #[test]
    fn read_observable_energy_meter() -> OpmResult<()> {
        let mut meter = EnergyMeter::default();
        assert_eq!(meter.read_observable("Energy"), None);

        // 1. Test with spectral energy data
        meter.record_spectrum(&create_he_ne_spec(1.5)?);
        assert_eq!(meter.read_observable("Energy"), Some(1.5));
        assert_eq!(meter.read_observable("energy"), Some(1.5)); // Case-insensitive alias

        // 2. Test with geometric ray data
        let ray = Ray::new_collimated(millimeter!(0.0, 0.0, 0.0), nanometer!(1064.0), joule!(3.0))?;
        meter.record_rays(&Rays::from(ray));
        assert_eq!(meter.read_observable("Energy"), Some(3.0));

        assert_eq!(meter.read_observable("unknown_metric"), None);
        Ok(())
    }
}
