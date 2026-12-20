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
        energy::{General2DGaussian, UniformDist},
        position::{Grid, Hexapolar},
        spectral::{
            Gaussian, NarrowbandPulse, SpectralDistribution, SpectralPhase, central_wavelength,
            temporal_envelope::{TempFlatTop, TempGaussian, TemporalEnvelope},
        },
    },
    joule,
    light::{
        LightResult, Rays, SurfaceOutcome, lightdata::ray_data_source::RayDataSource,
        spectrum_helper::create_he_ne_spec,
    },
    material::Material,
    meter, millimeter, nanometer,
    nodes::{NodeGroup, ReflectiveGrating, SourcePort, Wedge, test_helper::helper::*},
    num_per_mm,
    opm_document::OpmDocument,
    percent,
    refractive_index::{RefrIndexConst, RefrIndexSellmeier1, RefractiveIndexType},
    utils::{geom_transformation::Isometry, physical_constants::speed_of_light_in_vacuum},
};
use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::{Matrix3, Point2, Vector3};
use num_traits::Zero;
use std::f64::consts::PI;
use uom::si::{
    f64::{Length, Power, Time},
    time::{picosecond, second},
};

#[test]
fn default() {
    let node = PulseMonitor::default();
    assert!(node.light_data.is_none());
    assert_eq!(node.name(), "pulse monitor");
    assert_eq!(node.node_type(), "pulse monitor");
    assert_eq!(node.profile_method().unwrap(), ProfileMethod::Coherent);
    assert_eq!(node.profile_display().unwrap(), ProfileDisplay::Midpoints);
    assert!(!node.inverted());
}
/// The method and the display set on the monitor are the ones read back.
#[test]
fn set_profile_method_and_display() -> OpmResult<()> {
    let mut node = PulseMonitor::default();
    node.set_profile_display(ProfileDisplay::Exact)?;
    assert_eq!(node.profile_display()?, ProfileDisplay::Exact);
    node.set_profile_method(ProfileMethod::Incoherent)?;
    assert_eq!(node.profile_method()?, ProfileMethod::Incoherent);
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
/// - Centroid: the mean time, 63/9 = 7 ps.
/// - Each tube carries 1 J, each end half 0.5 J over half a tube, so the profile spans −2 to
///   16 ps: 2 J/ps from 6 to 8 ps, 0.5 J/ps from 4 to 6 and from 8 to 10 ps, and 0.25 J/ps
///   outside.
/// - RMS duration of the profile, with u the time from 7 ps: 2·(2·∫₀¹u²du + 0.5·∫₁³u²du +
///   0.25·∫₃⁹u²du) = 2·(2/3 + 13/3 + 58.5) = 127 J·ps² over 9 J give √(127/9) ps, in either display.
///   The arrival times alone would give √(118.5/9) ps.
/// - Half maximum 1 J/ps. With midpoints, the default display: the steps [4, 6] and [6, 6.5] ps
///   give the points (5 ps, 0.5) and (6.25 ps, 2), which cross 1 J/ps at 5 + 1.25/3 ps; [7.5, 8]
///   and [8, 10] ps give (7.75 ps, 2) and (9 ps, 0.5), which cross at 7.75 + 2.5/3 ps. The FWHM
///   is 2.25 + 1.25/3 = 19/6 ps.
/// - With the exact display the power jumps across half maximum at 6 and at 8 ps: 2 ps.
/// - The rays have one frequency, so the coherent method, the default, takes the field as their
///   envelope, the steps of the tubes: both methods give the same widths. The report names the
///   method used.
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
    assert_relative_eq!(ps("fwhm duration"), 19.0 / 6.0, max_relative = 1e-9);
    assert_relative_eq!(node.read_observable("total energy").unwrap(), 9.0);
    assert!(node.read_observable("unknown").is_none());
    for method in [ProfileMethod::Coherent, ProfileMethod::Incoherent] {
        node.set_profile_method(method)?;
        for (display, expected) in [
            (ProfileDisplay::Midpoints, 19.0 / 6.0),
            (ProfileDisplay::Exact, 2.0),
        ] {
            node.set_profile_display(display)?;
            let fwhm = node.read_observable("fwhm duration").unwrap() / 1e-12;
            assert_relative_eq!(fwhm, expected, max_relative = 1e-9);
            let rms = node.read_observable("rms duration").unwrap() / 1e-12;
            assert_relative_eq!(rms, (127.0_f64 / 9.0).sqrt(), max_relative = 1e-12);
        }
        let NodeReportResult::Report(report) = node.node_report("", AnalyzerKind::RayTrace)? else {
            panic!("a ray trace gives a report");
        };
        let Proptype::ProfileMethod(reported) = report.properties().get("profile method")? else {
            panic!("the report names the method");
        };
        assert_eq!(*reported, method);
    }
    Ok(())
}

/// A ray that does not know its place in a source gives no profile, so there are no durations, in
/// the report or as observables. When it arrives is still known.
#[test]
fn without_a_profile_there_are_no_durations() -> OpmResult<()> {
    let ray = crate::light::Ray::origin_along_z(nanometer!(800.0), joule!(1.0))?;
    let mut node = PulseMonitor::default();
    node.set_light_data(Some(LightData::Geometric(Rays::from(ray))));
    let NodeReportResult::Report(report) = node.node_report("", AnalyzerKind::RayTrace)? else {
        panic!("a ray trace gives a report");
    };
    for duration in ["rms duration", "fwhm duration"] {
        assert!(!report.properties().contains(duration), "{duration}");
        assert!(node.read_observable(duration).is_none(), "{duration}");
    }
    assert!(report.properties().contains("time centroid"));
    Ok(())
}

