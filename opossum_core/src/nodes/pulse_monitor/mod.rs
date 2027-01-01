#![warn(missing_docs)]
//! Pulse monitor: the temporal profile of the light and its mapping of time and wavelength.

mod beamlet;
mod chirp_z;
mod coherent_field;
mod footprint;
pub mod pulse_data;
mod ray_tubes;
pub mod time_profile;
pub use pulse_data::{PulseData, PulseSample};
pub use time_profile::{ProfileDisplay, ProfileMethod, ProfileResult, TimeProfile};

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
use num_traits::Zero;
use opm_macros_lib::OpmNode;
use uom::si::f64::{Energy, Time};

/// Name of the property holding how the temporal profile is built.
const PROFILE_METHOD: &str = "profile method";
/// Name of the property holding how the temporal profile is shown.
const PROFILE_DISPLAY: &str = "profile display";

inventory::submit! {
    NodeRegistration::new::<PulseMonitor>("pulse monitor", "temporal profile of a pulse")
}

/// A pulse monitor
///
/// It records when the light arrives: the temporal profile of the pulse, its power over time
/// rebuilt with or without the phase of the light (see [`ProfileMethod`]), and the time and
/// wavelength of every ray. This shows how a stretcher, a compressor or an amplifier deforms a
/// pulse. Only a ray trace carries times; an energy analysis and a ghost-focus analysis pass the
/// light on and report that the monitor has nothing to show there.
///
/// ## Optical Ports
///   - Inputs
///     - `input_1`
///   - Outputs
///     - `output_1`
///
/// ## Properties
///   - `name`
///   - `profile method`: how the temporal profile is built, from the coherent field by default
///     (see [`ProfileMethod`])
///   - `profile display`: how the profile is shown and its FWHM measured, the middles of its steps
///     joined by default (see [`ProfileDisplay`])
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
            .create_property(
                PROFILE_METHOD,
                "how the temporal profile is built from the rays",
                ProfileMethod::default().into(),
            )
            .expect("Hardcoded property creation must not fail");
        node_attr
            .create_property(
                PROFILE_DISPLAY,
                "how the temporal profile is shown and its width measured",
                ProfileDisplay::default().into(),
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
    /// Returns how the temporal profile is shown and its width measured.
    ///
    /// # Errors
    ///
    /// This function returns an error if the property is missing or of another type.
    pub fn profile_display(&self) -> OpmResult<ProfileDisplay> {
        if let Proptype::ProfileDisplay(display) = self.node_attr.get_property(PROFILE_DISPLAY)? {
            Ok(*display)
        } else {
            Err(OpossumError::Properties(
                "profile display has the wrong type".into(),
            ))
        }
    }
    /// Sets how the temporal profile is shown and its width measured.
    ///
    /// # Errors
    ///
    /// This function returns an error if the property cannot be set.
    pub fn set_profile_display(&mut self, display: ProfileDisplay) -> OpmResult<()> {
        self.node_attr.set_property(PROFILE_DISPLAY, display.into())
    }
    /// Returns how the temporal profile is built from the rays.
    ///
    /// # Errors
    ///
    /// This function returns an error if the property is missing or of another type.
    pub fn profile_method(&self) -> OpmResult<ProfileMethod> {
        if let Proptype::ProfileMethod(method) = self.node_attr.get_property(PROFILE_METHOD)? {
            Ok(*method)
        } else {
            Err(OpossumError::Properties(
                "profile method has the wrong type".into(),
            ))
        }
    }
    /// Sets how the temporal profile is built from the rays.
    ///
    /// # Errors
    ///
    /// This function returns an error if the property cannot be set.
    pub fn set_profile_method(&mut self, method: ProfileMethod) -> OpmResult<()> {
        self.node_attr.set_property(PROFILE_METHOD, method.into())
    }
    /// Returns the temporal profile of the pulse recorded in a ray trace, built by the method of
    /// this monitor, with notes on it (see [`ProfileMethod`]), and shown as its
    /// [`ProfileDisplay`] says.
    ///
    /// # Returns
    ///
    /// `None` if no ray-trace light has been recorded.
    ///
    /// # Errors
    ///
    /// This function returns an error if the method or the display cannot be read.
    pub fn time_profile(&self) -> OpmResult<Option<ProfileResult>> {
        let Some(LightData::Geometric(rays)) = &self.light_data else {
            return Ok(None);
        };
        let mut result = self.profile_method()?.profile(rays);
        if let Some(profile) = &mut result.profile {
            profile.display = self.profile_display()?;
            if let Some(first_arrival) = PulseData::from(rays).first_arrival() {
                profile.first_arrival = first_arrival;
            }
        }
        Ok(Some(result))
    }
    /// Returns the energy of the light recorded in a ray trace, as the method of this monitor adds it
    /// up: that of all rays, with their interference for [`ProfileMethod::Coherent`].
    ///
    /// It comes from the rays, so it is also known where the profile is not, or only in part.
    ///
    /// # Returns
    ///
    /// `None` if no ray-trace light has been recorded.
    ///
    /// # Errors
    ///
    /// This function returns an error if the method cannot be read.
    pub fn total_energy(&self) -> OpmResult<Option<Energy>> {
        let Some(LightData::Geometric(rays)) = &self.light_data else {
            return Ok(None);
        };
        let interference = self.profile_method()?.interference(rays);
        Ok(Some(rays.total_energy() + interference))
    }
    /// Returns the mean arrival time of the light recorded in a ray trace, as the method of this
    /// monitor adds it up: that of the rays, weighted by their energy, for
    /// [`ProfileMethod::Incoherent`], and the centroid of the profile for
    /// [`ProfileMethod::Coherent`]. Without a coherent profile the rays still tell it, as long as
    /// they do not interfere.
    ///
    /// # Arguments
    ///
    /// * `profile` - the profile of this monitor (see [`time_profile`](Self::time_profile)).
    ///
    /// # Returns
    ///
    /// `None` if it is not known or no light arrives.
    ///
    /// # Errors
    ///
    /// This function returns an error if the method cannot be read.
    fn time_centroid(&self, profile: Option<&TimeProfile>) -> OpmResult<Option<Time>> {
        let Some(LightData::Geometric(rays)) = &self.light_data else {
            return Ok(None);
        };
        let method = self.profile_method()?;
        Ok(match (method, profile) {
            (ProfileMethod::Coherent, Some(profile)) => profile.centroid(),
            _ if method.interference(rays).is_zero() => PulseData::from(rays).centroid(),
            _ => None,
        })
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

    /// Only a ray trace carries the arrival times of the light.
    fn shows_pulse_profile(&self, analysis: AnalyzerKind) -> bool {
        analysis == AnalyzerKind::RayTrace
    }

    fn node_report(&self, uuid: &str, analyzer: AnalyzerKind) -> OpmResult<NodeReportResult> {
        if !self.shows_pulse_profile(analyzer) {
            return Ok(NodeReportResult::incompatible_warning(format!(
                "Node '{}' ({}): A pulse can only be displayed for a ray tracing analysis.",
                self.name(),
                self.node_type()
            )));
        }
        let mut props = Properties::default();
        let mut notes = Vec::new();
        if let Some(result) = self.time_profile()? {
            props.create(
                PROFILE_METHOD,
                "how the temporal profile is built from the rays",
                self.profile_method()?.into(),
            )?;
            if let Some(centroid) = self.time_centroid(result.profile.as_ref())? {
                props.create(
                    "time centroid",
                    "energy-weighted mean arrival time",
                    centroid.into(),
                )?;
            }
            if let Some(profile) = result.profile {
                if let Some(fwhm) = profile.fwhm() {
                    props.create("fwhm duration", "FWHM of the temporal profile", fwhm.into())?;
                }
                if let Some(rms) = profile.rms_duration() {
                    props.create(
                        "rms duration",
                        "RMS duration of the temporal profile",
                        rms.into(),
                    )?;
                }
                props.create("Time profile", "power over arrival time", profile.into())?;
            }
            notes.extend(result.notes);
        }
        if let Some(energy) = self.total_energy()? {
            props.create(
                "total energy",
                "energy of the recorded light, with its interference for the method 'Coherent'",
                energy.into(),
            )?;
        }
        if let Some(pulse) = self.pulse() {
            props.create(
                "Pulse samples",
                "arrival time over wavelength of every ray, before any interference",
                pulse.into(),
            )?;
        }
        let mut report = NodeReport::new(self.node_type(), self.name(), uuid, props);
        for note in notes {
            report.add_note(ReportNote::new(ReportLevel::Warning, &note));
        }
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
                    "Energy of the recorded light, as the profile method adds it up",
                    MetricDimension::Energy,
                )
                .with_default_target(0.0),
            ],
            AnalyzerKind::Energy | AnalyzerKind::GhostFocus => Vec::new(),
        }
    }

    fn read_observable(&self, metric_name: &str) -> Option<f64> {
        let profile = || self.time_profile().ok()??.profile;
        match metric_name {
            "time centroid" => {
                let centroid = self.time_centroid(profile().as_ref()).ok()?;
                centroid.map(|t| t.value)
            }
            "rms duration" => profile()?.rms_duration().map(|t| t.value),
            "fwhm duration" => profile()?.fwhm().map(|t| t.value),
            "total energy" => self.total_energy().ok()?.map(|e| e.value),
            _ => None,
        }
    }
}

impl AnalysisEnergy for PulseMonitor {}
impl AnalysisGhostFocus for PulseMonitor {}
impl AnalysisRayTrace for PulseMonitor {}

#[cfg(test)]
mod beamlet_tests;
#[cfg(test)]
mod coherent_field_tests;
#[cfg(test)]
mod pulse_monitor_tests;
#[cfg(test)]
mod ray_tubes_tests;
#[cfg(test)]
mod test_helper;
