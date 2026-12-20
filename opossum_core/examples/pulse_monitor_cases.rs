//! Pulse monitor cases
//!
//! Writes one model for each special case of the pulse monitor into `opossum_core/playground`, loads
//! it again, analyzes it and prints what its monitors show. Run it from the workspace root:
//!
//! `cargo run -p opossum_core --example pulse_monitor_cases`
//!
//! In every model two monitors stand behind each other, one for each profile method. A monitor
//! passes the light on unchanged, so both see the same pulse.
//!
//! - `pulse_single_*`: the light takes one path.
//! - `pulse_grating_*`: it meets gratings.
//! - `pulse_paths_*`: a Mach-Zehnder interferometer splits it into two arms and joins them again.
#[path = "grating_examples/treacy_compressor.rs"]
mod treacy_compressor;

use opossum_core::{
    apertures::{Bore, CircleShape, Outline},
    core_optics::{OpticNodeExt, node_attr::NodePositioning},
    distributions::{
        energy::{General2DGaussian, UniformDist},
        position::{Grid, Hexapolar},
        spectral::{
            Gaussian, LaserLines, NarrowbandPulse, SpecDistType, SpectralPhase,
            temporal_envelope::{TempFlatTop, TempGaussian, TemporalEnvelope},
        },
    },
    light::Rays,
    material::Material,
    nodes::{ProfileMethod, PulseMonitor},
    percent,
    prelude::*,
    refractive_index::RefrIndexAir,
    reporting::node_report::NodeReport,
};
use std::path::Path;
use treacy_compressor::treacy_compressor;
use uom::si::{
    energy::joule as joule_unit,
    f64::{Angle, Length, Time},
    time::picosecond,
};
use uuid::Uuid;

/// Where the models go, seen from the workspace root.
const FOLDER: &str = "./opossum_core/playground";
/// The length of every leg of the interferometer, in mm.
const LEG: f64 = 150.0;
/// The number of wavelengths of a short pulse: enough for two pulses 10 ps apart.
const SAMPLES: usize = 241;

/// What the second arm of the interferometer has that the first one lacks.
enum SecondArm {
    /// Nothing: both arms are equal.
    Equal,
    /// A block of a material with plane, parallel faces.
    Block(RefrIndex, Length),
    /// An angle against the first arm, by a turned mirror.
    Tilt(Angle),
    /// An offset against the first arm, by a moved mirror, which makes the arm longer by as much.
    Offset(Length),
    /// A telescope that turns the beam over and makes it 1.5 times as wide.
    Telescope,
    /// A mirror with a bore, which loses the light in the middle of the beam.
    BoredMirror,
}
/// The material of a block in the second arm.
enum RefrIndex {
    /// N-BK7.
    Glass,
    /// A refractive index of 1.5 without dispersion.
    Constant,
}

fn main() -> OpmResult<()> {
    single_path()?;
    gratings()?;
    two_paths()?;
    save("pulse_two_sources", two_sources()?)
}

/// The cases in which all light takes one path.
fn single_path() -> OpmResult<()> {
    let short = || short_pulse(SAMPLES, 0.0, 0.0);
    for (name, light) in [
        ("stretched", short_pulse(400, 0.2, 0.0)?),
        ("fourier_limited", short()?),
        ("weak_chirp", short_pulse(400, 0.01, 0.0)?),
        ("third_order", short_pulse(400, 0.0, 0.02)?),
        ("undersampled", short_pulse(61, 0.2, 0.0)?),
        ("laser_lines", laser_lines(&[1050.0, 1054.0, 1060.0])?),
        ("one_laser_line", laser_lines(&[1054.0])?),
        ("narrowband_gaussian", narrowband_gaussian()?),
        ("narrowband_flat_top", narrowband_flat_top()?),
    ] {
        let document = behind(name, light.into(), |_, source| Ok((source, "output_1")))?;
        save(&format!("pulse_single_{name}"), document)?;
    }

    let raw = Rays::new_uniform_collimated(nanometer!(1054.0), joule!(1.0), &seven_positions()?)?;
    let document = behind("raw rays", RayDataSource::Raw(raw), |_, source| {
        Ok((source, "output_1"))
    })?;
    save("pulse_single_raw_rays", document)?;

    // each notch is given by its center and its width in nm
    for (name, light, notches) in [
        (
            "spectral_gap",
            short_pulse(1000, 0.6, 0.0)?,
            &[(1054.0, 4.0)][..],
        ),
        (
            "lone_wavelength",
            short_pulse(101, 0.05, 0.0)?,
            &[(1052.2, 1.6), (1054.3, 1.6)][..],
        ),
    ] {
        let document = behind(name, light.into(), |scenery, source| {
            let mut last = source;
            for (center, width) in notches {
                let filter = scenery.add_node(notch(*center, *width)?)?;
                scenery.connect_nodes(last, "output_1", filter, "input_1", millimeter!(50.0))?;
                last = filter;
            }
            Ok((last, "output_1"))
        })?;
        save(&format!("pulse_single_{name}"), document)?;
    }

    let mut document = behind("glass in air", short()?.into(), |scenery, source| {
        let glass = RefrIndexSellmeier1::default();
        let block =
            scenery.add_node(Wedge::new("N-BK7", millimeter!(50.0), degree!(0.0), glass)?)?;
        scenery.connect_nodes(source, "output_1", block, "input_1", millimeter!(50.0))?;
        Ok((block, "output_1"))
    })?;
    let air = Material::new_draft("air", None, None, RefrIndexAir::default().into());
    let ids: Vec<Uuid> = document.analyzers().keys().copied().collect();
    for id in ids {
        if let Some(info) = document.analyzer_mut(id)
            && let AnalyzerType::RayTrace(config) = info.analyzer_type_mut()
        {
            config.set_ambient_material(air.clone());
        }
    }
    save("pulse_single_glass_in_air", document)
}

