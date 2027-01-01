#![warn(missing_docs)]
//! Fluence measurement node
pub mod fluence_data;
pub mod fluence_grid;

use crate::{
    analyzers::{
        AnalyzerKind, energy::AnalysisEnergy, ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    core_optics::{
        NodeAttr, NodeAttrExt, OpticNode, OpticNodeExt, SurfacePorts,
        hit_map::{HitMap, fluence_estimator::FluenceEstimator},
        observable::{MetricDimension, ObservableDescriptor},
        optic_node::APERTURE_LIMIT_NOTE,
        optic_surface::OpticSurface,
    },
    error::OpmResult,
    geometry::{
        Geometry, SurfaceShape,
        body::{OPTIC_SHAPE, default_square_optic_shape},
    },
    joule,
    nodes::NodeRegistration,
    properties::{Properties, Proptype, validator::Validator},
    reporting::{
        node_report::{NodeReport, NodeReportResult},
        report_note::{ReportLevel, ReportNote},
    },
};
use fluence_data::FluenceData;
use log::warn;
use opm_macros_lib::OpmNode;

/// Alias for uom `RadiantExposure`, as this name is rather uncommon to use for laser scientists.
pub type Fluence = uom::si::f64::RadiantExposure;

inventory::submit! {
    NodeRegistration::new::<FluenceDetector>("fluence detector", "fluence detector")
}

/// A fluence monitor node
///
/// Calculates the spatial energy distribution (fluence) of an incoming ray bundle.
/// The algorithm used for calculating the fluence map is specified by the property `fluence estimator`.
/// By default, the Voronoi estimator is used ([`FluenceEstimator::Voronoi`]).
///
/// ## Optical Ports
///   - Inputs: `input_1`
///   - Outputs: `output_1`
///
/// ## Properties
///   - `name`
///   - `fluence estimator`
///   - `optic shape`: The window the light is recorded within (25 mm square by default).
#[derive(OpmNode, Clone, Debug)]
#[opm_node("hotpink")]
pub struct FluenceDetector {
    node_attr: NodeAttr,
    apodization_warning: bool,
}

/// The property that switches the error estimates of the report on (see the handbook, "Fluence
/// detector").
const ERROR_ESTIMATES: &str = "error estimates";

impl Default for FluenceDetector {
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("fluence detector");
        node_attr
            .create_property(
                "fluence estimator",
                "fluence estimator strategy",
                FluenceEstimator::Voronoi.into(),
            )
            .expect("Hardcoded property creation must not fail");
        node_attr
            .create_property(
                ERROR_ESTIMATES,
                "report how far the fluence may deviate from the map",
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
        let mut fld = Self {
            node_attr,
            apodization_warning: false,
        };
        fld.create_default_surface_properties()
            .expect("Hardcoded surface properties creation must not fail");
        fld.update_surfaces()
            .expect("Updating surfaces on default fluence detector must not fail");
        fld
    }
}

impl FluenceDetector {
    /// Creates a new [`FluenceDetector`].
    #[must_use]
    pub fn new(name: &str) -> Self {
        let mut fld = Self::default();
        fld.node_attr.set_name(name);
        fld
    }

    /// Calculates the current [`FluenceData`] based on the hit map of the detector surface.
    ///
    /// Evaluates the hit map recorded during ray tracing using the currently configured [`FluenceEstimator`].
    /// With the property `error estimates` switched on, a map that follows ray tubes carries the
    /// estimated deviation of the fluence from it (see [`HitMap::estimate_deviation`]).
    ///
    /// # Returns
    ///
    /// The map, or `None` if no light reached the detector.
    ///
    /// # Errors
    ///
    /// This function returns an error if the estimator cannot compute the map, e.g. a Voronoi map
    /// of rays that span no ray tubes.
    pub fn calc_fluence_data(&self) -> OpmResult<Option<FluenceData>> {
        let Some(hit_map) = self.recorded_hits() else {
            return Ok(None);
        };
        let Some(estimator) = self.estimator() else {
            return Ok(None);
        };
        let map = hit_map.calc_fluence_map((101, 101), &estimator)?;
        if self.reports_errors() && estimator.needs_ray_tubes() {
            return hit_map.estimate_deviation(map).map(Some);
        }
        Ok(Some(map))
    }
    /// Returns whether this detector reports how far the fluence may deviate from its map: its
    /// property `error estimates`.
    fn reports_errors(&self) -> bool {
        matches!(
            self.node_attr.get_property(ERROR_ESTIMATES),
            Ok(Proptype::Bool(true))
        )
    }
    /// Returns the hits this detector recorded, `None` if no light reached it.
    fn recorded_hits(&self) -> Option<&HitMap> {
        self.get_optic_surface("input_1")
            .map(OpticSurface::hit_map)
            .filter(|hit_map| !hit_map.is_empty())
    }
    /// Returns the estimator this detector computes its fluence map with, Voronoi if its property
    /// holds none, or `None` if it has no such property.
    fn estimator(&self) -> Option<FluenceEstimator> {
        match self.node_attr.get_property("fluence estimator").ok()? {
            Proptype::FluenceEstimator(est) => Some(*est),
            _ => Some(FluenceEstimator::Voronoi),
        }
    }
}

impl OpticNode for FluenceDetector {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::detector(
            SurfaceShape::Plane,
            self.cross_section()?,
        )?))
    }

    fn set_apodization_warning(&mut self, apodized: bool) {
        self.apodization_warning = apodized;
    }

    fn needs_ray_tubes(&self) -> bool {
        self.estimator()
            .is_some_and(FluenceEstimator::needs_ray_tubes)
    }

    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::SINGLE_SURFACE
    }

    fn node_report(&self, uuid: &str, analyzer: AnalyzerKind) -> OpmResult<NodeReportResult> {
        if analyzer == AnalyzerKind::Energy {
            return Ok(NodeReportResult::incompatible_warning(format!(
                "Node '{}' ({}): A fluence map can only be calculated during a ray tracing or ghostfocus analysis.",
                self.name(),
                self.node_type()
            )));
        }

        let mut props = Properties::default();

        let map = self.calc_fluence_data();
        if let Ok(Some(fluence_data)) = map {
            // Consistent canonical property names
            props.create(
                "Fluence",
                "2D spatial energy distribution",
                fluence_data.clone().into(),
            )?;
            props.create(
                "Peak Fluence",
                "Peak fluence of the distribution",
                Proptype::Fluence(fluence_data.peak()),
            )?;
            let energy = self
                .recorded_hits()
                .map_or_else(|| joule!(0.0), HitMap::energy);
            props.create(
                "Total energy",
                "Energy of the light that hit the detector",
                Proptype::Energy(energy),
            )?;
            // Explicit indication of the estimation method used
            props.create(
                "Estimator",
                "Fluence estimation algorithm used",
                (*fluence_data.estimator()).into(),
            )?;
            if self.reports_errors() {
                if let (Some(uncertainty), Some(peak_uncertainty)) = (
                    fluence_data.uncertainty_map(),
                    fluence_data.peak_uncertainty(),
                ) {
                    props.create(
                        "Peak fluence uncertainty",
                        "How far the peak of the fluence may lie above the peak of the map, estimated from the curvature of the fluence between the rays",
                        Proptype::Fluence(peak_uncertainty),
                    )?;
                    props.create(
                        "Fluence uncertainty",
                        "Estimated size of the deviation of the fluence from the map at each point, from the curvature of the fluence between the rays",
                        uncertainty.into(),
                    )?;
                }
                if let Some(drawn) = fluence_data.drawn_energy()
                    && energy.value > 0.0
                {
                    props.create(
                        "Energy deviation of the map",
                        "Share by which the energy the map holds misses the energy that hit the detector",
                        Proptype::F64((drawn / energy).value - 1.0),
                    )?;
                }
                if let Some(share) = fluence_data.edge_share() {
                    props.create(
                        "Energy in edge margins",
                        "Share of the energy at the edges of the light, placed only to within half a ray tube",
                        Proptype::F64(share),
                    )?;
                }
            }
        } else {
            let reason = match map {
                Err(error) => format!("Could not calculate the fluence map: {error}"),
                Ok(_) => "No light reached the detector, so it shows no fluence map.".into(),
            };
            warn!("Node '{}' ({}): {reason}", self.name(), self.node_type());
            props.create("Warning", "warning during analysis", reason.into())?;
        }
        let mut report = NodeReport::new(self.node_type(), self.name(), uuid, props);
        if self.apodization_warning {
            report.add_note(ReportNote::new(ReportLevel::Warning, APERTURE_LIMIT_NOTE));
        }
        Ok(NodeReportResult::Report(report))
    }

    fn observable_metrics(&self, analyzer: AnalyzerKind) -> Vec<ObservableDescriptor> {
        match analyzer {
            AnalyzerKind::RayTrace | AnalyzerKind::GhostFocus => vec![
                ObservableDescriptor::new(
                    "peak fluence",
                    "Peak fluence of the beam profile (J/m²)",
                    MetricDimension::Fluence,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "total energy",
                    "Energy of the light that hit the detector (J)",
                    MetricDimension::Energy,
                )
                .with_default_target(0.0),
            ],
            AnalyzerKind::Energy => Vec::new(),
        }
    }

    fn read_observable(&self, metric_name: &str) -> Option<f64> {
        let lower = metric_name.to_lowercase();
        match lower.as_str() {
            // SI base unit: J / m² (1 J/cm² = 10,000 J/m²)
            "peak fluence" | "peak" | "peak_fluence" => {
                Some(self.calc_fluence_data().ok().flatten()?.peak().value)
            }
            // SI base unit: Joule (J)
            "total energy" | "energy" | "total_energy" => {
                Some(self.recorded_hits()?.energy().value)
            }
            _ => None,
        }
    }
}

impl AnalysisGhostFocus for FluenceDetector {}
impl AnalysisEnergy for FluenceDetector {}
impl AnalysisRayTrace for FluenceDetector {}

#[cfg(test)]
mod tests;