/// The energy-weighted RMS spread of the arrival times about their centroid, in seconds.
fn spread_of_arrivals(pulse: &PulseData) -> f64 {
    let centroid = pulse.centroid().expect("the pulse has energy");
    let total = pulse.total_energy();
    let variance: f64 = pulse
        .samples
        .iter()
        .map(|s| (s.time - centroid).value.powi(2) * (s.energy / total).value)
        .sum();
    variance.sqrt()
}
/// A ray trace of `rays` from a source port through `between` (if any) to a pulse monitor
/// `distance` behind it. Returns the pulse the monitor records.
fn pulse_at_monitor(
    rays: Rays,
    between: Option<NodeGroup>,
    distance: Length,
) -> OpmResult<PulseData> {
    let report = report_at_monitor(rays, between, distance, PulseMonitor::default())?;
    match report.properties().get("Pulse samples")? {
        Proptype::PulseData(pulse) => Ok(pulse.clone()),
        _ => Err(OpossumError::Other("no pulse samples".into())),
    }
}
/// A ray trace of `rays` from a source port through `between` (if any) to `monitor`, opened to
/// record all light, `distance` behind it. Returns the report of the monitor.
fn report_at_monitor(
    rays: Rays,
    between: Option<NodeGroup>,
    distance: Length,
    mut monitor: PulseMonitor,
) -> OpmResult<NodeReport> {
    let mut scenery = NodeGroup::default();
    let source =
        scenery.add_node(SourcePort::default().with_alignment_wavelength(nanometer!(1054.0))?)?;
    monitor.set_optic_shape(OpticShape::Open)?;
    let monitor = scenery.add_node(monitor)?;
    if let Some(group) = between {
        let group = scenery.add_node(group)?;
        scenery.connect_nodes(source, "output_1", group, "input_1", millimeter!(400.0))?;
        scenery.connect_nodes(group, "output_1", monitor, "input_1", distance)?;
    } else {
        scenery.connect_nodes(source, "output_1", monitor, "input_1", distance)?;
    }
    let [report] = reports_of([monitor], scenery, source, rays)?;
    Ok(report)
}
/// A ray trace of `rays` from the source port `source` of `scenery`. Returns the reports of the
/// nodes `monitors`.
fn reports_of<const N: usize>(
    monitors: [uuid::Uuid; N],
    scenery: NodeGroup,
    source: uuid::Uuid,
    rays: Rays,
) -> OpmResult<[NodeReport; N]> {
    let mut config = RayTraceConfig::default();
    config.map_source(source, RayDataSource::Raw(rays).into());
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(config));
    let reports = document.analyze()?;
    let found: Vec<NodeReport> = monitors
        .iter()
        .filter_map(|monitor| {
            reports
                .iter()
                .flat_map(|report| report.node_reports())
                .find(|node_report| node_report.uuid() == monitor.simple().to_string())
                .cloned()
        })
        .collect();
    found
        .try_into()
        .map_err(|_| OpossumError::Other("a monitor gave no report".into()))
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
        spread_of_arrivals(&arrived),
        spread_of_arrivals(&start),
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
    let before = spread_of_arrivals(&stretched);
    let after = spread_of_arrivals(&compressed);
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
/// Treacy compressor end to end in the coherent profile. The temporal centroid of |E(t)|² is the
/// energy-weighted mean of the group delay dφ/dω, so the field rebuilt from the optical paths
/// must center where the arrival times do. This joins the phase a grating adds across its lines,
/// carried in the optical path only, with the group delay on the ray.
///
/// The prechirped pulse leaves the compressor with a higher-order delay spanning 88 ps over
/// 1040 to 1068 nm, which needs about 700 spectral samples (the monitor names the number); 801
/// are used. The slope of the phase between neighboring samples differs from the group delay at
/// their middle by φ‴·δω²/24, and the window loses e^(−32): the centroids agree to 1 fs. Without
/// the grating term in the optical path the coherent centroid moves by 7 ps.
#[test]
fn the_coherent_pulse_behind_a_treacy_compressor_centers_on_its_group_delay() -> OpmResult<()> {
    let spectrum_of = |samples: usize| {
        Gaussian::new(
            (nanometer!(1040.0), nanometer!(1068.0)),
            samples,
            nanometer!(1054.0),
            nanometer!(8.0),
            1.0,
        )
    };
    let rays_with = |samples: usize, phase: &SpectralPhase| {
        Rays::new_collimated_with_spectrum(
            &spectrum_of(samples)?,
            phase,
            &UniformDist::new(joule!(1.0))?,
            &seven_positions()?,
        )
    };
    let reference = central_wavelength(&spectrum_of(21)?.generate()?);
    let stretched = pulse_at_monitor(
        rays_with(21, &SpectralPhase::default())?,
        Some(treacy_compressor()?),
        millimeter!(400.0),
    )?;
    let (gdd, tod, _) = fit_dispersion(&stretched, reference);
    let s = Time::new::<second>(1.0);
    let prechirp = SpectralPhase::new(s * s * -gdd, s * s * s * -tod)?;

    let report = report_at_monitor(
        rays_with(801, &prechirp)?,
        Some(treacy_compressor()?),
        millimeter!(400.0),
        PulseMonitor::default(),
    )?;
    assert!(report.notes().is_empty(), "{:?}", report.notes());
    let Proptype::PulseData(pulse) = report.properties().get("Pulse samples")? else {
        panic!("no pulse samples");
    };
    let Proptype::TimeProfile(profile) = report.properties().get("Time profile")? else {
        panic!("no time profile");
    };
    // The window of the field opens before the first ray, which plots count the time from.
    assert_eq!(Some(profile.first_arrival), pulse.first_arrival());
    assert!(profile.samples[0].0 < profile.first_arrival);
    let (weighted, total) =
        profile
            .samples
            .iter()
            .fold((0.0, 0.0), |(weighted, total), (time, power)| {
                (
                    time.value.mul_add(power.value, weighted),
                    total + power.value,
                )
            });
    assert_abs_diff_eq!(
        weighted / total,
        pulse.centroid().unwrap().value,
        epsilon = 1e-15
    );
    Ok(())
}

