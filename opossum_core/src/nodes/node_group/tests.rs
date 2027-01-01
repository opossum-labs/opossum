use super::*;
use crate::{
    analyzers::{
        RayTraceConfig,
        energy::{AnalysisEnergy, EnergyConfig},
        raytrace::AnalysisRayTrace,
    },
    core_optics::VisualNode,
    core_optics::{OpticNode, OpticNodeExt, node_attr::NodePositioning},
    joule,
    light::{LightRays, LightSpectra, Ray, Rays},
    millimeter, nanometer,
    nodes::{Dummy, EnergyMeter, NodeReference, SourcePort, test_helper::helper::*},
    prelude::RayDataSource,
    properties::Proptype,
    utils::geom_transformation::Isometry,
};
use num_traits::Zero;

/// A group follows the ray tubes if a node in it does, however deep the node sits.
#[test]
fn a_group_follows_the_ray_tubes_of_a_node_inside_it() -> OpmResult<()> {
    let mut inner = NodeGroup::default();
    inner.add_node(crate::nodes::FluenceDetector::default())?;
    let mut outer = NodeGroup::default();
    outer.add_node(Dummy::default())?;
    assert!(!outer.needs_ray_tubes());
    outer.add_node(inner)?;
    assert!(outer.needs_ray_tubes());
    Ok(())
}
/// The hierarchy of a node is the node and every group around it, bottom-up to the root, found
/// by uuid also behind a group holding a node of the same name; the root alone for the root.
#[test]
fn the_hierarchy_of_a_node_names_every_group_around_it() -> OpmResult<()> {
    let mut inner = NodeGroup::new("inner");
    let leaf = inner.add_node(Dummy::new("leaf"))?;
    let mut outer = NodeGroup::new("outer");
    let inner = outer.add_node(inner)?;
    let mut other = NodeGroup::new("other");
    other.add_node(Dummy::new("leaf"))?;
    let mut root = NodeGroup::new("root");
    let top = root.add_node(Dummy::new("top"))?;
    root.add_node(other)?;
    let outer = root.add_node(outer)?;
    let root_id = root.node_attr().uuid();
    let named = |hierarchy: &[(Uuid, &str)]| {
        hierarchy
            .iter()
            .map(|(uuid, name)| (*uuid, (*name).to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        root.get_node_hierarchy_bottom_up(leaf)?,
        named(&[
            (leaf, "leaf"),
            (inner, "inner"),
            (outer, "outer"),
            (root_id, "root")
        ])
    );
    assert_eq!(
        root.get_node_hierarchy_bottom_up(top)?,
        named(&[(top, "top"), (root_id, "root")])
    );
    assert_eq!(
        root.get_node_hierarchy_bottom_up(root_id)?,
        named(&[(root_id, "root")])
    );
    assert!(root.get_node_hierarchy_bottom_up(Uuid::new_v4()).is_err());
    Ok(())
}
/// The schema of a group describes what a group writes: every field it writes is in the
/// schema, and every field the schema requires is written.
#[test]
fn schema_describes_what_a_group_writes() -> OpmResult<()> {
    let mut group = NodeGroup::default();
    group.add_node(Dummy::default())?;
    let written = serde_json::to_value(&group).unwrap();
    let written = written.as_object().unwrap();
    let schema = schemars::schema_for!(NodeGroup);
    let properties = schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .unwrap();
    for field in written.keys() {
        assert!(
            properties.contains_key(field),
            "the schema lacks the written field `{field}`"
        );
    }
    for field in schema
        .get("required")
        .and_then(serde_json::Value::as_array)
        .unwrap()
    {
        let field = field.as_str().unwrap();
        assert!(
            written.contains_key(field),
            "the schema requires `{field}`, which a group never writes"
        );
    }
    Ok(())
}
#[test]
fn default() -> OpmResult<()> {
    let node = NodeGroup::default();
    assert_eq!(node.name(), "group");
    assert_eq!(node.node_type(), "group");
    assert!(!node.node_attr().inverted());
    assert!(!node.expand_view()?);
    assert_eq!(node.node_color(), "yellow");
    assert_eq!(node.graph.edge_count(), 0);
    assert_eq!(node.graph.node_count(), 0);
    Ok(())
}

#[test]
fn expand_view_property() -> OpmResult<()> {
    let mut node = NodeGroup::default();
    node.set_expand_view(true)?;
    assert!(node.expand_view()?);
    node.set_expand_view(false)?;
    assert!(!node.expand_view()?);
    Ok(())
}

#[test]
fn new() {
    let node = NodeGroup::new("test");
    assert_eq!(node.name(), "test");
}

#[test]
fn inverted() -> OpmResult<()> {
    test_inverted::<NodeGroup>()
}

#[test]
fn ports() -> OpmResult<()> {
    let mut og = NodeGroup::default();
    let sn1_i = og.add_node(Dummy::default())?;
    let sn2_i = og.add_node(Dummy::default())?;
    og.connect_nodes(sn1_i, "output_1", sn2_i, "input_1", Length::zero())?;
    assert!(og.ports().names(&PortType::Input).is_empty());
    assert!(og.ports().names(&PortType::Output).is_empty());
    og.map_input_port(sn1_i, "input_1", "input_1")?;
    assert!(
        og.ports()
            .names(&PortType::Input)
            .contains(&("input_1".to_string()))
    );
    og.map_output_port(sn2_i, "output_1", "output_1")?;
    assert!(
        og.ports()
            .names(&PortType::Output)
            .contains(&("output_1".to_string()))
    );
    Ok(())
}

#[test]
fn ports_inverted() -> OpmResult<()> {
    let mut og = NodeGroup::default();
    let sn1_i = og.add_node(Dummy::default())?;
    let sn2_i = og.add_node(Dummy::default())?;
    og.connect_nodes(sn1_i, "output_1", sn2_i, "input_1", Length::zero())?;
    og.map_input_port(sn1_i, "input_1", "input_1")?;
    og.map_output_port(sn2_i, "output_1", "output_1")?;
    og.set_inverted(true)?;
    assert!(
        og.ports()
            .names(&PortType::Output)
            .contains(&("input_1".to_string()))
    );
    assert!(
        og.ports()
            .names(&PortType::Input)
            .contains(&("output_1".to_string()))
    );
    Ok(())
}

#[test]
fn report() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    scenery.add_node(Dummy::default())?;
    let report = scenery.toplevel_report(AnalyzerKind::Energy)?;
    assert!(
        ron::ser::to_string_pretty(&report, ron::ser::PrettyConfig::new().new_line("\n")).is_ok()
    );
    Ok(())
}

#[test]
fn report_empty() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    AnalysisEnergy::analyze(
        &mut scenery,
        LightSpectra::default(),
        &EnergyConfig::default(),
    )?;
    scenery.toplevel_report(AnalyzerKind::Energy)?;
    Ok(())
}

