//! Graphviz DOT and SVG graph generation for optical systems.
pub mod dottable;
pub use dottable::{Dottable, NodeDotRenderer, NodeLayout, format_node_to_dot};

use crate::error::{ReporterError, ReporterResult};
use askama::Template;
use opossum_core::{
    core_optics::{NodeAttrExt, PortType},
    nodes::NodeGroup,
    properties::proptype::format_quantity,
};
use std::{fs, path::Path};
use uom::si::length::meter;
use uuid::Uuid;

/// Represents an item inside a DOT group: either a rendered leaf node or an expanded subgraph.
enum DotItem {
    /// Pre-formatted DOT block for a single optical node (including its HTML-like table label).
    Node(String),
    /// Expanded child `NodeGroup` rendered as a Graphviz cluster subgraph.
    Subgraph(DotSubgraph),
}

/// Template data for an expanded `NodeGroup` cluster subgraph.
struct DotSubgraph {
    uuid: String,
    label: String,
    content: String,
}

/// Template data for a directed port-to-port connection in DOT syntax.
struct DotEdge {
    src: String,
    target: String,
    distance: String,
}

/// Askama template for rendering the nodes and edges of a single [`NodeGroup`].
#[derive(Template)]
#[template(path = "dot_group.dot", escape = "none")]
struct DotGroupTemplate {
    items: Vec<DotItem>,
    edges: Vec<DotEdge>,
}

/// Askama template for the top-level Graphviz `digraph` document.
#[derive(Template)]
#[template(path = "scenery.dot", escape = "none")]
struct SceneryDotTemplate<'a> {
    rankdir: &'a str,
    root_group: String,
}

/// Recursively resolves the endpoint string (`i<uuid>:"<port>"`) for a port connection.
fn resolve_port_endpoint(
    group: &NodeGroup,
    node_uuid: Uuid,
    port_name: &str,
    port_type: PortType,
) -> ReporterResult<String> {
    let node_idx = group
        .graph()
        .node_idx_by_uuid(node_uuid)
        .ok_or_else(|| ReporterError::Other(format!("Node {node_uuid} not found in group")))?;
    let node_ref = group.graph().node_by_idx(node_idx)?;
    let node_id = format!("i{}", node_ref.uuid().as_simple());
    if let Some(group_node) = node_ref.as_any().downcast_ref::<NodeGroup>()
        && group_node.expand_view()?
    {
        let effective_port_type = if group_node.graph().is_inverted() {
            port_type.opposite()
        } else {
            port_type
        };
        let port_info = group_node
            .graph()
            .port_map(&effective_port_type)
            .get(port_name)
            .ok_or_else(|| {
                ReporterError::Other(format!(
                    "Port {port_name} is not mapped in group {}",
                    group_node.name()
                ))
            })?;
        return resolve_port_endpoint(group_node, port_info.0, &port_info.1, port_type);
    }
    let escaped_port_name = port_name.replace('"', "\\\"");
    Ok(format!("{node_id}:\"{escaped_port_name}\""))
}

/// Builds and renders the DOT body for a `NodeGroup` using [`DotGroupTemplate`].
fn render_group_dot(group: &NodeGroup, rankdir: &str) -> ReporterResult<String> {
    let sorted = group.graph().topologically_sorted()?;
    let mut items = Vec::with_capacity(sorted.len());

    for idx in &sorted {
        let node_ref = group.graph().node_by_idx(*idx)?;
        let uuid = node_ref.node_attr().uuid().as_simple().to_string();
        let node_name = node_ref.name();
        let inverted = node_ref.inverted();
        let ports = node_ref.ports();

        if let Some(subgroup) = node_ref.as_any().downcast_ref::<NodeGroup>()
            && subgroup.expand_view()?
        {
            let inv_str = if inverted { " (inv)" } else { "" };
            let content = render_group_dot(subgroup, rankdir)?;
            items.push(DotItem::Subgraph(DotSubgraph {
                uuid,
                label: format!("{node_name}{inv_str}"),
                content,
            }));
            continue;
        }

        let dot_cell = format_node_to_dot(
            &uuid,
            node_name,
            inverted,
            &ports,
            rankdir,
            node_ref.node_color(),
        )?;
        items.push(DotItem::Node(dot_cell));
    }

    let connections = group.graph().connections();
    let mut edges = Vec::with_capacity(connections.len());
    for conn in connections {
        let src = resolve_port_endpoint(group, conn.src_id, &conn.src_port, PortType::Output)?;
        let target =
            resolve_port_endpoint(group, conn.target_id, &conn.target_port, PortType::Input)?;
        edges.push(DotEdge {
            src,
            target,
            distance: format_quantity(meter, conn.distance),
        });
    }

    let group_template = DotGroupTemplate { items, edges };
    group_template
        .render()
        .map_err(|e| ReporterError::Template(format!("Failed to render DOT group template: {e}")))
}