/// The cases with gratings: a single one, and a compressor whose source has the opposite phase.
fn gratings() -> OpmResult<()> {
    let light = short_pulse(400, 0.0, 0.0)?;
    let document = behind("single grating", light.into(), |scenery, source| {
        let grating = scenery.add_node(grating()?)?;
        scenery.connect_nodes(source, "output_1", grating, "input_1", millimeter!(300.0))?;
        Ok((grating, "output_1"))
    })?;
    save("pulse_grating_single", document)?;

    // The phase of the source is the opposite of what the gratings add at their distance, fitted to the
    // arrival times of an unchirped pulse. At 1 m, the higher orders that are left reach over 88 ps.
    let close = (millimeter!(100.0), 6.121_071, -0.092_153_8);
    let far = (millimeter!(1000.0), 61.500_12, -0.929_403);
    for (name, spectrum, (distance, gdd, tod)) in [
        ("compressor", spectrum(4.0, 7.0, 400)?, close),
        ("compressor_1m", spectrum(8.0, 14.0, 801)?, far),
        ("compressor_1m_undersampled", spectrum(8.0, 14.0, 21)?, far),
    ] {
        let light = chirped(spectrum, gdd, tod)?;
        let document = behind(name, light.into(), |scenery, source| {
            let group = treacy_compressor(nanometer!(1054.0), distance)?;
            let group = scenery.add_node(group)?;
            scenery.connect_nodes(source, "output_1", group, "input_1", millimeter!(400.0))?;
            Ok((group, "output_1"))
        })?;
        save(&format!("pulse_grating_{name}"), document)?;
    }
    Ok(())
}

/// The cases with an interferometer.
fn two_paths() -> OpmResult<()> {
    use RefrIndex::{Constant, Glass};
    use SecondArm::{Block, BoredMirror, Equal, Offset, Telescope, Tilt};
    let short = || short_pulse(SAMPLES, 0.0, 0.0);
    // a whole number of wavelengths, so that the moved mirror keeps both arms in phase
    let half_a_millimeter = 475.0 * nanometer!(1054.0);
    for (name, light, second_arm) in [
        ("short_equal", short()?, Equal),
        (
            "short_half_a_wave",
            short()?,
            Block(Constant, nanometer!(1054.0)),
        ),
        ("short_3mm", short()?, Block(Constant, millimeter!(6.0))),
        ("narrowband_equal", narrowband_gaussian()?, Equal),
        // from one position on the axis, both arms cancel to rounding
        ("dark_output", one_position(narrowband_flat_top()?)?, Equal),
        (
            "flat_top_3mm",
            narrowband_flat_top()?,
            Block(Constant, millimeter!(6.0)),
        ),
        (
            "narrowband_half_a_wave",
            narrowband_gaussian()?,
            Block(Constant, nanometer!(1054.0)),
        ),
        (
            "narrowband_glass",
            narrowband_gaussian()?,
            Block(Glass, millimeter!(50.0)),
        ),
        ("tilt_0.2_mrad", beam(short()?)?, Tilt(radian!(2e-4))),
        ("tilt_0.5_mrad", beam(short()?)?, Tilt(radian!(5e-4))),
        ("tilt_1_mrad", beam(short()?)?, Tilt(radian!(1e-3))),
        (
            "offset",
            beam(narrowband_gaussian()?)?,
            Offset(half_a_millimeter),
        ),
        (
            "side_by_side",
            beam(narrowband_gaussian()?)?,
            Offset(8.0 * half_a_millimeter),
        ),
        (
            "offset_one_position",
            one_position(narrowband_gaussian()?)?,
            Offset(half_a_millimeter),
        ),
        ("telescope", beam(narrowband_gaussian()?)?, Telescope),
        ("fluence", beam(narrowband_gaussian()?)?, BoredMirror),
    ] {
        save(
            &format!("pulse_paths_{name}"),
            interferometer(name, light, &second_arm)?,
        )?;
    }
    save(
        "pulse_paths_colors_through_a_bore",
        colors_through_a_bore()?,
    )
}

