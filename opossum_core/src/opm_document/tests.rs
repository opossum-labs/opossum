use super::*;
use crate::{
    analyzers::{AnalyzerType, RayTraceConfig, energy::EnergyConfig, raytrace::AnalysisRayTrace},
    core_optics::{Alignable, OpticNode, OpticRef, node_attr::HasNodeAttr},
    degree,
    gain::{ConstGain, GainModel},
    joule,
    light::{
        LightResult,
        lightdata::{
            energy_data_builder::{EnergyDataBuilder, EnergyLaserLines},
            ray_data_builder::RayDataBuilder,
        },
    },
    millimeter, nanometer,
    nodes::{
        ALIGNMENT_WAVELENGTH, BeamSplitter, Dummy, Lens, NodeReference, PositioningStop,
        ReflectiveGrating, SourcePort, ThinMirror, round_collimated_ray_builder,
    },
    opm_document::optimization::{MetricOperand, OperandMode},
    types::api_types::PositioningMark,
};
use approx::assert_relative_eq;
use uom::si::f64::Length;

#[test]
fn new() {
    let mut scenery = NodeGroup::default();
    scenery.node_attr_mut().set_name("MyTest");
    let document = OpmDocument::new(scenery);
    assert_eq!(document.scenery.node_attr().name(), "MyTest");
    assert!(document.analyzers.is_empty());
}

#[test]
fn default() {
    let document = OpmDocument::default();
    assert_eq!(document.opm_file_version, super::CURRENT_OPM_FILE_VERSION);
    assert!(document.analyzers.is_empty());
    assert!(document.pump_scenarios.is_empty());
}

#[test]
fn pump_scenario_crud() {
    let mut document = OpmDocument::default();
    let id = document.add_pump_scenario("full power");
    assert_eq!(document.pump_scenarios().len(), 1);
    assert_eq!(
        document.pump_scenario(id).map(PumpScenario::name),
        Some("full power")
    );
    assert!(document.pump_scenario(Uuid::new_v4()).is_none());

    document
        .pump_scenario_mut(id)
        .expect("the scenario just added must be there")
        .set_name("half power");
    assert_eq!(
        document.pump_scenario(id).map(PumpScenario::name),
        Some("half power")
    );

    let removed = document.remove_pump_scenario(id);
    assert_eq!(removed.as_ref().map(PumpScenario::name), Some("half power"));
    assert!(document.pump_scenarios().is_empty());
    assert!(document.remove_pump_scenario(id).is_none());

    // Restoring a scenario keeps its identity
    document.insert_pump_scenario(id, removed.expect("the scenario was removed above"));
    assert_eq!(
        document.pump_scenario(id).map(PumpScenario::name),
        Some("half power")
    );
}

#[test]
fn pruning_follows_deleted_nodes_in_every_scenario() -> OpmResult<()> {
    let mut document = OpmDocument::default();
    let lens_id = document.scenery_mut().add_node(Lens::default())?;
    let deleted_id = document.scenery_mut().add_node(Lens::default())?;
    let gain = GainModel::Const(ConstGain::new(2.0)?);
    for name in ["full power", "half power"] {
        let scenario_id = document.add_pump_scenario(name);
        let scenario = document
            .pump_scenario_mut(scenario_id)
            .expect("the scenario just added must be there");
        scenario.set_gain_model(lens_id, gain);
        scenario.set_gain_model(deleted_id, gain);
    }
    document.scenery_mut().delete_node(deleted_id)?;
    document.prune_pump_scenarios();

    for scenario in document.pump_scenarios().values() {
        assert_eq!(scenario.gain_model(lens_id), gain);
        assert_eq!(scenario.gain_model(deleted_id), GainModel::None);
    }
    Ok(())
}

#[test]
fn amplifier_node_candidacy_roundtrip() -> OpmResult<()> {
    let mut document = OpmDocument::default();
    let lens_id = document.scenery_mut().add_node(Lens::default())?;
    assert!(!document.is_amplifier_node(lens_id));
    assert!(document.amplifier_nodes().is_empty());

    document.set_is_amplifier_node(lens_id, true);
    assert!(document.is_amplifier_node(lens_id));
    assert_eq!(document.amplifier_nodes(), &BTreeSet::from([lens_id]));

    document.set_is_amplifier_node(lens_id, false);
    assert!(!document.is_amplifier_node(lens_id));
    assert!(document.amplifier_nodes().is_empty());
    Ok(())
}

#[test]
fn unmarking_a_candidate_wipes_its_gain_model_in_every_scenario() -> OpmResult<()> {
    let mut document = OpmDocument::default();
    let lens_id = document.scenery_mut().add_node(Lens::default())?;
    document.set_is_amplifier_node(lens_id, true);
    let gain = GainModel::Const(ConstGain::new(2.0)?);
    let full_power = document.add_pump_scenario("full power");
    let half_power = document.add_pump_scenario("half power");
    document
        .pump_scenario_mut(full_power)
        .expect("the scenario just added must be there")
        .set_gain_model(lens_id, gain);
    document
        .pump_scenario_mut(half_power)
        .expect("the scenario just added must be there")
        .set_gain_model(lens_id, gain);

    document.set_is_amplifier_node(lens_id, false);

    for scenario_id in [full_power, half_power] {
        assert_eq!(
            document
                .pump_scenario(scenario_id)
                .map(|scenario| scenario.gain_model(lens_id)),
            Some(GainModel::None)
        );
    }
    Ok(())
}

#[test]
fn set_amplifier_nodes_replaces_the_whole_set_without_touching_scenarios() -> OpmResult<()> {
    let mut document = OpmDocument::default();
    let lens_id = document.scenery_mut().add_node(Lens::default())?;
    let scenario_id = document.add_pump_scenario("full power");
    let gain = GainModel::Const(ConstGain::new(2.0)?);
    document
        .pump_scenario_mut(scenario_id)
        .expect("the scenario just added must be there")
        .set_gain_model(lens_id, gain);

    document.set_amplifier_nodes(BTreeSet::new());
    assert!(document.amplifier_nodes().is_empty());
    assert_eq!(
        document
            .pump_scenario(scenario_id)
            .map(|scenario| scenario.gain_model(lens_id)),
        Some(gain),
        "a whole-set replace must not wipe any scenario's gain model"
    );

    document.set_amplifier_nodes(BTreeSet::from([lens_id]));
    assert_eq!(document.amplifier_nodes(), &BTreeSet::from([lens_id]));
    Ok(())
}

