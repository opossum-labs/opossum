#![warn(missing_docs)]
//! Wavefront measurement node
pub mod wavefront_data;
pub mod zernike;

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
    error::{OpmResult, OpossumError},
    geometry::{
        Geometry, SurfaceShape,
        body::{OPTIC_SHAPE, default_square_optic_shape},
    },
    light::Rays,
    millimeter,
    nodes::{
        NodeRegistration,
        wavefront::zernike::{WavefrontDecomposition, ZernikeNoll},
    },
    properties::{Properties, Proptype, validator::Validator},
    reporting::{
        node_report::{NodeReport, NodeReportResult},
        report_note::{ReportLevel, ReportNote},
    },
    utils::{geom_transformation::Isometry, to_f64},
};
use log::warn;
use opm_macros_lib::OpmNode;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use wavefront_data::{STREHL_VALIDITY_THRESHOLD, WaveFrontData, WaveFrontMap};

const LOW_STREHL_WARNING: &str = "The estimated Strehl ratio is below 0.6. The RMS-based Mahajan approximation is only reliable above 0.6 and should be treated as a rough estimate only.";

inventory::submit! {
    NodeRegistration::new::<WaveFront>("wavefront monitor", "wavefront detector")
}

/// A wavefront monitor node
///
/// This node creates a wavefront view of an incoming ray bundle and can be used as an ideal wavefront-measurement device
///
/// ## Optical Ports
///   - Inputs
///     - `in1`
///   - Outputs
///     - `out1`
///
/// ## Properties
///   - `name`
///   - `optic shape`: the window the light is recorded within, a 25 mm square by default; light
///     outside it passes unrecorded
///
/// During analysis, the output port contains a replica of the input port similar to a [`Dummy`](crate::nodes::Dummy) node. This way,
/// different dectector nodes can be "stacked" or used somewhere within the optical setup.
#[derive(OpmNode, Serialize, Deserialize, Clone, Debug)]
#[opm_node("goldenrod1")]
pub struct WaveFront {
    #[serde(skip)]
    wavefront_data: Option<WaveFrontData>,
    node_attr: NodeAttr,
    apodization_warning: bool,
    /// Optional custom reference surface for wavefront evaluation (e.g. a sphere), with its vertex
    /// at the node.
    #[serde(skip)]
    reference_surface: Option<SurfaceShape>,
}

impl Default for WaveFront {
    /// create a wavefront monitor.
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("wavefront monitor");
        node_attr
            .create_property(
                "remove tilt",
                "remove a wavefront tilt (plane surface)",
                false.into(),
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
        node_attr
            .create_property(
                "decompose zernike",
                "decompose wavefront into Zernike polynomials",
                false.into(),
            )
            .unwrap();
        node_attr
            .create_property(
                "zernike max order",
                "maximum radial order n for Zernike decomposition",
                4.into(), // Default n=4 yields 15 modes up to spherical aberration
            )
            .unwrap();
        let mut wf = Self {
            wavefront_data: None,
            node_attr,
            apodization_warning: false,
            reference_surface: None,
        };
        wf.create_default_surface_properties().unwrap();
        wf.update_surfaces().unwrap();
        wf
    }
}
impl WaveFront {
    /// Report property and observable metric name for the estimated Strehl ratio.
    pub const ESTIMATED_STREHL_RATIO_PROP: &str = "Estimated Strehl Ratio";