/// A block of N-BK7 with plane, parallel faces.
fn glass_block(thickness: Length) -> OpmResult<NodeGroup> {
    block_of(RefrIndexSellmeier1::default(), thickness)
}
/// A block of the given material with plane, parallel faces.
fn block_of(glass: impl Into<Material>, thickness: Length) -> OpmResult<NodeGroup> {
    let mut group = NodeGroup::new("glass block");
    let block = group.add_node(Wedge::new("block", thickness, degree!(0.0), glass)?)?;
    group.map_input_port(block, "input_1", "input_1")?;
    group.map_output_port(block, "output_1", "output_1")?;
    Ok(group)
}
/// One beamlet with 1 J and no spectral phase: a Gaussian spectrum of 10 nm FWHM about `center`
/// in nm, sampled 400 times up to `half_span` nm on both sides.
fn unchirped_beamlet(center: f64, half_span: f64) -> OpmResult<Rays> {
    chirped_beamlet(center, half_span, &SpectralPhase::default())
}
/// The beamlet of [`unchirped_beamlet`] with a spectral phase.
fn chirped_beamlet(center: f64, half_span: f64, phase: &SpectralPhase) -> OpmResult<Rays> {
    Rays::new_collimated_with_spectrum(
        &Gaussian::new(
            (
                nanometer!(center - half_span),
                nanometer!(center + half_span),
            ),
            400,
            nanometer!(center),
            nanometer!(10.0),
            1.0,
        )?,
        phase,
        &UniformDist::new(joule!(1.0))?,
        &Hexapolar::new(millimeter!(1.0), 0)?,
    )
}
/// A single grating of 300 lines/mm spreads the colors, and at one place behind it they arrive
/// with the negative GDD of their angular dispersion, −λ³·g²·L/(2π·c²·cos²θ) at the distance L
/// along the diffracted ray of 1054 nm, θ its angle to the grating normal: at 0.3 m −0.060 ps².
///
/// - A pulse without chirp is stretched to τ₀·√(1 + (4·ln2·GDD/τ₀²)²) = 1.02 ps, τ₀ = 163 fs its
///   width without a grating, and keeps its 1 J. The third order, 3·|GDD|/ω, shears the delay by 1 %
///   and changes the width by its square. That the spectrum is Gaussian over the wavelength adds
///   (Δλ/λ)² = 0.01 %, and joining the samples by straight lines less. 0.2 % covers them.
/// - A pulse with the opposite GDD from the source is compressed to τ₀. What is left of the third
///   order, TOD·Δω³/6 at the half maximum, is 0.01 rad. The highest of the samples, 8 fs apart, may
///   miss the peak, which widens the pulse by 0.2 fs: 0.5 fs in all.
///
/// Compared where each color arrives instead, the second pulse would be the stretched one. The
/// arrival times of the rays tell nothing of the dispersion, so a window that followed them would
/// cut off the first.
///
/// Behind the grating the colors lie up to about 1 mm apart, next to a beam of unknown size, which
/// is noted.
#[test]
fn a_single_grating_compresses_a_chirped_pulse() -> OpmResult<()> {
    let wavelength = nanometer!(1054.0);
    let distance = millimeter!(300.0);
    let lines = num_per_mm!(300.0);
    let order = (lines * wavelength).value;
    // the Littrow angle of the order −1 is negative, so 5° more bring the grating closer to normal
    let incidence = (order / 2.0).asin() - degree!(5.0).value;
    let cos_squared = 1.0 - (order - incidence.sin()).powi(2);
    let c = speed_of_light_in_vacuum();
    let gdd = -order * order * wavelength * distance / (2.0 * PI * c * c * cos_squared);
    let no_tod = Time::zero() * Time::zero() * Time::zero();

    let fwhm_and_energy = |grating: bool, phase: &SpectralPhase| -> OpmResult<(f64, f64)> {
        let group = grating
            .then(|| -> OpmResult<NodeGroup> {
                let mut group = NodeGroup::new("grating");
                let grating = ReflectiveGrating::new("grating", lines, -1)?
                    .with_rot_from_littrow(wavelength, degree!(5.0))?;
                let grating = group.add_node(grating)?;
                group.map_input_port(grating, "input_1", "input_1")?;
                group.map_output_port(grating, "output_1", "output_1")?;
                Ok(group)
            })
            .transpose()?;
        let rays = chirped_beamlet(1054.0, 28.0, phase)?;
        let report = report_at_monitor(rays, group, distance, PulseMonitor::default())?;
        assert_eq!(report.notes().len(), usize::from(grating));
        let mut notes = report.notes().iter();
        assert!(notes.all(|n| n.message.contains("side by side")));
        let Proptype::TimeProfile(profile) = report.properties().get("Time profile")? else {
            panic!("the monitor reports a profile");
        };
        let fwhm = profile.fwhm().expect("the pulse has a width");
        Ok((fwhm.value, energy_of(&profile.samples)))
    };
    let unchirped = SpectralPhase::default();
    let (limit, _) = fwhm_and_energy(false, &unchirped)?;
    let (stretched, energy) = fwhm_and_energy(true, &unchirped)?;
    let stretch = 4.0 * 2.0_f64.ln() * gdd.value / (limit * limit);
    assert_relative_eq!(
        stretched,
        limit * stretch.hypot(1.0),
        epsilon = 0.0,
        max_relative = 2e-3
    );
    assert_relative_eq!(energy, 1.0, max_relative = 1e-6);

    let opposite = SpectralPhase::new(-gdd, no_tod)?;
    let (compressed, energy) = fwhm_and_energy(true, &opposite)?;
    assert_abs_diff_eq!(compressed, limit, epsilon = 0.5e-15);
    assert_relative_eq!(energy, 1.0, max_relative = 1e-6);
    Ok(())
}
/// A pulse of 163 fs keeps its energy behind glass, and its field arrives when its rays do: the
/// centroid of |E|², which follows from the phase and so from n, is the mean arrival time of the
/// rays, which follows from the group index. With n for both, the rays would be 47 fs/mm early and
/// the field would leave its window of ±550 fs behind 20 mm of N-BK7.
///
/// The field is sampled finely enough to be integrated exactly. What is missing are the tails
/// outside the window; they stem from the cut of the spectrum, 2.8 FWHM off its center, where
/// e^(−4·ln2·2.8²) = 4e-10 of the peak is left. They hold less than 1e-9 of the energy and, within
/// the period of 26 ps, shift the centroid by less than 1e-9·26 ps = 2.6e-20 s.
#[test]
fn a_short_pulse_behind_glass_arrives_with_its_rays() -> OpmResult<()> {
    for thickness in [20.0, 50.0] {
        let report = report_at_monitor(
            unchirped_beamlet(1053.0, 28.0)?,
            Some(glass_block(millimeter!(thickness))?),
            millimeter!(50.0),
            PulseMonitor::default(),
        )?;
        let Proptype::TimeProfile(profile) = report.properties().get("Time profile")? else {
            panic!("the monitor reports a profile");
        };
        let points = profile.displayed();
        let (mut energy, mut moment) = (0.0, 0.0);
        for pair in points.windows(2) {
            let step = (pair[1].0 - pair[0].0).value;
            for (time, power) in pair {
                energy += 0.5 * power.value * step;
                moment += 0.5 * power.value * step * time.value;
            }
        }
        assert_relative_eq!(energy, 1.0, epsilon = 0.0, max_relative = 1e-9);
        let Proptype::PulseData(pulse) = report.properties().get("Pulse samples")? else {
            panic!("the monitor reports its rays");
        };
        let arrival = pulse.centroid().expect("the rays bring energy").value;
        assert_abs_diff_eq!(moment / energy, arrival, epsilon = 2.6e-20);
    }
    Ok(())
}
/// 2 m of N-BK7 at 800 nm stretch a pulse of 10 nm FWHM to GDD·Δω: 2000 mm · 44.65 fs²/mm ·
/// 2πc·10 nm/(800 nm)² = 2.628 ps. Both methods agree on it, though `Coherent` takes it from the
/// phase, so from n, and `Incoherent` from the arrival times, so from the group index.
///
/// The formula leaves out the Fourier limit (0.06 %), the third order of the glass, which shears the
/// delay by 1 % and changes the width by its square (0.01 %), and that the spectrum is Gaussian over
/// the wavelength, (Δλ/λ)² = 0.02 %. `Incoherent` also joins steps of 1 % of the width by straight
/// lines (0.01 %). 0.2 % covers them; with n, `Incoherent` gives half the width.
#[test]
fn glass_stretches_a_pulse_alike_in_both_methods() -> OpmResult<()> {
    for method in [ProfileMethod::Coherent, ProfileMethod::Incoherent] {
        let mut monitor = PulseMonitor::default();
        monitor.set_profile_method(method)?;
        let report = report_at_monitor(
            unchirped_beamlet(800.0, 20.0)?,
            Some(glass_block(millimeter!(2000.0))?),
            millimeter!(50.0),
            monitor,
        )?;
        let Proptype::Time(fwhm) = report.properties().get("fwhm duration")? else {
            panic!("the monitor reports a duration");
        };
        assert_relative_eq!(fwhm.get::<picosecond>(), 2.628, max_relative = 2e-3);
    }
    Ok(())
}
/// A ray trace of `rays` through a Mach-Zehnder interferometer (see [`mach_zehnder`]) to a pulse
/// monitor behind each output, opened to record all light.
///
/// # Arguments
///
/// * `interferometer` - the interferometer as [`mach_zehnder`] returns it.
/// * `block` - what stands in the middle of the last leg of the arm the first splitter reflects,
///   if anything, and its thickness.
/// * `method` - the profile method of the monitors.
/// * `rays` - the light of the source.
///
/// # Returns
///
/// The reports at output 1 and at output 2. The light of an empty arm runs 3·100 + 50 mm to the
/// dummies and 50 mm on to the monitors.
fn reports_behind_a_mach_zehnder(
    interferometer: (NodeGroup, [uuid::Uuid; 7]),
    block: Option<(NodeGroup, Length)>,
    method: ProfileMethod,
    rays: Rays,
) -> OpmResult<[NodeReport; 2]> {
    let (mut scenery, [source, _, _, aside, combiner, out_1, out_2]) = interferometer;
    if let Some((block, thickness)) = block {
        scenery.disconnect_nodes(aside, "output_1")?;
        let block = scenery.add_node(block)?;
        let gap = (millimeter!(100.0) - thickness) / 2.0;
        scenery.connect_nodes(aside, "output_1", block, "input_1", gap)?;
        scenery.connect_nodes(block, "output_1", combiner, "input_2", gap)?;
    }
    let mut monitor_behind = |output| -> OpmResult<uuid::Uuid> {
        let mut monitor = PulseMonitor::default();
        monitor.set_optic_shape(OpticShape::Open)?;
        monitor.set_profile_method(method)?;
        let monitor = scenery.add_node(monitor)?;
        scenery.connect_nodes(output, "output_1", monitor, "input_1", millimeter!(50.0))?;
        Ok(monitor)
    };
    let monitors = [monitor_behind(out_1)?, monitor_behind(out_2)?];
    reports_of(monitors, scenery, source, rays)
}
/// A Mach-Zehnder interferometer splits a narrowband pulse of 1 J, a flat top of 30 ps, into two
/// arms. At each output both arms arrive with a quarter of the energy, so with 0.25 J / 30 ps:
///
/// - With 50 mm of N-BK7 in one arm they arrive L·(n_g − 1)/c ≈ 87 ps apart, and it is dark
///   between them.
/// - With equal arms, which meet equally many surfaces, they arrive together. Their power adds up,
///   and a note says that their interference is missing.
#[test]
fn both_arms_of_a_mach_zehnder_arrive_at_each_output() -> OpmResult<()> {
    let wavelength = nanometer!(1054.0);
    let envelope = TempFlatTop::new(Time::new::<picosecond>(30.0), 6)?;
    let pulse = NarrowbandPulse::new(wavelength, TemporalEnvelope::from(envelope))?;
    let c = speed_of_light_in_vacuum();
    let thickness = millimeter!(50.0);
    let glass = RefractiveIndexType::from(RefrIndexSellmeier1::default());
    let delay = (thickness * (glass.get_group_index(wavelength)? - 1.0) / c).get::<picosecond>();
    let arrival = (millimeter!(400.0) / c).get::<picosecond>();
    for (block, delay) in [
        (Some((glass_block(thickness)?, thickness)), delay),
        (None, 0.0),
    ] {
        let equal_arms = block.is_none();
        let rays = Rays::new_collimated_with_spectrum(
            &pulse,
            &SpectralPhase::default(),
            &UniformDist::new(joule!(1.0))?,
            &Hexapolar::new(millimeter!(1.0), 0)?,
        )?;
        let method = ProfileMethod::Incoherent;
        let interferometer = mach_zehnder(percent!(50.0))?;
        for report in reports_behind_a_mach_zehnder(interferometer, block, method, rays)? {
            let profile = profile_in(&report).expect("the monitor reports a profile");
            let in_arm = |ps: f64| if ps.abs() < 15.0 { 0.25 / 30e-12 } else { 0.0 };
            for after in [
                -16.0, -14.0, 0.0, 14.0, 16.0, 50.0, 71.0, 73.0, 87.0, 101.0, 103.0,
            ] {
                let expected = in_arm(after) + in_arm(after - delay);
                let time = Time::new::<picosecond>(arrival + after);
                let power = profile
                    .samples
                    .windows(2)
                    .find(|pair| pair[0].0 <= time && time < pair[1].0)
                    .map_or(0.0, |pair| pair[0].1.value);
                assert_abs_diff_eq!(power, expected, epsilon = 1e-9 * in_arm(0.0));
            }
            let notes = report.notes();
            assert_eq!(notes.len(), usize::from(equal_arms));
            assert!(notes.iter().all(|n| n.message.contains("interference")));
        }
    }
    Ok(())
}
/// The energy in J under points of a profile, joined by straight lines.
fn energy_of(points: &[(Time, Power)]) -> f64 {
    points
        .windows(2)
        .map(|pair| (0.5 * (pair[0].1 + pair[1].1) * (pair[1].0 - pair[0].0)).value)
        .sum()
}
/// A Fourier-limited pulse of 1 J and 163 fs behind a Mach-Zehnder interferometer whose splitters
/// transmit the share T and reflect R = 1 − T. Each reflection at a splitter turns the phase by
/// π/2, and both arms have one mirror. With φ = ω·ΔL/c the phase the block adds to one arm, the
/// outputs carry |T − R·e^(iφ)|² = T² + R² − 2TR·cos φ and |√(TR)·(1 + e^(iφ))|² = 2TR·(1 + cos φ)
/// of the energy at ω: together all of it, whatever T and φ are.
///
/// - Equal arms and T = 1/2: all light leaves through output 2. With T = 0.3 the outputs carry
///   (R − T)² = 0.16 and 4TR = 0.84.
/// - A block of n = 1.5, as thick as the wavelength, makes one arm λ/2 = 527 nm longer: the light
///   leaves through output 1, but for 4e-5, since φ = π holds only at the central wavelength.
/// - A block of 6 mm makes it 3 mm longer, 10 ps: the pulses do not meet, and each output shows two
///   of a quarter of the energy.
///
/// The energies are right to 1e-8. Less than 1e-9 of the light lies outside the window of the field.
/// The phase ω·L/c after 0.4 m is 2.4e6 rad, summed over five segments and compared with ω·t: a
/// rounding of each to 2^(−53) adds up to at most 4e-9 rad, and the energy changes by at most
/// half of that.
#[test]
fn the_outputs_of_a_mach_zehnder_share_the_energy() -> OpmResult<()> {
    let wavelength = nanometer!(1054.0);
    let c = speed_of_light_in_vacuum();
    for (transmission, longer_by) in [
        (0.5, None),
        (0.3, None),
        (0.5, Some(wavelength / 2.0)),
        (0.3, Some(wavelength / 2.0)),
        (0.5, Some(millimeter!(3.0))),
    ] {
        let rays = unchirped_beamlet(1054.0, 28.0)?;
        let shift = longer_by.unwrap_or_else(Length::zero);
        let cosine: f64 = rays
            .iter()
            .map(|ray| ray.energy().value * (2.0 * PI * (shift / ray.wavelength()).value).cos())
            .sum();
        let reflection = 1.0 - transmission;
        let both = 2.0 * transmission * reflection;
        let expected = [1.0 - both - both * cosine, both + both * cosine];
        let block = longer_by
            .map(|longer_by| -> OpmResult<(NodeGroup, Length)> {
                let thickness = longer_by / 0.5;
                Ok((block_of(RefrIndexConst::new(1.5)?, thickness)?, thickness))
            })
            .transpose()?;
        let outputs = reports_behind_a_mach_zehnder(
            mach_zehnder(percent!(100.0 * transmission))?,
            block,
            ProfileMethod::Coherent,
            rays,
        )?;
        for (report, expected) in outputs.iter().zip(expected) {
            let energy = value_in(report, "total energy").expect("the energy is always known");
            assert_abs_diff_eq!(energy, expected, epsilon = 1e-8);
            let Some(profile) = profile_in(report) else {
                assert!(expected < 1e-12, "only a dark output has no profile");
                continue;
            };
            assert!(report.notes().is_empty(), "{:?}", report.notes());
            assert_abs_diff_eq!(energy_of(&profile.samples), expected, epsilon = 1e-8);
            if shift > millimeter!(1.0) {
                let middle = (millimeter!(400.0) + shift / 2.0) / c;
                let split = profile.samples.partition_point(|(time, _)| *time < middle);
                let (early, late) = profile.samples.split_at(split);
                assert_abs_diff_eq!(energy_of(early), 0.25, epsilon = 1e-8);
                assert_abs_diff_eq!(energy_of(late), 0.25, epsilon = 1e-8);
            }
        }
    }
    Ok(())
}
/// A narrowband pulse of 1 J, a flat top of 1 ns, leaves a Mach-Zehnder interferometer as the short
/// pulse of [`the_outputs_of_a_mach_zehnder_share_the_energy`] does, but interferes for as long as
/// both arms arrive. One arm longer by ΔL comes later by ΔL/c, so they share the part
/// s = 1 − ΔL/(c·1 ns) of the pulse, and the outputs hold T² + R² − 2TR·s·cos φ and
/// 2TR·(1 + s·cos φ), φ = 2π·ΔL/λ. Even 3 mm leave s = 99 %, where the short pulse shows two pulses
/// of a quarter of the energy.
///
/// The phase is right to 4e-9 rad, as it is there, and so the energy to 1e-8.
///
/// The light comes from 37 start points, so the beam has an extent in both directions, and its overlap
/// is rounded. Where all of it cancels, the output shows no profile of what rounding leaves, but a
/// note.
#[test]
fn a_narrowband_pulse_interferes_behind_a_mach_zehnder() -> OpmResult<()> {
    let wavelength = nanometer!(1054.0);
    let duration = Time::new::<picosecond>(1000.0);
    let pulse = NarrowbandPulse::new(
        wavelength,
        TemporalEnvelope::from(TempFlatTop::new(duration, 6)?),
    )?;
    for (transmission, longer_by) in [
        (0.5, None),
        (0.3, None),
        (0.5, Some(wavelength / 2.0)),
        (0.3, Some(wavelength / 2.0)),
        (0.5, Some(millimeter!(3.0))),
    ] {
        let rays = Rays::new_collimated_with_spectrum(
            &pulse,
            &SpectralPhase::default(),
            &UniformDist::new(joule!(1.0))?,
            &Hexapolar::new(millimeter!(1.0), 3)?,
        )?;
        let shift = longer_by.unwrap_or_else(Length::zero);
        let shared = 1.0 - (shift / speed_of_light_in_vacuum() / duration).value;
        let cosine = shared * (2.0 * PI * (shift / wavelength).value).cos();
        let reflection = 1.0 - transmission;
        let both = 2.0 * transmission * reflection;
        let expected = [1.0 - both - both * cosine, both + both * cosine];
        let block = longer_by
            .map(|longer_by| -> OpmResult<(NodeGroup, Length)> {
                let thickness = longer_by / 0.5;
                Ok((block_of(RefrIndexConst::new(1.5)?, thickness)?, thickness))
            })
            .transpose()?;
        let outputs = reports_behind_a_mach_zehnder(
            mach_zehnder(percent!(100.0 * transmission))?,
            block,
            ProfileMethod::Coherent,
            rays,
        )?;
        for (report, expected) in outputs.iter().zip(expected) {
            let energy = value_in(report, "total energy").expect("the energy is always known");
            assert_abs_diff_eq!(energy, expected, epsilon = 1e-8);
            let is_dark = expected < 1e-12;
            let profile = profile_in(report);
            assert_eq!(profile.is_none(), is_dark, "{energy:e} J");
            assert_eq!(report.notes().len(), usize::from(is_dark));
            let mut notes = report.notes().iter();
            assert!(notes.all(|note| note.message.contains("cancels")));
            let shown = profile.map_or(0.0, |profile| energy_of(&profile.samples));
            assert_abs_diff_eq!(shown, expected, epsilon = 1e-8);
        }
    }
    Ok(())
}
/// Turning the mirror of one arm by half of α tilts this arm against the other by α. The beams are
/// Gaussian with w = 1 mm, so both outputs are the sum over the plane of the monitor of two waves
/// with the amplitude of the beam, one moved by δ = L·tan α, L = 200 mm from the mirror, and with
/// the phase k·(x·sin α + L·(cos α − 1)) against the other. The integral gives them the energy
/// (1 ± V·cos φ)/2 at each wavelength, with
///
/// - V = exp(−δ²/(2w²))·exp(−(k·w·sin α)²/8): the overlap, and the fringes across the beam, and
/// - φ = k·(sin α·δ/2 + L·(cos α − 1)), the phase in the middle between both beams.
///
/// So the light moves from one output to the other until each holds half of it, and together they
/// keep all of it. Without a tilt output 1 is dark, and a note says that its light cancels.
///
/// The start points, up to 0.5 mm apart, give the variance of the beam to 2e-7, and the profile
/// holds the energy to 1e-6: 2e-6 in all. Across the fringes, at least 1 mm wide, the points lie
/// h = 0.25 mm apart: their sum errs by exp(−(2π/h − k·sin α)²·w²/8) < 1e-19.
///
/// The rays at the edge of the beam are so weak that some of their wavelengths fall below the least
/// energy of a ray. What is left of their spectra gives no profile, but holds less than 1e-9 of the
/// energy, so there is no note on it.
#[test]
fn a_tilted_arm_shares_the_light_between_both_outputs() -> OpmResult<()> {
    let length = millimeter!(200.0);
    let waist = millimeter!(1.0);
    for tilt in [0.0, 2e-4, 5e-4, 1e-3] {
        let rays = Rays::new_collimated_with_spectrum(
            &Gaussian::new(
                (nanometer!(1024.0), nanometer!(1084.0)),
                31,
                nanometer!(1054.0),
                nanometer!(10.0),
                1.0,
            )?,
            &SpectralPhase::default(),
            &General2DGaussian::new(
                joule!(1.0),
                millimeter!(0.0, 0.0),
                millimeter!(0.5, 0.5),
                1.0,
                degree!(0.0),
                false,
            )?,
            &Grid::new(millimeter!(8.0, 8.0), Point2::new(33, 17))?,
        )?;
        let offset = length * f64::tan(tilt);
        let interference: f64 = rays
            .iter()
            .map(|ray| {
                let per_wave = |path: Length| 2.0 * PI * (path / ray.wavelength()).value;
                let fringes = per_wave(waist * tilt.sin());
                let overlap = f64::exp(-0.5 * (offset / waist).value.powi(2));
                let contrast = overlap * f64::exp(-fringes * fringes / 8.0);
                let middle = per_wave(offset * tilt.sin() / 2.0 + length * (tilt.cos() - 1.0));
                ray.energy().value * contrast * middle.cos()
            })
            .sum();

        let (mut scenery, nodes) = mach_zehnder(percent!(50.0))?;
        let turned = degree!(0.0, 0.5 * tilt.to_degrees() - 45.0, 0.0);
        let alignment = Isometry::new(millimeter!(0.0, 0.0, 0.0), turned)?;
        scenery.with_node_attr_mut(nodes[3], |attr| attr.set_alignment(alignment))?;
        let method = ProfileMethod::Coherent;
        let reports = reports_behind_a_mach_zehnder((scenery, nodes), None, method, rays)?;
        let expected = [0.5 - 0.5 * interference, 0.5 + 0.5 * interference];
        for (report, expected) in reports.iter().zip(expected) {
            let shown = profile_in(report).map_or(0.0, |profile| energy_of(&profile.samples));
            assert_abs_diff_eq!(shown, expected, epsilon = 2e-6);
            let energy = value_in(report, "total energy").expect("the energy is always known");
            assert_abs_diff_eq!(energy, expected, epsilon = 2e-6);
            // γ = exp(−δ²/(2w²)) falls below 99 % at δ = 0.14 mm, a tilt of 7.1e-4
            let is_estimated = tilt > 7.1e-4;
            let is_dark = expected < 1e-12;
            assert_eq!(report.notes().len(), usize::from(is_estimated || is_dark));
            let reason = if is_dark { "cancels" } else { "only estimated" };
            let mut notes = report.notes().iter();
            assert!(notes.all(|n| n.message.contains(reason)));
        }
    }
    Ok(())
}
/// The value of a time or an energy a report shows, in SI units, if it shows it.
fn value_in(report: &NodeReport, name: &str) -> Option<f64> {
    match report.properties().get(name) {
        Ok(Proptype::Time(time)) => Some(time.value),
        Ok(Proptype::Energy(energy)) => Some(energy.value),
        _ => None,
    }
}
/// The time profile a report shows, if it shows one.
fn profile_in(report: &NodeReport) -> Option<TimeProfile> {
    match report.properties().get("Time profile") {
        Ok(Proptype::TimeProfile(profile)) => Some(profile.clone()),
        _ => None,
    }
}
/// A beamlet of 1 J split into two arms of 0.5 J, the second later by `waves` wavelengths.
fn two_arms(beamlet: &Rays, waves: f64) -> OpmResult<Rays> {
    let mut rays = Rays::default();
    for ray in beamlet.iter() {
        for (outcome, waves) in [
            (SurfaceOutcome::Transmitted, 0.0),
            (SurfaceOutcome::Reflected, waves),
        ] {
            let mut part = ray.clone();
            part.scale_energy(0.5)?;
            let tag = part
                .source_sample()
                .ok_or_else(|| OpossumError::Other("a ray without a place in its source".into()))?;
            let path = part.path_length() + part.wavelength() * waves;
            part.set_start(part.time(), path, tag);
            part.record_surface_outcome(outcome);
            rays.add_ray(part);
        }
    }
    Ok(rays)
}
/// All values of a monitor follow its method, in the report and as observables. Two arms of 0.5 J
/// bring a pulse stretched to a few ps by a GDD of 0.2 ps², so that both methods can show it.
///
/// - `Incoherent` adds up their power: 1 J, however they lie to each other.
/// - `Coherent` adds up their fields: in phase they hold 2 J. Half a wave apart they cancel at
///   every wavelength. No light arrives then, so there is no profile, no centroid and no duration,
///   and a note says why.
///
/// The total energy is the energy of the profile, which lacks less than 1e-9 outside its window.
#[test]
fn all_values_follow_the_profile_method() -> OpmResult<()> {
    let ps = Time::new::<picosecond>(1.0);
    let chirp = SpectralPhase::new(ps * ps * 0.2, ps * ps * ps * 0.0)?;
    let beamlet = chirped_beamlet(1054.0, 28.0, &chirp)?;
    for (method, waves, energy) in [
        (ProfileMethod::Incoherent, 0.0, 1.0),
        (ProfileMethod::Incoherent, 0.5, 1.0),
        (ProfileMethod::Coherent, 0.0, 2.0),
        (ProfileMethod::Coherent, 0.5, 0.0),
    ] {
        let mut monitor = PulseMonitor::default();
        monitor.set_profile_method(method)?;
        monitor.set_light_data(Some(LightData::Geometric(two_arms(&beamlet, waves)?)));
        let NodeReportResult::Report(report) = monitor.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("a ray trace gives a report");
        };
        let case = format!("{method}, {waves} waves");
        let profile = profile_in(&report);
        let shown = profile.as_ref().map_or(0.0, |p| energy_of(&p.samples));
        assert_abs_diff_eq!(shown, energy, epsilon = 2e-9);
        assert_abs_diff_eq!(
            value_in(&report, "total energy").expect("the energy is always known"),
            energy,
            epsilon = 2e-9
        );
        for name in ["time centroid", "rms duration", "fwhm duration"] {
            assert_eq!(
                value_in(&report, name).is_some(),
                energy > 0.0,
                "{case}: {name}"
            );
        }
        for name in [
            "time centroid",
            "rms duration",
            "fwhm duration",
            "total energy",
        ] {
            assert_eq!(
                monitor.read_observable(name),
                value_in(&report, name),
                "{case}: {name}"
            );
        }
        assert_eq!(profile.is_some(), energy > 0.0, "{case}");
        let cancels = report.notes().iter().any(|n| n.message.contains("cancels"));
        assert_eq!(cancels, energy < 1.0, "{case}");
    }
    Ok(())
}
/// Over a single path both methods agree on the energy and on when the pulse arrives, though
/// `Coherent` takes it from the field and `Incoherent` from the rays. The tails of the field outside
/// its window hold less than 1e-9 of the energy and shift the centroid by less than 1e-9 of the
/// period of 26 ps, 2.6e-20 s (see [`a_short_pulse_behind_glass_arrives_with_its_rays`]).
#[test]
fn both_methods_agree_on_a_single_path() -> OpmResult<()> {
    let mut values = Vec::new();
    for method in [ProfileMethod::Coherent, ProfileMethod::Incoherent] {
        let mut monitor = PulseMonitor::default();
        monitor.set_profile_method(method)?;
        let report = report_at_monitor(
            unchirped_beamlet(1053.0, 28.0)?,
            Some(glass_block(millimeter!(20.0))?),
            millimeter!(50.0),
            monitor,
        )?;
        let value = |name| value_in(&report, name).expect("the value is known");
        values.push((value("total energy"), value("time centroid")));
    }
    let [(energy, arrival), (ray_energy, ray_arrival)] = values[..] else {
        panic!("one report for each method");
    };
    assert_eq!(energy, ray_energy);
    assert_abs_diff_eq!(arrival, ray_arrival, epsilon = 2.6e-20);
    Ok(())
}
/// A pulse chirped too strongly for its sampling has no coherent profile. Over a single path its
/// rays still tell when it arrives and with how much energy. Over two paths they do not: the
/// interference decides when most light arrives, so there is no centroid, and the interference
/// itself may be sampled too coarsely, so the note warns of the total energy.
#[test]
fn without_a_coherent_profile_the_rays_tell_what_they_can() -> OpmResult<()> {
    let ps = Time::new::<picosecond>(1.0);
    let chirp = SpectralPhase::new(ps * ps * 0.5, ps * ps * ps * 0.0)?;
    let beamlet = chirped_beamlet(1054.0, 28.0, &chirp)?;
    for (rays, paths) in [(beamlet.clone(), 1), (two_arms(&beamlet, 0.0)?, 2)] {
        let mut monitor = PulseMonitor::default();
        monitor.set_light_data(Some(LightData::Geometric(rays)));
        let NodeReportResult::Report(report) = monitor.node_report("", AnalyzerKind::RayTrace)?
        else {
            panic!("a ray trace gives a report");
        };
        assert!(profile_in(&report).is_none());
        assert_eq!(value_in(&report, "time centroid").is_some(), paths == 1);
        assert_relative_eq!(
            value_in(&report, "total energy").expect("the energy is always known"),
            f64::from(paths),
            max_relative = 1e-12
        );
        let [note] = report.notes() else {
            panic!("one note: {:?}", report.notes());
        };
        assert!(note.message.contains("spectral samples"));
        assert_eq!(note.message.contains("total energy"), paths == 2);
    }
    Ok(())
}