#[test]
fn analyze_dummy() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let node1 = scenery.add_node(Dummy::default())?;
    let node2 = scenery.add_node(Dummy::default())?;
    scenery.connect_nodes(node1, "output_1", node2, "input_1", Length::zero())?;
    AnalysisEnergy::analyze(
        &mut scenery,
        LightSpectra::default(),
        &EnergyConfig::default(),
    )?;
    Ok(())
}

#[test]
fn analyze_empty() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    AnalysisEnergy::analyze(
        &mut scenery,
        LightSpectra::default(),
        &EnergyConfig::default(),
    )?;
    Ok(())
}

#[test]
fn analyze_energy_threshold() -> OpmResult<()> {
    let mut rays = Rays::from(Ray::new_collimated(
        millimeter!(0., 0., 0.),
        nanometer!(1053.0),
        joule!(1.0),
    )?);
    rays.add_ray(Ray::new_collimated(
        millimeter!(0., 0., 0.),
        nanometer!(1053.0),
        joule!(0.1),
    )?);
    let ray_data_builder = RayDataSource::Raw(rays);
    let mut scenery = NodeGroup::default();
    let i_s = scenery.add_node(SourcePort::default())?;

    let mut em = EnergyMeter::default();
    em.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let i_e = scenery.add_node(em)?;
    scenery.connect_nodes(i_s, "output_1", i_e, "input_1", Length::zero())?;
    let mut raytrace_config = RayTraceConfig::default();
    raytrace_config.set_min_energy_per_ray(joule!(0.5))?;
    raytrace_config.map_source(i_s, ray_data_builder.into());
    AnalysisRayTrace::analyze(&mut scenery, LightRays::default(), &raytrace_config)?;
    let uuid = scenery.node(i_e)?.uuid().as_simple().to_string();
    let NodeReportResult::Report(report) = scenery
        .node(i_e)?
        .node_report(&uuid, AnalyzerKind::RayTrace)?
    else {
        panic!("NodeReportResult should be `Report`");
    };
    if let Proptype::Energy(e) = report.properties().get("Energy")? {
        assert_eq!(e, &joule!(1.0));
    } else {
        panic!("could not get energy")
    }
    Ok(())
}