#[test]
fn prune_amplifier_nodes_drops_deleted_node_entries() -> OpmResult<()> {
    let mut document = OpmDocument::default();
    let lens_id = document.scenery_mut().add_node(Lens::default())?;
    let deleted_id = document.scenery_mut().add_node(Lens::default())?;
    document.set_is_amplifier_node(lens_id, true);
    document.set_is_amplifier_node(deleted_id, true);
    document.scenery_mut().delete_node(deleted_id)?;

    document.prune_amplifier_nodes();

    assert!(document.is_amplifier_node(lens_id));
    assert!(!document.is_amplifier_node(deleted_id));
    Ok(())
}

#[test]
fn add_analyzer() {
    let mut document = OpmDocument::default();
    assert!(document.analyzers.is_empty());
    document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));
    assert_eq!(document.analyzers.len(), 1);
}

#[test]
fn add_analyzer_with_position() {
    let mut document = OpmDocument::default();
    let uuid =
        document.add_analyzer_with_position(AnalyzerType::Energy(EnergyConfig::default()), None);
    assert!(!uuid.is_nil());
}

#[test]
fn analyzers() {
    let mut document = OpmDocument::default();
    document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));
    document.add_analyzer(AnalyzerType::RayTrace(RayTraceConfig::default()));
    assert_eq!(document.analyzers().len(), 2);
}

#[test]
fn analyzer() {
    let mut document = OpmDocument::default();
    let uuid1 = document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));
    let uuid2 = document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));

    assert!(document.analyzer(uuid1).is_ok());
    assert!(document.analyzer(uuid2).is_ok());
    assert!(document.analyzer(Uuid::nil()).is_err());
}

#[test]
fn analyzer_mut() {
    let mut document = OpmDocument::default();
    let uuid1 = document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));
    let uuid2 = document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));

    assert!(document.analyzer_mut(uuid1).is_some());
    assert!(document.analyzer_mut(uuid2).is_some());
    assert!(document.analyzer_mut(Uuid::nil()).is_none());
}

#[test]
fn remove_analyzer() {
    let mut document = OpmDocument::default();
    let uuid1 = document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));
    let uuid2 = document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));

    assert!(document.remove_analyzer(uuid1).is_ok());
    assert_eq!(document.analyzers.len(), 1);
    assert!(document.remove_analyzer(Uuid::nil()).is_err());
    assert!(document.remove_analyzer(uuid2).is_ok());
    assert!(document.analyzers.is_empty());
}

/// A source port, a component 100 mm along and another 50 mm behind that.
///
/// The components are [`Dummy`]s, which have no thickness of their own, so the placements the
/// positioning run arrives at are exactly the distances the connections state.
fn lined_up_model() -> OpmResult<(OpmDocument, Uuid, Uuid, Uuid)> {
    let mut scenery = NodeGroup::default();
    let source = scenery.add_node(SourcePort::default())?;
    let first = scenery.add_node(Dummy::default())?;
    let second = scenery.add_node(Dummy::default())?;
    scenery.connect_nodes(source, "output_1", first, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(first, "output_1", second, "input_1", millimeter!(50.0))?;
    Ok((OpmDocument::new(scenery), source, first, second))
}

/// Where along the optical axis a node of the given scenery sits, in meter.
fn placed_at(scenery: &NodeGroup, node_id: Uuid) -> OpmResult<f64> {
    let (node_ref, _) = scenery.node_recursive(node_id)?;
    let placement = node_ref.node_attr().effective_position();
    Ok(placement
        .expect("this node was expected to be placed")
        .translation()
        .z
        .value)
}

fn is_placed(scenery: &NodeGroup, node_id: Uuid) -> OpmResult<bool> {
    let (node_ref, _) = scenery.node_recursive(node_id)?;
    Ok(node_ref.node_attr().effective_position().is_some())
}

/// A placement is saved with the model and a later run leaves an already placed node alone, so
/// drawing a setup must not reach back into the document it was asked about.
#[test]
fn a_positioning_run_leaves_the_document_it_came_from_alone() -> OpmResult<()> {
    let (mut document, source, first, second) = lined_up_model()?;
    let mut config = RayTraceConfig::default();
    config.map_source(source, RayDataBuilder::default());
    document.add_analyzer(AnalyzerType::RayTrace(config));
    let before = document.to_opm_file_string()?;

    let run = document.run_positioning()?;
    let placed = run.positioned_scenery()?;

    assert_eq!(document.to_opm_file_string()?, before);
    assert!(!is_placed(document.scenery(), first)?);
    assert!(!is_placed(document.scenery(), second)?);
    // The distances of the connections, measured from the source port in the origin.
    assert_relative_eq!(placed_at(placed, first)?, 0.1, epsilon = 1e-12);
    assert_relative_eq!(placed_at(placed, second)?, 0.15, epsilon = 1e-12);
    Ok(())
}

/// The setup is placed by its source ports alone, so a model nobody analyzes yet is placed all
/// the same.
#[test]
fn a_model_without_an_analyzer_is_placed() -> OpmResult<()> {
    let (document, _, first, second) = lined_up_model()?;
    let run = document.run_positioning()?;
    let placed = run.positioned_scenery()?;
    assert_relative_eq!(placed_at(placed, first)?, 0.1, epsilon = 1e-12);
    assert_relative_eq!(placed_at(placed, second)?, 0.15, epsilon = 1e-12);
    Ok(())
}

/// A model without a source port has nowhere to start the optical axis. It is not placed - a
/// stand-in source would have to guess which of several strands is meant - and the error says
/// what is missing. The model itself is left as it was.
#[test]
fn a_model_without_a_source_port_is_not_placed() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let first = scenery.add_node(Dummy::default())?;
    let second = scenery.add_node(Dummy::default())?;
    scenery.connect_nodes(first, "output_1", second, "input_1", millimeter!(50.0))?;
    let document = OpmDocument::new(scenery);
    let before = document.to_opm_file_string()?;

    let Err(error) = document.run_positioning() else {
        panic!("a model without a source port has nowhere to start the optical axis");
    };

    assert!(error.to_string().contains("no source port"), "{error}");
    assert_eq!(document.to_opm_file_string()?, before);
    Ok(())
}