    /// Creates a new [`WaveFront`] Monitor with the given `name`.
    /// # Attributes
    /// - `name`: name of the [`WaveFront`] Monitor
    /// # Errors
    /// This function returns an error if `update_surfaces` fails.
    pub fn new(name: &str) -> OpmResult<Self> {
        let mut wf = Self::default();
        wf.node_attr.set_name(name);
        wf.update_surfaces()?;
        Ok(wf)
    }
    /// Sets a custom reference surface for wavefront calculation.
    ///
    /// Allows analyzing wavefronts against curved surfaces like spheres. The surface's vertex sits
    /// at the node, so it moves with the node.
    ///
    /// # Arguments
    ///
    /// * `shape` - the shape of the reference surface.
    ///
    /// # Errors
    ///
    /// This function returns an error if the surface cannot be built from the given shape.
    pub fn set_reference_surface(&mut self, shape: SurfaceShape) -> OpmResult<()> {
        self.reference_surface = Some(shape);
        self.update_surfaces()
    }
    /// Returns the recorded [`WaveFrontData`] (prior to optional tilt removal), if any.
    #[must_use]
    pub const fn recorded_wavefront_data(&self) -> Option<&WaveFrontData> {
        self.wavefront_data.as_ref()
    }
    fn remove_tilt_enabled(&self) -> bool {
        self.node_attr
            .get_property("remove tilt")
            .ok()
            .and_then(|p| match p {
                Proptype::Bool(b) => Some(*b),
                _ => None,
            })
            .unwrap_or(false)
    }
    fn effective_first_map(&self) -> Option<Cow<'_, WaveFrontMap>> {
        let map = self.wavefront_data.as_ref()?.wavefront_error_maps.first()?;
        if self.remove_tilt_enabled() {
            let mut detilted = map.clone();
            detilted.remove_tilt().ok()?;
            Some(Cow::Owned(detilted))
        } else {
            Some(Cow::Borrowed(map))
        }
    }
    /// Helper function to append the report properties of a single [`WaveFrontMap`].
    ///
    /// Returns `true` if the estimated Strehl ratio falls below [`STREHL_VALIDITY_THRESHOLD`].
    fn add_map_report_properties(
        props: &mut Properties,
        wf_error_map: &WaveFrontMap,
        remove_tilt: bool,
        decomp_zernike: bool,
        zernike_order: usize,
    ) -> OpmResult<bool> {
        let wvl_nm = wf_error_map
            .wavelength()
            .get::<uom::si::length::nanometer>();
        let strehl = wf_error_map.strehl_ratio();

        props.create(
            &format!("Wavefront Map at {wvl_nm:.3} nm"),
            "Wavefront error map with respect to the chief ray (closest ray to the optical axis) for a specific spectral band",
            wf_error_map.clone().into(),
        )?;
        props.create(
            "Wavefront PtV",
            "Wavefront Peak-to-Valley value with respect to the chief ray (closest ray to the optical axis) for a specific spectral band",
            Proptype::WfLambda(wf_error_map.ptv(), wf_error_map.wavelength()),
        )?;
        props.create(
            "Wavefront RMS",
            "Wavefront root mean square value with respect to the chief ray (closest ray to the optical axis) for a specific spectral band",
            Proptype::WfLambda(wf_error_map.rms(), wf_error_map.wavelength()),
        )?;
        props.create(
            Self::ESTIMATED_STREHL_RATIO_PROP,
            "Estimated Strehl ratio calculated from the Wavefront RMS using the Mahajan approximation S = exp(-(2π · RMS)²)",
            Proptype::F64(strehl),
        )?;

        if remove_tilt {
            props.create(
                "Note",
                "note",
                "A possible wavefront tilt has been subtracted.".into(),
            )?;
        }

        if decomp_zernike {
            Self::add_decomposition_properties(props, wf_error_map, zernike_order)?;
        }

        Ok(strehl < STREHL_VALIDITY_THRESHOLD)
    }
    /// Helper function to evaluate and append polynomial basis decomposition to the report properties.
    fn add_decomposition_properties(
        props: &mut Properties,
        wf_error_map: &WaveFrontMap,
        order: usize,
    ) -> OpmResult<()> {
        let norm_radius = wf_error_map.max_radius();
        if norm_radius <= millimeter!(1.0e-9) {
            props.create(
                "Warning",
                "warning during decomposition",
                "Beam radius is near zero; cannot fit basis functions.".into(),
            )?;
            return Ok(());
        }

        let basis = ZernikeNoll::new(order, norm_radius);
        match wf_error_map.decompose(&basis) {
            Ok(decomp) => {
                let wvl_nm = wf_error_map
                    .wavelength()
                    .get::<uom::si::length::nanometer>();
                let decomp_prop = WavefrontDecomposition::new(decomp, wf_error_map.wavelength());

                props.create(
                    &format!(
                        "{} Decomposition at {wvl_nm:.3} nm",
                        decomp_prop.decomposition.basis_name
                    ),
                    "Wavefront decomposition into orthogonal polynomial basis modes",
                    decomp_prop.into(),
                )?;
            }
            Err(err) => {
                props.create(
                    "Warning",
                    "warning during wavefront decomposition",
                    format!("Failed to calculate basis coefficients: {err}").into(),
                )?;
            }
        }
        Ok(())
    }
}

