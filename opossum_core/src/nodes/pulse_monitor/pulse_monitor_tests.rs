use super::*;
use crate::{
    analyzers::{
        AnalyzerType, RayTraceConfig,
        energy::{AnalysisEnergy, EnergyConfig},
    },
    apertures::{OpticShape, RectangleShape},
    core_optics::{PortType, node_attr::HasNodeAttr},
    degree,
    distributions::{
        energy::UniformDist,
        position::Hexapolar,
        spectral::{
            Gaussian, NarrowbandPulse, SpectralDistribution, SpectralPhase, central_wavelength,
            temporal_envelope::{TempGaussian, TemporalEnvelope},
        },
    },
    joule,
    light::{
        LightResult, Rays, lightdata::ray_data_source::RayDataSource,
        spectrum_helper::create_he_ne_spec,
    },
    meter, millimeter, nanometer,
    nodes::{NodeGroup, ReflectiveGrating, SourcePort, test_helper::helper::*},
    num_per_mm,
    opm_document::OpmDocument,
    utils::physical_constants::speed_of_light_in_vacuum,
};
use approx::assert_relative_eq;
use nalgebra::{Matrix3, Vector3};
use num_traits::Zero;
use std::f64::consts::PI;
use uom::si::{
    f64::{Length, Time},
    time::{picosecond, second},
};

#[test]
fn default() {
    let node = PulseMonitor::default();
    assert!(node.light_data.is_none());
    assert_eq!(node.name(), "pulse monitor");
    assert_eq!(node.node_type(), "pulse monitor");
    assert_eq!(node.profile_display().unwrap(), ProfileDisplay::Midpoints);
    assert!(!node.inverted());
}
/// The display set on the monitor is the one read back.
#[test]
fn set_profile_display() -> OpmResult<()> {
    let mut node = PulseMonitor::default();
    node.set_profile_display(ProfileDisplay::Steps)?;
    assert_eq!(node.profile_display()?, ProfileDisplay::Steps);
    Ok(())
}
#[test]
fn new() -> OpmResult<()> {
    let node = PulseMonitor::new("test")?;
    assert_eq!(node.name(), "test");
    Ok(())
}
#[test]
fn ports() {
    let node = PulseMonitor::default();
    assert_eq!(node.ports().names(&PortType::Input), vec!["input_1"]);
    assert_eq!(node.ports().names(&PortType::Output), vec!["output_1"]);
}
#[test]
fn inverted() -> OpmResult<()> {
    test_inverted::<PulseMonitor>()
}
#[test]
fn analyze_empty() -> OpmResult<()> {
    test_analyze_empty::<PulseMonitor>()
}
#[test]
fn optic_shape_absent_in_file() -> OpmResult<()> {
    test_optic_shape_absent_in_file::<PulseMonitor>()
}
#[test]
fn records_inside_and_passes_all() -> OpmResult<()> {
    test_detector_records_inside_and_passes_all::<PulseMonitor>(|monitor| {
        monitor.light_data.as_ref()
    })
}
/// An energy analysis passes the light on unchanged; its report only says that there is nothing
/// to show.
#[test]
fn energy_analysis_passes_the_light_and_reports_incompatible() -> OpmResult<()> {
    let mut node = PulseMonitor::default();
    let light = LightData::Energy(create_he_ne_spec(1.0)?);
    let mut input = LightResult::default();
    input.insert("input_1".into(), light.clone());
    let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
    assert_eq!(output.get("output_1"), Some(&light));
    for analyzer in [AnalyzerKind::Energy, AnalyzerKind::GhostFocus] {
        let report = node.node_report("", analyzer)?;
        assert!(matches!(report, NodeReportResult::Incompatible(_)));
        assert!(node.observable_metrics(analyzer).is_empty());
    }
    assert!(node.pulse().is_none());
    Ok(())
}
/// Nine rays of 1 J, neighboring samples of one beamlet, at 0, 4, 6, 6.5, 7, 7.5, 8, 10 and
/// 14 ps: dense in the middle, sparse outside. The report and the observables carry the values of
/// this hand calculation.
///
/// - Centroid: the mean time, 63/9 = 7 ps. RMS duration: √(118.5/9) ps from the deviations
///   ±7, ±3, ±1, ±0.5 and 0 ps.
/// - Each tube carries 1 J, each end half 0.5 J over half a tube, so the profile spans −2 to
///   16 ps: 2 J/ps from 6 to 8 ps, 0.5 J/ps from 4 to 6 and from 8 to 10 ps, and 0.25 J/ps
///   outside.
/// - Half maximum 1 J/ps. As steps the power jumps across it at 6 and at 8 ps: 2 ps.
/// - As midpoints, the default, the steps [4, 6] and [6, 6.5] ps give the points (5 ps, 0.5) and
///   (6.25 ps, 2), which cross 1 J/ps at 5 + 1.25/3 ps; [7.5, 8] and [8, 10] ps give (7.75 ps, 2)
///   and (9 ps, 0.5), which cross at 7.75 + 2.5/3 ps. The FWHM is 2.25 + 1.25/3 = 19/6 ps.
#[test]
fn report_and_observables_of_a_ray_trace() -> OpmResult<()> {
    let mut node = PulseMonitor::default();
    let NodeReportResult::Report(empty) = node.node_report("", AnalyzerKind::RayTrace)? else {
        panic!("a ray trace gives a report");
    };
    assert_eq!(empty.properties().iter().count(), 0);

    let mut rays = Rays::default();
    let times = [0.0, 4.0, 6.0, 6.5, 7.0, 7.5, 8.0, 10.0, 14.0];
    for (sample, ps) in times.into_iter().enumerate() {
        let mut ray = crate::light::Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
        let tag = crate::light::SourceSample::new(uuid::Uuid::nil(), 0, sample)?;
        ray.set_start(Time::new::<picosecond>(ps), Length::zero(), tag);
        rays.add_ray(ray);
    }
    node.set_light_data(Some(LightData::Geometric(rays)));
    let NodeReportResult::Report(report) = node.node_report("", AnalyzerKind::RayTrace)? else {
        panic!("a ray trace gives a report");
    };
    let props = report.properties();
    for name in [
        "Time profile",
        "Pulse samples",
        "time centroid",
        "rms duration",
        "fwhm duration",
        "total energy",
    ] {
        assert!(props.contains(name), "missing {name}");
    }
    let names: Vec<String> = node
        .observable_metrics(AnalyzerKind::RayTrace)
        .into_iter()
        .map(|o| o.name)
        .collect();
    assert_eq!(
        names,
        [
            "time centroid",
            "rms duration",
            "fwhm duration",
            "total energy"
        ]
    );
    let ps = |name: &str| node.read_observable(name).unwrap() / 1e-12;
    assert_relative_eq!(ps("time centroid"), 7.0, max_relative = 1e-12);
    assert_relative_eq!(
        ps("rms duration"),
        (118.5_f64 / 9.0).sqrt(),
        max_relative = 1e-12
    );
    assert_relative_eq!(ps("fwhm duration"), 19.0 / 6.0, max_relative = 1e-9);
    assert_relative_eq!(node.read_observable("total energy").unwrap(), 9.0);
    assert!(node.read_observable("unknown").is_none());
    node.set_profile_display(ProfileDisplay::Steps)?;
    assert_relative_eq!(
        node.read_observable("fwhm duration").unwrap() / 1e-12,
        2.0,
        max_relative = 1e-9
    );
    Ok(())
}

