//! Tests of what happens to light passing a volume node: refraction, gain and absorption.
use super::*;
use crate::{
    absorption::absorption_model::AbsorptionModel,
    analyzers::{
        Analyzable, Analyzer, AnalyzerKind, GhostFocusConfig, RayTraceConfig,
        energy::{AnalysisEnergy, EnergyAnalyzer, EnergyConfig},
        ghostfocus::{AnalysisGhostFocus, GhostFocusAnalyzer},
        raytrace::{AnalysisRayTrace, RayTracingAnalyzer},
    },
    apertures::{Bore, CircleShape, OpticShape, Outline, RectangleShape},
    coatings::{CoatingConstantR, IdealAR},
    core_optics::{
        Alignable,
        node_attr::{HasNodeAttr, NodePositioning},
        optic_node_ext::single_io_port_names,
    },
    degree,
    error::{OpmResult, OpossumError},
    gain::{
        ConstGain, GainModel, Inversion, InversionLevel, MonochromaticSmallSignalGain,
        PumpScenario, PumpSource, SpectralGain, spectral::test::flat,
    },
    geometry::{
        Extruded, Face, FaceIndex, Geometry, SurfaceGeometry, SurfaceShape, body::OPTIC_SHAPE,
    },
    joule,
    light::{
        LightData, LightRays, LightResult, Ray, Rays, Spectrum,
        lightdata::energy_data_builder::{EnergyDataBuilder, EnergyLaserLines},
        spectrum_helper::create_he_ne_spec,
    },
    material::{MATERIAL, Material, SpectroscopicProperties},
    micrometer, millimeter, nanometer,
    nodes::test_helper::helper::{
        assert_ray_bundle_snapshot, placed_geometry, ray_bundle_snapshot,
    },
    nodes::{
        CylindricLens, EnergyMeter, Lens, Metertype, NodeGroup, NodeReference, SourcePort,
        SpotDiagram, ThinMirror, Wedge, create_node_ref, node_types, round_collimated_ray_builder,
    },
    percent,
    properties::{Proptype, proptype::AssetRef},
    reciprocal_centimeter,
    refractive_index::RefrIndexConst,
    reporting::node_report::NodeReportResult,
    utils::{
        geom_transformation::Isometry,
        physical_constants::photon_energy,
        test_helper::helper::{metered_energy, reposition_in_vacuum},
    },
};
use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::{Point3, Vector3};
use uom::si::{
    f64::{Length, LinearNumberDensity, ReciprocalLength, Time},
    linear_number_density::per_meter,
    time::nanosecond,
};
use uuid::Uuid;

/// A default-geometry lens with lossless host material (`AbsorptionModel::None`),
/// isolating gain and passivity tests from intrinsic glass absorption.
///
/// # Errors
///
/// Returns an error if the material property cannot be set.
fn lossless_lens() -> OpmResult<Lens> {
    let mut lens = Lens::default();
    lens.set_property(MATERIAL, Material::default().into())?;
    Ok(lens)
}

/// A lossless lens sitting at the origin, ready to be traced through.
///
/// # Errors
///
/// Returns an error if the lens cannot be built or placed.
fn placed_lens() -> OpmResult<Lens> {
    let mut lens = lossless_lens()?;
    lens.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    Ok(lens)
}