/// A drawing cannot follow an analyzer the model does not have.
#[test]
fn a_model_is_not_drawn_after_an_analyzer_it_does_not_have() -> OpmResult<()> {
    let (document, ..) = lined_up_model()?;
    assert!(document.drawing_analyzer(Some(Uuid::new_v4())).is_err());
    Ok(())
}

/// An empty model is no exception: it has no source port, and the error says so.
#[test]
fn an_empty_model_says_what_it_lacks() {
    let Err(error) = OpmDocument::default().run_positioning() else {
        panic!("an empty model has nothing to place");
    };
    assert!(error.to_string().contains("no source port"), "{error}");
}

/// The positioning a document that went through its file form arrives at: what a positioning
/// copy started from before it was a plain clone, and so the oracle the clone has to agree with.
fn placed_through_file(document: &OpmDocument) -> OpmResult<PositioningRun> {
    OpmDocument::from_string(&document.to_opm_file_string()?)?.run_positioning()
}

/// Where a node sits along the optical axis, or `None` if it was not placed.
fn z_of(scenery: &NodeGroup, node_id: Uuid) -> OpmResult<Option<f64>> {
    let (node_ref, _) = scenery.node_recursive(node_id)?;
    Ok(node_ref
        .node_attr()
        .effective_position()
        .map(|placement| placement.translation().z.value))
}

/// A property changed on the live document, with nothing rebuilt afterwards, has to reach the
/// placement. The file form rebuilt every node's surfaces from its properties on the way in; a
/// plain clone only carries over what the live node holds.
#[test]
fn a_property_changed_after_adding_the_node_reaches_the_placement() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let source = scenery.add_node(SourcePort::default())?;
    let lens = scenery.add_node(Lens::default())?;
    let after = scenery.add_node(Dummy::default())?;
    scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(lens, "output_1", after, "input_1", millimeter!(50.0))?;
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(single_ray_config(source)?));
    let default_thickness = document.run_positioning()?;

    document
        .scenery_mut()
        .graph_mut()
        .node_recursive_mut(lens)?
        .node_attr_mut()
        .set_property("center thickness", millimeter!(30.0).into())?;

    let run = document.run_positioning()?;
    let placed = run.positioned_scenery()?;
    let oracle = placed_through_file(&document)?;
    assert_eq!(
        z_of(placed, after)?,
        z_of(oracle.positioned_scenery()?, after)?
    );
    assert_ne!(
        z_of(placed, after)?,
        z_of(default_thickness.positioned_scenery()?, after)?,
        "the thicker lens has to push the component behind it"
    );
    Ok(())
}

/// A group, a node passed a second time through a reference, and a tilted mirror between them:
/// everything the clone has to copy besides plain nodes. The placement is the one the file form
/// gives, for the nodes inside the group as well, and the document it came from stays unplaced.
#[test]
fn a_group_and_a_reference_are_placed_as_through_the_file_form() -> OpmResult<()> {
    let mut group = NodeGroup::new("group");
    let inner_first = group.add_node(Dummy::default())?;
    let inner_second = group.add_node(Dummy::default())?;
    group.connect_nodes(
        inner_first,
        "output_1",
        inner_second,
        "input_1",
        millimeter!(20.0),
    )?;
    group.map_input_port(inner_first, "input_1", "input_1")?;
    group.map_output_port(inner_second, "output_1", "output_1")?;

    let mut scenery = NodeGroup::default();
    let source = scenery.add_node(SourcePort::default())?;
    let group = scenery.add_node(group)?;
    let fold = scenery.add_node(ThinMirror::new("fold").with_tilt(degree!(2.0, 0.0, 0.0))?)?;
    let second_pass = scenery.add_node(NodeReference::from_node(&scenery.node(group)?)?)?;
    scenery.connect_nodes(source, "output_1", group, "input_1", millimeter!(30.0))?;
    scenery.connect_nodes(group, "output_1", fold, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(fold, "output_1", second_pass, "input_1", millimeter!(50.0))?;
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(single_ray_config(source)?));
    let before = document.to_opm_file_string()?;

    let run = document.run_positioning()?;
    let placed = run.positioned_scenery()?;
    let oracle = placed_through_file(&document)?;
    let oracle = oracle.positioned_scenery()?;

    for node_id in [source, group, inner_first, inner_second, fold, second_pass] {
        assert_eq!(z_of(placed, node_id)?, z_of(oracle, node_id)?);
    }
    assert!(is_placed(placed, inner_second)?);
    assert!(is_placed(placed, fold)?);
    assert_eq!(document.to_opm_file_string()?, before);
    assert!(!is_placed(document.scenery(), inner_second)?);
    Ok(())
}

/// A source port aligned at 1000 nm, an untilted default grating 50 mm along and, if asked for, a
/// mirror 50 mm after that.
///
/// Untilted, the grating's order -1 does not propagate at 1000 nm (|m·λ·g| = 1.74 > 1), so the
/// optical axis ends at the grating.
fn source_then_untilted_grating(mirror_after: bool) -> OpmResult<(NodeGroup, Uuid, Uuid)> {
    let mut scenery = NodeGroup::default();
    let source =
        scenery.add_node(SourcePort::default().with_alignment_wavelength(nanometer!(1000.0))?)?;
    let grating = scenery.add_node(ReflectiveGrating::default())?;
    scenery.connect_nodes(source, "output_1", grating, "input_1", millimeter!(50.0))?;
    if mirror_after {
        let mirror = scenery.add_node(ThinMirror::default())?;
        scenery.connect_nodes(grating, "output_1", mirror, "input_1", millimeter!(50.0))?;
    }
    Ok((scenery, source, grating))
}