/// A ray trace of `rays` from a source port through `between` (if any) to a pulse monitor
/// `distance` behind it. Returns the pulse the monitor records.
fn pulse_at_monitor(
    rays: Rays,
    between: Option<NodeGroup>,
    distance: Length,
) -> OpmResult<PulseData> {
    let mut scenery = NodeGroup::default();
    let source =
        scenery.add_node(SourcePort::default().with_alignment_wavelength(nanometer!(1054.0))?)?;
    let mut monitor = PulseMonitor::default();
    monitor.set_optic_shape(OpticShape::Open)?;
    let monitor = scenery.add_node(monitor)?;
    if let Some(group) = between {
        let group = scenery.add_node(group)?;
        scenery.connect_nodes(source, "output_1", group, "input_1", millimeter!(400.0))?;
        scenery.connect_nodes(group, "output_1", monitor, "input_1", distance)?;
    } else {
        scenery.connect_nodes(source, "output_1", monitor, "input_1", distance)?;
    }
    let mut config = RayTraceConfig::default();
    config.map_source(source, RayDataSource::Raw(rays).into());
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(config));
    let reports = document.analyze()?;
    let report = reports
        .iter()
        .flat_map(|report| report.node_reports())
        .find(|node_report| node_report.uuid() == monitor.simple().to_string())
        .ok_or_else(|| OpossumError::Other("the monitor gave no report".into()))?;
    match report.properties().get("Pulse samples")? {
        Proptype::PulseData(pulse) => Ok(pulse.clone()),
        _ => Err(OpossumError::Other("no pulse samples".into())),
    }
}
fn seven_positions() -> OpmResult<Hexapolar> {
    Hexapolar::new(millimeter!(1.0), 1)
}