#[test]
fn get_optic_surface_mut() {
    let mut scenery = NodeGroup::default();
    assert!(scenery.get_optic_surface_mut("input_1").is_none())
}

#[test]
fn delete_mapped_node_cleans_up_outer_connections() -> OpmResult<()> {
    let mut outer_group = NodeGroup::new("outer_group");
    let outer_id = outer_group.node_attr().uuid();
    let mut inner_group = NodeGroup::new("inner_group");

    let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
    inner_group.map_output_port(n_inside, "output_1", "ext_out")?;

    let inner_id = outer_group.add_node(inner_group)?;
    let n_outside = outer_group.add_node(Dummy::new("outside_node"))?;
    outer_group.connect_nodes(inner_id, "ext_out", n_outside, "input_1", Length::zero())?;

    assert_eq!(outer_group.connections().len(), 1);

    let delta = outer_group.delete_node(n_inside)?;
    assert_eq!(outer_group.connections().len(), 0);

    let GraphDelta::NodeDeleted(deletion_delta) = &delta else {
        panic!("Expected GraphDelta::NodeDeleted variant from delete_node");
    };

    assert_eq!(deletion_delta.target_node_id, n_inside);
    assert_eq!(deletion_delta.deleted_nodes.len(), 1);
    assert_eq!(deletion_delta.deleted_nodes[0].node.uuid(), n_inside);
    assert_eq!(deletion_delta.deleted_nodes[0].parent_group_id, inner_id);

    assert_eq!(deletion_delta.removed_port_mappings.len(), 1);
    let port_mapping = &deletion_delta.removed_port_mappings[0];
    assert_eq!(port_mapping.group_id, inner_id);
    assert_eq!(port_mapping.port_type, PortType::Output);
    assert_eq!(port_mapping.external_name, "ext_out");
    assert_eq!(port_mapping.internal_node_id, n_inside);
    assert_eq!(port_mapping.internal_port_name, "output_1");

    assert_eq!(deletion_delta.removed_connections.len(), 1);
    let conn_record = &deletion_delta.removed_connections[0];
    assert_eq!(conn_record.parent_group_id, outer_id);
    assert_eq!(conn_record.connection.src_id, inner_id);
    assert_eq!(conn_record.connection.src_port, "ext_out");
    assert_eq!(conn_record.connection.target_id, n_outside);
    assert_eq!(conn_record.connection.target_port, "input_1");

    outer_group.apply_undo(&delta)?;

    assert!(outer_group.exists(n_inside));
    assert_eq!(outer_group.connections().len(), 1);
    let restored_conn = &outer_group.connections()[0];
    assert_eq!(restored_conn.src_id, inner_id);
    assert_eq!(restored_conn.src_port, "ext_out");
    assert_eq!(restored_conn.target_id, n_outside);
    assert_eq!(restored_conn.target_port, "input_1");

    Ok(())
}

