#![warn(missing_docs)]
//! Spot diagram detector node.

pub mod spot_data;
pub use spot_data::{SpotDiagramData, SpotHit};

use crate::{
    analyzers::{
        AnalyzerKind, energy::AnalysisEnergy, ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    core_optics::{
        NodeAttr, NodeAttrExt, OpticNode, OpticNodeExt, PortType, SurfacePorts,
        observable::{MetricDimension, ObservableDescriptor},
        optic_node::APERTURE_LIMIT_NOTE,
    },
    error::OpmResult,
    geometry::{
        Geometry, SurfaceShape,
        body::{OPTIC_SHAPE, default_square_optic_shape},
    },
    light::Rays,
    nanometer,
    nodes::NodeRegistration,
    properties::{Properties, validator::Validator},
    reporting::{
        node_report::{NodeReport, NodeReportResult},
        report_note::{ReportLevel, ReportNote},
    },
    utils::{geom_transformation::Isometry, to_f64},
};
use opm_macros_lib::OpmNode;

inventory::submit! {
    NodeRegistration::new::<SpotDiagram>("spot diagram", "spot diagram detector")
}

/// A spot-diagram monitor
///
/// Generates a 2D spot diagram of an incoming ray bundle.
///
/// ## Optical Ports
///   - Inputs: `in1`
///   - Outputs: `out1`
///
/// ## Properties
///   - `name`
///   - `plot_aperture`
///   - `optic shape`: the window the light is recorded within, a 25 mm square by default; light
///     outside it passes unrecorded
///
/// During analysis, the output port contains a replica of the input port similar to a [`Dummy`](crate::nodes::Dummy) node. This way,
/// different detector nodes can be "stacked" or used somewhere within the optical setup.
#[derive(OpmNode, Clone, Debug)]
#[opm_node("darkorange")]
pub struct SpotDiagram {
    spots: Option<Vec<SpotHit>>,
    node_attr: NodeAttr,
    apodization_warning: bool,
}

impl Default for SpotDiagram {
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("spot diagram");
        node_attr
            .create_property(
                "plot aperture",
                "flag that defines if the recording window is outlined in a plot",
                false.into(),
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
        let mut sd = Self {
            spots: None,
            node_attr,
            apodization_warning: false,
        };
        sd.create_default_surface_properties()
            .expect("Hardcoded property creation must not fail");
        sd.update_surfaces()
            .expect("Updating surfaces on a default spot diagram must not fail");
        sd
    }
}

impl SpotDiagram {
    /// Creates a new [`SpotDiagram`].
    ///
    /// # Errors
    /// Returns an error if updating surfaces fails.
    pub fn new(name: &str) -> OpmResult<Self> {
        let mut sd = Self::default();
        sd.node_attr.set_name(name);
        sd.update_surfaces()?;
        Ok(sd)
    }

    /// Returns the local detector-frame spot hits recorded by this [`SpotDiagram`], if any.
    #[must_use]
    pub fn recorded_spots(&self) -> Option<&[SpotHit]> {
        self.spots.as_deref()
    }
}
impl OpticNode for SpotDiagram {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::detector(
            SurfaceShape::Plane,
            self.cross_section()?,
        )?))
    }

    fn set_apodization_warning(&mut self, apodized: bool) {
        self.apodization_warning = apodized;
    }

    fn observable_metrics(&self, analyzer: AnalyzerKind) -> Vec<ObservableDescriptor> {
        match analyzer {
            AnalyzerKind::RayTrace | AnalyzerKind::GhostFocus => vec![
                ObservableDescriptor::new(
                    "rms beam radius",
                    "RMS Beam Radius",
                    MetricDimension::Length,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "geo beam radius",
                    "Geometric Beam Radius",
                    MetricDimension::Length,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "centroid x",
                    "Energy-Weighted Centroid X",
                    MetricDimension::Length,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "centroid y",
                    "Energy-Weighted Centroid Y",
                    MetricDimension::Length,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "valid rays",
                    "Number of Valid Rays",
                    MetricDimension::Dimensionless,
                )
                .with_default_target(1.0),
            ],
            AnalyzerKind::Energy => Vec::new(),
        }
    }

    fn read_observable(&self, metric_name: &str) -> Option<f64> {
        let spots = self.spots.as_deref()?;
        match metric_name {
            "rms beam radius" => spot_data::energy_weighted_beam_radius_rms(spots).map(|r| r.value),
            "geo beam radius" => spot_data::beam_radius_geo(spots).map(|r| r.value),
            "centroid x" => spot_data::energy_weighted_centroid(spots).map(|(x, _)| x.value),
            "centroid y" => spot_data::energy_weighted_centroid(spots).map(|(_, y)| y.value),
            "valid rays" => Some(to_f64(spots.len())),
            _ => None,
        }
    }

    fn read_observable_vector(&self, metric_name: &str) -> Option<Vec<f64>> {
        match metric_name {
            "rms beam radius" => {
                let spots = self.spots.as_deref()?;
                let n = spots.len();
                if n == 0 {
                    return None;
                }

                let total_energy = spot_data::total_energy(spots).get::<uom::si::energy::joule>();
                if total_energy <= 0.0 || !total_energy.is_finite() {
                    return None;
                }

                let (centroid_x, centroid_y) = spot_data::energy_weighted_centroid(spots)?;
                let scale_count = to_f64(2 * n);

                let mut residuals = Vec::with_capacity(2 * n);
                for spot in spots {
                    let ray_energy = spot.energy.get::<uom::si::energy::joule>().max(0.0);
                    let weight_factor = (scale_count * (ray_energy / total_energy)).sqrt();
                    residuals.push(weight_factor * (spot.x.value - centroid_x.value));
                    residuals.push(weight_factor * (spot.y.value - centroid_y.value));
                }
                Some(residuals)
            }
            _ => None,
        }
    }

    fn node_report(&self, uuid: &str, analyzer: AnalyzerKind) -> OpmResult<NodeReportResult> {
        if analyzer == AnalyzerKind::Energy {
            return Ok(NodeReportResult::incompatible_warning(format!(
                "Node '{}' ({}): A spot diagram can only be displayed for a ray tracing or ghostfocus analysis.",
                self.name(),
                self.node_type()
            )));
        }

        let mut props = Properties::default();
        let mut report = if let Some(spots) = self.spots.as_deref() {
            if let Ok(spot_data) = SpotDiagramData::from_hits(spots, nanometer!(0.2)) {
                props.create("Spot diagram", "2D spot diagram", spot_data.into())?;
            } else {
                props.create(
                    "note",
                    "spot diagram warning",
                    "Spot diagram could not be calculated. This could happen, if all rays miss the detector or are apodized.".into(),
                )?;
            }

            if let Some((cx, cy)) = spot_data::energy_weighted_centroid(spots) {
                props.create(
                    "centroid x",
                    "x position of energy-weighted centroid",
                    cx.into(),
                )?;
                props.create(
                    "centroid y",
                    "y position of energy-weighted centroid",
                    cy.into(),
                )?;
            }
            if let Some(radius) = spot_data::beam_radius_geo(spots) {
                props.create("geo beam radius", "geometric beam radius", radius.into())?;
            }
            if let Some(radius) = spot_data::energy_weighted_beam_radius_rms(spots) {
                props.create(
                    "rms beam radius",
                    "energy-weighted rms beam radius",
                    radius.into(),
                )?;
            }
            NodeReport::new(self.node_type(), self.name(), uuid, props)
        } else {
            NodeReport::new(self.node_type(), self.name(), uuid, Properties::default())
        };

        if self.apodization_warning {
            report.add_note(ReportNote::new(ReportLevel::Warning, APERTURE_LIMIT_NOTE));
        }
        Ok(NodeReportResult::Report(report))
    }

    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::SINGLE_SURFACE
    }

    fn record_rays(&mut self, rays: &Rays) {
        let input_port = self
            .ports()
            .names(&PortType::Input)
            .first()
            .cloned()
            .unwrap_or_else(|| "input_1".to_string());

        let iso = self
            .effective_surface_iso(&input_port)
            .unwrap_or_else(|_| Isometry::identity());

        self.spots = Some(SpotHit::from_rays(rays, &iso));
    }

    fn clear_recorded_data(&mut self) {
        self.spots = None;
    }
}