/// An operating point in which the node with the given [`Uuid`] amplifies by a constant factor.
///
/// # Errors
///
/// Returns an error if the gain factor is rejected.
fn scenario_with_gain(node_id: Uuid, gain: f64) -> OpmResult<PumpScenario> {
    Ok(scenario_with_model(
        node_id,
        GainModel::Const(ConstGain::new(gain)?),
        PumpSource::Unpumped,
    ))
}
/// An operating point in which the node with the given [`Uuid`] runs the given configuration.
///
/// The general form of [`scenario_with_gain`]: a model reading the medium's state needs the
/// pumping alongside it, and both have to come out of the same scenario.
fn scenario_with_model(node_id: Uuid, model: GainModel, pump: PumpSource) -> PumpScenario {
    let mut scenario = PumpScenario::new("full power");
    scenario.set_gain_model(node_id, model);
    scenario.set_pump_source(node_id, pump);
    scenario
}
/// The thickness of the plane-parallel amplifier head the small signal tests trace through.
const HEAD_THICKNESS: f64 = 10.0;
/// The refractive index of that head's material.
const HEAD_INDEX: f64 = 1.5;
/// How far the fold mirror of the double pass test is tilted, in degrees.
///
/// It has to be tilted at all so the returning beam is separated from the incoming one instead
/// of running back into the source - which is what a real double pass does too. The consequence
/// is that the second pass crosses the medium slightly obliquely, and the test has to account
/// for it.
const FOLD_TILT: f64 = 2.0;
/// The gain coefficient the medium of that head is pumped to.
fn head_gain_coefficient() -> ReciprocalLength {
    reciprocal_centimeter!(0.5)
}
/// The factor a single on-axis pass through that head amplifies by: `G = exp(g₀·d)`.
///
/// Worked out from the formula rather than hard coded, so the expectation is a statement of the
/// physics rather than a number somebody once measured.
fn single_pass_gain() -> f64 {
    f64::exp((head_gain_coefficient() * millimeter!(HEAD_THICKNESS)).value)
}
/// A plane-parallel amplifier head of [`HEAD_THICKNESS`], which a collimated bundle crosses
/// without being bent - so the chord of every ray really is the centre thickness.
fn amplifier_head() -> OpmResult<Lens> {
    let plane = millimeter!(f64::INFINITY);
    Lens::new(
        "head",
        plane,
        plane,
        millimeter!(HEAD_THICKNESS),
        RefrIndexConst::new(HEAD_INDEX)?,
    )
}
/// The factor a pass crossing that head at the given external angle amplifies by.
///
/// The generalisation of [`single_pass_gain`], which is this at normal incidence: refraction at
/// the entrance face bends the beam to `asin(sin θ / n)` inside the medium, so it travels
/// `d / cos` of that rather than `d`, and the gain follows the longer chord. This is precisely
/// what a constant factor cannot express, so a test using it is asserting the new capability
/// rather than repeating the old one.
fn gain_at_angle(external_degrees: f64) -> f64 {
    let internal = (external_degrees.to_radians().sin() / HEAD_INDEX).asin();
    f64::exp((head_gain_coefficient() * millimeter!(HEAD_THICKNESS)).value / internal.cos())
}
/// An operating point running the given node as a uniformly pumped small signal amplifier.
///
/// The magnitude lives on the model now (`peak_gain_coefficient`), and the const pump just says
/// "uniformly inverted" — so the head amplifies over the exact chord without a voxel grid.
fn scenario_with_small_signal(node_id: Uuid) -> OpmResult<PumpScenario> {
    Ok(scenario_with_model(
        node_id,
        GainModel::MonochromaticSmallSignalGain(MonochromaticSmallSignalGain::new(
            head_gain_coefficient(),
        )?),
        PumpSource::Const,
    ))
}
fn retraced_energy_value(lens: &mut Lens, config: &RayTraceConfig) -> OpmResult<f64> {
    retraced_energy_value_at(lens, config, nanometer!(1053.0))
}
/// The generalisation of [`retraced_energy_value`] to an arbitrary wavelength, so a
/// wavelength-dependent effect (a spectral absorption model) can be measured at more than the
/// one line the rest of the tests use.
fn retraced_energy_value_at(
    lens: &mut Lens,
    config: &RayTraceConfig,
    wavelength: Length,
) -> OpmResult<f64> {
    let rays = Rays::new_uniform_collimated(
        wavelength,
        joule!(1.0),
        &crate::distributions::position::Hexapolar::new(millimeter!(1.0), 1)?,
    )?;
    let energy_before = rays.total_energy();
    let incoming = LightResult::from([("input_1".into(), LightData::Geometric(rays))]);
    let outgoing = AnalysisRayTrace::analyze(lens, incoming, config)?;
    let Some(LightData::Geometric(rays)) = outgoing.get("output_1") else {
        return Err(OpossumError::Analysis(
            "expected ray data at the output port".into(),
        ));
    };
    Ok((rays.total_energy() / energy_before).value)
}
/// Trace a ray bundle through the given lens and return by how much its energy grew.
///
/// # Errors
///
/// Returns an error if the analysis fails or does not yield ray data.
fn traced_energy_ratio(lens: &mut Lens, config: &RayTraceConfig) -> OpmResult<f64> {
    lens.prepare_volume(config)?;
    retraced_energy_value(lens, config)
}
/// A material set after the lens was placed is the one the next analysis refracts with: once its
/// medium is prepared, as every analyzer does first, the lens bends the rays exactly like one
/// built with that material from the start, and no longer like before.
#[test]
fn a_changed_material_takes_effect_in_the_next_analysis() -> OpmResult<()> {
    let config = RayTraceConfig::default();
    let lens_of = |index: f64| -> OpmResult<Lens> {
        let mut lens = Lens::new(
            "lens",
            millimeter!(100.0),
            millimeter!(-100.0),
            millimeter!(5.0),
            RefrIndexConst::new(index)?,
        )?;
        lens.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        Ok(lens)
    };
    let directions = |lens: &mut Lens| -> OpmResult<Vec<Vector3<f64>>> {
        lens.prepare_volume(&config)?;
        let rays = Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &crate::distributions::position::Hexapolar::new(millimeter!(5.0), 1)?,
        )?;
        let incoming = LightResult::from([("input_1".into(), LightData::Geometric(rays))]);
        let outgoing = AnalysisRayTrace::analyze(lens, incoming, &config)?;
        let Some(LightData::Geometric(rays)) = outgoing.get("output_1") else {
            return Err(OpossumError::Analysis(
                "expected ray data at the output port".into(),
            ));
        };
        Ok(rays.iter().map(Ray::direction).collect())
    };
    let mut changed = lens_of(1.5)?;
    let before = directions(&mut changed)?;
    changed.set_property(MATERIAL, Material::from(RefrIndexConst::new(2.0)?).into())?;
    let after = directions(&mut changed)?;
    assert_eq!(after, directions(&mut lens_of(2.0)?)?);
    assert_ne!(
        after, before,
        "the new material has to bend the rays differently"
    );
    Ok(())
}
/// A lens whose material is only referred to, and never resolved, refuses to refract rather
/// than refracting with some other index.
#[test]
fn an_unresolved_material_is_refused_rather_than_refracted_with() -> OpmResult<()> {
    let mut lens = placed_lens()?;
    lens.set_property(MATERIAL, Proptype::Material(AssetRef::Id(Uuid::new_v4())))?;
    lens.update_surfaces()?;
    let rays = Rays::new_uniform_collimated(
        nanometer!(1053.0),
        joule!(1.0),
        &crate::distributions::position::Hexapolar::new(millimeter!(1.0), 1)?,
    )?;
    let incoming = LightResult::from([("input_1".into(), LightData::Geometric(rays))]);
    let error = AnalysisRayTrace::analyze(&mut lens, incoming, &RayTraceConfig::default())
        .expect_err("a lens without a resolved material refracted");
    assert!(error.to_string().contains("no material"), "{error}");
    Ok(())
}
/// The point of the whole exercise: a component amplifies because the operating point says so.
#[test]
fn a_scenario_amplifies_the_rays_passing_the_medium() -> OpmResult<()> {
    let mut lens = placed_lens()?;
    let node_id = lens.node_attr().uuid();
    // Without an operating point the very same lens is passive, so the two runs differ by
    // nothing but the scenario.
    assert_abs_diff_eq!(
        traced_energy_ratio(&mut lens, &RayTraceConfig::default())?,
        1.0,
        epsilon = 1e-12
    );
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_gain(node_id, 2.5)?));
    assert_abs_diff_eq!(
        traced_energy_ratio(&mut lens, &config)?,
        2.5,
        epsilon = 1e-12
    );
    Ok(())
}
/// A scenario amplifies the nodes it names and nothing else.
#[test]
fn a_node_the_scenario_does_not_name_stays_passive() -> OpmResult<()> {
    let mut lens = placed_lens()?;
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_gain(Uuid::new_v4(), 2.5)?));
    assert_abs_diff_eq!(
        traced_energy_ratio(&mut lens, &config)?,
        1.0,
        epsilon = 1e-12
    );
    Ok(())
}
/// The medium is bounded by the very surfaces light is traced at: its front face is the
/// surface under the input port, its rear face the one under the output port: along the axis
/// a ray travels inside it from the vertex of the one to the vertex of the other.
#[test]
fn the_prepared_body_is_bounded_by_the_surfaces_light_is_traced_at() -> OpmResult<()> {
    let mut lens = placed_lens()?;
    lens.prepare_volume(&RayTraceConfig::default())?;
    let body = lens
        .node_attr()
        .runtime_geometry()
        .and_then(|geometry| geometry.kind().as_body())
        .ok_or_else(|| OpossumError::Other("the lens has no medium".into()))?;
    let vertex = |port: &str| -> OpmResult<Point3<Length>> {
        Ok(lens
            .effective_surface_iso(port)?
            .transform_point(&Point3::origin()))
    };
    let (front, rear) = (vertex("input_1")?, vertex("output_1")?);
    let along_the_axis = Ray::new(
        front - (rear - front),
        (rear - front).map(|c| c.value),
        nanometer!(1053.0),
        joule!(1.0),
    )?;
    let chord = body
        .path_length_inside(&along_the_axis)
        .ok_or_else(|| OpossumError::Other("the ray along the axis missed the medium".into()))?;
    assert_abs_diff_eq!(
        chord.value,
        (rear - front).map(|c| c.value).norm(),
        epsilon = 1e-12
    );
    Ok(())
}
/// A passive volume node gets a prepared body even without a gain model.
///
/// This is the regression test for the `prepare_volume` contract: the body is geometry, so it is
/// built for every volume node regardless of the operating point. A passive lens (no active
/// scenario) once returned from `prepare_volume` before its body was built. Now its runtime
/// geometry always has a body, with no inversion.
///
/// The last assertion (energy ratio `1.0`) pins the "stays passive" guarantee: the body must not
/// cause any energy change when no gain model is present.
#[test]
fn a_passive_volume_node_has_a_prepared_body_after_prepare_volume() -> OpmResult<()> {
    let mut lens = placed_lens()?;
    let config = RayTraceConfig::default(); // no active pump scenario
    lens.prepare_volume(&config)?;
    // The body is now available even though no gain model was set.
    assert!(
        lens.node_attr()
            .runtime_geometry()
            .and_then(|geometry| geometry.kind().as_body())
            .is_some(),
        "prepare_volume must build the body for a passive volume node"
    );
    // And the inversion slot is empty — the body alone does nothing to the rays.
    assert!(
        lens.node_attr()
            .runtime_geometry()
            .and_then(|geometry| geometry.kind().as_body())
            .is_some_and(|body| body.inversion().is_none()),
        "a passive node must not have an inversion field"
    );
    // The passive contract: no gain model → no energy change, even with a prepared body.
    assert_abs_diff_eq!(
        retraced_energy_value(&mut lens, &config)?,
        1.0,
        epsilon = 1e-12
    );
    Ok(())
}
/// An energy flow analysis has to amplify too - a constant gain needs no ray to be evaluated,
/// and leaving it out would silently report an amplifier chain as passive.
#[test]
fn a_scenario_amplifies_the_energy_flow() -> OpmResult<()> {
    let mut lens = placed_lens()?;
    let mut config = EnergyConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_gain(lens.node_attr().uuid(), 2.5)?));
    lens.prepare_volume(&config)?;
    let spectrum = create_he_ne_spec(1.0)?;
    let energy_before = spectrum.total_energy();
    let incoming = LightResult::from([("input_1".into(), LightData::Energy(spectrum))]);
    let outgoing = AnalysisEnergy::analyze(&mut lens, incoming, &config)?;
    let Some(LightData::Energy(spectrum)) = outgoing.get("output_1") else {
        panic!("expected energy data at the output port");
    };
    assert_abs_diff_eq!(
        spectrum.total_energy() / energy_before,
        2.5,
        epsilon = 1e-12
    );
    Ok(())
}
/// Trace a collimated bundle of 1 J through the given model and return the energy its
/// [`EnergyMeter`] recorded.
///
/// The model is placed and analyzed as a whole rather than node by node, which puts the nodes at
/// the distances they are connected with - the amplifying nodes therefore sit where a real
/// layout would put them instead of all sharing one position.
///
/// The model is cleared out before the run, as
/// [`OpmDocument::analyze`](crate::opm_document::OpmDocument::analyze) does between two
/// operating points, so the same model may be measured in several scenarios in a row and every
/// run starts from the same state.
///
/// # Errors
///
/// Returns an error if the analysis fails or its report holds no energy reading.
fn metered_energy_of(model: &mut NodeGroup, source: Uuid, gains: PumpScenario) -> OpmResult<f64> {
    model.clear_edges();
    model.reset_data();
    let mut config = RayTraceConfig::default();
    config.map_source(
        source,
        round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 3)?,
    );
    config.set_active_pump_scenario(Some(gains));
    let analyzer = RayTracingAnalyzer::new(config);
    reposition_in_vacuum(model)?;
    analyzer.analyze(model)?;
    metered_energy(&analyzer.report(model)?)
}
/// The energy flow counterpart of [`metered_energy_of`]: 1 J into the model, the
/// [`EnergyMeter`]'s reading out of it.
///
/// # Errors
///
/// Returns an error if the analysis fails or its report holds no energy reading.
fn metered_energy_of_energy_flow(
    model: &mut NodeGroup,
    source: Uuid,
    gains: PumpScenario,
) -> OpmResult<f64> {
    let mut config = EnergyConfig::default();
    config.map_source(
        source,
        EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
            vec![(nanometer!(1053.0), joule!(1.0))],
            nanometer!(1.0),
        )?),
    );
    config.set_active_pump_scenario(Some(gains));
    let analyzer = EnergyAnalyzer::new(config);
    analyzer.analyze(model)?;
    metered_energy(&analyzer.report(model)?)
}
/// Several amplifiers in a row multiply, so a chain's overall gain is the product of its stages.
///
/// This is the layout an amplifier chain is actually built as, and the first case where one
/// scenario has to hand each of several nodes *its own* factor - a single lookup reused for the
/// whole run would pass the single-stage test and fail here.
#[test]
fn a_chain_of_amplifiers_multiplies_their_factors() -> OpmResult<()> {
    let gains = [2.0, 3.0, 5.0];
    let mut model = NodeGroup::default();
    let source = model.add_node(SourcePort::default())?;
    let mut scenario = PumpScenario::new("full power");
    let mut upstream = source;
    for gain in gains {
        let stage = model.add_node(lossless_lens()?)?;
        model.connect_nodes(upstream, "output_1", stage, "input_1", millimeter!(20.0))?;
        scenario.set_gain_model(stage, GainModel::Const(ConstGain::new(gain)?));
        upstream = stage;
    }
    let meter = model.add_node(EnergyMeter::default())?;
    model.connect_nodes(upstream, "output_1", meter, "input_1", millimeter!(20.0))?;

    assert_relative_eq!(
        metered_energy_of(&mut model, source, scenario)?,
        gains.iter().product::<f64>(),
        epsilon = 1e-9
    );
    Ok(())
}
/// A multipass amplifier: the same head, passed several times, gains its factor once per pass.
///
/// Built from [`NodeReference`]s, which need no amplification machinery of their own - what this
/// pins down is that the scenario is looked up under the uuid of the node that *has* the medium,
/// not under the uuid of the reference standing in for it. Were it the latter, a multipass
/// amplifier would silently run passive on every pass but the first.
///
/// Analyzed as an energy flow, like the reference node's own example
/// (`examples/reference_test.rs`): a reference chained in a straight line is a statement about
/// how often the light passes a component, not about where that component is - which is exactly
/// what an energy analysis asks. Sending rays through it instead would need the beam folded back
/// onto the head by real mirrors, since the head keeps the one position it was placed at.
#[test]
fn passing_the_same_amplifier_again_amplifies_again() -> OpmResult<()> {
    let passes = 3;
    let gain = 2.0;
    let mut model = NodeGroup::default();
    let source = model.add_node(SourcePort::default())?;
    let head = model.add_node(Lens::default())?;
    model.connect_nodes(source, "output_1", head, "input_1", millimeter!(20.0))?;
    let mut scenario = PumpScenario::new("full power");
    scenario.set_gain_model(head, GainModel::Const(ConstGain::new(gain)?));

    let mut upstream = head;
    for _ in 1..passes {
        let further_pass = model.add_node(NodeReference::from_node(&model.node(head)?)?)?;
        model.connect_nodes(
            upstream,
            "output_1",
            further_pass,
            "input_1",
            millimeter!(20.0),
        )?;
        upstream = further_pass;
    }
    let meter = model.add_node(EnergyMeter::default())?;
    model.connect_nodes(upstream, "output_1", meter, "input_1", millimeter!(20.0))?;

    assert_relative_eq!(
        metered_energy_of_energy_flow(&mut model, source, scenario)?,
        gain.powi(passes),
        epsilon = 1e-9
    );
    Ok(())
}
/// A folded double pass: a mirror sends the beam back through the very same head, and the rays
/// leave with the gain applied twice.
///
/// The ray trace counterpart of [`passing_the_same_amplifier_again_amplifies_again`], and the
/// one that pins down the geometry as well as the bookkeeping: here the second pass really
/// traverses the medium a second time, entering it through the surface the first pass left by.
/// The head is therefore reached as an *inverted* [`NodeReference`], which is what turns its
/// ports around - it is entered through the port it normally leaves by, exactly as
/// `examples/lens_inverse.rs` builds the same fold.
///
/// The passive run is measured first. Both passes are lossless without a scenario, so anything
/// the second measurement shows above 1 J came from the operating point rather than from the
/// fold - without that baseline a mirror quietly swallowing rays would be indistinguishable
/// from an amplifier that only ran once.
#[test]
fn a_mirror_folding_the_beam_back_amplifies_on_both_passes() -> OpmResult<()> {
    let gain = 2.0;
    let mut model = NodeGroup::default();
    let source = model.add_node(SourcePort::default())?;
    let head = model.add_node(lossless_lens()?)?;
    // Tilted, so the returning beam is separated from the incoming one instead of running back
    // into the source - which is what a real double pass does too.
    let fold = model.add_node(ThinMirror::new("fold").with_tilt(degree!(2.0, 0.0, 0.0))?)?;
    let mut second_pass = NodeReference::from_node(&model.node(head)?)?;
    second_pass.set_inverted(true)?;
    let second_pass = model.add_node(second_pass)?;
    let meter = model.add_node(EnergyMeter::default())?;
    model.connect_nodes(source, "output_1", head, "input_1", millimeter!(30.0))?;
    model.connect_nodes(head, "output_1", fold, "input_1", millimeter!(50.0))?;
    model.connect_nodes(fold, "output_1", second_pass, "output_1", millimeter!(50.0))?;
    model.connect_nodes(second_pass, "input_1", meter, "input_1", millimeter!(30.0))?;

    assert_relative_eq!(
        metered_energy_of(&mut model, source, PumpScenario::new("cold"))?,
        1.0,
        epsilon = 1e-9
    );
    let mut scenario = PumpScenario::new("full power");
    scenario.set_gain_model(head, GainModel::Const(ConstGain::new(gain)?));
    assert_relative_eq!(
        metered_energy_of(&mut model, source, scenario)?,
        gain * gain,
        epsilon = 1e-9
    );
    Ok(())
}
/// The reflectivity both faces of the amplifier head in the ghost focus test carry.
///
/// An uncoated glass surface at normal incidence, which is what makes the ghost paths below
/// exist in the first place.
const GHOST_REFLECTIVITY: f64 = 0.04;
/// Run a ghost focus analysis on an amplifier head reflecting [`GHOST_REFLECTIVITY`] at both
/// faces, and return the energy accumulated at each bounce level.
///
/// The head is plane on both sides, so every reflection runs straight back the way it came and
/// the ghost paths are the ones written out in
/// [`ghost_reflections_are_amplified_on_every_pass_through_the_medium`] - no focusing, no
/// walk-off, nothing to obscure the energy bookkeeping.
///
/// # Arguments
///
/// * `model` - how the head amplifies. [`GainModel::None`] makes it a passive lens.
/// * `pump` - how its medium is pumped, which only a model reading the inversion cares about.
/// * `max_bounces` - how many reflections the analysis follows.
///
/// # Returns
///
/// The total energy of all ray bundles accumulated at bounce 0, 1, ... in joule.
///
/// # Errors
///
/// Returns an error if the model cannot be built or the analysis fails.
fn ghost_energies_per_bounce(
    gain_model: GainModel,
    pump: PumpSource,
    max_bounces: usize,
) -> OpmResult<Vec<f64>> {
    Ok(ghost_run(amplifier_head()?, gain_model, pump, max_bounces)?.0)
}
/// A source, the given head with both faces reflecting [`GHOST_REFLECTIVITY`], and an energy meter
/// in a row.
///
/// # Returns
///
/// The scenery, and the ids of the source and of the head in it.
fn ghost_scenery(mut head: Lens) -> OpmResult<(NodeGroup, Uuid, Uuid)> {
    for face in [Extruded::FRONT, Extruded::REAR] {
        head.set_coating(
            face,
            &CoatingConstantR::new(percent!(GHOST_REFLECTIVITY * 100.0))?.into(),
        )?;
    }
    let mut model = NodeGroup::default();
    let source = model.add_node(SourcePort::default())?;
    let head = model.add_node(head)?;
    let meter = model.add_node(EnergyMeter::default())?;
    model.connect_nodes(source, "output_1", head, "input_1", millimeter!(30.0))?;
    model.connect_nodes(head, "output_1", meter, "input_1", millimeter!(30.0))?;
    Ok((model, source, head))
}
/// Run [`ghost_energies_per_bounce`] with the given head, and also return the inversion the
/// analysis leaves in it.
fn ghost_run(
    head: Lens,
    gain_model: GainModel,
    pump: PumpSource,
    max_bounces: usize,
) -> OpmResult<(Vec<f64>, Option<Inversion>)> {
    let (mut model, source, head) = ghost_scenery(head)?;
    let mut config = GhostFocusConfig::default();
    config.set_max_bounces(max_bounces);
    config.map_source(
        source,
        round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
    );
    config.set_active_pump_scenario(Some(scenario_with_model(head, gain_model, pump)));

    let analyzer = GhostFocusAnalyzer::new(config);
    analyzer.analyze(&mut model)?;
    let energies = model
        .accumulated_rays()
        .iter()
        .map(|bundles| {
            bundles
                .values()
                .map(|rays| rays.total_energy().value)
                .sum::<f64>()
        })
        .collect();
    let head = model.node(head)?;
    let inversion = head
        .node_attr()
        .runtime_geometry()
        .and_then(|geometry| geometry.kind().as_body()?.inversion().cloned());
    Ok((energies, inversion))
}
/// The small-signal gain of the [`spectral_head`] along its axis.
const SPECTRAL_GAIN: f64 = 5.0;
/// A plane-parallel head of [`HEAD_THICKNESS`] whose dopant emits and reabsorbs alike at every
/// wavelength, and the model that depletes it, pumped to [`SPECTRAL_GAIN`].
fn spectral_head() -> OpmResult<(Lens, GainModel)> {
    let plane = millimeter!(f64::INFINITY);
    let head = Lens::new(
        "spectral head",
        plane,
        plane,
        millimeter!(HEAD_THICKNESS),
        flat(3e-19, 2e-20, 3e19)?,
    )?;
    let level = InversionLevel::AxialGain(SPECTRAL_GAIN);
    let model = SpectralGain::new(level, Some(nanometer!(1000.0)), (8, 8, 8))?;
    Ok((head, model.into()))
}
/// Every kind of node that encloses a medium reports on its inversion if the model computes with an
/// absolute population. A passive node and the models that know no such population report nothing.
#[test]
fn only_an_absolute_population_is_reported() -> OpmResult<()> {
    let material = || flat(3e-19, 2e-20, 3e19);
    let plane = millimeter!(f64::INFINITY);
    let thickness = millimeter!(HEAD_THICKNESS);
    let nodes: [Box<dyn Analyzable>; 3] = [
        Box::new(Lens::new("lens", plane, plane, thickness, material()?)?),
        Box::new(CylindricLens::new(
            "cylindric lens",
            plane,
            plane,
            thickness,
            material()?,
        )?),
        Box::new(Wedge::new("wedge", thickness, degree!(1.0), material()?)?),
    ];
    let (_, spectral) = spectral_head()?;
    let small_signal = MonochromaticSmallSignalGain::new(head_gain_coefficient())?;
    for mut node in nodes {
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        for (model, reports) in [
            (GainModel::None, false),
            (GainModel::Const(ConstGain::new(2.0)?), false),
            (small_signal.into(), false),
            (spectral, true),
        ] {
            let mut config = RayTraceConfig::default();
            let scenario = scenario_with_model(node.node_attr().uuid(), model, PumpSource::Const);
            config.set_active_pump_scenario(Some(scenario));
            node.reset_data();
            node.prepare_volume(&config)?;
            let report = node.node_report("uuid", AnalyzerKind::RayTrace)?;
            let what = format!("{} with the gain model {model}: {report:?}", node.name());
            match report {
                NodeReportResult::Report(report) => {
                    assert!(reports, "{what}");
                    assert_eq!(report.name(), node.name());
                    assert_eq!(report.node_type(), node.node_type());
                    assert_eq!(report.uuid(), "uuid");
                }
                NodeReportResult::None => assert!(!reports, "{what}"),
                NodeReportResult::Incompatible(_) => panic!("{what}"),
            }
        }
    }
    Ok(())
}
/// A ghost gains as if the main beam had not depleted the medium, however strong the main beam is.
///
/// The analysis follows the light by its reflections, not by time, so it does not know what the
/// main beam has left when a ghost arrives. The inversion the pump left gives the largest gain the
/// ghost can find. Each further reflection therefore multiplies the energy by `R·G₀`, starting from
/// the main beam behind the medium, and the front face adds its own reflection `R` to bounce 1. Some
/// tens of roundings of 1.1·10⁻¹⁶ make 10⁻¹².
#[test]
fn ghosts_gain_as_before_the_main_beam() -> OpmResult<()> {
    let (head, model) = spectral_head()?;
    let (energies, _) = ghost_run(head, model, PumpSource::Const, 3)?;
    let (r, main) = (GHOST_REFLECTIVITY, energies[0]);
    let t = 1.0 - r;
    assert!(
        main < 0.5 * t * SPECTRAL_GAIN * t,
        "the main beam does not deplete the medium: {main} J"
    );
    let per_bounce = r * SPECTRAL_GAIN;
    let expected = [
        main,
        main.mul_add(per_bounce, r),
        main * per_bounce.powi(2),
        main * per_bounce.powi(3),
    ];
    assert_eq!(energies.len(), expected.len());
    for (energy, expected) in energies.iter().zip(&expected) {
        assert_relative_eq!(energy, expected, max_relative = 1e-12);
    }
    Ok(())
}
/// The ghosts leave the medium as they find it: after three bounces it holds, bit for bit, what the
/// main beam left. The main beam itself depletes it.
#[test]
fn ghosts_do_not_deplete_the_medium() -> OpmResult<()> {
    let inversion_after = |max_bounces: usize, depletion: bool| -> OpmResult<Option<Inversion>> {
        let (head, model) = spectral_head()?;
        let GainModel::SpectralGain(model) = model else {
            panic!("the spectral head runs a spectral gain");
        };
        let model = model.with_depletion(depletion).into();
        Ok(ghost_run(head, model, PumpSource::Const, max_bounces)?.1)
    };
    let left_by_the_main_beam = inversion_after(0, true)?;
    // compared without printing the hundreds of cells
    assert!(left_by_the_main_beam.is_some());
    assert!(
        left_by_the_main_beam != inversion_after(0, false)?,
        "the main beam left the medium as the pump did"
    );
    assert!(
        left_by_the_main_beam == inversion_after(3, true)?,
        "the ghosts changed the medium"
    );
    Ok(())
}
/// The node warns under its own name about a pass with too few rays, here the 7 rays of the source,
/// and only about the main beam: the ghosts do not deplete the medium.
#[test]
fn an_amplifier_warns_under_its_name_about_too_few_rays() -> OpmResult<()> {
    testing_logger::setup();
    let (head, model) = spectral_head()?;
    ghost_run(head, model, PumpSource::Const, 2)?;
    testing_logger::validate(|logs| {
        let about_rays: Vec<&str> = logs
            .iter()
            .filter(|log| log.level == log::Level::Warn && log.body.contains("rays share a cell"))
            .map(|log| log.body.as_str())
            .collect();
        assert_eq!(about_rays.len(), 1, "{about_rays:?}");
        assert!(
            about_rays[0].starts_with("amplifier 'spectral head' (lens): in pass 1, only "),
            "{about_rays:?}"
        );
    });
    Ok(())
}
/// The report of a ghost focus analysis says that the ghosts gain as if the medium were not depleted,
/// if there are ghosts and the light depletes a medium, and only then. It calls that an upper limit
/// only where the medium amplifies: one that absorbs is bleached, and a ghost may find more.
#[test]
fn a_ghost_focus_report_says_that_the_gain_of_the_ghosts_is_a_limit() -> OpmResult<()> {
    let says_so = |gain_model: GainModel, max_bounces: usize| -> OpmResult<bool> {
        let (mut model, _, head) = ghost_scenery(spectral_head()?.0)?;
        let mut config = GhostFocusConfig::default();
        config.set_max_bounces(max_bounces);
        config.set_active_pump_scenario(Some(scenario_with_model(
            head,
            gain_model,
            PumpSource::Const,
        )));
        let analyzer = GhostFocusAnalyzer::new(config);
        analyzer.analyze(&mut model)?;
        let report = analyzer.report(&model)?;
        let global = report.node_reports()[0].properties();
        let Ok(Proptype::String(text)) = global.get("Gain of the ghosts") else {
            return Ok(false);
        };
        assert!(
            text.contains("upper limit where the medium amplifies"),
            "{text}"
        );
        Ok(true)
    };
    let (_, depleting) = spectral_head()?;
    assert!(says_so(depleting, 1)?);
    assert!(!says_so(depleting, 0)?);
    let GainModel::SpectralGain(model) = depleting else {
        panic!("the spectral head runs a spectral gain");
    };
    assert!(!says_so(model.with_depletion(false).into(), 1)?);
    assert!(!says_so(GainModel::Const(ConstGain::new(2.0)?), 1)?);
    Ok(())
}
/// The main beam of a ghost focus analysis depletes the medium as in a ray trace, so both measure
/// the same energy behind it. The rays are the same, so only the rounding of their sum differs: 10⁻¹².
#[test]
fn the_main_beam_depletes_as_in_a_ray_trace() -> OpmResult<()> {
    let (head, gain_model) = spectral_head()?;
    let (energies, _) = ghost_run(head.clone(), gain_model, PumpSource::Const, 1)?;
    let (mut model, source, head) = ghost_scenery(head)?;
    let mut config = RayTraceConfig::default();
    config.map_source(
        source,
        round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
    );
    config.set_active_pump_scenario(Some(scenario_with_model(
        head,
        gain_model,
        PumpSource::Const,
    )));
    let analyzer = RayTracingAnalyzer::new(config);
    reposition_in_vacuum(&mut model)?;
    analyzer.analyze(&mut model)?;
    assert_relative_eq!(
        metered_energy(&analyzer.report(&model)?)?,
        energies[0],
        max_relative = 1e-12
    );
    Ok(())
}
/// A ray of the main beam depletes the medium also after a total reflection, which counts as a bounce
/// like the reflection of a ghost: it gains what a ray without a bounce does. The
/// turned direction is rounded: 10⁻¹².
#[test]
fn a_main_beam_after_a_total_reflection_depletes() -> OpmResult<()> {
    let glass = RefrIndexConst::new(HEAD_INDEX)?.into();
    let straight = |energy| -> OpmResult<Ray> {
        let mut ray = Ray::new(
            millimeter!(0.0, 0.0, -10.0),
            Vector3::z(),
            nanometer!(1000.0),
            energy,
        )?;
        ray.set_refractive_index(&glass)?;
        Ok(ray)
    };
    // A plane behind the ray, square to it, turned by 45° towards the ray that arrives along x.
    let mut reflected = Ray::new(
        millimeter!(0.0, 0.0, -10.0),
        Vector3::x(),
        nanometer!(1000.0),
        joule!(1.0),
    )?;
    reflected.set_refractive_index(&glass)?;
    let mirror = Isometry::new(millimeter!(0.0, 0.0, -10.0), degree!(0.0, 135.0, 0.0))?;
    let hit = Geometry::from(Face::new(SurfaceShape::Plane, mirror))
        .intersect(SurfaceGeometry::FACE, &reflected)
        .expect("the ray starts on the plane");
    let air = RefrIndexConst::new(1.0)?.into();
    reflected.refract_at(&hit, &IdealAR, Some(&air))?;
    assert_eq!(reflected.number_of_bounces(), 1);
    assert_relative_eq!(reflected.direction().z, 1.0, max_relative = 1e-12);

    let leaving = |ray: Ray| -> OpmResult<f64> {
        let (mut head, model) = spectral_head()?;
        head.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut config = GhostFocusConfig::default();
        let node_id = head.node_attr().uuid();
        config.set_active_pump_scenario(Some(scenario_with_model(
            node_id,
            model,
            PumpSource::Const,
        )));
        head.prepare_volume(&config)?;
        let incoming = LightRays::from([("input_1".into(), vec![Rays::from(ray)])]);
        let outgoing =
            AnalysisGhostFocus::analyze(&mut head, incoming, &config, &mut Vec::new(), 0)?;
        Ok(outgoing["output_1"][0].total_energy().value)
    };
    let unbounced = leaving(straight(joule!(1.0))?)?;
    assert!(unbounced < 0.5 * SPECTRAL_GAIN, "{unbounced} J");
    assert_relative_eq!(leaving(reflected)?, unbounced, max_relative = 1e-12);
    Ok(())
}
/// Every traversal of a pumped medium multiplies by the gain - the ghost paths included.
///
/// This is the case the ghost focus analysis exists for, and the one where getting the gain
/// wrong is most consequential: a ghost is dangerous because of the fluence it carries, and a
/// ghost that ran through an amplifier twice more than the main beam carries orders of magnitude
/// more of it. Counting its passes wrong understates exactly the hazard being looked for.
///
/// With both faces reflecting `R` and transmitting `T = 1 - R`, the paths up to the second
/// bounce are, written out with one `G` per traversal of the medium:
///
/// - **bounce 0** - straight through: `T·G·T`
/// - **bounce 1** - the front-face reflection, which never enters the medium at all (`R`), plus
///   the ghost that entered, reflected off the rear face and came back out (`T·G·R·G·T`)
/// - **bounce 2** - that ghost reflected once more off the front face from inside and sent
///   forward again: `T·G·R·G·R·G·T`
/// - **bounce 3** - reflected once more off the rear face and sent back: `T·G·R·G·R·G·R·G·T`.
///   A ghost of an earlier pass does not come back: every ghost runs exactly once.
///
/// The same formulas with `G = 1` describe the passive head, which is checked first: it pins
/// down the reflection bookkeeping itself, so the pumped run can only differ by the gain.
#[test]
fn ghost_reflections_are_amplified_on_every_pass_through_the_medium() -> OpmResult<()> {
    let r = GHOST_REFLECTIVITY;
    let t = 1.0 - r;
    // The powers of `g` are the number of times each path crosses the medium - which is the
    // whole assertion here, so they are spelled out rather than folded into an exponent.
    let expected_energies = |g: f64| {
        let straight_through = t * g * t;
        let front_face_reflection = r;
        let ghost_off_the_rear_face = t * g * r * g * t;
        let ghost_reflected_once_more = t * g * r * g * r * g * t;
        let ghost_reflected_twice_more = t * g * r * g * r * g * r * g * t;
        [
            straight_through,
            front_face_reflection + ghost_off_the_rear_face,
            ghost_reflected_once_more,
            ghost_reflected_twice_more,
        ]
    };
    for gain in [1.0, 2.0, 3.0] {
        let measured = ghost_energies_per_bounce(
            GainModel::Const(ConstGain::new(gain)?),
            PumpSource::Unpumped,
            3,
        )?;
        let expected = expected_energies(gain);
        assert_eq!(
            measured.len(),
            expected.len(),
            "expected one energy per bounce level up to the third"
        );
        for (bounce, (measured, expected)) in measured.iter().zip(expected.iter()).enumerate() {
            assert_relative_eq!(measured, expected, epsilon = 1e-9);
            assert!(
                *measured > 0.0,
                "bounce {bounce} carries no energy at all with a gain of {gain}"
            );
        }
    }
    Ok(())
}
/// A ghost focus analysis traverses the very same medium and has to amplify there too.
///
/// It reaches the volume through an entry point of its own
/// ([`OpticNodeExt::unified_analyze_volume_node_ghost_focus`]), so "the ray trace amplifies" says
/// nothing about it: a stray reflection running through a pumped head picks up its gain like any
/// other pass, and reporting it as if it did not is exactly the error that analysis exists to
/// catch.
#[test]
fn a_scenario_amplifies_a_ghost_focus_pass() -> OpmResult<()> {
    let mut lens = placed_lens()?;
    let mut config = GhostFocusConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_gain(lens.node_attr().uuid(), 2.5)?));
    lens.prepare_volume(&config)?;
    let rays = Rays::new_uniform_collimated(
        nanometer!(1053.0),
        joule!(1.0),
        &crate::distributions::position::Hexapolar::new(millimeter!(1.0), 1)?,
    )?;
    let energy_before = rays.total_energy();
    let incoming = LightRays::from([("input_1".into(), vec![rays])]);
    let outgoing = AnalysisGhostFocus::analyze(&mut lens, incoming, &config, &mut Vec::new(), 0)?;
    let energy_after: uom::si::f64::Energy = outgoing
        .get("output_1")
        .ok_or_else(|| OpossumError::Analysis("expected rays at the output port".into()))?
        .iter()
        .map(Rays::total_energy)
        .sum();
    assert_abs_diff_eq!((energy_after / energy_before).value, 2.5, epsilon = 1e-12);
    Ok(())
}
/// The acceptance test of the small signal stage: a real amplifier head against a hand
/// calculation.
///
/// A plane-parallel head of 10 mm, uniformly pumped to g₀ = 0.5 / cm, amplifies a collimated
/// bundle by `exp(0.5) ≈ 1.6487`. Nothing about the number is hard coded - it is worked out from
/// the formula in [`single_pass_gain`], so the test states the physics rather than a
/// measurement.
#[test]
fn a_small_signal_scenario_amplifies_by_exp_of_the_path() -> OpmResult<()> {
    let mut head = amplifier_head()?;
    head.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let node_id = head.node_attr().uuid();
    // Passive without a scenario, so the two runs differ by nothing but the operating point.
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &RayTraceConfig::default())?,
        1.0,
        epsilon = 1e-9
    );
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_small_signal(node_id)?));
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &config)?,
        single_pass_gain(),
        epsilon = 1e-9
    );
    Ok(())
}
/// `prepare_volume` always uses the current node position, not a body cached at an earlier one.
///
/// This is the regression test for the bug commit `b1f766b8` identified but incompletely fixed.
/// The body was once kept apart from the surfaces and built when the node was loaded
/// (`after_deserialization_hook`), at the origin, because `calc_node_positions` had not run
/// yet; `prepare_volume` then reused that stale body for all subsequent runs. A head placed
/// anywhere but the origin had its inversion field laid out at the wrong coordinates, so
/// `gain_exponent_at` found no inversion for any real ray and returned exactly `0.0`, giving a
/// gain factor of `1.0`.
///
/// After the fix: `prepare_volume` always installs the geometry anew at the current position,
/// so the inversion and the sampling frame are always consistent with the node's actual position.
#[test]
fn prepare_volume_uses_current_position_not_a_cached_body() -> OpmResult<()> {
    let mut head = amplifier_head()?;
    // Start with the head at identity.
    head.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let node_id = head.node_attr().uuid();

    // Seed a body at the current (identity) position, as loading the node used to.
    let identity_body = placed_geometry(&head)?;
    head.node_attr_mut().set_runtime_geometry(identity_body);

    // Move the head 500 mm along z — what `calc_node_positions` does after deserialization.
    head.set_positioning(NodePositioning::Absolute(Isometry::new(
        millimeter!(0.0, 0.0, 500.0),
        degree!(0.0, 0.0, 0.0),
    )?))?;
    // Simulate `reset_data`, which clears only the inversion.
    if let Some(body) = head
        .node_attr_mut()
        .runtime_geometry_mut()
        .and_then(|geometry| geometry.kind_mut().as_body_mut())
    {
        *body.inversion_mut() = None;
    }

    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_small_signal(node_id)?));

    // `traced_energy_ratio` calls `prepare_volume`, which rebuilds the body at 500 mm; a reused
    // identity body would find no inversion at the real position and give a factor of `1.0`.
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &config)?,
        single_pass_gain(),
        epsilon = 1e-9
    );
    Ok(())
}
/// An inverted, decentered and tilted biconvex lens, with its anchor, the vertex of its rear
/// face, placed 20 mm along z.
///
/// # Errors
///
/// Returns an error if the lens cannot be built or placed.
fn inverted_aligned_lens() -> OpmResult<Lens> {
    let mut lens = Lens::new(
        "head",
        millimeter!(80.0),
        millimeter!(-120.0),
        millimeter!(8.0),
        RefrIndexConst::new(HEAD_INDEX)?,
    )?;
    lens.set_inverted(true)?;
    lens.set_positioning(NodePositioning::Absolute(Isometry::new(
        millimeter!(0.0, 0.0, 20.0),
        degree!(0.0, 0.0, 0.0),
    )?))?;
    lens.set_alignment(millimeter!(1.0, -2.0, 0.0), degree!(3.0, -2.0, 0.0))?;
    Ok(lens)
}
/// A collimated bundle of 19 rays (1 J in total) coming from −z and travelling along +z, into an
/// inverted node through its anchor (see [`OpticNodeExt::anchor_frame`]).
///
/// # Errors
///
/// Returns an error if the bundle cannot be built.
fn bundle_into_the_anchor() -> OpmResult<Rays> {
    Ok(Rays::new_uniform_collimated(
        nanometer!(1053.0),
        joule!(1.0),
        &crate::distributions::position::Hexapolar::new(millimeter!(5.0), 2)?,
    )?
    .transformed_by_iso(&Isometry::new_along_z(millimeter!(-20.0))?))
}
/// The largest energy of a single ray in the bundle, in joule.
fn largest_energy(rays: &Rays) -> f64 {
    rays.iter()
        .map(|ray| ray.energy().value)
        .fold(0.0, f64::max)
}
/// Assert that every one of the given number of rays left the medium valid and with more energy
/// than any of them entered with.
fn assert_every_ray_gained(rays: &Rays, ray_count: usize, entering_energy: f64) {
    let valid: Vec<_> = rays.iter().filter(|ray| ray.valid()).collect();
    assert_eq!(valid.len(), ray_count, "every ray has to pass the medium");
    for (index, ray) in valid.iter().enumerate() {
        assert!(
            ray.energy().value > entering_energy,
            "ray {index} left the medium with {} J, not more than the {entering_energy} J \
                 a ray entered with",
            ray.energy().value
        );
    }
}
/// Every ray crossing an inverted, curved amplifier gains.
///
/// Regression test: on a backwards pass a ray starts on the surface it has just entered
/// through, and its chord was lost whenever rounding put that start just outside the medium.
#[test]
fn every_ray_through_an_inverted_curved_amplifier_gains() -> OpmResult<()> {
    let mut lens = inverted_aligned_lens()?;
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_small_signal(lens.node_attr().uuid())?));
    lens.prepare_volume(&config)?;
    let (in_port, out_port) = single_io_port_names(&lens)?;
    let rays = bundle_into_the_anchor()?;
    let (ray_count, entering_energy) = (rays.nr_of_rays(true), largest_energy(&rays));
    let incoming = LightResult::from([(in_port, LightData::Geometric(rays))]);
    let outgoing = AnalysisRayTrace::analyze(&mut lens, incoming, &config)?;
    let Some(LightData::Geometric(rays)) = outgoing.get(&out_port) else {
        panic!("expected ray data at the output port");
    };
    assert_every_ray_gained(rays, ray_count, entering_energy);
    Ok(())
}
/// The ghost focus variant of [`every_ray_through_an_inverted_curved_amplifier_gains`]: a ghost
/// running back through the medium starts on a surface of it just the same.
#[test]
fn every_ghost_focus_ray_through_an_inverted_curved_amplifier_gains() -> OpmResult<()> {
    let mut lens = inverted_aligned_lens()?;
    let mut config = GhostFocusConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_small_signal(lens.node_attr().uuid())?));
    lens.prepare_volume(&config)?;
    let (in_port, out_port) = single_io_port_names(&lens)?;
    let rays = bundle_into_the_anchor()?;
    let (ray_count, entering_energy) = (rays.nr_of_rays(true), largest_energy(&rays));
    let incoming = LightRays::from([(in_port, vec![rays])]);
    let outgoing = AnalysisGhostFocus::analyze(&mut lens, incoming, &config, &mut Vec::new(), 0)?;
    let Some([rays, ..]) = outgoing.get(&out_port).map(Vec::as_slice) else {
        panic!("expected rays at the output port");
    };
    assert_every_ray_gained(rays, ray_count, entering_energy);
    Ok(())
}
/// Every ray through the inverted, curved amplifier gains exactly `exp(g₀·L)`, where `L` is the
/// straight path between the two points it was refracted at.
///
/// The medium is pumped uniformly, so the factor follows from each ray's own path alone. This
/// checks the values recorded in [`an_inverted_aligned_lens_amplifies_as_recorded`] without
/// relying on them.
#[test]
fn every_ray_gains_exp_of_its_path_between_the_refractions() -> OpmResult<()> {
    let mut lens = inverted_aligned_lens()?;
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_small_signal(lens.node_attr().uuid())?));
    lens.prepare_volume(&config)?;
    let (in_port, out_port) = single_io_port_names(&lens)?;
    let rays = bundle_into_the_anchor()?;
    let (ray_count, entering_energy) = (rays.nr_of_rays(true), largest_energy(&rays));
    let incoming = LightResult::from([(in_port, LightData::Geometric(rays))]);
    let outgoing = AnalysisRayTrace::analyze(&mut lens, incoming, &config)?;
    let Some(LightData::Geometric(rays)) = outgoing.get(&out_port) else {
        panic!("expected ray data at the output port");
    };
    assert_eq!(rays.nr_of_rays(true), ray_count);
    let mismatches: Vec<String> = rays
        .iter()
        .enumerate()
        .filter_map(|(index, ray)| {
            // The last two positions are where the ray entered and where it left the medium.
            let positions = ray.position_history_with_current();
            let point = |row: usize| {
                nalgebra::Point3::new(
                    positions[(row, 0)],
                    positions[(row, 1)],
                    positions[(row, 2)],
                )
            };
            let last = positions.nrows() - 1;
            let path = crate::utils::math_utils::distance_3d_point(&point(last - 1), &point(last));
            let expected = entering_energy * f64::exp((head_gain_coefficient() * path).value);
            let actual = ray.energy().value;
            ((actual - expected).abs() > 1e-9 * expected)
                .then(|| format!("ray {index}: {actual} J instead of {expected} J"))
        })
        .collect();
    assert!(mismatches.is_empty(), "{mismatches:#?}");
    Ok(())
}
/// The gain an inverted, decentred and tilted biconvex lens applies, ray by ray.
///
/// A small signal model amplifies over the chord of every ray through the medium, so this pins
/// the whole way from the node's geometry to the gain - in the configuration where mixing up
/// entrance and exit or the frame of the medium would show.
#[test]
fn an_inverted_aligned_lens_amplifies_as_recorded() -> OpmResult<()> {
    let mut lens = inverted_aligned_lens()?;
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_small_signal(lens.node_attr().uuid())?));
    lens.prepare_volume(&config)?;
    let (in_port, out_port) = single_io_port_names(&lens)?;
    let incoming = LightResult::from([(in_port, LightData::Geometric(bundle_into_the_anchor()?))]);
    let outgoing = AnalysisRayTrace::analyze(&mut lens, incoming, &config)?;
    let Some(LightData::Geometric(rays)) = outgoing.get(&out_port) else {
        panic!("expected ray data at the output port");
    };
    assert_ray_bundle_snapshot(
        &ray_bundle_snapshot(rays),
        &[
            [
                -0.070_402_599_262,
                -0.183_192_649_214,
                28.038_516_896_472,
                0.009_111_566_334,
                -0.022_356_381_113,
                0.999_708_543_318,
                0.078_321_323_145,
                52.015_975_561_805,
            ],
            [
                -0.068_924_559_597,
                2.266_504_806_520,
                28.060_856_248_567,
                0.009_109_643_208,
                -0.048_170_521_670,
                0.998_797_584_720,
                0.077_636_945_797,
                51.951_940_219_061,
            ],
            [
                2.047_867_109_467,
                1.041_123_339_980,
                28.125_819_177_458,
                -0.013_205_878_612,
                -0.035_274_661_741,
                0.999_290_399_738,
                0.078_001_760_429,
                52.063_616_272_593,
            ],
            [
                2.046_311_392_892,
                -1.406_129_341_156,
                28.066_083_055_405,
                -0.013_173_955_757,
                -0.009_500_341_929,
                0.999_868_086_496,
                0.078_440_305_027,
                52.058_710_120_495,
            ],
            [
                -0.070_774_098_024,
                -2.628_557_771_260,
                27.941_293_036_303,
                0.009_150_262_343,
                0.003_428_707_377,
                0.999_952_257_193,
                0.078_511_390_472,
                51.941_913_558_506,
            ],
            [
                -2.187_423_850_765,
                -1.404_551_735_306,
                27.876_286_152_898,
                0.031_498_194_999,
                -0.009_421_565_107,
                0.999_459_402_789,
                0.078_144_435_878,
                51.830_254_353_538,
            ],
            [
                -2.187_128_602_268,
                1.043_255_630_443,
                27.936_113_589_156,
                0.031_489_430_956,
                -0.035_246_517_463,
                0.998_882_424_885,
                0.077_708_533_891,
                51.835_375_569_302,
            ],
            [
                -0.066_328_066_198,
                4.723_192_273_783,
                28.007_877_460_044,
                0.009_144_992_766,
                -0.074_138_146_762,
                0.997_206_049_070,
                0.076_468_190_943,
                51.748_887_232_467,
            ],
            [
                2.380_382_284_146,
                4.064_660_792_322,
                28.101_536_593_999,
                -0.016_703_860_604,
                -0.067_174_935_148,
                0.997_601_377_870,
                0.076_750_302_686,
                51.879_567_463_188,
            ],
            [
                4.169_654_578_681,
                2.269_719_373_388,
                28.138_176_387_137,
                -0.035_561_089_873,
                -0.048_238_324_877,
                0.998_202_621_165,
                0.077_190_616_599,
                51.972_936_997_250,
            ],
            [
                4.822_534_924_344,
                -0.179_593_098_596,
                28.107_976_482_184,
                -0.042_417_060_896,
                -0.022_422_364_500,
                0.998_848_352_111,
                0.077_671_962_256,
                52.003_853_034_021,
            ],
            [
                4.165_259_273_599,
                -2.626_856_489_992,
                28.018_961_749_546,
                -0.035_473_565_014,
                0.003_382_818_977,
                0.999_364_889_678,
                0.078_063_844_733,
                51.963_813_710_987,
            ],
            [
                2.374_629_485_401,
                -4.417_282_883_364,
                27.894_918_424_001,
                -0.016_586_750_679,
                0.022_310_236_121,
                0.999_613_491_839,
                0.078_258_920_911,
                51.863_453_060_056,
            ],
            [
                -0.070_043_340_061,
                -5.072_202_937_774,
                27.769_084_957_124,
                0.009_226_127_578,
                0.029_308_501_614,
                0.999_527_833_681,
                0.078_204_117_707,
                51.729_783_844_470,
            ],
            [
                -2.514_874_113_831,
                -4.416_253_560_362,
                27.675_245_428_539,
                0.035_087_579_036,
                0.022_474_893_563,
                0.999_131_493_326,
                0.077_915_663_928,
                51.598_839_342_539,
            ],
            [
                -4.305_451_265_020,
                -2.624_253_235_676,
                27.638_610_861_974,
                0.054_063_386_072,
                0.003_592_773_969,
                0.998_531_042_212,
                0.077_473_180_199,
                51.505_803_786_561,
            ],
            [
                -4.961_515_982_882,
                -0.175_299_706_162,
                27.668_996_388_501,
                0.061_025_332_025,
                -0.022_298_302_016,
                0.997_887_115_148,
                0.076_996_006_728,
                51.475_485_992_735,
            ],
            [
                -4.306_119_837_390,
                2.274_545_760_174,
                27.758_191_519_616,
                0.054_069_233_331,
                -0.048_233_086_322,
                0.997_371_589_424,
                0.076_610_466_331,
                51.515_789_591_690,
            ],
            [
                -2.514_185_253_566,
                4.067_913_200_066,
                27.882_229_618_217,
                0.035_063_845_979,
                -0.067_214_991_423,
                0.997_122_194_936,
                0.076_417_560_002,
                51.615_816_270_886,
            ],
        ],
    );
    Ok(())
}
/// A new thickness takes effect in the next analysis even if nobody refreshed the node's
/// surfaces: the medium the gain acts in and the surfaces the rays cross are the same.
#[test]
fn prepare_volume_follows_a_changed_thickness() -> OpmResult<()> {
    let mut head = amplifier_head()?;
    head.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let thickness = millimeter!(2.0 * HEAD_THICKNESS);
    head.node_attr_mut()
        .set_property("center thickness", thickness.into())?;
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_small_signal(head.node_attr().uuid())?));
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &config)?,
        f64::exp((head_gain_coefficient() * thickness).value),
        epsilon = 1e-9
    );
    assert_abs_diff_eq!(
        head.effective_surface_iso("output_1")?
            .translation()
            .z
            .value,
        thickness.value,
        epsilon = 1e-15
    );
    Ok(())
}
/// The two halves of an operating point really are independent.
///
/// A gain model that reads the medium finds nothing there if nobody pumped it, and a medium
/// nobody pumped must come out exactly as passive as it went in - not "almost", and not with the
/// model's own parameters leaking into the result.
#[test]
fn a_small_signal_head_is_passive_without_a_pump() -> OpmResult<()> {
    let mut head = amplifier_head()?;
    head.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_model(
        head.node_attr().uuid(),
        // A model that would amplify given a pump: the point is that no pump leaves it passive.
        GainModel::MonochromaticSmallSignalGain(MonochromaticSmallSignalGain::new(
            head_gain_coefficient(),
        )?),
        PumpSource::Unpumped,
    )));
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &config)?,
        1.0,
        epsilon = 1e-12
    );
    Ok(())
}
/// An energy flow analysis has no rays and therefore no path to integrate the gain along.
///
/// It says so instead of guessing: silently amplifying by nothing would report a pumped chain as
/// passive, and silently picking some path length would invent a number nobody stated.
#[test]
fn an_energy_flow_refuses_a_path_dependent_model() -> OpmResult<()> {
    let mut head = amplifier_head()?;
    head.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let mut config = EnergyConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_small_signal(head.node_attr().uuid())?));
    head.prepare_volume(&config)?;
    let incoming =
        LightResult::from([("input_1".into(), LightData::Energy(create_he_ne_spec(1.0)?))]);
    let result = AnalysisEnergy::analyze(&mut head, incoming, &config);
    assert!(
        result.is_err(),
        "an energy flow analysis must not silently evaluate a path dependent gain"
    );
    Ok(())
}
/// A folded double pass through a pumped medium amplifies on both passes.
///
/// The small signal counterpart of
/// [`a_mirror_folding_the_beam_back_amplifies_on_both_passes`], and the test that pins down the
/// march through an **inverted** node: the returning beam enters the head through the face the
/// first pass left by. The body is geometry and keeps its physical orientation either way, so
/// the march has to work in both directions.
///
/// The two passes do **not** gain the same amount, and that is the point. The fold mirror is
/// tilted by [`FOLD_TILT`], so it sends the beam back at twice that angle and the second pass
/// crosses the medium obliquely - over a chord longer by `1/cos` of the refracted angle. A
/// constant gain is blind to this; a path dependent one must not be, so the expectation is
/// built from the two angles rather than from twice the same factor.
#[test]
fn a_folded_double_pass_amplifies_small_signal_on_both_passes() -> OpmResult<()> {
    let mut model = NodeGroup::default();
    let source = model.add_node(SourcePort::default())?;
    let head = model.add_node(amplifier_head()?)?;
    let fold = model.add_node(ThinMirror::new("fold").with_tilt(degree!(FOLD_TILT, 0.0, 0.0))?)?;
    let mut second_pass = NodeReference::from_node(&model.node(head)?)?;
    second_pass.set_inverted(true)?;
    let second_pass = model.add_node(second_pass)?;
    let meter = model.add_node(EnergyMeter::default())?;
    model.connect_nodes(source, "output_1", head, "input_1", millimeter!(30.0))?;
    model.connect_nodes(head, "output_1", fold, "input_1", millimeter!(50.0))?;
    model.connect_nodes(fold, "output_1", second_pass, "output_1", millimeter!(50.0))?;
    model.connect_nodes(second_pass, "input_1", meter, "input_1", millimeter!(30.0))?;

    // The passive baseline first: both passes are lossless without a scenario, so anything the
    // pumped run shows above 1 J came from the operating point rather than from the fold.
    assert_relative_eq!(
        metered_energy_of(&mut model, source, PumpScenario::new("cold"))?,
        1.0,
        epsilon = 1e-9
    );
    assert_relative_eq!(
        metered_energy_of(&mut model, source, scenario_with_small_signal(head)?)?,
        single_pass_gain() * gain_at_angle(2.0 * FOLD_TILT),
        epsilon = 1e-9
    );
    Ok(())
}
/// A multipass amplifier extracts, pass after pass, what the solution of Frantz and Nodvik gives for
/// the gain the last pass and the decay since then left, and the gain falls from pass to pass.
///
/// Mirrors fold 1 J back and forth through the head, and every further pass runs through a
/// [`NodeReference`] to it, so the passes have to share one medium. One cell covers the 40 mm × 40 mm
/// across the head, so the fluence is 1/16 J/cm² wherever the rays run.
///
/// From one pass to the next, the light travels 10 mm in the head of the index 1.5 and 40 mm outside
/// of it, for 55 mm/c = 183 ps. The excited ions live for 5 ns only, so that 4 % of them decay on the
/// way. They absorb again: with none excited, the exponent would be −σ_a·N·L = −0.6.
///
/// Each pass errs by at most half the fluence step of 10⁻³, and passes on what it errs without
/// amplifying it: 2·10⁻³ after four. The mirrors turn the beam by 1°, or 0.7° in the head, which
/// lengthens a path and its exponent by up to 3·10⁻⁴ and changes the decay by less: 3·10⁻³ in all.
#[test]
fn each_pass_of_a_multipass_amplifier_finds_less_gain() -> OpmResult<()> {
    let energy_behind = |passes: usize| -> OpmResult<f64> {
        let (mut head, _) = spectral_head()?;
        let mut material = flat(3e-19, 2e-20, 3e19)?;
        let ions = material.spectroscopic.expect("the medium amplifies");
        material.spectroscopic = Some(SpectroscopicProperties::new(
            ions.emission_cross_section().clone(),
            ions.absorption_cross_section().clone(),
            ions.dopant_density(),
            Time::new::<nanosecond>(5.0),
        )?);
        head.set_property(MATERIAL, material.into())?;
        head.set_optic_shape(RectangleShape::new(millimeter!(40.0), millimeter!(40.0))?)?;
        let level = InversionLevel::AxialGain(SPECTRAL_GAIN);
        let gain_model = SpectralGain::new(level, Some(nanometer!(1000.0)), (1, 1, 8))?
            .with_fluence_step(1e-3)?;
        let mut model = NodeGroup::default();
        let source = model.add_node(SourcePort::default())?;
        let head = model.add_node(head)?;
        model.connect_nodes(source, "output_1", head, "input_1", millimeter!(20.0))?;
        let mut last = (head, "output_1");
        for nth in 1..passes {
            let mirror = ThinMirror::new("fold").with_tilt(degree!(0.5, 0.0, 0.0))?;
            let mirror = model.add_node(mirror)?;
            model.connect_nodes(last.0, last.1, mirror, "input_1", millimeter!(20.0))?;
            let mut further_pass = NodeReference::from_node(&model.node(head)?)?;
            let backwards = nth % 2 == 1;
            further_pass.set_inverted(backwards)?;
            let further_pass = model.add_node(further_pass)?;
            let (enter, leave) = if backwards {
                ("output_1", "input_1")
            } else {
                ("input_1", "output_1")
            };
            model.connect_nodes(mirror, "output_1", further_pass, enter, millimeter!(20.0))?;
            last = (further_pass, leave);
        }
        let meter = model.add_node(EnergyMeter::default())?;
        model.connect_nodes(last.0, last.1, meter, "input_1", millimeter!(20.0))?;
        let scenario = scenario_with_model(head, gain_model.into(), PumpSource::Const);
        metered_energy_of(&mut model, source, scenario)
    };
    // The energy that saturates the 16 cm² of the head, for the sum of the cross sections.
    let saturation = 16.0 * photon_energy(nanometer!(1000.0)).value / 3.2e-19;
    let left_after_decay = f64::exp(-55e-3 / 299_792_458.0 / 5e-9);
    let (mut energy, mut gain, mut last_factor) = (1.0_f64, SPECTRAL_GAIN, SPECTRAL_GAIN);
    for passes in 1..=4 {
        let leaving = saturation * (gain * (energy / saturation).exp_m1()).ln_1p();
        let measured = energy_behind(passes)?;
        assert_relative_eq!(measured, leaving, max_relative = 3e-3);
        let factor = leaving / energy;
        assert!(factor < last_factor - 0.1, "pass {passes} gains {factor}");
        gain *= ((energy - leaving) / saturation).exp();
        gain = ((gain.ln() + 0.6) * left_after_decay - 0.6).exp();
        (energy, last_factor) = (leaving, factor);
    }
    Ok(())
}
/// The report of a multipass amplifier lists its passes with the energies that meters in front of the
/// head and behind every pass measure, as its faces reflect nothing: also those of the passes through
/// a [`NodeReference`]. The factors of the rays round to 10⁻¹².
///
/// The first pass runs along the axis, so it finds the gain set for it. One cell covers the medium
/// across the beam, so all light finds the same inversion: each pass gains less than the small-signal
/// gain it finds, and more than the next one finds.
#[test]
fn the_passes_are_reported_with_the_energies_meters_measure() -> OpmResult<()> {
    let (mut head, _) = spectral_head()?;
    head.set_optic_shape(RectangleShape::new(millimeter!(10.0), millimeter!(10.0))?)?;
    let level = InversionLevel::AxialGain(SPECTRAL_GAIN);
    let gain_model = SpectralGain::new(level, Some(nanometer!(1000.0)), (1, 1, 8))?;
    let mut model = NodeGroup::default();
    let source = model.add_node(SourcePort::default())?;
    let meter = model.add_node(EnergyMeter::new("meter 0", Metertype::default())?)?;
    let head = model.add_node(head)?;
    model.connect_nodes(source, "output_1", meter, "input_1", millimeter!(10.0))?;
    model.connect_nodes(meter, "output_1", head, "input_1", millimeter!(10.0))?;
    let mut last = (head, "output_1");
    for nth in 1..=3 {
        let meter = EnergyMeter::new(&format!("meter {nth}"), Metertype::default())?;
        let meter = model.add_node(meter)?;
        model.connect_nodes(last.0, last.1, meter, "input_1", millimeter!(10.0))?;
        if nth == 3 {
            break;
        }
        let mirror = ThinMirror::new("fold").with_tilt(degree!(0.5, 0.0, 0.0))?;
        let mirror = model.add_node(mirror)?;
        model.connect_nodes(meter, "output_1", mirror, "input_1", millimeter!(10.0))?;
        let mut further_pass = NodeReference::from_node(&model.node(head)?)?;
        let backwards = nth % 2 == 1;
        further_pass.set_inverted(backwards)?;
        let further_pass = model.add_node(further_pass)?;
        let (enter, leave) = if backwards {
            ("output_1", "input_1")
        } else {
            ("input_1", "output_1")
        };
        model.connect_nodes(mirror, "output_1", further_pass, enter, millimeter!(20.0))?;
        last = (further_pass, leave);
    }
    let mut config = RayTraceConfig::default();
    config.map_source(
        source,
        round_collimated_ray_builder(millimeter!(2.0), joule!(0.05), 6)?,
    );
    config.set_active_pump_scenario(Some(scenario_with_model(
        head,
        gain_model.into(),
        PumpSource::Const,
    )));
    let analyzer = RayTracingAnalyzer::new(config);
    reposition_in_vacuum(&mut model)?;
    analyzer.analyze(&mut model)?;
    let report = analyzer.report(&model)?;
    let property = |node: &str, name: &str| -> OpmResult<Proptype> {
        let mut reports = report.node_reports().iter();
        let report = reports
            .find(|report| report.name() == node)
            .ok_or_else(|| OpossumError::Other(format!("no report of '{node}'")))?;
        report.properties().get(name).cloned()
    };
    let measured = |nth: usize| -> OpmResult<f64> {
        let energy = property(&format!("meter {nth}"), "Energy")?;
        Ok(energy.as_f64().expect("a meter reports an energy"))
    };
    let Proptype::AmplifierPasses(reported) = property("spectral head", "Passes")? else {
        panic!("the passes are reported as something else");
    };
    assert_eq!(reported.passes.len(), 3);
    let mut found = SPECTRAL_GAIN;
    for (nth, pass) in reported.passes.iter().enumerate() {
        assert_relative_eq!(pass.energy_in.value, measured(nth)?, max_relative = 1e-12);
        assert_relative_eq!(
            pass.energy_out.value,
            measured(nth + 1)?,
            max_relative = 1e-12
        );
        let small_signal_gain = pass
            .small_signal_gain
            .expect("the light crosses the medium");
        if nth == 0 {
            assert_relative_eq!(small_signal_gain, SPECTRAL_GAIN, max_relative = 1e-12);
        } else {
            assert!(small_signal_gain < found, "{reported:?}");
        }
        let gain = pass.gain().expect("there is light");
        assert!((1.0..small_signal_gain).contains(&gain), "{reported:?}");
        found = gain;
    }
    Ok(())
}
/// Ghost paths through a pumped medium pick up the small signal gain on every traversal.
///
/// The same path algebra as
/// [`ghost_reflections_are_amplified_on_every_pass_through_the_medium`], with `G = exp(g₀·d)`
/// instead of a stated factor. Worth checking separately: the ghost focus analysis reaches the
/// volume through an entry point of its own, and a reflected ray crosses the medium in the
/// opposite direction, which is exactly where a march that assumed a direction would break.
#[test]
fn small_signal_ghost_reflections_are_amplified_on_every_pass() -> OpmResult<()> {
    let r = GHOST_REFLECTIVITY;
    let t = 1.0 - r;
    let g = single_pass_gain();
    let expected = [t * g * t, r + t * g * r * g * t, t * g * r * g * r * g * t];
    let measured = ghost_energies_per_bounce(
        GainModel::MonochromaticSmallSignalGain(MonochromaticSmallSignalGain::new(
            head_gain_coefficient(),
        )?),
        PumpSource::Const,
        2,
    )?;
    assert_eq!(measured.len(), expected.len());
    for (bounce, (measured, expected)) in measured.iter().zip(expected.iter()).enumerate() {
        assert_relative_eq!(measured, expected, epsilon = 1e-6);
        assert!(*measured > 0.0, "bounce {bounce} carries no energy at all");
    }
    Ok(())
}
/// A node declares an [`OPTIC_SHAPE`] that bounds a region exactly when its geometry ends
/// sideways or records within a window, and the geometry it installs has exactly that window.
/// The dummy starts with an open optic shape and neither ends sideways nor has a window.
///
/// The extent of a component is stated by the property, decides the hits through the geometry
/// each surface is a face of, and bounds the medium through the same geometry; all three have to
/// agree, or rays would hit a component of one size while the medium has another.
#[test]
fn a_declared_optic_shape_bounds_every_installed_surface() -> OpmResult<()> {
    // A point a kilometer off the axis: no component reaches that far.
    let far = millimeter!(1.0e6, 1.0e6, 0.0);
    for (node_type, _) in node_types() {
        let optic_ref = create_node_ref(node_type)?;
        let geometry = optic_ref.create_geometry()?;
        let window = geometry
            .as_ref()
            .and_then(|geometry| geometry.kind().window().cloned());
        let ends_sideways = geometry.as_ref().is_some_and(|geometry| {
            geometry.kind().window().is_some() || !geometry.kind().includes(FaceIndex::new(0), &far)
        });
        let bounded = matches!(
            optic_ref.node_attr().get_property(OPTIC_SHAPE),
            Ok(Proptype::OpticShape(OpticShape::Bounded(_)))
        );
        assert_eq!(
            bounded, ends_sideways,
            "node type '{node_type}' declares a bounding '{OPTIC_SHAPE}' or has a geometry \
                 that ends sideways, but not both"
        );
        assert_eq!(
            optic_ref
                .node_attr()
                .runtime_geometry()
                .and_then(|installed| installed.kind().window()),
            window.as_ref(),
            "node type '{node_type}'"
        );
    }
    Ok(())
}
/// Only what merely records light, is an idealization or has no optical function may be
/// unbounded: the detectors, the paraxial surface and the dummy accept an open optic shape,
/// every real component refuses one.
#[test]
fn only_detectors_ideal_surfaces_and_the_dummy_may_be_open() -> OpmResult<()> {
    let mut may_be_open = Vec::new();
    for (node_type, _) in node_types() {
        let mut node_attr = create_node_ref(node_type)?.node_attr().clone();
        if node_attr.get_property(OPTIC_SHAPE).is_ok()
            && node_attr
                .set_property(OPTIC_SHAPE, OpticShape::Open.into())
                .is_ok()
        {
            may_be_open.push(node_type);
        }
    }
    may_be_open.sort_unstable();
    assert_eq!(
        may_be_open,
        [
            "dummy",
            "energy meter",
            "fluence detector",
            "paraxial surface",
            "pulse monitor",
            "spectrometer",
            "spot diagram",
            "wavefront monitor",
        ]
    );
    Ok(())
}
/// Every node type with an optic shape starts out with the one stated for it: round optics in
/// the usual 1 inch mount, the bored mirror with a bore of 5 mm through its center, the cylindric
/// lens as a rectangle 20 mm across its curvature and 30 mm along its cylinder axis, gratings and
/// detectors as a 25 mm square, the dummy open.
#[test]
fn every_node_type_starts_with_its_default_optic_shape() -> OpmResult<()> {
    let round = OpticShape::from(CircleShape::new(millimeter!(12.5))?);
    let bored = OpticShape::from(Outline::new(
        CircleShape::new(millimeter!(12.5))?,
        Some(Bore::new(
            CircleShape::new(millimeter!(2.5))?,
            millimeter!(0.0, 0.0),
            degree!(0.0),
        )),
    )?);
    let square = OpticShape::from(RectangleShape::new(millimeter!(25.0), millimeter!(25.0))?);
    let cylindric = OpticShape::from(RectangleShape::new(millimeter!(20.0), millimeter!(30.0))?);
    let mut actual = Vec::new();
    for (node_type, _) in node_types() {
        let optic_ref = create_node_ref(node_type)?;
        if let Ok(Proptype::OpticShape(optic_shape)) =
            optic_ref.node_attr().get_property(OPTIC_SHAPE)
        {
            actual.push((node_type, optic_shape.clone()));
        }
    }
    actual.sort_by_key(|(node_type, _)| *node_type);
    assert_eq!(
        actual,
        [
            ("beam splitter", round.clone()),
            ("bored mirror", bored),
            ("cylindric lens", cylindric),
            ("dummy", OpticShape::Open),
            ("energy meter", square.clone()),
            ("fluence detector", square.clone()),
            ("ideal filter", round.clone()),
            ("lens", round.clone()),
            ("mirror", round.clone()),
            ("parabolic mirror", round.clone()),
            ("paraxial surface", round.clone()),
            ("pulse monitor", square.clone()),
            ("reflective grating", square.clone()),
            ("spectrometer", square.clone()),
            ("spot diagram", square.clone()),
            ("wavefront monitor", square),
            ("wedge", round),
        ]
    );
    Ok(())
}
/// Phase A: every analyzer installs a prepared medium before the first ray is traced.
///
/// The medium is installed on the node's `NodeAttr` slot rather than passed per call, so an
/// amplifier that did not get its medium prepared before the first ray would find nothing to
/// read from. This test pins down that all three analyzers honour the contract: ray trace,
/// energy flow, and ghost focus each call `prepare_volume` on every volume node they traverse.
#[test]
fn every_analyzer_prepares_the_media_it_traverses() -> OpmResult<()> {
    let make_model = || -> OpmResult<(NodeGroup, Uuid, Uuid)> {
        let mut model = NodeGroup::default();
        let source = model.add_node(SourcePort::default())?;
        let head = model.add_node(amplifier_head()?)?;
        let screen = model.add_node(SpotDiagram::default())?;
        model.connect_nodes(source, "output_1", head, "input_1", millimeter!(30.0))?;
        model.connect_nodes(head, "output_1", screen, "input_1", millimeter!(30.0))?;
        Ok((model, source, head))
    };
    let medium_is_prepared = |model: &NodeGroup, head: Uuid| -> OpmResult<bool> {
        let head_ref = model.graph().node(head)?;
        Ok(head_ref
            .node_attr()
            .runtime_geometry()
            .and_then(|geometry| geometry.kind().as_body())
            .is_some())
    };

    // Ray trace
    let (mut model, source, head) = make_model()?;
    let mut config = RayTraceConfig::default();
    config.map_source(
        source,
        round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
    );
    config.set_active_pump_scenario(Some(scenario_with_small_signal(head)?));
    RayTracingAnalyzer::new(config).analyze(&mut model)?;
    assert!(
        medium_is_prepared(&model, head)?,
        "ray trace did not prepare the medium"
    );

    // Energy flow — uses ConstGain because the energy flow analysis has no path length and
    // refuses path-dependent models; the important thing is that prepare_volume is called.
    let (mut model, source, head) = make_model()?;
    let mut config = EnergyConfig::default();
    config.map_source(
        source,
        EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
            vec![(nanometer!(1053.0), joule!(1.0))],
            nanometer!(1.0),
        )?),
    );
    config.set_active_pump_scenario(Some(scenario_with_gain(head, 2.0)?));
    EnergyAnalyzer::new(config).analyze(&mut model)?;
    assert!(
        medium_is_prepared(&model, head)?,
        "energy flow did not prepare the medium"
    );

    // Ghost focus
    let (mut model, source, head) = make_model()?;
    let mut config = GhostFocusConfig::default();
    config.map_source(
        source,
        round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
    );
    config.set_active_pump_scenario(Some(scenario_with_small_signal(head)?));
    GhostFocusAnalyzer::new(config).analyze(&mut model)?;
    assert!(
        medium_is_prepared(&model, head)?,
        "ghost focus did not prepare the medium"
    );

    Ok(())
}
/// The Lambert-Beer absorption coefficient the absorbing head's host material carries.
///
/// `α = 50 / m` over the [`HEAD_THICKNESS`] of 10 mm gives `α·d = 0.5`, so a single on-axis
/// pass transmits `exp(-0.5)`.
fn head_absorption_coefficient() -> LinearNumberDensity {
    LinearNumberDensity::new::<per_meter>(50.0)
}
/// The transmittance a single on-axis pass through the absorbing head gives: `T = exp(-α·d)`.
///
/// Worked out from the formula rather than hard coded, so the expectation states the physics.
fn single_pass_transmittance() -> f64 {
    let alpha = head_absorption_coefficient().get::<per_meter>();
    let d = millimeter!(HEAD_THICKNESS).get::<uom::si::length::meter>();
    (-alpha * d).exp()
}
/// A plane-parallel head of [`HEAD_THICKNESS`] whose host material carries the given absorption
/// model, placed at the origin so a collimated bundle crosses it straight and the chord of
/// every ray is exactly the centre thickness.
///
/// # Errors
///
/// Returns an error if the material or lens cannot be built or the head cannot be placed.
fn head_with_absorption(absorption: AbsorptionModel) -> OpmResult<Lens> {
    let plane = millimeter!(f64::INFINITY);
    let mut material = Material::new_draft(
        "absorbing glass",
        None,
        None,
        RefrIndexConst::new(HEAD_INDEX)?.into(),
    );
    material.optical.absorption = absorption;
    let mut head = Lens::new(
        "absorbing head",
        plane,
        plane,
        millimeter!(HEAD_THICKNESS),
        material,
    )?;
    head.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    Ok(head)
}
/// The [`head_with_absorption`] whose host material follows the constant Lambert-Beer law with
/// the given coefficient.
fn absorbing_head(alpha: LinearNumberDensity) -> OpmResult<Lens> {
    head_with_absorption(AbsorptionModel::new_lambert_beer_constant(alpha)?)
}
/// A host material that defines absorption attenuates the rays crossing its volume, without any
/// operating point being involved.
///
/// The counterpart of [`a_scenario_amplifies_the_rays_passing_the_medium`] for the passive,
/// material-bound half: the head is named by no scenario, so the only thing that can change the
/// energy is the absorption its own material carries.
#[test]
fn a_material_absorbs_the_rays_passing_the_medium() -> OpmResult<()> {
    let mut head = absorbing_head(head_absorption_coefficient())?;
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &RayTraceConfig::default())?,
        single_pass_transmittance(),
        epsilon = 1e-9
    );
    Ok(())
}
/// The absorption is looked up at each ray's own wavelength, so a spectral model attenuates two
/// lines differently.
///
/// A constant model could pass [`a_material_absorbs_the_rays_passing_the_medium`] while ignoring
/// the wavelength entirely; tracing two lines through a [`AbsorptionModel::LambertBeerSpectrum`]
/// with different coefficients is what pins down that `ray.wavelength()` really reaches the
/// transmittance.
#[test]
fn material_absorption_is_looked_up_per_wavelength() -> OpmResult<()> {
    // α = 100 / m at 500 nm and α = 50 / m at 1000 nm, on a grid whose points coincide with the
    // queried lines so no interpolation stands between the input and the expectation.
    let mut spectrum = Spectrum::new(micrometer!(0.5)..micrometer!(1.5), micrometer!(0.5))?;
    spectrum.set_data(vec![(0.5, 100.0), (1.0, 50.0), (1.5, 25.0)])?;
    let mut head = head_with_absorption(AbsorptionModel::from(spectrum))?;

    let d = millimeter!(HEAD_THICKNESS).get::<uom::si::length::meter>();
    let config = RayTraceConfig::default();
    // Prepare the body once; both traces reuse it. (`traced_energy_ratio` does this internally,
    // but the two-wavelength measurement calls the lower-level helper directly.)
    head.prepare_volume(&config)?;
    assert_relative_eq!(
        retraced_energy_value_at(&mut head, &config, nanometer!(1000.0))?,
        (-50.0 * d).exp(),
        epsilon = 1e-9
    );
    assert_relative_eq!(
        retraced_energy_value_at(&mut head, &config, nanometer!(500.0))?,
        (-100.0 * d).exp(),
        epsilon = 1e-9
    );
    Ok(())
}
/// Dopant gain and host-material absorption act together on the same pass through the medium.
///
/// This is the case the whole design has to allow: the amplification comes from the operating
/// point (a doped medium being pumped), the absorption from the component's own host material,
/// and the two are independent. Traced through the same head they must compose multiplicatively
/// — `G·T` — which is only true if both were applied over the one chord in the one pass.
#[test]
fn absorption_and_gain_act_together_on_one_pass() -> OpmResult<()> {
    let gain = 2.5;
    let mut head = absorbing_head(head_absorption_coefficient())?;
    let node_id = head.node_attr().uuid();

    // Absorption alone, no operating point: transmittance only.
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &RayTraceConfig::default())?,
        single_pass_transmittance(),
        epsilon = 1e-9
    );

    // The same head, now also amplifying by a constant factor: the two effects multiply.
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_gain(node_id, gain)?));
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &config)?,
        gain * single_pass_transmittance(),
        epsilon = 1e-9
    );
    Ok(())
}
/// A fixed attenuation multiplies with every gain, down to nothing: a transmittance or a gain factor
/// of zero leaves exactly no energy, also where both are zero.
///
/// The attenuation does not follow the path, so it cannot be recovered from an absorption
/// coefficient, and both zeros have an infinite logarithm. The factor `G·T` takes some ten
/// roundings of 1.1·10⁻¹⁶ each: 10⁻¹⁴.
#[test]
fn a_fixed_attenuation_multiplies_with_every_gain() -> OpmResult<()> {
    for transmittance in [0.8, 0.0] {
        let mut head =
            head_with_absorption(AbsorptionModel::new_constant_attenuation(transmittance)?)?;
        let node_id = head.node_attr().uuid();
        for (scenario, gain) in [
            (None, 1.0),
            (Some(scenario_with_gain(node_id, 2.5)?), 2.5),
            (Some(scenario_with_gain(node_id, 0.0)?), 0.0),
            (
                Some(scenario_with_small_signal(node_id)?),
                single_pass_gain(),
            ),
        ] {
            let mut config = RayTraceConfig::default();
            config.set_active_pump_scenario(scenario);
            assert_relative_eq!(
                traced_energy_ratio(&mut head, &config)?,
                gain * transmittance,
                epsilon = 0.0,
                max_relative = 1e-14
            );
        }
    }
    Ok(())
}
/// A gain too large for a floating point number is accepted where the absorption brings the net
/// factor back: only what a ray leaves with has to be finite.
///
/// The gain is e⁷²⁰, beyond the largest `f64` (e⁷⁰⁹·⁸), the transmittance e⁻⁷⁰⁰. Both exponents are
/// rounded to about 10⁻¹³ (the spacing of `f64` at 720), a few times each, and the error of their
/// sum is the relative error of the factor: 10⁻¹².
#[test]
fn absorption_brings_an_overflowing_gain_back() -> OpmResult<()> {
    let mut head = absorbing_head(LinearNumberDensity::new::<per_meter>(70_000.0))?;
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario_with_model(
        head.node_attr().uuid(),
        MonochromaticSmallSignalGain::new(reciprocal_centimeter!(720.0))?.into(),
        PumpSource::Const,
    )));
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &config)?,
        f64::exp(20.0),
        max_relative = 1e-12
    );
    Ok(())
}
/// A material whose absorption model is [`AbsorptionModel::None`] leaves the rays untouched.
///
/// The passive contract for the material-bound half: an explicitly transparent material must
/// not change the energy of a ray crossing it, exactly as no material information at all would.
#[test]
fn a_none_absorption_model_leaves_the_rays_untouched() -> OpmResult<()> {
    let mut head = head_with_absorption(AbsorptionModel::None)?;
    assert_relative_eq!(
        traced_energy_ratio(&mut head, &RayTraceConfig::default())?,
        1.0,
        epsilon = 1e-12
    );
    Ok(())
}