impl OpticNode for WaveFront {
    /// The surface wavefronts are measured on: the reference surface, or a plane if none is set,
    /// within the recording window.
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::detector(
            self.reference_surface
                .clone()
                .unwrap_or(SurfaceShape::Plane),
            self.cross_section()?,
        )?))
    }
    fn set_apodization_warning(&mut self, apodized: bool) {
        self.apodization_warning = apodized;
    }
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::SINGLE_SURFACE
    }
    fn node_report(&self, uuid: &str, analyzer: AnalyzerKind) -> OpmResult<NodeReportResult> {
        if analyzer == AnalyzerKind::Energy {
            return Ok(NodeReportResult::incompatible_warning(format!(
                "Node '{}' ({}): A wavefront plot can only be calculated during a ray tracing or ghostfocus analysis.",
                self.name(),
                self.node_type()
            )));
        }
        let mut props = Properties::default();
        let mut low_strehl_warning = false;

        if let Some(wf_data) = &self.wavefront_data {
            let Ok(Proptype::Bool(remove_tilt)) = self.node_attr.get_property("remove tilt") else {
                return Err(OpossumError::Analysis(
                    "cannot read `remove tilt` flag".into(),
                ));
            };
            let Ok(Proptype::Bool(decomp_zernike)) =
                self.node_attr.get_property("decompose zernike")
            else {
                return Err(OpossumError::Analysis(
                    "cannot read `decompose zernike` flag".into(),
                ));
            };
            let Ok(Proptype::I32(max_order)) = self.node_attr.get_property("zernike max order")
            else {
                return Err(OpossumError::Analysis(
                    "cannot read `zernike max order`".into(),
                ));
            };
            let zernike_order = usize::try_from(*max_order).unwrap_or(0);

            let maps_opt: OpmResult<Vec<WaveFrontMap>> = if *remove_tilt {
                wf_data
                    .wavefront_error_maps
                    .iter()
                    .cloned()
                    .map(|mut map| {
                        map.remove_tilt()?;
                        Ok(map)
                    })
                    .collect()
            } else {
                Ok(wf_data.wavefront_error_maps.clone())
            };

            if let Ok(ref maps) = maps_opt
                && !maps.is_empty()
            {
                for wf_error_map in maps {
                    if Self::add_map_report_properties(
                        &mut props,
                        wf_error_map,
                        *remove_tilt,
                        *decomp_zernike,
                        zernike_order,
                    )? {
                        low_strehl_warning = true;
                    }
                }
            } else {
                props.create(
                    "Warning",
                    "warning during wavefront calculation",
                    "This warning might have been created if the wavefront monitor was used with zero distance from Source or with multiple wavelengths in a completely paraxial setup.".into(),
                )?;
            }
        }

        let mut report = NodeReport::new(self.node_type(), self.name(), uuid, props);
        if self.apodization_warning {
            report.add_note(ReportNote::new(ReportLevel::Warning, APERTURE_LIMIT_NOTE));
        }
        if low_strehl_warning {
            report.add_note(ReportNote::new(ReportLevel::Warning, LOW_STREHL_WARNING));
        }
        Ok(NodeReportResult::Report(report))
    }
    fn record_rays(&mut self, rays: &Rays) {
        let iso = self
            .effective_surface_iso("input_1")
            .unwrap_or_else(|_| Isometry::identity());
        self.wavefront_data =
            Some(WaveFrontData::from_rays(rays, true, false, &iso, false).unwrap_or_default());
    }
    fn clear_recorded_data(&mut self) {
        self.wavefront_data = None;
    }
    fn observable_metrics(&self, analyzer: AnalyzerKind) -> Vec<ObservableDescriptor> {
        match analyzer {
            AnalyzerKind::RayTrace | AnalyzerKind::GhostFocus => vec![
                // Wavefront error in fractions of wavelength lambda (waves)
                ObservableDescriptor::new(
                    "Wavefront RMS",
                    "Wavefront root mean square error relative to chief ray (waves)",
                    MetricDimension::Dimensionless,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "Wavefront PtV",
                    "Wavefront peak-to-valley error (waves)",
                    MetricDimension::Dimensionless,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    Self::ESTIMATED_STREHL_RATIO_PROP,
                    "Estimated Strehl ratio from wavefront RMS (Mahajan approximation)",
                    MetricDimension::Dimensionless,
                )
                .with_default_target(1.0),
                // Optical path difference (OPD) in SI base units (meters)
                ObservableDescriptor::new(
                    "Wavefront RMS OPD",
                    "Wavefront root mean square optical path difference (meters)",
                    MetricDimension::Length,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "Wavefront PtV OPD",
                    "Wavefront peak-to-valley optical path difference (meters)",
                    MetricDimension::Length,
                )
                .with_default_target(0.0),
                // Primary aberration modes (Zernike coefficients in waves)
                ObservableDescriptor::new(
                    "Zernike Defocus",
                    "Z4 Defocus coefficient (waves)",
                    MetricDimension::Dimensionless,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "Zernike Spherical",
                    "Z11 Primary spherical aberration coefficient (waves)",
                    MetricDimension::Dimensionless,
                )
                .with_default_target(0.0),
            ],
            AnalyzerKind::Energy => Vec::new(),
        }
    }

    fn read_observable(&self, metric_name: &str) -> Option<f64> {
        let map = self.effective_first_map()?;
        let wvl_m = map.wavelength().get::<uom::si::length::meter>();

        let lower = metric_name.to_lowercase();
        match lower.as_str() {
            // Metrics in waves (dimensionless)
            "wavefront rms" | "rms" => Some(map.rms()),
            "wavefront ptv" | "ptv" => Some(map.ptv()),
            "estimated strehl ratio" | "strehl ratio" | "strehl" => Some(map.strehl_ratio()),

            // Metrics in meters (Length)
            "wavefront rms opd" | "rms opd" => Some(map.rms() * wvl_m),
            "wavefront ptv opd" | "ptv opd" => Some(map.ptv() * wvl_m),

            // Zernike coefficients on-demand
            "zernike defocus" | "z4" => {
                let norm_r = map.max_radius();
                let basis = ZernikeNoll::new(2, norm_r);
                map.decompose(&basis).ok().map(|d| d.modes[3].coefficient)
            }
            "zernike spherical" | "z11" => {
                let norm_r = map.max_radius();
                let basis = ZernikeNoll::new(4, norm_r);
                map.decompose(&basis).ok().map(|d| d.modes[10].coefficient)
            }

            _ => None,
        }
    }

    fn read_observable_vector(&self, metric_name: &str) -> Option<Vec<f64>> {
        let map = self.effective_first_map()?;

        let lower = metric_name.to_lowercase();
        match lower.as_str() {
            "wavefront rms" | "rms" | "wavefront rms opd" | "rms opd" => {
                let opds = map.opd();
                let n = opds.len();
                if n == 0 {
                    return None;
                }

                // Subtract mean OPD so sum(r_i^2) strictly matches RMS^2
                let mean = opds.iter().sum::<f64>() / to_f64(n);
                let wvl_factor = if lower.contains("opd") {
                    map.wavelength().get::<uom::si::length::meter>()
                } else {
                    1.0 // Dimensionless in waves
                };

                let centered_opds = opds.iter().map(|&val| (val - mean) * wvl_factor).collect();
                Some(centered_opds)
            }
            _ => None,
        }
    }
}
impl From<WaveFrontMap> for Proptype {
    fn from(value: WaveFrontMap) -> Self {
        Self::WaveFrontData(value)
    }
}
impl AnalysisGhostFocus for WaveFront {}
impl AnalysisEnergy for WaveFront {}
impl AnalysisRayTrace for WaveFront {}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::{RayTraceConfig, energy::EnergyConfig},
        core_optics::{PortType, node_attr::NodePositioning},
        distributions::position::Hexapolar,
        joule,
        light::{LightRays, LightSpectra, Rays, spectrum_helper::create_he_ne_spec},
        millimeter, nanometer,
        nodes::test_helper::helper::*,
        utils::geom_transformation::Isometry,
    };
    use approx::assert_relative_eq;
    #[test]
    fn default() {
        let node = WaveFront::default();
        assert!(node.wavefront_data.is_none());
        assert_eq!(node.name(), "wavefront monitor");
        assert_eq!(node.node_type(), "wavefront monitor");
        assert!(!node.inverted());
        assert_eq!(node.node_color(), "goldenrod1");
    }
    #[test]
    fn new() -> OpmResult<()> {
        let meter = WaveFront::new("test")?;
        assert_eq!(meter.name(), "test");
        assert!(meter.wavefront_data.is_none());
        Ok(())
    }
    #[test]
    fn ports() {
        let meter = WaveFront::default();
        assert_eq!(meter.ports().names(&PortType::Input), vec!["input_1"]);
        assert_eq!(meter.ports().names(&PortType::Output), vec!["output_1"]);
    }
    #[test]
    fn ports_inverted() -> OpmResult<()> {
        let mut meter = WaveFront::default();
        meter.set_inverted(true)?;
        assert_eq!(meter.ports().names(&PortType::Input), vec!["output_1"]);
        assert_eq!(meter.ports().names(&PortType::Output), vec!["input_1"]);
        Ok(())
    }
    #[test]
    fn inverted() -> OpmResult<()> {
        test_inverted::<WaveFront>()
    }
    #[test]
    fn analyze_empty() -> OpmResult<()> {
        test_analyze_empty::<WaveFront>()
    }
    #[test]
    fn analyze_wrong() -> OpmResult<()> {
        let mut node = WaveFront::default();
        let mut input = LightSpectra::default();
        let input_light = create_he_ne_spec(1.0)?;
        input.insert("output_1".into(), input_light);
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }
    #[test]
    fn analyze_ok() -> OpmResult<()> {
        let mut node = WaveFront::default();
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut input = LightRays::default();
        let input_light = Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(1.), 1)?,
        )?;
        input.insert("input_1".into(), input_light);
        let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
        assert!(output.contains_key("output_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("output_1");
        assert!(output.is_some());
        Ok(())
    }
    #[test]
    fn optic_shape_absent_in_file() -> OpmResult<()> {
        test_optic_shape_absent_in_file::<WaveFront>()
    }
    #[test]
    fn records_inside_and_passes_all() -> OpmResult<()> {
        test_detector_records_inside_and_passes_all::<WaveFront>(|monitor, expected, is_ghost| {
            if !is_ghost {
                let map = monitor
                    .recorded_wavefront_data()
                    .and_then(|data| data.wavefront_error_maps.first())
                    .expect("wavefront recorded map");
                assert_recorded_heights(map.y(), expected);
            }
        })
    }
    #[test]
    fn analyze_inverse() -> OpmResult<()> {
        let mut node = WaveFront::default();
        node.set_inverted(true)?;
        let mut input = LightSpectra::default();
        let input_light = create_he_ne_spec(1.0)?;
        input.insert("output_1".into(), input_light.clone());
        let output_map = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert_eq!(output_map.len(), 1);
        let result_light = output_map.get("input_1");
        assert_eq!(result_light, Some(&input_light));
        Ok(())
    }
    #[test]
    fn report() -> OpmResult<()> {
        let mut wf = WaveFront::default();
        assert!(matches!(
            wf.node_report("", AnalyzerKind::Energy)?,
            NodeReportResult::Incompatible(_)
        ));
        wf.record_rays(&Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(1.), 1)?,
        )?);
        let NodeReportResult::Report(node_report) = wf.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("Wrong report variant");
        };
        assert_eq!(node_report.node_type(), "wavefront monitor");
        assert_eq!(node_report.name(), "wavefront monitor");
        let props = node_report.properties();
        assert!(props.contains("Wavefront Map at 1053.000 nm"));
        assert!(props.contains("Wavefront RMS"));
        assert!(props.contains("Wavefront PtV"));
        assert!(props.contains("Estimated Strehl Ratio"));
        let Ok(Proptype::F64(strehl)) = props.get("Estimated Strehl Ratio") else {
            panic!("Expected F64 property for Estimated Strehl Ratio");
        };
        assert_relative_eq!(*strehl, 1.0, epsilon = 1e-12);
        assert!(node_report.notes().is_empty());
        let nr_of_props = props.iter().count();
        assert_eq!(nr_of_props, 4);

        Ok(())
    }
    #[test]
    fn report_low_strehl_emits_warning() -> OpmResult<()> {
        use crate::light::Ray;

        let mut wf = WaveFront::default();
        let mut rays = Rays::default();
        // Two rays with 0.5 lambda OPD difference -> RMS = 0.25 lambda -> Strehl ≈ 0.085 < 0.6
        let r1 = Ray::new_collimated(millimeter!(0.0, 0.0, 0.0), nanometer!(1000.0), joule!(1.0))?;
        let mut r2 =
            Ray::new_collimated(millimeter!(1.0, 0.0, 0.0), nanometer!(1000.0), joule!(1.0))?;
        r2.propagate(nanometer!(500.0))?;
        rays.add_ray(r1);
        rays.add_ray(r2);
        wf.record_rays(&rays);

        let NodeReportResult::Report(node_report) = wf.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("Wrong report variant");
        };
        let Ok(Proptype::F64(strehl)) = node_report.properties().get("Estimated Strehl Ratio")
        else {
            panic!("Expected F64 property for Estimated Strehl Ratio");
        };
        assert!(*strehl < STREHL_VALIDITY_THRESHOLD);
        assert_eq!(node_report.notes().len(), 1);
        assert_eq!(node_report.notes()[0].level, ReportLevel::Warning);
        assert_eq!(node_report.notes()[0].message, LOW_STREHL_WARNING);

        Ok(())
    }
    #[test]
    fn report_with_zernike() -> OpmResult<()> {
        let mut wf = WaveFront::default();
        wf.node_attr
            .set_property("decompose zernike", true.into())?;
        wf.node_attr.set_property("zernike max order", 2.into())?; // Order 2: 6 modes (j=1..6)

        // Generate hexapolar rays with 2 rings (enough points for 6 modes)
        wf.record_rays(&Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(2.0), 2)?,
        )?);

        let NodeReportResult::Report(node_report) = wf.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("Wrong report variant");
        };

        let props = node_report.properties();
        assert!(props.contains("Wavefront Map at 1053.000 nm"));
        assert!(props.contains("Wavefront RMS"));
        assert!(props.contains("Wavefront PtV"));
        assert!(props.contains("Estimated Strehl Ratio"));
        assert!(props.contains("Zernike Decomposition at 1053.000 nm"));
        assert_eq!(props.nr_of_props(), 5);
        Ok(())
    }

    #[test]
    fn test_read_observable_vector() -> OpmResult<()> {
        let mut node = WaveFront::default();
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut input = LightRays::default();
        let input_light = Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(1.0), 2)?,
        )?;
        input.insert("input_1".into(), input_light);
        let _ = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;

        let rms = node.read_observable("wavefront rms").unwrap();
        let vec_data = node.read_observable_vector("wavefront rms").unwrap();
        assert_eq!(vec_data.len(), 19); // Hexapolar with 2 rings = 1 + 6 + 12 = 19 rays
        let n = vec_data.len() as f64;
        let sum_sq: f64 = vec_data.iter().map(|&r| r * r).sum();
        let rms_from_vec = (sum_sq / n).sqrt();
        assert_relative_eq!(rms, rms_from_vec, epsilon = 1e-12);
        Ok(())
    }

    #[test]
    fn remove_tilt_applies_after_recording_and_reset_clears() -> OpmResult<()> {
        use crate::light::Ray;

        let mut wf = WaveFront::default();
        let mut rays = Rays::default();
        // Three rays forming a pure tilted wavefront (OPD linear in x)
        for (x_mm, opl_nm) in [(-1.0, 100.0), (0.0, 600.0), (1.0, 1100.0)] {
            let mut ray =
                Ray::new_collimated(millimeter!(x_mm, 0.0, 0.0), nanometer!(1000.0), joule!(1.0))?;
            ray.propagate(nanometer!(opl_nm))?;
            rays.add_ray(ray);
        }
        wf.record_rays(&rays);

        let rms_with_tilt = wf
            .read_observable("wavefront rms")
            .expect("wavefront rms must exist");
        assert!(rms_with_tilt > 0.1);

        // Enabling `remove tilt` after recording must take effect without re-recording
        wf.node_attr.set_property("remove tilt", true.into())?;
        let rms_detilted = wf
            .read_observable("wavefront rms")
            .expect("detilted wavefront rms must exist");
        assert_relative_eq!(rms_detilted, 0.0, epsilon = 1e-12);
        let strehl_detilted = wf
            .read_observable("Estimated Strehl Ratio")
            .expect("detilted estimated strehl ratio must exist");
        assert_relative_eq!(strehl_detilted, 1.0, epsilon = 1e-12);

        wf.reset_data();
        assert!(wf.recorded_wavefront_data().is_none());
        assert_eq!(wf.read_observable("wavefront rms"), None);
        assert_eq!(wf.read_observable("Estimated Strehl Ratio"), None);
        Ok(())
    }

    #[test]
    fn observable_strehl_ratio() -> OpmResult<()> {
        let wf = WaveFront::default();
        let metrics = wf.observable_metrics(AnalyzerKind::RayTrace);
        let strehl_desc = metrics
            .iter()
            .find(|m| m.name == "Estimated Strehl Ratio")
            .expect("Estimated Strehl Ratio observable must be registered");
        assert_eq!(strehl_desc.dimension, MetricDimension::Dimensionless);
        assert_eq!(strehl_desc.default_target, Some(1.0));
        assert!(wf.observable_metrics(AnalyzerKind::Energy).is_empty());

        let mut wf = wf;
        wf.record_rays(&Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(1.0), 1)?,
        )?);
        assert_relative_eq!(
            wf.read_observable("Estimated Strehl Ratio").unwrap(),
            1.0,
            epsilon = 1e-12
        );
        assert_relative_eq!(
            wf.read_observable("strehl ratio").unwrap(),
            1.0,
            epsilon = 1e-12
        );
        assert_relative_eq!(wf.read_observable("strehl").unwrap(), 1.0, epsilon = 1e-12);
        assert_eq!(wf.read_observable_vector("Estimated Strehl Ratio"), None);
        Ok(())
    }
}