/// Regression test for a deletion that orphans several connections at once: removing one moves
/// the last one to its index, so the next one was missed.
#[test]
fn delete_mapped_node_cleans_up_all_outer_connections() -> OpmResult<()> {
    let mut outer_group = NodeGroup::new("outer_group");
    let mut inner_group = NodeGroup::new("inner_group");
    let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
    inner_group.map_input_port(n_inside, "input_1", "ext_in")?;
    inner_group.map_output_port(n_inside, "output_1", "ext_out")?;
    let inner_id = outer_group.add_node(inner_group)?;
    let n_before = outer_group.add_node(Dummy::new("before"))?;
    let n_after = outer_group.add_node(Dummy::new("after"))?;
    outer_group.connect_nodes(n_before, "output_1", inner_id, "ext_in", Length::zero())?;
    outer_group.connect_nodes(inner_id, "ext_out", n_after, "input_1", Length::zero())?;

    let delta = outer_group.delete_node(n_inside)?;
    assert_eq!(outer_group.connections().len(), 0);

    outer_group.apply_undo(&delta)?;
    assert_eq!(outer_group.connections().len(), 2);
    Ok(())
}

#[test]
fn delete_mapped_node_cleans_up_nested_outer_connections() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let mut mid_group = NodeGroup::new("mid_group");
    let mut inner_group = NodeGroup::new("inner_group");

    let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
    inner_group.map_output_port(n_inside, "output_1", "ext_inner")?;

    let inner_id = mid_group.add_node(inner_group)?;
    mid_group.map_output_port(inner_id, "ext_inner", "ext_mid")?;

    let mid_id = top_group.add_node(mid_group)?;
    let n_outside = top_group.add_node(Dummy::new("outside_node"))?;
    top_group.connect_nodes(mid_id, "ext_mid", n_outside, "input_1", Length::zero())?;

    assert_eq!(top_group.connections().len(), 1);

    let delta = top_group.delete_node(n_inside)?;
    assert_eq!(top_group.connections().len(), 0);

    let GraphDelta::NodeDeleted(deletion_delta) = &delta else {
        panic!("Expected GraphDelta::NodeDeleted variant from delete_node");
    };

    assert_eq!(deletion_delta.deleted_nodes.len(), 1);
    assert_eq!(deletion_delta.removed_connections.len(), 1);
    assert_eq!(deletion_delta.removed_port_mappings.len(), 2);

    top_group.apply_undo(&delta)?;

    assert_eq!(top_group.connections().len(), 1);
    assert!(top_group.exists(n_inside));

    Ok(())
}

/// The root reports itself, every other node the group holding it however deep it sits, and an
/// unknown uuid is an error.
#[test]
fn parent_group_id_or_self() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let top_id = top_group.node_attr().uuid();
    let mut inner_group = NodeGroup::new("inner_group");
    let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
    let inner_id = top_group.add_node(inner_group)?;
    let n_top = top_group.add_node(Dummy::new("top_node"))?;

    assert_eq!(top_group.parent_group_id_or_self(top_id)?, top_id);
    assert_eq!(top_group.parent_group_id_or_self(n_top)?, top_id);
    assert_eq!(top_group.parent_group_id_or_self(inner_id)?, top_id);
    assert_eq!(top_group.parent_group_id_or_self(n_inside)?, inner_id);
    assert!(top_group.parent_group_id_or_self(Uuid::new_v4()).is_err());
    Ok(())
}