/// A time of `value` ps.
fn ps(value: f64) -> Time {
    Time::new::<picosecond>(value)
}
/// Seven positions: the middle and a ring of 1 mm radius.
fn seven_positions() -> OpmResult<Hexapolar> {
    Hexapolar::new(millimeter!(1.0), 1)
}
/// A collimated beam of 1 J from [`seven_positions`].
fn collimated(spectrum: SpecDistType) -> OpmResult<CollimatedSrc> {
    Ok(CollimatedSrc::new(
        seven_positions()?.into(),
        UniformDist::new(joule!(1.0))?.into(),
        spectrum,
    ))
}
/// A collimated beam with a spectral phase of `gdd` ps² and `tod` ps³.
fn chirped(spectrum: impl Into<SpecDistType>, gdd: f64, tod: f64) -> OpmResult<CollimatedSrc> {
    let mut light = collimated(spectrum.into())?;
    let unit = ps(1.0);
    light.set_spectral_phase(SpectralPhase::new(
        unit * unit * gdd,
        unit * unit * unit * tod,
    )?);
    Ok(light)
}
/// A Gaussian spectrum around 1054 nm with the given FWHM, sampled up to `half_span` on both sides, both
/// in nm.
fn spectrum(fwhm: f64, half_span: f64, samples: usize) -> OpmResult<Gaussian> {
    let range = (
        nanometer!(1054.0 - half_span),
        nanometer!(1054.0 + half_span),
    );
    Gaussian::new(range, samples, nanometer!(1054.0), nanometer!(fwhm), 1.0)
}
/// A pulse with a spectrum of 10 nm FWHM, 163 fs long without a phase.
fn short_pulse(samples: usize, gdd: f64, tod: f64) -> OpmResult<CollimatedSrc> {
    chirped(spectrum(10.0, 28.0, samples)?, gdd, tod)
}
/// Laser lines at the given wavelengths in nm, with a chirp of 1 ps².
fn laser_lines(wavelengths: &[f64]) -> OpmResult<CollimatedSrc> {
    let lines = wavelengths.iter().map(|nm| (nanometer!(*nm), 1.0));
    chirped(LaserLines::new(lines.collect())?, 1.0, 0.0)
}
/// A pulse of the single wavelength 1054 nm with the given envelope.
fn narrowband(envelope: TemporalEnvelope) -> OpmResult<CollimatedSrc> {
    collimated(NarrowbandPulse::new(nanometer!(1054.0), envelope)?.into())
}
/// A narrowband pulse of 20 ps FWHM.
fn narrowband_gaussian() -> OpmResult<CollimatedSrc> {
    narrowband(TempGaussian::new(ps(20.0), 1.0, 101)?.into())
}
/// A narrowband flat top of 1 ns.
fn narrowband_flat_top() -> OpmResult<CollimatedSrc> {
    narrowband(TempFlatTop::new(ps(1000.0), 11)?.into())
}
/// The light of `light` as a Gaussian beam of w = 1 mm, from start positions close enough together for
/// the fringes of two arms at 1 mrad.
fn beam(light: CollimatedSrc) -> OpmResult<CollimatedSrc> {
    let energy = General2DGaussian::new(
        joule!(1.0),
        millimeter!(0.0, 0.0),
        millimeter!(0.5, 0.5),
        1.0,
        degree!(0.0),
        false,
    )?;
    let positions = Grid::new(millimeter!(5.0, 5.0), nalgebra::Point2::new(21, 11))?;
    let mut beam = CollimatedSrc::new(positions.into(), energy.into(), light.spect_dist().clone());
    beam.set_spectral_phase(light.spectral_phase().clone());
    Ok(beam)
}
/// The light of `light` from a single start position.
fn one_position(mut light: CollimatedSrc) -> OpmResult<CollimatedSrc> {
    light.set_pos_dist(Hexapolar::new(millimeter!(1.0), 0)?.into());
    Ok(light)
}

