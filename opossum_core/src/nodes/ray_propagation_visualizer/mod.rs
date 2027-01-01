//! Ray propagation monitor node.
#![warn(missing_docs)]

pub mod history;
#[cfg(test)]
mod tests;

pub use history::{RayPositionHistories, RayPositionHistorySpectrum};

use nalgebra::Vector3;
use opm_macros_lib::OpmNode;
use serde::{Deserialize, Serialize};

use crate::{
    analyzers::{
        AnalyzerKind, energy::AnalysisEnergy, ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    core_optics::{
        NodeAttr, NodeAttrExt, OpticNode, OpticNodeExt, SurfacePorts,
        optic_node::APERTURE_LIMIT_NOTE,
    },
    error::OpmResult,
    geometry::Geometry,
    light::Rays,
    nodes::NodeRegistration,
    properties::{Properties, Proptype, validator::Validator},
    reporting::{
        node_report::{NodeReport, NodeReportResult},
        report_note::{ReportLevel, ReportNote},
    },
};

inventory::submit! {
    NodeRegistration::new::<RayPropagationVisualizer>("ray propagation", "ray propagation plotter")
}

/// A ray-propagation monitor.
///
/// It generates a plot that visualizes the ray path during propagation through the scenery.
///
/// ## Optical Ports
///   - Inputs: `input_1`
///   - Outputs: `output_1`
///
/// ## Properties
///   - `view direction`: Normal vector defining the projection plane (default: x-axis -> y-z plane).
///   - `ray transparency`: Alpha value in [0.0, 1.0] for ray rendering.
#[derive(OpmNode, Serialize, Deserialize, Clone, Debug)]
#[opm_node("darkgreen")]
pub struct RayPropagationVisualizer {
    #[serde(skip)]
    ray_position_histories: Option<RayPositionHistories>,
    node_attr: NodeAttr,
    apodization_warning: bool,
}

impl Default for RayPropagationVisualizer {
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("ray propagation");
        node_attr
            .create_property(
                "view direction",
                "plane to project the ray positions onto, defined by the normal vector. default: y-z plane",
                Vector3::x().into(),
            )
            .unwrap();

        node_attr
            .create_property_with_validator(
                "ray transparency",
                "transparency (alpha) value of the ray colors to be plotted",
                Validator::NumericInRange { min: 0., max: 1. },
                0.4.into(),
            )
            .unwrap();

        let mut rpv = Self {
            ray_position_histories: None,
            node_attr,
            apodization_warning: false,
        };
        rpv.create_default_surface_properties().unwrap();
        rpv.update_surfaces().unwrap();
        rpv
    }
}

impl RayPropagationVisualizer {
    /// Creates a new [`RayPropagationVisualizer`].
    ///
    /// # Arguments
    /// * `name` - Name of the node.
    /// * `view_normal_vector` - Optional normal vector of the projection plane.
    ///
    /// # Errors
    /// Returns an error if the `view direction` property cannot be set.
    pub fn new(name: &str, view_normal_vector: Option<Vector3<f64>>) -> OpmResult<Self> {
        let mut rpv = Self::default();
        rpv.node_attr.set_name(name);
        if let Some(view_vec) = view_normal_vector {
            rpv.node_attr
                .set_property("view direction", view_vec.into())?;
        } else {
            rpv.node_attr
                .set_property("view direction", Vector3::x().into())?;
        }
        Ok(rpv)
    }

    /// Returns the recorded [`RayPositionHistories`], if any.
    #[must_use]
    pub const fn recorded_histories(&self) -> Option<&RayPositionHistories> {
        self.ray_position_histories.as_ref()
    }
}

impl OpticNode for RayPropagationVisualizer {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::plane(None)))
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
                "Node '{}' ({}): A propagation plot can only be calculated during a ray tracing or ghostfocus analysis.",
                self.name(),
                self.node_type()
            )));
        }

        let mut props = Properties::default();
        let mut report =
            NodeReport::new(self.node_type(), self.name(), uuid, Properties::default());

        if let Some(mut ray_position_histories) = self.ray_position_histories.clone() {
            // Use the exact property key "view direction" (with space) matching Default::default()
            if let Ok(Proptype::Vec3(view_vec)) = self.properties().get("view direction") {
                ray_position_histories.plot_view_direction = Some(*view_vec);
            }
            if let Ok(Proptype::F64(transparency)) = self.properties().get("ray transparency") {
                ray_position_histories.ray_transparency = *transparency;
            }
            props.create(
                "Ray plot",
                "Ray plot",
                Proptype::RayPositionHistory(ray_position_histories),
            )?;

            report = NodeReport::new(self.node_type(), self.name(), uuid, props);

            if self.apodization_warning {
                report.add_note(ReportNote::new(ReportLevel::Warning, APERTURE_LIMIT_NOTE));
            }
        }

        Ok(NodeReportResult::Report(report))
    }

    fn record_rays(&mut self, rays: &Rays) {
        self.ray_position_histories = rays.get_rays_position_history(true).ok();
    }

    fn clear_recorded_data(&mut self) {
        self.ray_position_histories = None;
    }
}

impl AnalysisGhostFocus for RayPropagationVisualizer {}
impl AnalysisEnergy for RayPropagationVisualizer {}
impl AnalysisRayTrace for RayPropagationVisualizer {}