/// Generates a Graphviz DOT representation of the given optical scenery.
///
/// # Errors
/// Returns an error if the graph traversal or DOT template rendering fails.
pub fn scenery_to_dot(scenery: &NodeGroup, rankdir: &str) -> ReporterResult<String> {
    let rankdir = if rankdir == "LR" { "LR" } else { "TB" };
    let root_group = render_group_dot(scenery, rankdir)?;
    let template = SceneryDotTemplate {
        rankdir,
        root_group,
    };
    template
        .render()
        .map_err(|e| ReporterError::Template(format!("Failed to render scenery DOT template: {e}")))
}

/// Converts a DOT string into an SVG string using the pure-Rust `graphviz-pure` engine.
///
/// The diagnostics of the engine go to the debug log only: they concern the picture of the graph,
/// as the guessed width of the "μ" in a distance, and never the model.
///
/// # Errors
/// Returns an error if parsing the DOT syntax, laying out the graph, or SVG rendering fails.
pub fn dot_to_svg(dot_string: &str) -> ReporterResult<String> {
    let rendered = graphviz_pure::render_dot(dot_string, "dot", "svg")
        .map_err(|e| ReporterError::Graphviz(format!("conversion to SVG failed: {e}")))?;
    for diag in rendered.diagnostics() {
        log::debug!("Graphviz diagnostic: {diag:?}");
    }
    Ok(rendered.into_output())
}