/// A filter that blocks the wavelengths around `center`, over `width`, both in nm.
fn notch(center: f64, width: f64) -> OpmResult<IdealFilter> {
    let band = BandFilter::new(
        BandFilterType::Notch,
        nanometer!(center),
        nanometer!(width),
        percent!(0.0)..percent!(100.0),
        None,
        nanometer!(1000.0)..nanometer!(1110.0),
        nanometer!(0.01),
    )?;
    let filter = FilterTypeBuilder::Spectrum(SpectralFilterBuilder::BandFilter(band));
    IdealFilter::new(&format!("notch at {center} nm"), &filter)
}
/// A grating of 300 lines/mm, close to normal incidence.
fn grating() -> OpmResult<ReflectiveGrating> {
    ReflectiveGrating::new("grating", num_per_mm!(300.0), -1)?
        .with_rot_from_littrow(nanometer!(1054.0), degree!(5.0))
}

/// A mirror with a bore of the given radius that runs along the arriving beam.
///
/// # Arguments
///
/// * `pitch` - the angle the mirror is turned by, in degrees.
fn bored_mirror(name: &str, radius: Length, pitch: f64) -> OpmResult<BoredMirror> {
    let bore = Bore::new(
        CircleShape::new(radius)?,
        millimeter!(0.0, 0.0),
        degree!(0.0),
    )
    .with_tilt(degree!(180.0), degree!(pitch));
    let mut mirror = BoredMirror::new(name).with_tilt(degree!(0.0, pitch, 0.0))?;
    let edge = CircleShape::new(millimeter!(12.5))?;
    mirror.set_optic_shape(Outline::new(edge, Some(bore))?)?;
    Ok(mirror)
}