/// A narrowband Gaussian pulse of 100 ps FWHM through 1 m of vacuum arrives 1 m / c later,
/// with its duration and its energy unchanged.
#[test]
fn a_narrowband_pulse_through_vacuum_is_only_delayed() -> OpmResult<()> {
    let envelope = TempGaussian::new(Time::new::<picosecond>(100.0), 1.0, 21)?;
    let spectrum = NarrowbandPulse::new(nanometer!(1054.0), TemporalEnvelope::from(envelope))?;
    let rays = Rays::new_collimated_with_spectrum(
        &spectrum,
        &SpectralPhase::default(),
        &UniformDist::new(joule!(1.0))?,
        &seven_positions()?,
    )?;
    let start = PulseData::from(&rays);
    let arrived = pulse_at_monitor(rays, None, millimeter!(1000.0))?;
    let delay = (meter!(1.0) / speed_of_light_in_vacuum()).value;
    assert_relative_eq!(
        arrived.centroid().unwrap().value,
        start.centroid().unwrap().value + delay,
        epsilon = 0.0,
        max_relative = 1e-12
    );
    assert_relative_eq!(
        arrived.rms_duration().unwrap().value,
        start.rms_duration().unwrap().value,
        epsilon = 0.0,
        max_relative = 1e-9
    );
    assert_relative_eq!(
        arrived.total_energy().value,
        start.total_energy().value,
        max_relative = 1e-12
    );
    Ok(())
}

/// A Gaussian spectrum with a GDD of 1 ps² keeps its mapping of time and wavelength through
/// vacuum: every ray is delayed by the same 1 m / c.
#[test]
fn a_chirped_pulse_through_vacuum_keeps_its_time_wavelength_mapping() -> OpmResult<()> {
    let spectrum = Gaussian::new(
        (nanometer!(1040.0), nanometer!(1068.0)),
        15,
        nanometer!(1054.0),
        nanometer!(8.0),
        1.0,
    )?;
    let ps = Time::new::<picosecond>(1.0);
    let rays = Rays::new_collimated_with_spectrum(
        &spectrum,
        &SpectralPhase::new(ps * ps, ps * ps * ps * 0.0)?,
        &UniformDist::new(joule!(1.0))?,
        &seven_positions()?,
    )?;
    let start = PulseData::from(&rays);
    let arrived = pulse_at_monitor(rays, None, millimeter!(1000.0))?;
    let delay = (meter!(1.0) / speed_of_light_in_vacuum()).value;
    assert_eq!(arrived.samples.len(), start.samples.len());
    for (at_source, at_monitor) in start.samples.iter().zip(&arrived.samples) {
        assert_eq!(at_monitor.wavelength, at_source.wavelength);
        assert_relative_eq!(
            at_monitor.time.value - at_source.time.value,
            delay,
            epsilon = 0.0,
            max_relative = 1e-9
        );
    }
    Ok(())
}

