//! Single-pass amplifier: how a Gaussian pump profile imprints onto the output fluence.
//!
//! An input beam with a flat-top energy distribution enters a pumped glass slab. The pump is a
//! Gaussian spot strongest on the optical axis and falling off radially; the longitudinal profile
//! is uniform (flat) along the axis. Because the unsaturated small-signal model integrates
//! `G = exp(∫ g₀·β ds)` along each ray's actual path, axial rays pick up more gain than edge
//! rays — and the output fluence map at the detector follows the pump shape.
//!
//! # What to look for
//!
//! Load the resulting `.opm` file in the GUI and run the ray-tracing analysis in the
//! `Gaussian pump` scenario. The fluence detector shows a bright central spot that falls off
//! radially, even though the input beam has a flat top — the pump profile has been imprinted
//! onto the beam. The peak on-axis single-pass gain follows from the standard formula:
//!
//! ```text
//! G = exp(g₀ · L) = exp(0.2 cm⁻¹ × 10 cm) = exp(2) ≈ 7.4
//! ```
//!
//! At r = σ = 5 mm, the pump has fallen to 61 % of its peak and the fluence to 45 % of its value on
//! the axis. The steep edge between 6 and 8 mm is that of the input beam, not that of the pump.
//!
//! Run with
//!
//! ```bash
//! cargo run -p opossum_core --example tutorial_12_amplifier_gaussian_pump_fluence
//! ```
use opossum_core::{
    core_optics::{NodeAttrExt, hit_map::fluence_estimator::FluenceEstimator},
    distributions::{energy::General2DGaussian, position::FibonacciEllipse, spectral::LaserLines},
    gain::{
        AnalyticPump, GainModel, LongitudinalProfile, MonochromaticSmallSignalGain, PumpSource,
        TransversalProfile,
    },
    prelude::*,
    reciprocal_centimeter,
    utils::super_gaussian::SuperGaussianShape,
};
use std::{env, path::Path};

fn main() -> OpmResult<()> {
    let mut scenery = NodeGroup::new("Small-signal gain: pump profile imprinted on fluence");

    // Hardware: a plane-parallel glass slab (flat surfaces, 100 mm thick, n = 1.5).
    // Nothing about the lens node says "amplifier" — that is decided below in the pump scenario.
    let source = scenery.add_node(SourcePort::new("oscillator"))?;
    let head = scenery.add_node(Lens::new(
        "amplifier head",
        millimeter!(f64::INFINITY), // flat input surface
        millimeter!(f64::INFINITY), // flat output surface
        millimeter!(100.0),
        RefrIndexConst::new(1.5)?,
    )?)?;
    let mut detector = FluenceDetector::new("output fluence");
    detector.set_property("fluence estimator", FluenceEstimator::Voronoi.into())?;
    let detector_id = scenery.add_node(detector)?;

    scenery.connect_nodes(source, "output_1", head, "input_1", millimeter!(200.0))?;
    scenery.connect_nodes(head, "output_1", detector_id, "input_1", millimeter!(100.0))?;

    let mut document = OpmDocument::new(scenery);
    // Marks the node in the GUI's pump-scenario editor; the analysis reads the gain model below.
    document.set_is_amplifier_node(head, true);

    // Pump scenario: Gaussian transversal profile (σ = 5 mm), flat along the optical axis.
    // g₀ = 0.2 cm⁻¹ at the axis where the pump is strongest. The flat longitudinal profile
    // means the inversion is the same on the entrance face as on the exit face, so the only
    // spatial variation across the aperture comes from the transversal Gaussian spot.
    let scenario_id = document.add_pump_scenario("Gaussian pump");
    let scenario = document
        .pump_scenario_mut(scenario_id)
        .expect("the scenario just added must be there");

    scenario.set_gain_model(
        head,
        GainModel::MonochromaticSmallSignalGain(
            // g₀ at the axis; G_max = exp(0.2 × 10) ≈ 7.4
            MonochromaticSmallSignalGain::new(reciprocal_centimeter!(0.2))?
                .with_grid((64, 64, 16))?, // 64 × 64 transversal cells; 16 longitudinal
        ),
    );
    scenario.set_pump_source(
        head,
        PumpSource::Analytic(AnalyticPump::new(
            TransversalProfile::SuperGaussian(SuperGaussianShape::new(
                millimeter!(0.0, 0.0), // pump centered on the optical axis
                millimeter!(5.0, 5.0), // σ = 5 mm along x and y
                1.0,                   // order 1 = standard Gaussian
                degree!(0.0),
                false,
            )?),
            LongitudinalProfile::Flat, // uniform inversion from entrance to exit face
        )),
    );

    // Ray-tracing analysis: 10 000 rays on a Fibonacci grid so the aperture is sampled uniformly.
    // The Super-Gaussian of power 8 is flat within 1 % up to a radius of 5 mm, where any larger
    // variation of the fluence at the detector is due to gain. Beyond 8 mm it is practically dark.
    let mut config = RayTraceConfig::default();
    config.map_source(
        source,
        RayDataSource::Collimated(CollimatedSrc::new(
            FibonacciEllipse::new(millimeter!(10.0), millimeter!(10.0), 10_000)?.into(),
            General2DGaussian::new(
                joule!(0.1),
                millimeter!(0.0, 0.0), // centered on axis
                millimeter!(5.0, 5.0), // sigma — matches the pump spot width
                8.0,                   // high order: nearly flat-top within the aperture
                degree!(0.0),
                false,
            )?
            .into(),
            LaserLines::new(vec![(nanometer!(1054.0), 1.0)])?.into(),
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
    let out_path = Path::new(&out_dir).join("tutorial_12_amplifier_gaussian_pump_fluence.opm");
    document.save_to_file(&out_path)
}