/// A ray-trace configuration feeding the given source port a single ray at 1000 nm.
fn single_ray_config(source: Uuid) -> OpmResult<RayTraceConfig> {
    let mut config = RayTraceConfig::default();
    config.map_source(
        source,
        round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 0)?,
    );
    Ok(config)
}

/// An untilted grating swallows the optical axis, so the mirror after it cannot be placed. That has
/// to stop the run - but with a message that names the grating and says how to tilt it, rather than
/// the bare "empty ray bundle, cannot define up-direction" it used to be.
#[test]
fn positioning_stops_at_an_evanescent_grating_with_a_clear_error() -> OpmResult<()> {
    let (scenery, source, _) = source_then_untilted_grating(true)?;
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(single_ray_config(source)?));

    let run = document.run_positioning()?;
    let Err(error) = run.positioned_scenery() else {
        panic!("the mirror after the grating cannot be placed");
    };
    let error = error.to_string();

    assert!(error.contains("'reflective grating'"), "{error}");
    assert!(error.contains("evanescent"), "{error}");
    assert!(error.contains("Littrow angle of -60.46°"), "{error}");
    Ok(())
}

/// The nodes the stops of `run` name, in the order it lists them.
fn stopped_at(run: &PositioningRun) -> Vec<Uuid> {
    run.stops().iter().map(PositioningStop::node).collect()
}

/// A run that stops tells where and why: at the untilted grating that swallows the axis, ahead of
/// the mirror after it.
#[test]
fn a_stopped_run_tells_the_node_it_stopped_at() -> OpmResult<()> {
    let (scenery, _, grating) = source_then_untilted_grating(true)?;
    let run = OpmDocument::new(scenery).run_positioning()?;
    assert_eq!(stopped_at(&run), vec![grating]);
    let reason = run.stops()[0].reason().to_string();
    assert!(reason.contains("evanescent"), "{reason}");
    Ok(())
}

/// A source port aligned at 1000 nm into a bench of an untilted grating and a mirror, ahead of a
/// screen: the grating swallows the axis. The bench feeds the screen, so its failure stops the run
/// rather than ending a terminal strand. Returns the scenery, the bench, the grating, the mirror
/// and the screen.
fn source_into_a_stopping_bench() -> OpmResult<(NodeGroup, Uuid, Uuid, Uuid, Uuid)> {
    let mut bench = NodeGroup::new("bench");
    let grating = bench.add_node(ReflectiveGrating::default())?;
    let mirror = bench.add_node(ThinMirror::default())?;
    bench.connect_nodes(grating, "output_1", mirror, "input_1", millimeter!(50.0))?;
    bench.map_input_port(grating, "input_1", "input_1")?;
    bench.map_output_port(mirror, "output_1", "output_1")?;
    let mut scenery = NodeGroup::default();
    let source =
        scenery.add_node(SourcePort::default().with_alignment_wavelength(nanometer!(1000.0))?)?;
    let bench = scenery.add_node(bench)?;
    let screen = scenery.add_node(Dummy::new("screen"))?;
    scenery.connect_nodes(source, "output_1", bench, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(bench, "output_1", screen, "input_1", millimeter!(50.0))?;
    Ok((scenery, bench, grating, mirror, screen))
}

/// A run that stops inside a group tells the group and, within it, the node it stopped at.
#[test]
fn a_stop_inside_a_group_names_the_group_and_the_node() -> OpmResult<()> {
    let (scenery, bench, grating, ..) = source_into_a_stopping_bench()?;

    let run = OpmDocument::new(scenery).run_positioning()?;

    assert_eq!(stopped_at(&run), vec![bench, grating]);
    Ok(())
}

/// The marks of `run` as node and mark, sorted by node.
fn marked(run: &PositioningRun) -> Vec<(Uuid, PositioningMark)> {
    let mut marks: Vec<_> = run.marks().iter().map(|m| (m.uid, m.mark)).collect();
    marks.sort();
    marks
}

/// A run that stops marks the node it stopped at and the nodes it left unplaced; every group
/// holding them, the top-level one included, is marked with the worse, here the stop.
#[test]
fn a_stopped_run_marks_where_it_stopped_and_what_it_left_unplaced() -> OpmResult<()> {
    use PositioningMark::{Stopped, Unplaced};
    let (scenery, bench, grating, mirror, screen) = source_into_a_stopping_bench()?;
    let root = scenery.node_attr().uuid();

    let marks = marked(&OpmDocument::new(scenery).run_positioning()?);

    let mut expected = vec![
        (root, Stopped),
        (bench, Stopped),
        (grating, Stopped),
        (mirror, Unplaced),
        (screen, Unplaced),
    ];
    expected.sort();
    assert_eq!(marks, expected);
    Ok(())
}

/// A stopped node carries the reason of its stop, and so do the groups holding it: the reason
/// the grating gives, not the bench's own, which only wraps it. An unplaced node carries none.
#[test]
fn a_stop_mark_carries_the_reason_of_the_node_it_stopped_at() -> OpmResult<()> {
    let (scenery, bench, grating, mirror, _) = source_into_a_stopping_bench()?;
    let root = scenery.node_attr().uuid();
    let run = OpmDocument::new(scenery).run_positioning()?;
    let grating_reason = run
        .stops()
        .iter()
        .find(|stop| stop.node() == grating)
        .map(|stop| stop.reason().to_string());

    let marks = run.marks();

    let reason_of = |uid: Uuid| {
        marks
            .iter()
            .find(|m| m.uid == uid)
            .map(|m| m.reason.clone())
    };
    assert!(
        grating_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("evanescent")),
        "{grating_reason:?}"
    );
    for stopped in [grating, bench, root] {
        assert_eq!(reason_of(stopped), Some(grating_reason.clone()));
    }
    assert_eq!(reason_of(mirror), Some(None));
    Ok(())
}