/// The four-grating Treacy compressor of the grating examples, with 1740 lines/mm and the
/// gratings 1000, 2500 and 1000 mm apart.
fn treacy_compressor() -> OpmResult<NodeGroup> {
    let alignment = nanometer!(1054.0);
    let mut group = NodeGroup::new("Treacy compressor");
    let outer = |name: &str, order: i32, angle: f64| -> OpmResult<ReflectiveGrating> {
        let grating = ReflectiveGrating::new(name, num_per_mm!(1740.0), order)?
            .with_rot_from_littrow(alignment, degree!(angle))?;
        let rotation = grating
            .node_attr()
            .alignment()
            .as_ref()
            .ok_or_else(|| OpossumError::Other("grating without alignment".into()))?
            .rotation();
        grating.with_tilt(rotation)
    };
    let wide: OpticShape = RectangleShape::new(millimeter!(300.0), millimeter!(30.0))?.into();
    let mut grating_2 = ReflectiveGrating::new("grating 2", num_per_mm!(1740.0), -1)?
        .to_rot_from_littrow(alignment, degree!(-4.001))?;
    grating_2.set_optic_shape(wide.clone())?;
    let mut grating_3 = ReflectiveGrating::new("grating 3", num_per_mm!(1740.0), 1)?
        .with_rot_from_littrow(alignment, degree!(4.0))?;
    grating_3.set_optic_shape(wide)?;
    let g1 = group.add_node(outer("grating 1", -1, -4.0)?)?;
    let g2 = group.add_node(grating_2)?;
    let g3 = group.add_node(grating_3)?;
    let fourth = ReflectiveGrating::new("grating 4", num_per_mm!(1740.0), 1)?
        .to_rot_from_littrow(alignment, degree!(4.0))?;
    let rotation = fourth
        .node_attr()
        .alignment()
        .as_ref()
        .ok_or_else(|| OpossumError::Other("grating without alignment".into()))?
        .rotation();
    let g4 = group.add_node(fourth.with_tilt(rotation)?)?;
    group.connect_nodes(g1, "output_1", g2, "input_1", millimeter!(1000.0))?;
    group.connect_nodes(g2, "output_1", g3, "input_1", millimeter!(2500.0))?;
    group.connect_nodes(g3, "output_1", g4, "input_1", millimeter!(1000.0))?;
    group.map_input_port(g1, "input_1", "input_1")?;
    group.map_output_port(g4, "output_1", "output_1")?;
    Ok(group)
}
/// Fits τ(ω) = a + GDD·Δω + TOD/2·Δω² to the energy-weighted samples, Δω = ω − ω₀.
/// Returns (GDD, TOD, residual) in s², s³ and s; the residual is the energy-weighted RMS of the
/// times about the fit, the part of the delay that GDD and TOD cannot describe.
fn fit_dispersion(pulse: &PulseData, reference: Length) -> (f64, f64, f64) {
    let omega = |wavelength: Length| 2.0 * PI * speed_of_light_in_vacuum().value / wavelength.value;
    let omega_0 = omega(reference);
    let basis = |wavelength: Length| {
        let dw = omega(wavelength) - omega_0;
        Vector3::new(1.0, dw, dw * dw / 2.0)
    };
    let mut normal = Matrix3::<f64>::zeros();
    let mut right = Vector3::<f64>::zeros();
    for sample in &pulse.samples {
        let b = basis(sample.wavelength);
        normal += sample.energy.value * b * b.transpose();
        right += sample.energy.value * sample.time.value * b;
    }
    let solution = normal.lu().solve(&right).expect("the fit is not singular");
    let total = pulse.total_energy().value;
    let variance: f64 = pulse
        .samples
        .iter()
        .map(|s| {
            s.energy.value / total * (s.time.value - solution.dot(&basis(s.wavelength))).powi(2)
        })
        .sum();
    (solution[1], solution[2], variance.sqrt())
}
/// Treacy compressor end to end: a Gaussian spectrum without phase leaves the compressor with the
/// compressor's GDD and TOD. Given the opposite spectral phase at the source, the same pulse leaves
/// it compressed: by more than two orders of magnitude, down to exactly the higher-order delay
/// that GDD and TOD cannot cancel. This joins the group delay on the ray (phase 1) with the pulse
/// at the source and the monitor (phase 2).
#[test]
fn a_prechirped_pulse_leaves_a_treacy_compressor_compressed() -> OpmResult<()> {
    let spectrum = Gaussian::new(
        (nanometer!(1040.0), nanometer!(1068.0)),
        21,
        nanometer!(1054.0),
        nanometer!(8.0),
        1.0,
    )?;
    let reference = central_wavelength(&spectrum.generate()?);
    let rays_with = |phase: &SpectralPhase| {
        Rays::new_collimated_with_spectrum(
            &spectrum,
            phase,
            &UniformDist::new(joule!(1.0))?,
            &seven_positions()?,
        )
    };
    let stretched = pulse_at_monitor(
        rays_with(&SpectralPhase::default())?,
        Some(treacy_compressor()?),
        millimeter!(400.0),
    )?;
    let (gdd, tod, higher_order) = fit_dispersion(&stretched, reference);
    assert!(
        gdd < 0.0,
        "a grating compressor has a negative GDD: {gdd:e} s²"
    );

    let s = Time::new::<second>(1.0);
    let prechirp = SpectralPhase::new(s * s * -gdd, s * s * s * -tod)?;
    let compressed = pulse_at_monitor(
        rays_with(&prechirp)?,
        Some(treacy_compressor()?),
        millimeter!(400.0),
    )?;
    let before = stretched.rms_duration().unwrap().value;
    let after = compressed.rms_duration().unwrap().value;
    assert!(
        after < before * 1e-2,
        "stretched {before:e} s, compressed {after:e} s"
    );
    assert_relative_eq!(after, higher_order, epsilon = 0.0, max_relative = 1e-6);
    assert_relative_eq!(
        compressed.total_energy().value,
        stretched.total_energy().value,
        max_relative = 1e-12
    );
    Ok(())
}
