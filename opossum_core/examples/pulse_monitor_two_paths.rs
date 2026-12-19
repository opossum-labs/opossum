//! Pulse over two paths
//!
//! A Mach-Zehnder interferometer splits a narrowband pulse of 1 J and 20 ps FWHM into two arms and
//! joins them again. A pulse monitor at each output shows how the light of both arms arrives.
//!
//! The program writes two models:
//!
//! - `pulse_two_paths_glass.opm`: 50 mm of N-BK7 delay one arm by 87 ps. Each monitor shows two
//!   pulses of 0.25 J and no light between them.
//! - `pulse_two_paths_equal.opm`: both arms are equally long. Each monitor shows one pulse of
//!   0.5 J, and a note says that the interference of both arms is left out.
use opossum_core::{
    distributions::{
        energy::UniformDist,
        position::Hexapolar,
        spectral::{
            NarrowbandPulse,
            temporal_envelope::{TempGaussian, TemporalEnvelope},
        },
    },
    nodes::{ProfileMethod, PulseMonitor},
    percent,
    prelude::*,
};
use std::path::Path;
use uom::si::{
    f64::{Length, Time},
    time::picosecond,
};

fn main() -> OpmResult<()> {
    let folder = Path::new("./opossum_core/playground");
    interferometer("Mach-Zehnder, glass in one arm", Some(millimeter!(50.0)))?
        .save_to_file(&folder.join("pulse_two_paths_glass.opm"))?;
    interferometer("Mach-Zehnder, equal arms", None)?
        .save_to_file(&folder.join("pulse_two_paths_equal.opm"))
}

/// Builds the interferometer, every leg 100 mm long.
///
/// # Arguments
///
/// * `name` - the name of the model.
/// * `glass` - the thickness of the block of N-BK7 in the reflected arm, if there is one.
///
/// # Errors
///
/// This function returns an error if a node cannot be built or connected.
fn interferometer(name: &str, glass: Option<Length>) -> OpmResult<OpmDocument> {
    let half = SplittingConfigBuilder::FixedRatio(percent!(50.0));
    let leg = millimeter!(100.0);
    let mut scenery = NodeGroup::new(name);
    let source = scenery.add_node(SourcePort::new("source"))?;
    let splitter = scenery
        .add_node(BeamSplitter::new("splitter", &half)?.with_tilt(degree!(0.0, 45.0, 0.0))?)?;
    let mirror_1 =
        scenery.add_node(ThinMirror::new("mirror arm 1").with_tilt(degree!(0.0, 45.0, 0.0))?)?;
    let mirror_2 =
        scenery.add_node(ThinMirror::new("mirror arm 2").with_tilt(degree!(0.0, -45.0, 0.0))?)?;
    let combiner = scenery
        .add_node(BeamSplitter::new("combiner", &half)?.with_tilt(degree!(0.0, -45.0, 0.0))?)?;

    scenery.connect_nodes(source, "output_1", splitter, "input_1", leg)?;
    scenery.connect_nodes(splitter, "out1_trans1_refl2", mirror_1, "input_1", leg)?;
    scenery.connect_nodes(splitter, "out2_trans2_refl1", mirror_2, "input_1", leg)?;
    scenery.connect_nodes(mirror_1, "output_1", combiner, "input_1", leg)?;
    if let Some(thickness) = glass {
        let block = Wedge::new(
            "N-BK7",
            thickness,
            degree!(0.0),
            RefrIndexSellmeier1::default(),
        )?;
        let block = scenery.add_node(block)?;
        let gap = (leg - thickness) / 2.0;
        scenery.connect_nodes(mirror_2, "output_1", block, "input_1", gap)?;
        scenery.connect_nodes(block, "output_1", combiner, "input_2", gap)?;
    } else {
        scenery.connect_nodes(mirror_2, "output_1", combiner, "input_2", leg)?;
    }
    for (name, port) in [
        ("pulse output 1", "out1_trans1_refl2"),
        ("pulse output 2", "out2_trans2_refl1"),
    ] {
        let mut monitor = PulseMonitor::new(name)?;
        monitor.set_profile_method(ProfileMethod::Incoherent)?;
        let monitor = scenery.add_node(monitor)?;
        scenery.connect_nodes(combiner, port, monitor, "input_1", leg)?;
    }

    let envelope = TempGaussian::new(Time::new::<picosecond>(20.0), 1.0, 101)?;
    let pulse = NarrowbandPulse::new(nanometer!(1054.0), TemporalEnvelope::from(envelope))?;
    let light = RayDataSource::Collimated(CollimatedSrc::new(
        Hexapolar::new(millimeter!(2.0), 2)?.into(),
        UniformDist::new(joule!(1.0))?.into(),
        pulse.into(),
    ));
    let mut config = RayTraceConfig::default();
    config.map_source(source, light.into());
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(config));
    Ok(document)
}