impl AnalysisEnergy for SpotDiagram {}
impl AnalysisGhostFocus for SpotDiagram {}
impl AnalysisRayTrace for SpotDiagram {}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::energy::EnergyConfig,
        core_optics::{PortType, node_attr::NodePositioning},
        distributions::position::Hexapolar,
        joule,
        light::{LightRayBundles, LightSpectra, Rays, spectrum_helper::create_he_ne_spec},
        nodes::{NodeGroup, SourcePort, test_helper::helper::*},
        prelude::{AnalyzerType, EnergyDataBuilder, GhostFocusConfig, OpmDocument},
    };
    use uom::{num_traits::Zero, si::f64::Length};

    #[test]
    fn default() {
        let node = SpotDiagram::default();
        assert!(node.spots.is_none());
        assert_eq!(node.name(), "spot diagram");
        assert_eq!(node.node_type(), "spot diagram");
        assert!(!node.inverted());
        assert_eq!(node.node_color(), "darkorange");
    }

    #[test]
    fn new() -> OpmResult<()> {
        let spot = SpotDiagram::new("test")?;
        assert_eq!(spot.name(), "test");
        assert!(spot.spots.is_none());
        Ok(())
    }

    #[test]
    fn ports() {
        let spot = SpotDiagram::default();
        assert_eq!(spot.ports().names(&PortType::Input), vec!["input_1"]);
        assert_eq!(spot.ports().names(&PortType::Output), vec!["output_1"]);
    }

    #[test]
    fn ports_inverted() -> OpmResult<()> {
        let mut spot = SpotDiagram::default();
        spot.set_inverted(true)?;
        assert_eq!(spot.ports().names(&PortType::Input), vec!["output_1"]);
        assert_eq!(spot.ports().names(&PortType::Output), vec!["input_1"]);
        Ok(())
    }

    #[test]
    fn inverted() -> OpmResult<()> {
        test_inverted::<SpotDiagram>()
    }

    #[test]
    fn reset_data() {
        let mut spot = SpotDiagram {
            spots: Some(Vec::new()),
            ..Default::default()
        };
        spot.reset_data();
        assert!(spot.spots.is_none());
    }

    #[test]
    fn analyze_energy_empty() -> OpmResult<()> {
        test_analyze_empty::<SpotDiagram>()
    }

    #[test]
    fn analyze_energy_wrong() -> OpmResult<()> {
        let mut node = SpotDiagram::default();
        let mut input = LightSpectra::default();
        let input_light = create_he_ne_spec(1.0)?;
        input.insert("output_1".into(), input_light);
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }

    #[test]
    fn analyze_energy_ok() -> OpmResult<()> {
        let mut node = SpotDiagram::default();
        let mut input = LightSpectra::default();
        let input_light = create_he_ne_spec(1.0)?;
        input.insert("input_1".into(), input_light.clone());
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.contains_key("output_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("output_1");
        assert!(output.is_some());
        let output = output.unwrap();
        assert_eq!(*output, input_light);
        Ok(())
    }

    #[test]
    fn optic_shape_absent_in_file() -> OpmResult<()> {
        test_optic_shape_absent_in_file::<SpotDiagram>()
    }

    #[test]
    fn records_inside_and_passes_all() -> OpmResult<()> {
        use uom::si::length::millimeter;
        test_detector_records_inside_and_passes_all::<SpotDiagram>(|diagram, expected, is_ghost| {
            if !is_ghost {
                let heights: Vec<f64> = diagram
                    .recorded_spots()
                    .expect("spot diagram recorded spots")
                    .iter()
                    .map(|spot| spot.y.get::<millimeter>())
                    .collect();
                assert_recorded_heights(&heights, expected);
            }
        })
    }

    #[test]
    fn analyze_energy_inverse() -> OpmResult<()> {
        let mut node = SpotDiagram::default();
        node.set_inverted(true)?;
        let mut input = LightSpectra::default();
        let input_light = create_he_ne_spec(1.0)?;
        input.insert("output_1".into(), input_light.clone());

        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.contains_key("input_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("input_1");
        assert!(output.is_some());
        let output = output.unwrap();
        assert_eq!(*output, input_light);
        Ok(())
    }

    #[test]
    fn analyze_ghostfocus_ok() -> OpmResult<()> {
        let mut node = SpotDiagram::default();
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut input = LightRayBundles::default();
        let light_rays = Rays::default();
        input.insert("input_1".into(), vec![light_rays.clone()]);
        let output = AnalysisGhostFocus::analyze(
            &mut node,
            input,
            &GhostFocusConfig::default(),
            &mut vec![],
            0,
        )?;
        assert!(output.contains_key("output_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("output_1");
        assert!(output.is_some());
        let output = output.unwrap();
        assert_eq!(output[0], light_rays);
        Ok(())
    }

    #[test]
    fn report() -> OpmResult<()> {
        let mut sd = SpotDiagram::default();
        let res = sd.node_report("", AnalyzerKind::RayTrace)?;
        let NodeReportResult::Report(node_report) = res else {
            panic!("Node report should be `Report` variant");
        };
        assert_eq!(node_report.node_type(), "spot diagram");
        assert_eq!(node_report.name(), "spot diagram");
        let node_props = node_report.properties();
        let nr_of_props = node_props.iter().fold(0, |c, _p| c + 1);
        assert_eq!(nr_of_props, 0);

        sd.record_rays(&Rays::default());
        let NodeReportResult::Report(node_report) = sd.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("Node report should be `Report` variant");
        };
        assert!(node_report.properties().contains("Spot diagram"));

        sd.record_rays(&Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(Length::zero(), 1)?,
        )?);
        let NodeReportResult::Report(node_report) = sd.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("Node report should be `Report` variant");
        };
        let node_props = node_report.properties();
        let nr_of_props = node_props.iter().fold(0, |c, _p| c + 1);
        assert_eq!(nr_of_props, 5);

        sd.set_apodization_warning(true);
        let NodeReportResult::Report(node_report) = sd.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("Node report should be `Report` variant");
        };
        let notes = node_report.notes();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].level, ReportLevel::Warning);
        assert_eq!(notes[0].message, APERTURE_LIMIT_NOTE);
        Ok(())
    }

    #[test]
    fn show_warning_if_energy_analysis() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let i_src = scenery.add_node(SourcePort::default())?;
        let i_sd = scenery.add_node(SpotDiagram::default())?;
        scenery.connect_nodes(i_src, "output_1", i_sd, "input_1", Length::zero())?;
        let mut doc = OpmDocument::new(scenery);
        let mut config = EnergyConfig::default();
        config.map_source(i_src, EnergyDataBuilder::default());
        doc.add_analyzer(AnalyzerType::Energy(config));

        let reports = doc.analyze()?;
        let report = reports.first().expect("No report found");

        assert!(
            report.node_reports().is_empty(),
            "Incompatible detector nodes must not generate a NodeReport"
        );

        let note = report
            .notes()
            .first()
            .expect("Expected top-level warning note in AnalysisReport");

        assert_eq!(note.level, ReportLevel::Warning);
        assert!(
            note.message
                .contains("A spot diagram can only be displayed")
        );
        assert!(note.message.contains("spot diagram"));
        Ok(())
    }

    #[test]
    fn observable_metrics_spot_diagram() {
        let sd = SpotDiagram::default();
        assert!(sd.observable_metrics(AnalyzerKind::Energy).is_empty());
        let metrics = sd.observable_metrics(AnalyzerKind::RayTrace);
        assert_eq!(metrics.len(), 5);
        assert_eq!(metrics[0].name, "rms beam radius");
        assert_eq!(metrics[1].name, "geo beam radius");
        assert_eq!(metrics[2].name, "centroid x");
        assert_eq!(metrics[3].name, "centroid y");
        assert_eq!(metrics[4].name, "valid rays");
    }

    #[test]
    fn read_observable_spot_diagram() -> OpmResult<()> {
        let mut sd = SpotDiagram::default();
        assert_eq!(sd.read_observable("rms beam radius"), None);

        sd.record_rays(&Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(Length::zero(), 1)?,
        )?);

        assert!(sd.read_observable("rms beam radius").is_some());
        assert!(sd.read_observable("geo beam radius").is_some());
        assert!(sd.read_observable("centroid x").is_some());
        assert!(sd.read_observable("centroid y").is_some());
        assert_eq!(sd.read_observable("unknown_metric"), None);
        Ok(())
    }
    #[test]
    fn read_observable_vector_spot_diagram() -> OpmResult<()> {
        use crate::{
            distributions::{energy::General2DGaussian, position::Hexapolar},
            millimeter, radian,
        };
        use approx::assert_relative_eq;

        let mut sd = SpotDiagram::default();
        assert_eq!(sd.read_observable_vector("rms beam radius"), None);

        // Use non-uniform Gaussian energy distribution to verify energy weighting
        let pos_strategy = Hexapolar::new(millimeter!(5.0), 2)?;
        let energy_strategy = General2DGaussian::new(
            joule!(2.0),
            millimeter!(0.5, -0.3),
            millimeter!(2.0, 2.0),
            1.0,
            radian!(0.0),
            true,
        )?;
        sd.record_rays(&Rays::new_collimated(
            nanometer!(1053.0),
            &energy_strategy,
            &pos_strategy,
        )?);

        let rms_scalar = sd
            .read_observable("rms beam radius")
            .expect("scalar rms beam radius must exist");
        let residuals = sd
            .read_observable_vector("rms beam radius")
            .expect("vector rms beam radius must exist");

        // Hexapolar with 2 rings has 19 rays -> 38 Cartesian residual components
        assert_eq!(residuals.len(), 38);

        let mean_sq: f64 = residuals.iter().map(|r| r * r).sum::<f64>() / (residuals.len() as f64);
        assert_relative_eq!(mean_sq.sqrt(), rms_scalar, max_relative = 1e-12);

        // Non-vectorized metrics have no vector form
        assert_eq!(sd.read_observable_vector("centroid x"), None);
        assert!(sd.read_observable("centroid x").is_some());

        Ok(())
    }
}