/// A run that finishes leaves no stop behind.
#[test]
fn a_finished_run_tells_no_stop() -> OpmResult<()> {
    let (document, ..) = lined_up_model()?;
    assert!(document.run_positioning()?.stops().is_empty());
    Ok(())
}

/// Positioned again once the cause is gone, the same scenery no longer holds the stop of the run
/// before: at 500 nm the untilted grating lets the axis through.
#[test]
fn a_second_run_forgets_where_the_first_stopped() -> OpmResult<()> {
    let (mut scenery, source, _) = source_then_untilted_grating(true)?;
    let config = OpmDocument::default().positioning_config();
    assert!(scenery.reposition(&config).is_err());
    assert!(!scenery.clone().take_positioning_stops().is_empty());

    scenery.with_node_attr_mut(source, |attr| {
        attr.set_property(ALIGNMENT_WAVELENGTH, nanometer!(500.0).into())
    })??;
    scenery.reposition(&config)?;

    assert!(scenery.take_positioning_stops().is_empty());
    Ok(())
}

/// With nothing after it, a grating that swallows the optical axis leaves nothing unplaced, while
/// the light does reach the grating itself - so the run finishes and the grating can be drawn. Its
/// empty outgoing bundle used to fail the whole run.
#[test]
fn a_terminal_evanescent_grating_is_still_placed() -> OpmResult<()> {
    let (scenery, source, grating) = source_then_untilted_grating(false)?;
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(single_ray_config(source)?));

    let run = document.run_positioning()?;

    assert!(is_placed(run.positioned_scenery()?, grating)?);
    Ok(())
}

/// The optical axis a terminal grating swallows ends where the grating sits, so a drawing shows
/// it reach the grating. The grating's failure used to leave no axis at all, not even the part up
/// to it.
#[test]
fn the_axis_a_terminal_grating_swallows_ends_at_the_grating() -> OpmResult<()> {
    let (scenery, source, grating) = source_then_untilted_grating(false)?;
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(single_ray_config(source)?));
    let run = document.run_positioning()?;
    let grating_at = z_of(run.positioned_scenery()?, grating)?
        .ok_or_else(|| OpossumError::Other("the grating is not placed".into()))?;

    let axes = run.optical_axis();

    assert_eq!(axes.len(), 1, "the axis ends at the grating");
    let ends: Vec<f64> = axes[0].iter().map(|ray| ray.position().z.value).collect();
    assert_eq!(ends.len(), 1);
    assert_relative_eq!(ends[0], grating_at, epsilon = 1e-12);
    Ok(())
}

/// Any node that lets no light out ends the optical axis, not only a grating. A run that is not
/// flagged as positioning skips the grating's own check and hands its empty bundle on, which shows
/// that the graph walk itself says where the axis was lost.
#[test]
fn an_empty_outgoing_bundle_names_the_node_and_port() -> OpmResult<()> {
    let (mut scenery, source, _) = source_then_untilted_grating(true)?;

    let Err(error) = AnalysisRayTrace::calc_node_positions(
        &mut scenery,
        LightResult::default(),
        &single_ray_config(source)?,
    ) else {
        panic!("the mirror after the grating cannot be placed");
    };
    let error = error.to_string();

    assert!(error.contains("no light leaves"), "{error}");
    assert!(error.contains("'output_1'"), "{error}");
    Ok(())
}

/// With nothing after it, a node that lets no light out leaves nothing unplaced, whoever notices
/// the empty bundle - here the graph walk, as the run is not flagged as positioning.
#[test]
fn an_empty_outgoing_bundle_at_the_last_node_stops_nothing() -> OpmResult<()> {
    let (mut scenery, source, grating) = source_then_untilted_grating(false)?;

    AnalysisRayTrace::calc_node_positions(
        &mut scenery,
        LightResult::default(),
        &single_ray_config(source)?,
    )?;

    assert!(is_placed(&scenery, grating)?);
    Ok(())
}

/// A default lens shifted 20 mm up, so the optical axis runs past its optic shape of 12.5 mm.
fn missed_lens() -> OpmResult<OpticRef> {
    let lens = Lens::default().with_decenter(millimeter!(0.0, 20.0, 0.0))?;
    Ok(OpticRef::new(Box::new(lens)))
}

/// A source port 50 mm in front of the nodes `row`, which follow each other 50 mm apart, each
/// node's first output feeding the next one's first input.
///
/// # Arguments
///
/// - `row`: the nodes
/// - `grouped`: whether they sit in a group with nothing after it, its input mapped to the first
///   node's
/// - `mapped`: whether the group also maps the last node's output outward, to an output nothing is
///   connected to
///
/// # Returns
///
/// The scenery and the group, if there is one.
fn behind_a_source(
    row: Vec<OpticRef>,
    grouped: bool,
    mapped: bool,
) -> OpmResult<(NodeGroup, Option<Uuid>)> {
    let mut chain = NodeGroup::new("bench");
    let mut ids = Vec::new();
    for node in row {
        ids.push(chain.add_node_ref(node)?);
    }
    for pair in ids.windows(2) {
        chain.connect_nodes(pair[0], "output_1", pair[1], "input_1", millimeter!(50.0))?;
    }
    let (first, last) = (ids[0], ids[ids.len() - 1]);
    let (mut scenery, entry, bench) = if grouped {
        chain.map_input_port(first, "input_1", "input_1")?;
        if mapped {
            chain.map_output_port(last, "output_1", "output_1")?;
        }
        let mut scenery = NodeGroup::default();
        let bench = scenery.add_node(chain)?;
        (scenery, bench, Some(bench))
    } else {
        (chain, first, None)
    };
    let source = scenery.add_node(SourcePort::default())?;
    scenery.connect_nodes(source, "output_1", entry, "input_1", millimeter!(50.0))?;
    Ok((scenery, bench))
}

