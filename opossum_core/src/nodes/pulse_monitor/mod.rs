#![warn(missing_docs)]
//! Pulse monitor: the temporal profile of the light and its mapping of time and wavelength.

pub mod pulse_data;
pub use pulse_data::{PulseData, PulseSample, TimeProfile};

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
    light::LightData,
    nodes::NodeRegistration,
    properties::{Properties, Proptype, validator::Validator},
    reporting::{
        node_report::{NodeReport, NodeReportResult},
        report_note::{ReportLevel, ReportNote},
    },
};
use opm_macros_lib::OpmNode;

/// Name of the property holding the number of time bins of the profile.
const TIME_BINS: &str = "time bins";

inventory::submit! {
    NodeRegistration::new::<PulseMonitor>("pulse monitor", "temporal profile of a pulse")
}

/// A pulse monitor
///
/// It records when the light arrives: the temporal profile of the pulse, binned by arrival time,
/// and the time and wavelength of every ray. This shows how a stretcher, a compressor or an
/// amplifier deforms a pulse. Only a ray trace carries times; an energy analysis and a ghost-focus
/// analysis pass the light on and report that the monitor has nothing to show there.
///
/// ## Optical Ports
///   - Inputs
///     - `input_1`
///   - Outputs
///     - `output_1`
///
/// ## Properties
///   - `name`
///   - `time bins`: the number of equal time bins of the profile, 50 by default
///   - `optic shape`: the window the light is recorded within, a 25 mm square by default; light
///     outside it passes unrecorded
///
/// During analysis, the output port contains a replica of the input port similar to a
/// [`Dummy`](crate::nodes::Dummy) node, so detectors can be stacked.
#[derive(OpmNode, Clone, Debug)]
#[opm_node("mediumpurple")]
pub struct PulseMonitor {
    light_data: Option<LightData>,
    node_attr: NodeAttr,
    apodization_warning: bool,
}

impl Default for PulseMonitor {
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("pulse monitor");
        node_attr
            .create_property_with_validator(
                TIME_BINS,
                "number of time bins of the temporal profile",
                Validator::NumericIsPositive,
                50_i32.into(),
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
        let mut monitor = Self {
            light_data: None,
            node_attr,
            apodization_warning: false,
        };
        monitor
            .create_default_surface_properties()
            .expect("Hardcoded property creation must not fail");
        monitor
            .update_surfaces()
            .expect("Updating surfaces on a default pulse monitor must not fail");
        monitor
    }
}

impl PulseMonitor {
    /// Creates a new [`PulseMonitor`] with the given name.
    ///
    /// # Errors
    ///
    /// This function returns an error if its surfaces cannot be updated.
    pub fn new(name: &str) -> OpmResult<Self> {
        let mut monitor = Self::default();
        monitor.node_attr.set_name(name);
        monitor.update_surfaces()?;
        Ok(monitor)
    }
    /// Returns the number of time bins of the temporal profile.
    ///
    /// # Errors
    ///
    /// This function returns an error if the property is missing or not a positive integer.
    pub fn time_bins(&self) -> OpmResult<usize> {
        if let Proptype::I32(bins) = self.node_attr.get_property(TIME_BINS)? {
            usize::try_from(*bins)
                .ok()
                .filter(|bins| *bins > 0)
                .ok_or_else(|| OpossumError::Properties("time bins must be positive".into()))
        } else {
            Err(OpossumError::Properties(
                "time bins must be an integer".into(),
            ))
        }
    }
    /// Sets the number of time bins of the temporal profile.
    ///
    /// # Errors
    ///
    /// This function returns an error, and keeps the old value, if `bins` is zero or does not fit
    /// the property.
    pub fn set_time_bins(&mut self, bins: usize) -> OpmResult<()> {
        let bins = i32::try_from(bins)
            .map_err(|_| OpossumError::Properties("too many time bins".into()))?;
        self.node_attr.set_property(TIME_BINS, bins.into())
    }
    /// Returns the pulse recorded in a ray trace.
    ///
    /// Returns `None` if no ray-trace light has been recorded.
    #[must_use]
    pub fn pulse(&self) -> Option<PulseData> {
        if let Some(LightData::Geometric(rays)) = &self.light_data {
            Some(PulseData::from(rays))
        } else {
            None
        }
    }
}

impl OpticNode for PulseMonitor {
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

    fn set_light_data(&mut self, ld: Option<LightData>) {
        self.light_data = ld;
    }

    fn node_report(&self, uuid: &str, analyzer: AnalyzerKind) -> OpmResult<NodeReportResult> {
        if analyzer != AnalyzerKind::RayTrace {
            return Ok(NodeReportResult::incompatible_warning(format!(
                "Node '{}' ({}): A pulse can only be displayed for a ray tracing analysis.",
                self.name(),
                self.node_type()
            )));
        }
        let mut props = Properties::default();
        if let Some(pulse) = self.pulse() {
            if let Some(profile) = pulse.time_profile(self.time_bins()?) {
                if let Some(fwhm) = profile.fwhm() {
                    props.create("fwhm duration", "FWHM of the temporal profile", fwhm.into())?;
                }
                props.create("Time profile", "energy over arrival time", profile.into())?;
            }
            if let Some(centroid) = pulse.centroid() {
                props.create(
                    "time centroid",
                    "energy-weighted mean arrival time",
                    centroid.into(),
                )?;
            }
            if let Some(rms) = pulse.rms_duration() {
                props.create(
                    "rms duration",
                    "energy-weighted rms spread of the arrival times",
                    rms.into(),
                )?;
            }
            props.create(
                "total energy",
                "energy of the recorded rays",
                pulse.total_energy().into(),
            )?;
            props.create(
                "Pulse samples",
                "arrival time over wavelength of every ray",
                pulse.into(),
            )?;
        }
        let mut report = NodeReport::new(self.node_type(), self.name(), uuid, props);
        if self.apodization_warning {
            report.add_note(ReportNote::new(ReportLevel::Warning, APERTURE_LIMIT_NOTE));
        }
        Ok(NodeReportResult::Report(report))
    }

    fn observable_metrics(&self, analyzer: AnalyzerKind) -> Vec<ObservableDescriptor> {
        match analyzer {
            AnalyzerKind::RayTrace => vec![
                ObservableDescriptor::new(
                    "time centroid",
                    "Energy-weighted mean arrival time",
                    MetricDimension::Time,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "rms duration",
                    "RMS pulse duration",
                    MetricDimension::Time,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "fwhm duration",
                    "FWHM pulse duration",
                    MetricDimension::Time,
                )
                .with_default_target(0.0),
                ObservableDescriptor::new(
                    "total energy",
                    "Energy of the recorded rays",
                    MetricDimension::Energy,
                )
                .with_default_target(0.0),
            ],
            AnalyzerKind::Energy | AnalyzerKind::GhostFocus => Vec::new(),
        }
    }

    fn read_observable(&self, metric_name: &str) -> Option<f64> {
        let pulse = self.pulse()?;
        match metric_name {
            "time centroid" => pulse.centroid().map(|t| t.value),
            "rms duration" => pulse.rms_duration().map(|t| t.value),
            "fwhm duration" => pulse
                .time_profile(self.time_bins().ok()?)?
                .fwhm()
                .map(|t| t.value),
            "total energy" => Some(pulse.total_energy().value),
            _ => None,
        }
    }
}

impl AnalysisEnergy for PulseMonitor {}
impl AnalysisGhostFocus for PulseMonitor {}
impl AnalysisRayTrace for PulseMonitor {}

#[cfg(test)]
mod pulse_monitor_tests;