/// The hierarchy runs from the node itself up to the root, each entry with its name, however
/// deep the node sits; the root reports only itself, and an unknown uuid is an error.
#[test]
fn get_node_hierarchy_bottom_up() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let top_id = top_group.node_attr().uuid();
    let mut deep_group = NodeGroup::new("deep_group");
    let n_deep = deep_group.add_node(Dummy::new("deep_node"))?;
    let mut inner_group = NodeGroup::new("inner_group");
    let deep_id = inner_group.add_node(deep_group)?;
    let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
    let inner_id = top_group.add_node(inner_group)?;
    let n_top = top_group.add_node(Dummy::new("top_node"))?;

    let entry = |id: Uuid, name: &str| (id, name.to_string());
    assert_eq!(
        top_group.get_node_hierarchy_bottom_up(n_deep)?,
        vec![
            entry(n_deep, "deep_node"),
            entry(deep_id, "deep_group"),
            entry(inner_id, "inner_group"),
            entry(top_id, "top_group"),
        ]
    );
    assert_eq!(
        top_group.get_node_hierarchy_bottom_up(n_inside)?,
        vec![
            entry(n_inside, "inside_node"),
            entry(inner_id, "inner_group"),
            entry(top_id, "top_group"),
        ]
    );
    assert_eq!(
        top_group.get_node_hierarchy_bottom_up(inner_id)?,
        vec![entry(inner_id, "inner_group"), entry(top_id, "top_group")]
    );
    assert_eq!(
        top_group.get_node_hierarchy_bottom_up(n_top)?,
        vec![entry(n_top, "top_node"), entry(top_id, "top_group")]
    );
    assert_eq!(
        top_group.get_node_hierarchy_bottom_up(top_id)?,
        vec![entry(top_id, "top_group")]
    );
    assert!(
        top_group
            .get_node_hierarchy_bottom_up(Uuid::new_v4())
            .is_err()
    );
    Ok(())
}

/// A reference may sit in the group of its target or in any group enclosing it, since the
/// target lies inside its home group either way; a reference to a group may sit next to it.
#[test]
fn check_reference_placement_allows_a_target_inside_the_home_group() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let top_id = top_group.node_attr().uuid();
    let mut inner_group = NodeGroup::new("inner_group");
    let n_inside = inner_group.add_node(Dummy::new("inside_node"))?;
    let inner_id = top_group.add_node(inner_group)?;
    let n_top = top_group.add_node(Dummy::new("top_node"))?;

    top_group.check_reference_placement(n_top, top_id)?;
    top_group.check_reference_placement(n_inside, inner_id)?;
    top_group.check_reference_placement(n_inside, top_id)?;
    top_group.check_reference_placement(inner_id, top_id)?;
    Ok(())
}

/// A reference cannot reach a target in a sibling group, nor one in a group enclosing its own.
#[test]
fn check_reference_placement_rejects_a_target_outside_the_home_group() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let mut group_a = NodeGroup::new("group_a");
    let n_a = group_a.add_node(Dummy::new("node_a"))?;
    top_group.add_node(group_a)?;
    let b_id = top_group.add_node(NodeGroup::new("group_b"))?;
    let n_top = top_group.add_node(Dummy::new("top_node"))?;

    for target in [n_a, n_top] {
        let error = top_group
            .check_reference_placement(target, b_id)
            .unwrap_err();
        assert!(error.to_string().contains("cannot reach"), "{error}");
    }
    let error = top_group.check_reference_placement(n_a, b_id).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("'top_group > group_b' cannot reach 'top_group > group_a > node_a'"),
        "the message names both places from the outermost group down: {error}"
    );
    Ok(())
}

/// A reference to a group cannot sit in that group or in a group nested in it: the group would
/// contain its own reference.
#[test]
fn check_reference_placement_rejects_a_home_inside_the_target() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let mut outer = NodeGroup::new("outer");
    let nested_id = outer.add_node(NodeGroup::new("nested"))?;
    let outer_id = top_group.add_node(outer)?;

    for home in [outer_id, nested_id] {
        let error = top_group
            .check_reference_placement(outer_id, home)
            .unwrap_err();
        assert!(
            error.to_string().contains("itself or lies inside it"),
            "{error}"
        );
    }
    Ok(())
}

/// A uuid that is not part of the group is an error, never a silent pass.
#[test]
fn check_reference_placement_rejects_unknown_nodes() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let top_id = top_group.node_attr().uuid();
    let n_top = top_group.add_node(Dummy::new("top_node"))?;

    assert!(
        top_group
            .check_reference_placement(Uuid::new_v4(), top_id)
            .is_err()
    );
    assert!(
        top_group
            .check_reference_placement(n_top, Uuid::new_v4())
            .is_err()
    );
    Ok(())
}

/// A reference to a node that was never added to the model.
fn reference_to_nowhere() -> OpmResult<NodeReference> {
    NodeReference::from_node(&OpticRef::new(Box::new(Dummy::new("nowhere"))))
}

