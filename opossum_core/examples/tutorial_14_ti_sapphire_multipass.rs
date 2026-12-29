//! Multipass amplifier: a chirped pulse saturates a Ti:sapphire crystal in four passes.
//!
//! A pulse of 5 mJ, stretched to 235 ps, passes a Ti:sapphire crystal four times. The crystal is
//! pumped to a small-signal gain of 2 per pass at 794 nm. Every pass takes a part of the stored
//! energy, so the next one finds less gain. Six flat mirrors send the light back past the crystal
//! and into it again, always from the same side (a bow-tie), here seen from above:
//!
//! ```text
//!                                              detectors
//!                                              mirror 3a
//!                                              mirror 2a
//!   seed -------------- crystal -------------- mirror 1a
//!   mirror 1b
//!   mirror 2b
//!   mirror 3b
//! ```
//!
//! The further passes run through a [`NodeReference`] to the crystal, so all four share one medium.
//!
//! # Geometry
//!
//! All mirrors are tilted by the same angle of 0.5° about the y axis, in the same sense. Each turns
//! the beam by 1°, so it enters the crystal at 0°, 2°, 4° and 6°. On its way back it passes the
//! middle of the crystal at a distance of 18 mm, clear of the crystal and its mount.
//!
//! The mirrors behind the crystal are 1 m away from it. The distance to the next mirror decides
//! where the beam meets the crystal again. It is chosen so that every pass crosses the middle of the
//! crystal, and grows a little from one round trip to the next because the beam gets steeper. A
//! round trip takes 14 ns, so the pulse has long left the crystal when it comes back.
//!
//! # What to look for
//!
//! Load the resulting `.opm` file in the GUI and run the ray-tracing analysis. It runs once with
//! and once without saturation. In the report of the crystal, the table of the passes shows the gain
//! falling from pass to pass, and the maps show where the beam took the energy from. Without
//! saturation every pass gains the same.
//!
//! The red part of the pulse arrives first and takes its share before the blue finds the crystal. So
//! with saturation the middle of the pulse arrives earlier (`time centroid` of `pulse after`), and
//! the spectrum behind the last pass lies at longer wavelengths.
//!
//! The pulse monitors and the spectrometers have a window of 1 mm × 1 mm on purpose: they look at
//! the middle of the beam, where the saturation is strongest. The report notes that the window limits
//! the measurement. The energy meter sees the whole beam.
//!
//! Run with
//!
//! ```bash
//! cargo run -p opossum_core --example tutorial_14_ti_sapphire_multipass
//! ```
use opossum_core::{
    apertures::RectangleShape,
    core_optics::OpticNodeExt,
    distributions::{
        energy::General2DGaussian,
        position::FibonacciEllipse,
        spectral::{ContinuousSpectrum, Gaussian, SpectralPhase},
    },
    gain::{InversionLevel, PumpSource, SpectralGain},
    material::{CrossSection, Material, SpectroscopicProperties},
    nodes::{ProfileMethod, PulseMonitor},
    prelude::*,
    refractive_index::RefractiveIndexType,
};
use std::{env, path::Path};
use uom::si::{
    f64::{Time, VolumetricNumberDensity},
    time::{microsecond, picosecond},
    volumetric_number_density::per_cubic_centimeter,
};

/// Ti:sapphire with 0.1 wt% Ti₂O₃ for light polarized along the c axis.
///
/// The handbook tells where the data come from (Reference > Materials > Ti:sapphire data).
fn ti_sapphire() -> OpmResult<Material> {
    let table = |kind: &str| {
        let folder = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/files_for_testing/spectroscopy"
        );
        CrossSection::from_csv(&Path::new(folder).join(format!("ti_sapphire_{kind}.csv")))
    };
    let mut material = Material::default();
    material.header.name = "Ti:sapphire (pi)".into();
    material.optical.refractive_index = RefractiveIndexType::Sellmeier1(RefrIndexSellmeier1::new(
        1.503_975_9,
        0.550_691_41,
        6.592_737_9,
        0.005_480_263_2,
        0.014_799_428,
        402.895_14,
        nanometer!(200.0)..nanometer!(5000.0),
    )?);
    material.spectroscopic = Some(SpectroscopicProperties::new(
        table("emission")?,
        table("absorption")?,
        VolumetricNumberDensity::new::<per_cubic_centimeter>(3.33e19),
        Time::new::<microsecond>(3.15),
    )?);
    Ok(material)
}

/// A pulse monitor that looks at the middle of the beam.
///
/// The report shows every ray it records as a point, so the window also keeps the report small.
fn pulse_monitor(name: &str) -> OpmResult<PulseMonitor> {
    let mut monitor = PulseMonitor::new(name)?;
    monitor.set_optic_shape(RectangleShape::new(millimeter!(1.0), millimeter!(1.0))?)?;
    // Adding up the power is right for a pulse stretched this much, and needs few wavelengths.
    monitor.set_profile_method(ProfileMethod::Incoherent)?;
    Ok(monitor)
}

/// A spectrometer that looks at the middle of the beam.
fn spectrometer(name: &str) -> OpmResult<Spectrometer> {
    let mut spectrometer = Spectrometer::new(name, SpectrometerType::Ideal)?;
    spectrometer.set_optic_shape(RectangleShape::new(millimeter!(1.0), millimeter!(1.0))?)?;
    Ok(spectrometer)
}

