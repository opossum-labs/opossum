#![warn(missing_docs)]
//! # DOT Graph Export
//!
//! Provides traits and implementations for exporting the optical system as a graph
//! in (graphviz) DOT format. Enables visualization and analysis of node connectivity and structure.
//! Types implementing [`Dottable`] can be rendered as graph nodes and edges.
use num_traits::ToPrimitive;
use opossum_core::core_optics::{OpticPorts, PortType};
use opossum_core::error::OpmResult;
use std::fmt::Write as _;

/// Structure for holding the calculated layout parameters for the node's table representation.
pub struct NodeLayout {
    node_cell_size: usize,
    num_cells: usize,
    row_col_span: usize,
    input_port_start: usize,
    output_port_start: usize,
}

/// This trait deals with the translation of the [`NodeGroup`](crate::nodes::NodeGroup) structure to the dot-file
/// format which is needed to visualize the graphs
pub trait Dottable {
    /// Return component type specific code in 'dot' format for `graphviz` visualization.
    ///
    /// # Errors
    /// This function returns an error if the overridden particular implementation generates an error.
    fn to_dot(
        &self,
        node_index: &str,
        name: &str,
        inverted: bool,
        ports: &OpticPorts,
        rankdir: &str,
    ) -> OpmResult<String> {
        let inv_string = if inverted { " (inv)" } else { "" };
        let node_name = format!("{name}{inv_string}");
        let mut dot_str = format!("\ti{node_index} [\n\t\tshape=plaintext\n");
        let mut indent_level = 2;

        dot_str.push_str(&self.add_html_like_labels(&node_name, &mut indent_level, ports, rankdir));
        Ok(dot_str)
    }
    /// Create the dot-string of each defined port
    ///
    /// # Attributes
    /// * `port_name`:  Name of the port, stored in the table cell
    /// * `input_flag`: Boolean that describes if the port is an input or an output. True for inputs, false for outputs.
    /// * `port_index`: Index of the port for this specific Node
    ///
    /// # Returns
    /// Returns the String that describes the table cell of the ports.
    fn create_port_cell_str(&self, port_name: &str, input_flag: bool, port_index: usize) -> String {
        // inputs marked as green, outputs as blue
        let color_str = if input_flag {
            "\"lightgreen\""
        } else {
            "\"lightblue\""
        };
        // part of the tooltip that describes if the port is an input or output
        let in_out_str = if input_flag {
            "Input port"
        } else {
            "Output port"
        };
        format!(
            "<TD WIDTH=\"16\" HEIGHT=\"16\" FIXEDSIZE=\"TRUE\" PORT=\"{port_name}\" BORDER=\"1\" BGCOLOR={color_str} HREF=\"\" TOOLTIP=\"{in_out_str} {port_index}: {port_name}\">{port_index}</TD>\n"
        )
    }
    /// Defines the displayed color of the node
    ///
    /// # Returns
    /// Returns the color string of the node.
    fn node_color(&self) -> &'static str {
        "lightgray"
    }
    /// Creates the start- or end-sequence of an html-like container within the dot file
    ///
    /// # Attributes
    /// * `container_str`:  The inner string that is wrapped in this container
    /// * `indent_level`:   Intendation level when creating the dot file. Just for readability
    /// * `start_flag`:     Boolean that describes if the container starts or ends here. True for sart, false otherwise.
    /// * `indent_incr`:    Defines if the indentation level increases, drops or remains the same. Just for readability.
    ///
    /// # Returns
    /// Returns the String that describes the start- or end-sequence of an html-like container.
    fn create_html_like_container(
        &self,
        container_str: &str,
        indent_level: &mut usize,
        start_flag: bool,
        indent_incr: i32,
    ) -> String {
        let container = match container_str {
            "row" => {
                if start_flag {
                    "<TR BORDER=\"0\">"
                } else {
                    "</TR>"
                }
            }
            "table" => {
                if start_flag {
                    "<TABLE BORDER=\"0\" CELLBORDER=\"0\" CELLSPACING=\"0\" CELLPADDING=\"0\" ALIGN=\"CENTER\">"
                } else {
                    "</TABLE>"
                }
            }
            _ => "Invalid container string!",
        };

        let new_str = "\t".repeat(*indent_level) + container + "\n";
        *indent_level = indent_level.saturating_add_signed(indent_incr as isize);

        new_str
    }

    /// Helper method to calculate layout parameters for the node table.
    fn calculate_layout(
        &self,
        node_name: &str,
        input_port_num: usize,
        output_port_num: usize,
    ) -> NodeLayout {
        let max_ports = input_port_num.max(output_port_num);
        let (num_cells, row_col_span) = if max_ports > 1 {
            ((max_ports + 1) * 2 + 1, max_ports * 2 + 1)
        } else {
            (7, 5)
        };
        let body_cells = num_cells - 2;
        let node_name_chars = node_name.len().to_f64().unwrap_or(0.0);
        let min_width_from_ports = 16 * (max_ports * 2 + 1);
        // Courier at 10pt has an exact advance width of 6.0pt per character; add 16pt horizontal padding.
        let min_width_from_name = node_name_chars
            .mul_add(6.0, 16.0)
            .ceil()
            .to_usize()
            .unwrap_or(80);
        let required_body_width = min_width_from_ports.max(min_width_from_name).max(80);
        let single_cell_size = required_body_width.div_ceil(body_cells);
        let node_cell_size = single_cell_size * body_cells;
        let input_port_start = if num_cells > 7 || max_ports > 1 {
            max_ports - input_port_num + 2
        } else {
            3
        };
        let output_port_start = if num_cells > 7 || max_ports > 1 {
            max_ports - output_port_num + 2
        } else {
            3
        };
        NodeLayout {
            node_cell_size,
            num_cells,
            row_col_span,
            input_port_start,
            output_port_start,
        }
    }

    /// Helper method to create the main body cell of the node.
    fn create_node_body_cell(&self, node_name: &str, rankdir: &str, layout: &NodeLayout) -> String {
        let (width, height) = if rankdir == "LR" {
            (layout.node_cell_size, layout.node_cell_size)
        } else {
            (layout.node_cell_size, 16 + layout.row_col_span - 1)
        };

        format!(
            "<TD FIXEDSIZE=\"TRUE\" ROWSPAN=\"{}\" COLSPAN=\"{}\" BGCOLOR=\"{}\" WIDTH=\"{}\" HEIGHT=\"{}\" BORDER=\"1\" ALIGN=\"CENTER\" CELLPADDING=\"0\" STYLE=\"ROUNDED\">{}</TD>\n",
            layout.row_col_span,
            layout.row_col_span,
            self.node_color(),
            width,
            height,
            node_name
        )
    }

    /// Helper method to create empty spacer cells.
    fn create_spacer_cell(
        &self,
        ax_nums: (usize, usize),
        rankdir: &str,
        layout: &NodeLayout,
    ) -> String {
        let (row, col) = ax_nums;
        let is_corner =
            (row == 0 || row == layout.num_cells - 1) && (col == 1 || col == layout.num_cells - 2);
        let is_side_middle =
            (col == 0 || col == layout.num_cells - 1) && (row == 1 || row == layout.num_cells - 2);
        if is_corner || is_side_middle {
            let size = (layout.node_cell_size - (layout.num_cells - 4) * 16) / 2;
            let (width, height) = if rankdir == "LR" {
                ("16".to_string(), size.to_string())
            } else {
                (
                    if is_corner {
                        "16".to_string()
                    } else {
                        size.to_string()
                    },
                    "1".to_string(),
                )
            };
            return format!(
                "<TD FIXEDSIZE=\"TRUE\" ALIGN=\"CENTER\" WIDTH=\"{width}\" HEIGHT=\"{height}\"></TD>\n"
            );
        }
        // Default inner spacer
        let (width, height) = if rankdir == "LR" {
            ("16", "16")
        } else {
            ("16", "1")
        };
        format!(
            "<TD FIXEDSIZE=\"TRUE\" ALIGN=\"CENTER\" WIDTH=\"{width}\" HEIGHT=\"{height}\"></TD>\n"
        )
    }
    /// Creates the respective table cell of the optical node, depending on the number of ports and orientation of the node
    ///
    /// # Attributes
    /// * `ports`:          Reference to the input and output ports
    /// * `ports_count`:    Respective number of input and output ports
    /// * `ax_nums`:        Total number of rows and columns off the node table to display it correctly
    /// * `node_name`:      Name of the node
    ///
    /// # Returns
    /// Returns the String that describes the table cell of the node table.
    fn create_node_table_cells(
        &self,
        ports: (&Vec<String>, &Vec<String>),
        ports_count: (&mut usize, &mut usize),
        ax_nums: (usize, usize),
        node_name: &str,
        rankdir: &str,
    ) -> String {
        let (inputs, outputs) = ports;
        let (in_port_count, out_port_count) = ports_count;
        let (row, col) = ax_nums;

        let layout = self.calculate_layout(node_name, inputs.len(), outputs.len());

        // Try to create an input port cell
        if col == 0
            && *in_port_count < inputs.len()
            && row >= layout.input_port_start
            && (row - layout.input_port_start) % 2 == 0
        {
            let cell = self.create_port_cell_str(&inputs[*in_port_count], true, *in_port_count + 1);
            *in_port_count += 1;
            return cell;
        }
        // Try to create an output port cell
        if col == layout.num_cells - 1
            && *out_port_count < outputs.len()
            && row >= layout.output_port_start
            && (row - layout.output_port_start) % 2 == 0
        {
            let cell =
                self.create_port_cell_str(&outputs[*out_port_count], false, *out_port_count + 1);
            *out_port_count += 1;
            return cell;
        }

        // Try to create the main node body cell
        if row == 1 && col == 1 {
            return self.create_node_body_cell(node_name, rankdir, &layout);
        }
        // Otherwise, create a spacer cell
        self.create_spacer_cell(ax_nums, rankdir, &layout)
    }

    /// Creates the html-like label that describes the node to be displayed via graphwiz
    ///
    /// # Attributes
    /// * `node_name`:      Name of the node
    /// * `indent_level`:   Intendation level when creating the dot file. Just for readability
    /// * `ports`:          Reference to the [`OpticPorts`] of the node
    /// * `rankdir`:        Describes the orientation in which the node graph is built. "LR" for left to right or "TB" or "" for top to bottom
    ///
    /// # Returns
    /// Returns the String that describes the complete node in a dot-string label.
    fn add_html_like_labels(
        &self,
        node_name: &str,
        indent_level: &mut usize,
        ports: &OpticPorts,
        rankdir: &str,
    ) -> String {
        let mut dot_str = "\t\tlabel=<\n".to_owned();

        let mut inputs = ports.names(&PortType::Input);
        let mut outputs = ports.names(&PortType::Output);
        let mut in_port_count = 0;
        let mut out_port_count = 0;
        inputs.sort();
        outputs.sort();

        let num_cells = if inputs.len() <= outputs.len() && outputs.len() > 1 {
            (outputs.len() + 1) * 2 + 1
        } else if inputs.len() > outputs.len() && inputs.len() > 1 {
            (inputs.len() + 1) * 2 + 1
        } else {
            7
        };

        // Start Table environment
        dot_str.push_str(&self.create_html_like_container("table", indent_level, true, 1));

        //create each cell of the table
        for row_num in 0..num_cells {
            dot_str.push_str(&self.create_html_like_container("row", indent_level, true, 1));
            for col_num in 0..num_cells {
                if rankdir == "LR"
                    && !(col_num > 1
                        && col_num < num_cells - 1
                        && row_num >= 1
                        && row_num < num_cells - 1)
                    && !(col_num >= 1
                        && col_num < num_cells - 1
                        && row_num > 1
                        && row_num < num_cells - 1)
                {
                    dot_str.push_str(&"\t".repeat(*indent_level));
                    dot_str.push_str(&self.create_node_table_cells(
                        (&inputs, &outputs),
                        (&mut in_port_count, &mut out_port_count),
                        (row_num, col_num),
                        node_name,
                        rankdir,
                    ));
                } else if rankdir != "LR"
                    && !(row_num > 1
                        && row_num < num_cells - 1
                        && col_num >= 1
                        && col_num < num_cells - 1)
                    && !(row_num >= 1
                        && row_num < num_cells - 1
                        && col_num > 1
                        && col_num < num_cells - 1)
                {
                    dot_str.push_str(&"\t".repeat(*indent_level));
                    dot_str.push_str(&self.create_node_table_cells(
                        (&inputs, &outputs),
                        (&mut in_port_count, &mut out_port_count),
                        (col_num, row_num),
                        node_name,
                        rankdir,
                    ));
                }
            }
            *indent_level -= 1;
            dot_str.push_str(&self.create_html_like_container("row", indent_level, false, 0));
        }
        //end table environment
        dot_str.push_str(&self.create_html_like_container("table", indent_level, false, -1));

        //end node-shape description
        let _ = writeln!(dot_str, "{}>];", "\t".repeat(*indent_level));
        dot_str
    }
}