/// Every reference that cannot reach its target is listed, however deep it sits, in the order
/// the nodes were added; a reference in its target's group or above it is not.
#[test]
fn unresolvable_references_lists_those_that_cannot_reach_their_target() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let n_top = top_group.add_node(Dummy::new("top_node"))?;
    let top_node = top_group.node(n_top)?;
    let mut group_a = NodeGroup::new("group_a");
    let n_a = group_a.add_node(Dummy::new("node_a"))?;
    let node_a = group_a.node(n_a)?;
    group_a.add_node(NodeReference::from_node(&node_a)?)?;
    let mut group_b = NodeGroup::new("group_b");
    let sideways = group_b.add_node(NodeReference::from_node(&node_a)?)?;
    let upward = group_b.add_node(NodeReference::from_node(&top_node)?)?;
    top_group.add_node(group_a)?;
    top_group.add_node(group_b)?;
    top_group.add_node(NodeReference::from_node(&node_a)?)?;
    let dangling = top_group.add_node(reference_to_nowhere()?)?;

    let listed: Vec<Uuid> = top_group
        .unresolvable_references()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(listed, vec![sideways, upward, dangling]);
    Ok(())
}

/// A model whose references all resolve passes; otherwise the error names each reference that
/// cannot reach its target and says why.
#[test]
fn validate_references_names_every_reference_that_cannot_reach_its_target() -> OpmResult<()> {
    let mut top_group = NodeGroup::new("top_group");
    let mut group_a = NodeGroup::new("group_a");
    let n_a = group_a.add_node(Dummy::new("node_a"))?;
    let node_a = group_a.node(n_a)?;
    top_group.add_node(group_a)?;
    top_group.add_node(NodeReference::from_node(&node_a)?)?;
    top_group.validate_references()?;

    let mut group_b = NodeGroup::new("group_b");
    group_b.add_node(NodeReference::from_node(&node_a)?)?;
    top_group.add_node(group_b)?;
    top_group.add_node(reference_to_nowhere()?)?;
    let message = top_group.validate_references().unwrap_err().to_string();
    assert!(
        message.contains(
            "'ref (node_a)': a reference in 'top_group > group_b' cannot reach 'top_group > group_a > node_a'"
        ),
        "{message}"
    );
    assert!(
        message.contains("'ref (nowhere)': the node it refers to"),
        "{message}"
    );
    Ok(())
}

mod group_port_mapping_tests {
    use super::super::*;
    use crate::{
        meter,
        nodes::{BeamSplitter, Dummy},
    };

    #[test]
    fn connecting_already_mapped_port() -> OpmResult<()> {
        let mut group = NodeGroup::new("g");
        let n1 = group.add_node(Dummy::new("n1"))?;
        group.map_input_port(n1, "input_1", "in")?;
        let n2 = group.add_node(Dummy::default())?;
        let error = group
            .connect_nodes(n2, "output_1", n1, "input_1", meter!(0.))
            .unwrap_err();
        assert!(error.to_string().contains("'input_1'"), "{error}");
        Ok(())
    }

    /// A mapped port blocks only itself: the other ports of the node stay free to connect, on the
    /// input side and on the output side.
    #[test]
    fn connecting_a_free_port_of_a_node_with_a_mapped_port() -> OpmResult<()> {
        let mut group = NodeGroup::new("g");
        let splitter = group.add_node(BeamSplitter::default())?;
        let before = group.add_node(Dummy::default())?;
        let after = group.add_node(Dummy::default())?;
        group.map_input_port(splitter, "input_1", "in")?;
        group.map_output_port(splitter, "out2_trans2_refl1", "out")?;
        group.connect_nodes(before, "output_1", splitter, "input_2", meter!(0.1))?;
        group.connect_nodes(splitter, "out1_trans1_refl2", after, "input_1", meter!(0.1))?;
        assert_eq!(group.connections().len(), 2);
        assert_eq!(group.graph().port_map(&PortType::Input).len(), 1);
        assert_eq!(group.graph().port_map(&PortType::Output).len(), 1);
        Ok(())
    }
}