/// A lens the optical axis misses, with nothing after it, leaves nothing unplaced, so the run
/// finishes; but the lens, and every group holding it, is marked as where the axis stops. The run
/// used to pass it unnoticed, whether the lens sits in a group or not, and whether that group maps
/// its output outward or not.
#[test]
fn a_missed_last_lens_is_marked_but_the_run_finishes() -> OpmResult<()> {
    for (grouped, mapped) in [(false, false), (true, false), (true, true)] {
        let case = format!("grouped: {grouped}, output mapped: {mapped}");
        let lens = missed_lens()?;
        let (scenery, bench) = behind_a_source(vec![lens.clone()], grouped, mapped)?;
        let root = scenery.node_attr().uuid();

        let run = OpmDocument::new(scenery).run_positioning()?;

        assert!(run.positioned_scenery().is_ok(), "{case}");
        let marks = marked(&run);
        for marked in [Some(lens.uuid()), bench, Some(root)].into_iter().flatten() {
            assert!(
                marks.contains(&(marked, PositioningMark::Stopped)),
                "{case}: {marks:?}"
            );
        }
    }
    Ok(())
}

/// A lens the optical axis misses, with a screen after it, stops the run there and leaves the
/// screen unplaced; grouped with the screen in a group with nothing after it, just as without the
/// group. The group's failure used to be passed over as that of a node with nothing after it.
#[test]
fn a_missed_lens_stops_the_run_whether_grouped_or_not() -> OpmResult<()> {
    for grouped in [false, true] {
        let (lens, screen) = (
            missed_lens()?,
            OpticRef::new(Box::new(Dummy::new("screen"))),
        );
        let (lens_id, screen_id) = (lens.uuid(), screen.uuid());
        let (scenery, _) = behind_a_source(vec![lens, screen], grouped, false)?;

        let run = OpmDocument::new(scenery).run_positioning()?;

        assert!(run.positioned_scenery().is_err(), "grouped: {grouped}");
        let marks = marked(&run);
        assert!(
            marks.contains(&(lens_id, PositioningMark::Stopped)),
            "grouped: {grouped}: {marks:?}"
        );
        assert!(
            marks.contains(&(screen_id, PositioningMark::Unplaced)),
            "grouped: {grouped}: {marks:?}"
        );
    }
    Ok(())
}

/// An energy analysis whose only source shines a single laser line at `wavelength`.
fn energy_config_at(source: Uuid, wavelength: Length) -> OpmResult<EnergyConfig> {
    let mut config = EnergyConfig::default();
    config.map_source(
        source,
        EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
            vec![(wavelength, joule!(1.0))],
            nanometer!(1.0),
        )?),
    );
    Ok(config)
}

/// The light of an energy analysis does not place the model either: it is drawn at the alignment
/// wavelength of the source port. The untilted grating would let light of 500 nm through
/// (|m·λ·g| = 0.87), but the port is aligned at 1000 nm, at which it swallows the axis.
#[test]
fn a_model_analyzed_for_energy_is_drawn_at_the_alignment_wavelength_of_the_port() -> OpmResult<()> {
    let (scenery, source, _) = source_then_untilted_grating(true)?;
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::Energy(energy_config_at(
        source,
        nanometer!(500.0),
    )?));

    let run = document.run_positioning()?;

    let Err(error) = run.positioned_scenery() else {
        panic!("the axis at 1000 nm ends at the grating");
    };
    assert!(error.to_string().contains("evanescent"), "{error}");
    Ok(())
}

/// An energy analysis needs no placement, so it runs on a model whose optical axis ends at the
/// untilted grating all the same; an analysis that traces rays stops there, saying why.
#[test]
fn only_an_analysis_that_traces_rays_needs_the_model_placed() -> OpmResult<()> {
    let (scenery, source, _) = source_then_untilted_grating(true)?;
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::Energy(energy_config_at(
        source,
        nanometer!(500.0),
    )?));
    assert_eq!(document.analyze()?.len(), 1);

    document.add_analyzer(AnalyzerType::RayTrace(single_ray_config(source)?));
    let Err(error) = document.analyze() else {
        panic!("the ray trace needs the model placed, and its axis ends at the grating");
    };
    assert!(error.to_string().contains("evanescent"), "{error}");
    Ok(())
}

/// An energy analysis only knows a wavelength for each source, while one whose light is rays
/// knows how that light runs. Unless the energy analysis is named, a drawing follows the one with
/// rays, even when it comes second.
#[test]
fn an_energy_analysis_is_passed_over_for_one_whose_light_is_rays() -> OpmResult<()> {
    let (scenery, source, _) = source_then_untilted_grating(true)?;
    let mut document = OpmDocument::new(scenery);
    let energy = document.add_analyzer(AnalyzerType::Energy(energy_config_at(
        source,
        nanometer!(500.0),
    )?));
    let ray_trace = document.add_analyzer(AnalyzerType::RayTrace(single_ray_config(source)?));

    let followed = |named| -> OpmResult<Option<Uuid>> {
        Ok(document.drawing_analyzer(named)?.map(|(id, _)| id))
    };
    assert_eq!(followed(None)?, Some(ray_trace));
    assert_eq!(followed(Some(energy))?, Some(energy));
    Ok(())
}

/// A strand no source feeds - a block pasted next to the setup, say - is left unplaced, and the
/// rest is placed all the same. A beam splitter in it with something after it used to stop the
/// whole run, as the only component that fails without an incoming axis.
#[test]
fn a_strand_the_axis_does_not_reach_leaves_the_rest_placed() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let source = scenery.add_node(SourcePort::default())?;
    let lens = scenery.add_node(Lens::default())?;
    scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(50.0))?;
    let loose_lens = scenery.add_node(Lens::default())?;
    let splitter = scenery.add_node(BeamSplitter::default())?;
    let after = scenery.add_node(Dummy::default())?;
    scenery.connect_nodes(
        loose_lens,
        "output_1",
        splitter,
        "input_1",
        millimeter!(50.0),
    )?;
    scenery.connect_nodes(
        splitter,
        "out1_trans1_refl2",
        after,
        "input_1",
        millimeter!(50.0),
    )?;
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(single_ray_config(source)?));

    let run = document.run_positioning()?;
    let placed = run.positioned_scenery()?;

    assert!(is_placed(placed, lens)?);
    for unreached in [loose_lens, splitter, after] {
        assert!(!is_placed(placed, unreached)?);
    }
    Ok(())
}