/// Helper struct to render any node with a specified color to DOT format.
pub struct NodeDotRenderer {
    color: &'static str,
}

impl NodeDotRenderer {
    /// Creates a new [`NodeDotRenderer`] with the given node color.
    #[must_use]
    pub const fn new(color: &'static str) -> Self {
        Self { color }
    }
}

impl Dottable for NodeDotRenderer {
    fn node_color(&self) -> &'static str {
        self.color
    }
}

/// Formats an optical node into its Graphviz DOT representation.
///
/// # Errors
/// Returns an error if DOT string formatting fails.
pub fn format_node_to_dot(
    node_index: &str,
    name: &str,
    inverted: bool,
    ports: &OpticPorts,
    rankdir: &str,
    color: &'static str,
) -> OpmResult<String> {
    NodeDotRenderer::new(color).to_dot(node_index, name, inverted, ports, rankdir)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        error::ReporterResult,
        graphviz::{dot_to_svg, scenery_to_dot},
    };
    use num_traits::Zero;
    use opossum_core::{
        coatings::SplittingConfigBuilder,
        core_optics::{OpticPorts, PortType},
        error::OpmResult,
        nodes::{BeamSplitter, Dummy, EnergyMeter, Metertype, NodeGroup, SourcePort},
    };
    use uom::si::f64::Length;

    #[test]
    fn calculate_layout_single_and_multi_port() {
        let renderer = NodeDotRenderer::new("lightgray");

        // Short name, 1 input / 1 output -> minimum body width 80, 7 cells, span 5
        let layout_single = renderer.calculate_layout("Test", 1, 1);
        assert_eq!(layout_single.num_cells, 7);
        assert_eq!(layout_single.row_col_span, 5);
        assert_eq!(layout_single.node_cell_size, 80);
        assert_eq!(layout_single.input_port_start, 3);
        assert_eq!(layout_single.output_port_start, 3);

        // Long name (20 chars -> 20 * 6.0 + 16.0 = 136pt), body_cells = 5 -> ceil(136/5)*5 = 140
        let layout_long_name = renderer.calculate_layout("TwentyCharactersLong", 1, 1);
        assert_eq!(layout_long_name.node_cell_size, 140);

        // Multi-port node: 1 input, 3 outputs -> max_ports = 3 -> num_cells = 9, span = 7
        // min_width_from_ports = 16 * 7 = 112, body_cells = 7 -> ceil(112/7)*7 = 112
        let layout_multi = renderer.calculate_layout("Splitter", 1, 3);
        assert_eq!(layout_multi.num_cells, 9);
        assert_eq!(layout_multi.row_col_span, 7);
        assert_eq!(layout_multi.node_cell_size, 112);
        assert_eq!(layout_multi.input_port_start, 4);
        assert_eq!(layout_multi.output_port_start, 2);
    }

    #[test]
    fn create_port_cell_str_formats_input_and_output() {
        let renderer = NodeDotRenderer::new("lightgray");

        let in_cell = renderer.create_port_cell_str("input_1", true, 1);
        assert!(in_cell.contains("PORT=\"input_1\""));
        assert!(in_cell.contains("BGCOLOR=\"lightgreen\""));
        assert!(in_cell.contains("TOOLTIP=\"Input port 1: input_1\""));
        assert!(in_cell.contains("FIXEDSIZE=\"TRUE\""));
        assert!(in_cell.contains(">1</TD>"));

        let out_cell = renderer.create_port_cell_str("output_2", false, 2);
        assert!(out_cell.contains("PORT=\"output_2\""));
        assert!(out_cell.contains("BGCOLOR=\"lightblue\""));
        assert!(out_cell.contains("TOOLTIP=\"Output port 2: output_2\""));
        assert!(out_cell.contains(">2</TD>"));
    }

    #[test]
    fn create_html_like_container_handles_invalid_name() {
        let renderer = NodeDotRenderer::new("lightgray");
        let mut indent = 1;
        let invalid = renderer.create_html_like_container("unknown", &mut indent, true, 1);
        assert_eq!(invalid, "\tInvalid container string!\n");
        assert_eq!(indent, 2);
    }

    #[test]
    fn format_node_to_dot_inverted_and_orientations() -> OpmResult<()> {
        let mut ports = OpticPorts::default();
        ports.add(&PortType::Input, "in1")?;
        ports.add(&PortType::Output, "out1")?;

        // "MyLens (inv)" has 12 chars -> 12 * 6.0 + 16.0 = 88 -> rounded up to multiple of 5 = 90
        let dot_lr = format_node_to_dot("abc123", "MyLens", true, &ports, "LR", "lightblue")?;
        assert!(dot_lr.starts_with("\tiabc123 [\n\t\tshape=plaintext\n"));
        assert!(dot_lr.contains("BGCOLOR=\"lightblue\""));
        assert!(dot_lr.contains("WIDTH=\"90\" HEIGHT=\"90\""));
        assert!(dot_lr.contains(">MyLens (inv)</TD>"));
        assert!(dot_lr.ends_with("\t\t>];\n"));

        // "MyLens" has 6 chars -> 6 * 6.0 + 16.0 = 52 -> clamped to min body width 80
        let dot_tb = format_node_to_dot("abc123", "MyLens", false, &ports, "TB", "lightblue")?;
        assert!(dot_tb.contains("WIDTH=\"80\" HEIGHT=\"20\""));
        assert!(dot_tb.contains(">MyLens</TD>"));
        assert!(!dot_tb.contains("(inv)"));
        Ok(())
    }

    #[test]
    fn to_dot_empty() -> ReporterResult<()> {
        let scenery = NodeGroup::new("Test");

        let dot_tb = scenery_to_dot(&scenery, "TB")?;
        assert!(dot_tb.starts_with("digraph {\n"));
        assert!(dot_tb.contains("rankdir = \"TB\";"));
        assert!(dot_tb.contains("fontname=\"Courier\""));
        assert!(!dot_tb.contains("shape=plaintext"));
        assert!(!dot_tb.contains("->"));
        assert!(dot_to_svg(&dot_tb)?.contains("<svg"));

        let dot_lr = scenery_to_dot(&scenery, "LR")?;
        assert!(dot_lr.contains("rankdir = \"LR\";"));
        assert!(dot_to_svg(&dot_lr)?.contains("<svg"));
        Ok(())
    }

    #[test]
    fn to_dot_with_node() -> ReporterResult<()> {
        let mut scenery = NodeGroup::default();
        let node_uuid = scenery.add_node(Dummy::new("TestDummy"))?;
        let node_id = format!("i{}", node_uuid.as_simple());

        for rankdir in ["TB", "LR"] {
            let dot = scenery_to_dot(&scenery, rankdir)?;
            assert!(dot.contains(&format!("rankdir = \"{rankdir}\";")));
            assert!(dot.contains(&format!("\t{node_id} [\n\t\tshape=plaintext")));
            assert!(dot.contains(">TestDummy</TD>"));
            assert!(dot.contains("PORT=\"input_1\""));
            assert!(dot.contains("PORT=\"output_1\""));
            assert!(!dot.contains("->"));
            assert!(dot_to_svg(&dot)?.contains("<svg"));
        }
        Ok(())
    }

    #[test]
    fn to_dot_full() -> ReporterResult<()> {
        let mut scenery = NodeGroup::default();
        let i_s = scenery.add_node(SourcePort::default())?;
        let bs = BeamSplitter::new("Splitter", &SplittingConfigBuilder::FixedRatio(0.6))?;
        let i_bs = scenery.add_node(bs)?;
        let i_d1 = scenery.add_node(EnergyMeter::new(
            "Energy meter 1",
            Metertype::IdealEnergyMeter,
        )?)?;
        let i_d2 = scenery.add_node(EnergyMeter::new(
            "Energy meter 2",
            Metertype::IdealEnergyMeter,
        )?)?;

        scenery.connect_nodes(i_s, "output_1", i_bs, "input_1", Length::zero())?;
        scenery.connect_nodes(i_bs, "out1_trans1_refl2", i_d1, "input_1", Length::zero())?;
        scenery.connect_nodes(i_bs, "out2_trans2_refl1", i_d2, "input_1", Length::zero())?;

        let s_id = format!("i{}", i_s.as_simple());
        let bs_id = format!("i{}", i_bs.as_simple());
        let d1_id = format!("i{}", i_d1.as_simple());
        let d2_id = format!("i{}", i_d2.as_simple());

        for rankdir in ["TB", "LR"] {
            let dot = scenery_to_dot(&scenery, rankdir)?;
            assert!(dot.contains(&format!("rankdir = \"{rankdir}\";")));
            assert!(dot.contains(">Splitter</TD>"));
            assert!(dot.contains(">Energy meter 1</TD>"));
            assert!(dot.contains(">Energy meter 2</TD>"));
            assert!(dot.contains(&format!(
                "{s_id}:\"output_1\" -> {bs_id}:\"input_1\" [label=\"   0.000 m\"]"
            )));
            assert!(dot.contains(&format!(
                "{bs_id}:\"out1_trans1_refl2\" -> {d1_id}:\"input_1\" [label=\"   0.000 m\"]"
            )));
            assert!(dot.contains(&format!(
                "{bs_id}:\"out2_trans2_refl1\" -> {d2_id}:\"input_1\" [label=\"   0.000 m\"]"
            )));
            assert!(dot_to_svg(&dot)?.contains("<svg"));
        }
        Ok(())
    }

    #[test]
    fn to_dot_group() -> ReporterResult<()> {
        let mut scenery = NodeGroup::default();

        // Expanded group 1 containing an expanded nested subgroup
        let mut group1 = NodeGroup::new("group 1");
        group1.set_expand_view(true)?;
        let g1_n1 = group1.add_node(Dummy::new("node1"))?;
        let g1_n2 = group1.add_node(BeamSplitter::default())?;
        group1.map_output_port(g1_n2, "out1_trans1_refl2", "output_1")?;
        group1.connect_nodes(g1_n1, "output_1", g1_n2, "input_1", Length::zero())?;

        let mut nested_group = NodeGroup::new("group 1_1");
        nested_group.set_expand_view(true)?;
        let nested_g_n1 = nested_group.add_node(Dummy::new("node1_1"))?;
        let nested_g_n2 = nested_group.add_node(Dummy::new("node1_2"))?;
        nested_group.connect_nodes(
            nested_g_n1,
            "output_1",
            nested_g_n2,
            "input_1",
            Length::zero(),
        )?;
        nested_group.map_input_port(nested_g_n1, "input_1", "input_1")?;
        nested_group.map_output_port(nested_g_n2, "output_1", "output_1")?;
        let nested_group_id = group1.add_node(nested_group)?;
        group1.connect_nodes(
            nested_group_id,
            "output_1",
            g1_n1,
            "input_1",
            Length::zero(),
        )?;

        // Collapsed group 2
        let mut group2 = NodeGroup::new("group 2");
        group2.set_expand_view(false)?;
        let g2_n1 = group2.add_node(Dummy::new("node2_1"))?;
        let g2_n2 = group2.add_node(Dummy::new("node2_2"))?;
        group2.map_input_port(g2_n1, "input_1", "input_1")?;
        group2.connect_nodes(g2_n1, "output_1", g2_n2, "input_1", Length::zero())?;

        let scene_g1 = scenery.add_node(group1)?;
        let scene_g2 = scenery.add_node(group2)?;
        scenery.connect_nodes(scene_g1, "output_1", scene_g2, "input_1", Length::zero())?;

        let g1_subgraph_id = format!("i{}", scene_g1.as_simple());
        let nested_subgraph_id = format!("i{}", nested_group_id.as_simple());
        let g1_n1_id = format!("i{}", g1_n1.as_simple());
        let g1_n2_id = format!("i{}", g1_n2.as_simple());
        let nested_n2_id = format!("i{}", nested_g_n2.as_simple());
        let g2_collapsed_id = format!("i{}", scene_g2.as_simple());

        for rankdir in ["TB", "LR"] {
            let dot = scenery_to_dot(&scenery, rankdir)?;
            // Expanded groups become cluster subgraphs
            assert!(dot.contains(&format!("subgraph {g1_subgraph_id} {{")));
            assert!(dot.contains("label=\"group 1\""));
            assert!(dot.contains("cluster=true"));
            assert!(dot.contains(&format!("subgraph {nested_subgraph_id} {{")));
            assert!(dot.contains("label=\"group 1_1\""));
            // Collapsed group is rendered as a single node without internal nodes
            assert!(dot.contains(&format!("\t{g2_collapsed_id} [")));
            assert!(dot.contains(">group 2</TD>"));
            assert!(!dot.contains(">node2_1</TD>"));
            assert!(!dot.contains(">node2_2</TD>"));
            // Port mappings across expanded groups resolve to inner leaf nodes
            assert!(dot.contains(&format!(
                "{nested_n2_id}:\"output_1\" -> {g1_n1_id}:\"input_1\" [label=\"   0.000 m\"]"
            )));
            assert!(dot.contains(&format!(
                "{g1_n2_id}:\"out1_trans1_refl2\" -> {g2_collapsed_id}:\"input_1\" [label=\"   0.000 m\"]"
            )));
            assert!(dot_to_svg(&dot)?.contains("<svg"));
        }
        Ok(())
    }
}