/// Creates `scenery.svg` in the specified directory.
///
/// # Errors
/// Returns an error if creating the directory, rendering the SVG, or writing the file fails.
pub fn create_scenery_svg(scenery: &NodeGroup, output_dir: &Path) -> ReporterResult<()> {
    if !output_dir.exists() {
        fs::create_dir_all(output_dir).map_err(|e| {
            ReporterError::Io(std::io::Error::new(
                e.kind(),
                format!("Failed to create directory '{}': {e}", output_dir.display()),
            ))
        })?;
    }
    let dot_str = scenery_to_dot(scenery, "")?;
    let svg_str = dot_to_svg(&dot_str)?;
    let svg_path = output_dir.join("scenery.svg");
    fs::write(&svg_path, &svg_str).map_err(|e| {
        ReporterError::Io(std::io::Error::new(
            e.kind(),
            format!("writing diagram file (.svg) failed: {e}"),
        ))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_traits::Zero;
    use opossum_core::{
        core_optics::OpticNode,
        nodes::{Dummy, EnergyMeter, SourcePort},
        opm_document::OpmDocument,
    };

    #[test]
    fn test_scenery_to_dot() -> ReporterResult<()> {
        let mut scenery = NodeGroup::new("Nested Group Dot test");
        let i_s = scenery.add_node(SourcePort::default())?;
        let mut group = NodeGroup::default();
        group.set_expand_view(true)?;
        let g_n1 = group.add_node(Dummy::new("node1"))?;
        group.map_input_port(g_n1, "input_1", "input_1")?;
        group.map_output_port(g_n1, "output_1", "output_1")?;
        let i_g = scenery.add_node(group)?;
        let i_d = scenery.add_node(EnergyMeter::default())?;
        scenery.connect_nodes(
            i_s,
            "output_1",
            i_g,
            "input_1",
            uom::si::f64::Length::zero(),
        )?;
        scenery.connect_nodes(
            i_g,
            "output_1",
            i_d,
            "input_1",
            uom::si::f64::Length::zero(),
        )?;
        // Empty or unknown rankdir must fall back to "TB"
        let dot = scenery_to_dot(&scenery, "")?;
        assert!(dot.contains("digraph {"));
        assert!(dot.contains("rankdir = \"TB\";"));
        assert!(dot.contains("subgraph i"));
        Ok(())
    }

    #[test]
    fn test_create_scenery_svg() -> ReporterResult<()> {
        let document =
            OpmDocument::from_file(Path::new("./files_for_testing/opm/opticscenery.opm"))?;
        let temp_dir = tempfile::tempdir()?;
        // Also test automatic creation of a non-existent subdirectory
        let nested_out_dir = temp_dir.path().join("nested_diagrams");
        create_scenery_svg(document.scenery(), &nested_out_dir)?;
        let svg_file = nested_out_dir.join("scenery.svg");
        assert!(svg_file.is_file());
        let svg_content = fs::read_to_string(&svg_file)?;
        assert!(svg_content.contains("<svg"));
        Ok(())
    }

    #[test]
    fn test_collapsed_group_with_numeric_prefixed_port_name() -> ReporterResult<()> {
        let mut scenery = NodeGroup::new("Collapsed Group UUID Port Test");
        let i_s = scenery.add_node(SourcePort::default())?;
        let mut group = NodeGroup::new("group");
        group.set_expand_view(false)?;
        let g_n1 = group.add_node(Dummy::new("dummy"))?;
        let uuid_port_name = "39fb599df71a4c31a280994255bd0387";
        group.map_input_port(g_n1, "input_1", uuid_port_name)?;
        let i_g = scenery.add_node(group)?;
        scenery.connect_nodes(
            i_s,
            "output_1",
            i_g,
            uuid_port_name,
            uom::si::f64::Length::zero(),
        )?;
        let dot = scenery_to_dot(&scenery, "TB")?;
        assert!(dot.contains(&format!(":\"{uuid_port_name}\"")));
        Ok(())
    }

    #[test]
    fn test_dot_to_svg_invalid_syntax() {
        let res = dot_to_svg("this is not valid dot syntax {{{");
        assert!(matches!(res, Err(ReporterError::Graphviz(_))));
    }

    #[test]
    fn test_resolve_port_endpoint_errors_and_inverted_group() -> ReporterResult<()> {
        let mut scenery = NodeGroup::new("Error & Inversion Test");
        let unknown_uuid = Uuid::new_v4();
        let err_missing_node =
            resolve_port_endpoint(&scenery, unknown_uuid, "input_1", PortType::Input);
        assert!(matches!(err_missing_node, Err(ReporterError::Other(_))));

        // Expanded group without mapped port -> error
        let mut unmapped_group = NodeGroup::new("unmapped");
        unmapped_group.set_expand_view(true)?;
        let unmapped_id = scenery.add_node(unmapped_group)?;
        let err_unmapped =
            resolve_port_endpoint(&scenery, unmapped_id, "missing_port", PortType::Input);
        assert!(matches!(err_unmapped, Err(ReporterError::Other(_))));

        // Inverted expanded group swaps input/output port map lookup
        let mut inv_group = NodeGroup::new("inverted_group");
        inv_group.set_expand_view(true)?;
        let inner_dummy = inv_group.add_node(Dummy::new("inner"))?;
        inv_group.map_input_port(inner_dummy, "input_1", "mapped_in")?;
        inv_group.map_output_port(inner_dummy, "output_1", "mapped_out")?;
        inv_group.set_inverted(true)?;
        let inv_group_id = scenery.add_node(inv_group)?;

        let resolved =
            resolve_port_endpoint(&scenery, inv_group_id, "mapped_out", PortType::Input)?;
        assert_eq!(
            resolved,
            format!("i{}:\"output_1\"", inner_dummy.as_simple())
        );
        Ok(())
    }
}