#[test]
fn opm_document_optimization_config_roundtrip() -> OpmResult<()> {
    use super::optimization::{
        CouplingType, FreeVariable, OptimizationAlgorithm, OptimizationConfig, ParameterAddress,
        ParameterCoupling,
    };

    let mut doc = OpmDocument::default();
    assert!(doc.optimization_config().is_none());

    let node_id = Uuid::new_v4();
    let addr = ParameterAddress::NodeProperty {
        node_id,
        property_name: "thickness".to_string(),
    };
    let var = FreeVariable::new(addr.clone());
    let coupling = ParameterCoupling {
        target: addr.clone(),
        rule: CouplingType::Identical {
            source: addr.clone(),
        },
    };
    let operand = MetricOperand::new(addr, 0.05, OperandMode::Equal, 1.0, 1e-3);

    let config = OptimizationConfig::new()
        .with_variable(var)
        .with_coupling(coupling)
        .with_operand(operand)
        .with_algorithm(OptimizationAlgorithm::dls());

    doc.set_optimization_config(Some(config.clone()));

    // Serialize to RON string
    let opm_string = doc.to_opm_file_string()?;
    assert!(opm_string.contains("optimization_config"));

    // Deserialize back
    let restored = OpmDocument::from_string(&opm_string)?;
    assert_eq!(restored.optimization_config(), Some(&config));

    // Clearing config
    let mut doc_cleared = doc.clone();
    doc_cleared.set_optimization_config(None);
    let cleared_opm_string = doc_cleared.to_opm_file_string()?;
    assert!(!cleared_opm_string.contains("optimization_config"));
    let restored_cleared = OpmDocument::from_string(&cleared_opm_string)?;
    assert!(restored_cleared.optimization_config().is_none());

    Ok(())
}

/// A source feeding an inverted reference to a group no pass placed before. With `screen`, the
/// reference feeds a screen 100 mm behind it, so the run stops there; without, it ends a strand,
/// and the run goes on past the stop.
fn source_into_an_inverted_reference_to_a_group(screen: bool) -> OpmResult<NodeGroup> {
    let mut group = NodeGroup::new("group");
    let inner = group.add_node(Dummy::default())?;
    group.map_input_port(inner, "input_1", "input_1")?;
    group.map_output_port(inner, "output_1", "output_1")?;
    let mut scenery = NodeGroup::default();
    let group = scenery.add_node(group)?;
    let mut reference = NodeReference::from_node(&scenery.node(group)?)?;
    reference.set_inverted(true)?;
    let reference = scenery.add_node(reference)?;
    let source = scenery.add_node(SourcePort::default())?;
    scenery.connect_nodes(
        source,
        "output_1",
        reference,
        "output_1",
        millimeter!(100.0),
    )?;
    if screen {
        let screen = scenery.add_node(Dummy::new("screen"))?;
        scenery.connect_nodes(reference, "input_1", screen, "input_1", millimeter!(100.0))?;
    }
    Ok(scenery)
}

/// A run tells why the model cannot be placed when an inverted reference reaches a group before
/// the group is placed, whether the run stops there or, the reference ending a strand, goes on.
#[test]
fn a_run_tells_an_inverted_reference_placing_a_group() -> OpmResult<()> {
    for screen in [true, false] {
        let run = OpmDocument::new(source_into_an_inverted_reference_to_a_group(screen)?)
            .run_positioning()?;
        assert!(
            matches!(run.unplaceable_reason(), Some(OpossumError::Unplaceable(_))),
            "screen behind the reference: {screen}"
        );
    }
    Ok(())
}

/// A run that stops for another reason, as at a grating swallowing the axis, tells no reason the
/// model cannot be placed.
#[test]
fn a_run_stopped_by_light_tells_no_unplaceable_reason() -> OpmResult<()> {
    let (scenery, _, _) = source_then_untilted_grating(true)?;
    let run = OpmDocument::new(scenery).run_positioning()?;
    assert!(!run.stops().is_empty());
    assert_eq!(run.unplaceable_reason(), None);
    Ok(())
}

/// Tests of the check that refuses an edit leaving an amplifier unable to build its inversion.
mod amplifier_check {
    use super::*;
    use crate::{
        core_optics::NodeAttrExt,
        gain::{InversionLevel, PumpConfig, PumpSource, SpectralGain},
        material::{CrossSection, MATERIAL, SpectroscopicProperties},
        opm_document::delta::{DeltaDirection, DocumentDelta},
        prelude::Proptype,
        refractive_index::RefrIndexConst,
    };
    use uom::si::{
        area::square_centimeter,
        f64::{Area, Time, VolumetricNumberDensity},
        time::microsecond,
        volumetric_number_density::per_cubic_centimeter,
    };