/// Adds a source port aligned for 1054 nm.
fn add_source(scenery: &mut NodeGroup, name: &str) -> OpmResult<Uuid> {
    scenery.add_node(SourcePort::new(name).with_alignment_wavelength(nanometer!(1054.0))?)
}
/// Adds one monitor for each profile method behind the port of a node. Returns the last one.
fn add_monitors(
    scenery: &mut NodeGroup,
    name: &str,
    (node, port): (Uuid, &str),
) -> OpmResult<Uuid> {
    let mut last = (node, port);
    let mut distance = millimeter!(300.0);
    for method in [ProfileMethod::Coherent, ProfileMethod::Incoherent] {
        let mut monitor = PulseMonitor::new(&format!("{name}{method}"))?;
        monitor.set_profile_method(method)?;
        let monitor = scenery.add_node(monitor)?;
        scenery.connect_nodes(last.0, last.1, monitor, "input_1", distance)?;
        last = (monitor, "output_1");
        distance = millimeter!(10.0);
    }
    Ok(last.0)
}
/// A document with a ray trace of `scenery` with the light of each source.
fn document_of(
    scenery: NodeGroup,
    light: impl IntoIterator<Item = (Uuid, RayDataSource)>,
) -> OpmDocument {
    let mut config = RayTraceConfig::default();
    for (source, light) in light {
        config.map_source(source, light.into());
    }
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(config));
    document
}
/// The two monitors behind what `between` adds behind the source.
///
/// # Arguments
///
/// * `name` - the name of the model.
/// * `light` - the light of the source.
/// * `between` - adds nodes behind the given source, connects them, and returns the last one and its
///   output port.
fn behind(
    name: &str,
    light: RayDataSource,
    between: impl Fn(&mut NodeGroup, Uuid) -> OpmResult<(Uuid, &'static str)>,
) -> OpmResult<OpmDocument> {
    let mut scenery = NodeGroup::new(name);
    let source = add_source(&mut scenery, "source")?;
    let last = between(&mut scenery, source)?;
    add_monitors(&mut scenery, "", last)?;
    Ok(document_of(scenery, [(source, light)]))
}

/// A Mach-Zehnder interferometer with monitors at both outputs.
fn interferometer(
    name: &str,
    light: CollimatedSrc,
    second_arm: &SecondArm,
) -> OpmResult<OpmDocument> {
    let half = SplittingConfigBuilder::FixedRatio(percent!(50.0));
    let leg = millimeter!(LEG);
    let mut scenery = NodeGroup::new(name);
    let source = add_source(&mut scenery, "source")?;
    let splitter = BeamSplitter::new("splitter", &half)?.with_tilt(degree!(0.0, 45.0, 0.0))?;
    let splitter = scenery.add_node(splitter)?;
    scenery.connect_nodes(source, "output_1", splitter, "input_1", leg)?;
    let outputs = joined_arms(
        &mut scenery,
        (splitter, "out1_trans1_refl2"),
        (splitter, "out2_trans2_refl1"),
        second_arm,
    )?;
    for (name, output) in ["output 1, ", "output 2, "].into_iter().zip(outputs) {
        let monitor = add_monitors(&mut scenery, name, output)?;
        if matches!(second_arm, SecondArm::BoredMirror) {
            let detector = scenery.add_node(FluenceDetector::new(&format!("{name}fluence")))?;
            scenery.connect_nodes(monitor, "output_1", detector, "input_1", millimeter!(10.0))?;
        }
    }
    Ok(document_of(scenery, [(source, light.into())]))
}
/// Adds both arms of an interferometer behind its splitter and the beam splitter that joins them.
///
/// # Arguments
///
/// * `first`, `second` - the node and the port each arm starts at.
/// * `second_arm` - what the second arm has that the first one lacks.
///
/// # Returns
///
/// The node and the port of both outputs.
fn joined_arms(
    scenery: &mut NodeGroup,
    first: (Uuid, &str),
    second: (Uuid, &str),
    second_arm: &SecondArm,
) -> OpmResult<[(Uuid, &'static str); 2]> {
    let half = SplittingConfigBuilder::FixedRatio(percent!(50.0));
    let leg = millimeter!(LEG);
    let mirror_1 = ThinMirror::new("mirror arm 1").with_tilt(degree!(0.0, 45.0, 0.0))?;
    let mirror_1 = scenery.add_node(mirror_1)?;
    let turned = degree!(0.0, -45.0, 0.0);
    let mirror_2 = ThinMirror::new("mirror arm 2");
    let (mirror_2, entry, exit) = match second_arm {
        SecondArm::BoredMirror => {
            let mirror = bored_mirror("bored mirror arm 2", millimeter!(0.5), -45.0)?;
            (scenery.add_node(mirror)?, "mirror", "in_front")
        }
        SecondArm::Tilt(angle) => {
            let half_of_it = degree!(0.0, 0.5 * angle.value.to_degrees() - 45.0, 0.0);
            let mirror = mirror_2.with_tilt(half_of_it)?;
            (scenery.add_node(mirror)?, "input_1", "output_1")
        }
        SecondArm::Offset(offset) => {
            let mut mirror = mirror_2;
            let zero = millimeter!(0.0);
            let moved = nalgebra::Point3::new(zero, zero, *offset);
            mirror.set_alignment(moved, turned)?;
            (scenery.add_node(mirror)?, "input_1", "output_1")
        }
        _ => {
            let mirror = mirror_2.with_tilt(turned)?;
            (scenery.add_node(mirror)?, "input_1", "output_1")
        }
    };
    let combiner = BeamSplitter::new("combiner", &half)?.with_tilt(turned)?;
    let combiner = scenery.add_node(combiner)?;
    scenery.connect_nodes(first.0, first.1, mirror_1, "input_1", leg)?;
    scenery.connect_nodes(second.0, second.1, mirror_2, entry, leg)?;
    scenery.connect_nodes(mirror_1, "output_1", combiner, "input_1", leg)?;

    let (mut last, mut port, mut rest) = (mirror_2, exit, leg);
    match second_arm {
        SecondArm::Block(material, thickness) => {
            let flat = degree!(0.0);
            let block = match material {
                RefrIndex::Glass => {
                    Wedge::new("N-BK7", *thickness, flat, RefrIndexSellmeier1::default())
                }
                RefrIndex::Constant => {
                    Wedge::new("n = 1.5", *thickness, flat, RefrIndexConst::new(1.5)?)
                }
            };
            let block = scenery.add_node(block?)?;
            rest = (leg - *thickness) / 2.0;
            scenery.connect_nodes(last, port, block, "input_1", rest)?;
            (last, port) = (block, "output_1");
        }
        SecondArm::Telescope => {
            for (name, focal_length, distance) in
                [("f = 40 mm", 40.0, 25.0), ("f = 60 mm", 60.0, 100.0)]
            {
                let lens = ParaxialSurface::new(name, millimeter!(focal_length))?;
                let lens = scenery.add_node(lens)?;
                scenery.connect_nodes(last, port, lens, "input_1", millimeter!(distance))?;
                (last, port) = (lens, "output_1");
                rest -= millimeter!(distance);
            }
        }
        _ => {}
    }
    scenery.connect_nodes(last, port, combiner, "input_2", rest)?;
    Ok([
        (combiner, "out1_trans1_refl2"),
        (combiner, "out2_trans2_refl1"),
    ])
}
/// A grating spreads the wavelengths of a stretched pulse. The middle of the spectrum passes the bore of
/// a mirror and takes the first arm, the rest is reflected into the second arm, which 20 mm of N-BK7
/// delay by 35 ps.
fn colors_through_a_bore() -> OpmResult<OpmDocument> {
    let mut light = chirped(spectrum(10.0, 14.0, 500)?, 0.4, 0.0)?;
    light.set_pos_dist(Hexapolar::new(millimeter!(0.1), 1)?.into());
    let mut scenery = NodeGroup::new("colors through a bore");
    let source = add_source(&mut scenery, "source")?;
    let grating = scenery.add_node(grating()?)?;
    let mirror = scenery.add_node(bored_mirror("bored mirror", millimeter!(0.4), 45.0)?)?;
    scenery.connect_nodes(source, "output_1", grating, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(grating, "output_1", mirror, "mirror", millimeter!(300.0))?;
    let outputs = joined_arms(
        &mut scenery,
        (mirror, "behind"),
        (mirror, "in_front"),
        &SecondArm::Block(RefrIndex::Glass, millimeter!(20.0)),
    )?;
    for (name, output) in ["output 1, ", "output 2, "].into_iter().zip(outputs) {
        add_monitors(&mut scenery, name, output)?;
    }
    Ok(document_of(scenery, [(source, light.into())]))
}
/// Two sources with the same start positions and wavelengths meet at a beam splitter.
fn two_sources() -> OpmResult<OpmDocument> {
    let half = SplittingConfigBuilder::FixedRatio(percent!(50.0));
    let mut scenery = NodeGroup::new("two sources");
    let first = add_source(&mut scenery, "source 1")?;
    // the second source is placed in front of the beam splitter, not beside the first one
    let mut second = SourcePort::new("source 2").with_alignment_wavelength(nanometer!(1054.0))?;
    second.set_positioning(NodePositioning::Automatic(None))?;
    let second = scenery.add_node(second)?;
    let combiner = BeamSplitter::new("combiner", &half)?.with_tilt(degree!(0.0, 45.0, 0.0))?;
    let combiner = scenery.add_node(combiner)?;
    for (source, port) in [(first, "input_1"), (second, "input_2")] {
        scenery.connect_nodes(source, "output_1", combiner, port, millimeter!(LEG))?;
    }
    for (name, port) in [
        ("output 1, ", "out1_trans1_refl2"),
        ("output 2, ", "out2_trans2_refl1"),
    ] {
        add_monitors(&mut scenery, name, (combiner, port))?;
    }
    let light = short_pulse(SAMPLES, 0.0, 0.0)?;
    Ok(document_of(
        scenery,
        [(first, light.clone().into()), (second, light.into())],
    ))
}

/// Saves a model as `name`.opm, loads it again, analyzes it and prints what its detectors show.
fn save(name: &str, document: OpmDocument) -> OpmResult<()> {
    let path = Path::new(FOLDER).join(format!("{name}.opm"));
    document.save_to_file(&path)?;
    println!("\n{name}.opm");
    for report in OpmDocument::from_file(&path)?.analyze()? {
        for detector in report.node_reports() {
            if ["pulse monitor", "fluence detector"].contains(&detector.node_type()) {
                print_report(detector);
            }
        }
    }
    Ok(())
}
/// Prints the energy, the duration and the notes of a detector.
fn print_report(report: &NodeReport) {
    print!("  {}:", report.name());
    for (name, value) in report.properties() {
        match value.prop() {
            Proptype::Energy(energy) => print!(" {name} {:.6} J;", energy.get::<joule_unit>()),
            Proptype::Time(time) if name.contains("duration") => {
                print!(" {name} {:.4} ps;", time.get::<picosecond>());
            }
            Proptype::Fluence(fluence) => print!(" {name} {:.2} J/cm²;", fluence.value / 1e4),
            _ => {}
        }
    }
    println!();
    for note in report.notes() {
        println!("    - {}", note.message);
    }
}