fn main() -> OpmResult<()> {
    let mut scenery = NodeGroup::new("Ti:sapphire multipass amplifier");

    let seed = SourcePort::new("seed").with_alignment_wavelength(nanometer!(800.0))?;
    let seed = scenery.add_node(seed)?;
    let pulse_before = scenery.add_node(pulse_monitor("pulse before")?)?;
    let spectrum_before = scenery.add_node(spectrometer("spectrum before")?)?;
    let plane = millimeter!(f64::INFINITY);
    let mut crystal = Lens::new("crystal", plane, plane, millimeter!(20.0), ti_sapphire()?)?;
    crystal.set_optic_shape(RectangleShape::new(millimeter!(10.0), millimeter!(10.0))?)?;
    let crystal = scenery.add_node(crystal)?;
    // The detectors stand further away than the mirrors, clear of the beams between those. Every
    // connection is given by the nodes it joins and the distance in mm.
    let mut connections = vec![
        (seed, pulse_before, 100.0),
        (pulse_before, spectrum_before, 100.0),
        (spectrum_before, crystal, 1200.0),
    ];

    // Three round trips. The distances between the mirrors let each pass cross the middle of the
    // crystal. The distance into a reference has no effect, as the crystal already stands.
    let mut pass = crystal;
    for (trip, between_mirrors) in [(1, 2028.3), (2, 2045.5), (3, 2062.7)] {
        let mirror = |which: &str| {
            ThinMirror::new(&format!("mirror {trip}{which}")).with_tilt(degree!(0.0, 0.5, 0.0))
        };
        let behind = scenery.add_node(mirror("a")?)?;
        let in_front = scenery.add_node(mirror("b")?)?;
        let next_pass = NodeReference::from_node(&scenery.node(crystal)?)?;
        let next_pass = scenery.add_node(next_pass)?;
        connections.extend([
            (pass, behind, 1000.0),
            (behind, in_front, between_mirrors),
            (in_front, next_pass, 1000.0),
        ]);
        pass = next_pass;
    }

    let energy_after = scenery.add_node(EnergyMeter::new("energy after", Metertype::default())?)?;
    let spectrum_after = scenery.add_node(spectrometer("spectrum after")?)?;
    let pulse_after = scenery.add_node(pulse_monitor("pulse after")?)?;
    connections.extend([
        (pass, energy_after, 1200.0),
        (energy_after, spectrum_after, 100.0),
        (spectrum_after, pulse_after, 100.0),
    ]);
    for (from, to, distance) in connections {
        scenery.connect_nodes(from, "output_1", to, "input_1", millimeter!(distance))?;
    }

    let mut document = OpmDocument::new(scenery);
    // Marks the node in the GUI's pump-scenario editor; the analysis reads the gain model below.
    document.set_is_amplifier_node(crystal, true);

    // An evenly pumped crystal with a small-signal gain of 2 along its axis. The two scenarios only
    // differ in whether the light depletes the medium. The grid of 32 × 32 × 16 cells resolves the
    // beam radius of 2 mm with 6.4 cells; several passes need at least 5.
    let saturated = SpectralGain::new(
        InversionLevel::AxialGain(2.0),
        Some(nanometer!(794.0)),
        (32, 32, 16),
    )?;
    for (name, model) in [
        ("With saturation", saturated.with_inversion_maps(true)),
        ("Without saturation", saturated.with_depletion(false)),
    ] {
        let id = document.add_pump_scenario(name);
        let scenario = document
            .pump_scenario_mut(id)
            .expect("the scenario just added must be there");
        scenario.set_gain_model(crystal, model.into());
        scenario.set_pump_source(crystal, PumpSource::Const);
    }

    // The seed: 5 mJ in a Gaussian beam with a radius of 2 mm (1/e²), which is 2σ. The rays start
    // within twice that radius. Their 2600 points put 5 of them into every cell of the crystal.
    // The spectrum is 40 nm wide, cut off where it has fallen to 1 %. A group delay dispersion of
    // 2 ps² stretches it to 235 ps, with the red in front.
    let ps = Time::new::<picosecond>(1.0);
    let chirp = SpectralPhase::new(2.0 * ps * ps, 0.0 * ps * ps * ps)?;
    let spectrum = Gaussian::new(
        (nanometer!(748.0), nanometer!(852.0)),
        50,
        nanometer!(800.0),
        nanometer!(40.0),
        1.0,
    )?;
    let mut config = RayTraceConfig::default();
    config.map_source(
        seed,
        RayDataSource::Collimated(CollimatedSrc::new(
            FibonacciEllipse::new(millimeter!(4.0), millimeter!(4.0), 2600)?.into(),
            General2DGaussian::new(
                joule!(5e-3),
                millimeter!(0.0, 0.0),
                millimeter!(1.0, 1.0),
                1.0,
                degree!(0.0),
                false,
            )?
            .into(),
            ContinuousSpectrum::new(spectrum, chirp).into(),
        ))
        .into(),
    );
    let analyzer_id = document.add_analyzer(AnalyzerType::RayTrace(config));
    let scenario_ids = document.pump_scenarios().keys().copied().collect();
    document
        .analyzer_mut(analyzer_id)
        .expect("the analyzer just added must be there")
        .set_pump_scenarios(scenario_ids);

    // Read the output directory from the environment, fallback to playground
    let out_dir = env::var("OPOSSUM_EXAMPLES_OUT_DIR")
        .unwrap_or_else(|_| "./opossum_core/playground".to_string());
    let out_path = Path::new(&out_dir).join("tutorial_14_ti_sapphire_multipass.opm");
    document.save_to_file(&out_path)
}