    /// A medium like Ti:sapphire with flat cross sections: σ_e = 2.33·10⁻¹⁹ cm², no reabsorption,
    /// 3.33·10¹⁹ ions per cm³.
    fn laser_medium() -> OpmResult<Material> {
        let flat = |cm2: f64| {
            CrossSection::new(&[
                (nanometer!(600.0), Area::new::<square_centimeter>(cm2)),
                (nanometer!(1100.0), Area::new::<square_centimeter>(cm2)),
            ])
        };
        let mut material = Material::from(RefrIndexConst::new(1.76)?);
        material.spectroscopic = Some(SpectroscopicProperties::new(
            flat(2.33e-19)?,
            flat(0.0)?,
            VolumetricNumberDensity::new::<per_cubic_centimeter>(3.33e19),
            Time::new::<microsecond>(3.15),
        )?);
        Ok(material)
    }
    /// A document with a lens named "crystal" of the given center thickness in mm and material,
    /// and an empty pump scenario.
    fn document_with(thickness: f64, material: Material) -> OpmResult<(OpmDocument, Uuid, Uuid)> {
        let mut lens = Lens::new(
            "crystal",
            millimeter!(1000.0),
            millimeter!(-1000.0),
            millimeter!(thickness),
            RefrIndexConst::new(1.76)?,
        )?;
        lens.set_property(MATERIAL, material.into())?;
        let mut document = OpmDocument::default();
        let lens_id = document.scenery_mut().add_node(lens)?;
        let scenario_id = document.add_pump_scenario("pumped");
        Ok((document, lens_id, scenario_id))
    }
    /// The delta that sets the gain model of the lens in the scenario, with a uniform pump.
    fn set_model(
        document: &OpmDocument,
        scenario: Uuid,
        lens: Uuid,
        model: GainModel,
    ) -> DocumentDelta {
        let old = document.pump_scenario(scenario).unwrap().clone();
        let mut new = old.clone();
        new.set_config(lens, PumpConfig::new(model, PumpSource::Const));
        DocumentDelta::PatchPumpScenario {
            id: scenario,
            old,
            new,
        }
    }
    /// The delta that sets a property of the lens.
    fn set_property(
        document: &OpmDocument,
        lens: Uuid,
        name: &str,
        value: Proptype,
    ) -> OpmResult<DocumentDelta> {
        let old = document
            .scenery()
            .with_node_attr(lens, |attr| attr.get_property(name).cloned())??;
        Ok(DocumentDelta::PatchProperty {
            uuid: lens,
            parent_group_id: document.scenery().node_attr().uuid(),
            prop_name: name.into(),
            old: Box::new(old),
            new: Box::new(value),
        })
    }
    fn axial_gain(gain: f64) -> OpmResult<GainModel> {
        Ok(SpectralGain::new(InversionLevel::AxialGain(gain), None, (8, 8, 8))?.into())
    }

    #[test]
    fn a_spectral_gain_on_a_glass_is_refused_and_the_scenario_kept() -> OpmResult<()> {
        let (mut document, lens, scenario) = document_with(20.0, Material::default())?;
        let delta = set_model(&document, scenario, lens, axial_gain(2.0)?);
        let error = document
            .apply_delta(&delta, DeltaDirection::Redo)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("amplifier 'crystal' (Spectral-Gain)")
                && error.contains("has no spectroscopic properties"),
            "{error}"
        );
        assert_eq!(
            document.pump_scenario(scenario).unwrap().gain_model(lens),
            GainModel::None
        );
        Ok(())
    }

    #[test]
    fn a_glass_replacing_the_laser_medium_is_refused_and_the_material_kept() -> OpmResult<()> {
        let medium = laser_medium()?;
        let (mut document, lens, scenario) = document_with(20.0, medium.clone())?;
        let delta = set_model(&document, scenario, lens, axial_gain(2.0)?);
        document.apply_delta(&delta, DeltaDirection::Redo)?;
        let to_glass = set_property(&document, lens, MATERIAL, Material::default().into())?;
        let error = document
            .apply_delta(&to_glass, DeltaDirection::Redo)
            .unwrap_err()
            .to_string();
        assert!(error.contains("has no spectroscopic properties"), "{error}");
        let kept = document
            .scenery()
            .with_node_attr(lens, |attr| attr.get_property(MATERIAL).cloned())??;
        assert_eq!(kept, medium.into());
        Ok(())
    }

    /// G₀ = 5 needs ln 5/(σ_e·N_tot·L) = 10 % of the ions in 20 mm of the medium, but 104 % in
    /// 2 mm, where full inversion gains only exp(2.33·10⁻¹⁹·3.33·10¹⁹·0.2) = 4.72. Thinning the
    /// crystal that far is refused and the thickness kept.
    #[test]
    fn thinning_the_crystal_below_full_inversion_is_refused() -> OpmResult<()> {
        let (mut document, lens, scenario) = document_with(20.0, laser_medium()?)?;
        let delta = set_model(&document, scenario, lens, axial_gain(5.0)?);
        document.apply_delta(&delta, DeltaDirection::Redo)?;
        let thinner = set_property(&document, lens, "center thickness", millimeter!(2.0).into())?;
        let error = document
            .apply_delta(&thinner, DeltaDirection::Redo)
            .unwrap_err()
            .to_string();
        assert!(error.contains("with all of them excited"), "{error}");
        let kept = document
            .scenery()
            .with_node_attr(lens, |attr| attr.get_property("center thickness").cloned())??;
        assert_eq!(kept, millimeter!(20.0).into());
        Ok(())
    }

    #[test]
    fn a_constant_gain_needs_no_spectroscopy() -> OpmResult<()> {
        let (mut document, lens, scenario) = document_with(20.0, Material::default())?;
        let delta = set_model(&document, scenario, lens, ConstGain::new(2.0)?.into());
        document.apply_delta(&delta, DeltaDirection::Redo)?;
        let thinner = set_property(&document, lens, "center thickness", millimeter!(2.0).into())?;
        document.apply_delta(&thinner, DeltaDirection::Redo)?;
        Ok(())
    }

    /// Undo restores an earlier state, which was checked when it was made, so it is not checked
    /// again: taking back the model leaves the scenario empty.
    #[test]
    fn undo_is_not_checked() -> OpmResult<()> {
        let (mut document, lens, scenario) = document_with(20.0, laser_medium()?)?;
        let delta = set_model(&document, scenario, lens, axial_gain(5.0)?);
        document.apply_delta(&delta, DeltaDirection::Redo)?;
        document.apply_delta(&delta, DeltaDirection::Undo)?;
        assert_eq!(
            document.pump_scenario(scenario).unwrap().gain_model(lens),
            GainModel::None
        );
        Ok(())
    }
}
