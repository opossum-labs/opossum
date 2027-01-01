//! Module for generating HTML reports from analysis results using `askama`.
use askama::Template;
use log::{info, warn};
use opossum_core::{
    core_optics::node_attr::HasNodeAttr,
    gain::{AmplifierPasses, InversionSummary, PassReliability, PassSummary},
    nodes::WavefrontDecomposition,
    properties::{
        Properties, Proptype,
        proptype::{AssetRef, format_quantity, format_value_with_prefix},
    },
    reporting::{
        analysis_report::AnalysisReport,
        node_report::NodeReport,
        report_note::{ReportLevel, ReportNote},
    },
    utils::file_utils::sanitize_filename,
};
use std::{fs, iter, path::Path};
use uom::si::{
    Unit,
    energy::joule,
    f64::{Energy, Length, RadiantExposure},
    length::{meter, nanometer},
    radiant_exposure::joule_per_square_centimeter,
    reciprocal_length::reciprocal_centimeter,
    time::second,
    volumetric_number_density::per_cubic_centimeter,
};

use crate::{
    error::{ReporterError, ReporterResult},
    plotting::{Plottable, export_node_report_plots},
};

#[derive(Template)]
#[template(path = "prop_plotly.html")]
struct HtmlPlotlyTemplate<'a> {
    plotly_snippet: &'a str,
}

fn render_plotly_prop<T: Plottable>(
    plottable: &T,
    id: &str,
    property_name: &str,
    report_number: usize,
) -> ReporterResult<String> {
    let div_id = format!("plotly_{report_number}_{id}_{property_name}");
    plottable.to_plotly_html(&div_id)?.map_or_else(
        || Ok(String::from("<em>No plot data available</em>")),
        |snippet| {
            let template = HtmlPlotlyTemplate {
                plotly_snippet: &snippet,
            };
            Ok(template.render()?)
        },
    )
}

/// Escapes special HTML characters in plain text strings.
fn escape_html(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#x27;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

#[derive(Template)]
#[template(path = "prop_image.html")]
struct HtmlImageTemplate<'a> {
    src: &'a str,
}

struct HtmlDecompMeta {
    key: String,
    val: String,
}

struct HtmlDecompMode {
    label: String,
    coeff_lambda: String,
    coeff_physical: String,
}

#[derive(Template)]
#[template(path = "prop_decomposition.html")]
struct HtmlDecompTemplate {
    basis_name: String,
    residual_rms: String,
    metadata: Vec<HtmlDecompMeta>,
    modes: Vec<HtmlDecompMode>,
}

fn render_decomposition_html(decomp_data: &WavefrontDecomposition) -> ReporterResult<String> {
    const NOISE_THRESHOLD_LAMBDA: f64 = 1e-6;
    let wvl = decomp_data.wavelength;
    let residual_rms_val = if decomp_data.decomposition.residual_rms.abs() < NOISE_THRESHOLD_LAMBDA
    {
        0.0
    } else {
        decomp_data.decomposition.residual_rms
    };
    let mut modes = Vec::new();
    for mode in &decomp_data.decomposition.modes {
        if mode.is_piston {
            continue;
        }
        let coeff = if mode.coefficient.abs() < NOISE_THRESHOLD_LAMBDA {
            0.0
        } else {
            mode.coefficient
        };
        let coeff_lambda_str = format!("{}λ", format_value_with_prefix(coeff));
        let physical_val = coeff * wvl.value;
        let coeff_phys_str = format_quantity(meter, Length::new::<meter>(physical_val));
        modes.push(HtmlDecompMode {
            label: mode.label.clone(),
            coeff_lambda: coeff_lambda_str,
            coeff_physical: coeff_phys_str,
        });
    }
    let metadata = decomp_data
        .decomposition
        .metadata
        .iter()
        .map(|(k, v)| HtmlDecompMeta {
            key: k.clone(),
            val: v.clone(),
        })
        .collect();
    let template = HtmlDecompTemplate {
        basis_name: decomp_data.decomposition.basis_name.clone(),
        residual_rms: format!("{}λ", format_value_with_prefix(residual_rms_val)),
        metadata,
        modes,
    };
    Ok(template.render()?)
}

#[derive(Template)]
#[template(path = "prop_inversion.html")]
struct HtmlInversionTemplate {
    /// What each quantity is, and its value with its unit.
    quantities: Vec<(&'static str, String)>,
    crystal_axis_in_medium: bool,
}

/// Render what the inversion of an amplifier amounts to as a table, with the quantities named as
/// the editor of the pump scenario names them.
///
/// # Errors
///
/// This function returns an error if the template cannot be rendered.
fn render_inversion_html(summary: &InversionSummary) -> ReporterResult<String> {
    let fluence =
        |value: RadiantExposure| format!("{:.3} J/cm²", value.get::<joule_per_square_centimeter>());
    let mut quantities = vec![
        (
            "Reference wavelength",
            format!("{:.3} nm", summary.reference_wavelength.get::<nanometer>()),
        ),
        (
            "Excited ions at the pump peak",
            format!("{:.3} %", 100.0 * summary.peak_fraction),
        ),
        (
            "Their density",
            format!(
                "{:.3e} cm⁻³",
                summary.peak_density.get::<per_cubic_centimeter>()
            ),
        ),
        (
            "Gain coefficient at the pump peak",
            format!(
                "{:.3} 1/cm",
                summary.peak_gain_coefficient.get::<reciprocal_centimeter>()
            ),
        ),
        ("Saturation fluence", fluence(summary.saturation_fluence)),
        (
            "Stored energy",
            format_quantity(joule, summary.stored_energy),
        ),
    ];
    if let Some(axis) = summary.axis {
        quantities.push(("Axial gain G₀", format!("{:.3}", axis.gain)));
        quantities.push(("Stored fluence on the axis", fluence(axis.stored_fluence)));
    }
    let template = HtmlInversionTemplate {
        quantities,
        crystal_axis_in_medium: summary.axis.is_some(),
    };
    Ok(template.render()?)
}

/// What stands in a table where there is no value.
const NO_VALUE: &str = "–";

#[derive(Template)]
#[template(path = "prop_table.html")]
struct HtmlTableTemplate {
    caption: &'static str,
    /// The label of each column and what it means.
    columns: Vec<(&'static str, &'static str)>,
    rows: Vec<Vec<String>>,
}

/// Render the passes through an amplifier: what each did, and how reliable it is if the light
/// depletes the medium.
///
/// # Errors
///
/// This function returns an error if a template cannot be rendered.
fn render_passes_html(passes: &AmplifierPasses) -> ReporterResult<String> {
    let mut html = pass_energies_table(passes).render()?;
    if passes.passes.iter().any(|pass| pass.reliability.is_some()) {
        html += &pass_reliability_table(passes).render()?;
    }
    Ok(html)
}

/// A column of a table of passes: the label, what it means, and the value for a pass.
type PassColumn<'a> = (
    &'static str,
    &'static str,
    &'a dyn Fn(&PassSummary) -> String,
);

/// Tabulate the passes through an amplifier, with a row for each of them.
///
/// # Arguments
///
/// * `caption` - what the table shows.
/// * `passes` - the passes in the order they were computed.
/// * `columns` - the columns behind the number of the pass.
fn pass_table(
    caption: &'static str,
    passes: &[PassSummary],
    columns: &[PassColumn<'_>],
) -> HtmlTableTemplate {
    let rows = (1..).zip(passes).map(|(number, pass)| {
        let values = columns.iter().map(|(_, _, value)| value(pass));
        iter::once(format!("{number}")).chain(values).collect()
    });
    let labels = columns.iter().map(|(label, meaning, _)| (*label, *meaning));
    HtmlTableTemplate {
        caption,
        columns: iter::once(("Pass", "in the order the passes were computed"))
            .chain(labels)
            .collect(),
        rows: rows.collect(),
    }
}

/// Tabulate how reliable the passes through an amplifier are.
fn pass_reliability_table(passes: &AmplifierPasses) -> HtmlTableTemplate {
    let of = |pass: &PassSummary, show: &dyn Fn(PassReliability) -> String| {
        pass.reliability.map_or_else(|| NO_VALUE.into(), show)
    };
    pass_table(
        "How reliable each pass is",
        &passes.passes,
        &[
            (
                "Rays per cell",
                "rays that share a cell of the medium, on average; with too few, the energy comes \
                 out too low",
                &|pass| of(pass, &|r| format!("{:.1}", r.rays_per_cell)),
            ),
            (
                "Cells per beam radius",
                "cells across the radius of the beam, where it is narrower; with too few, the \
                 energy comes out too high",
                &|pass| of(pass, &|r| format!("{:.1}", r.cells_per_radius)),
            ),
            (
                "Slices",
                "parts the light was split into, between which the medium was brought up to date; \
                 a smaller fluence step gives more of them",
                &|pass| of(pass, &|r| format!("{}", r.slices)),
            ),
            (
                "Photon balance",
                "photons the light gained less ions the medium lost, relative to all there were; \
                 only rounding may be left",
                &|pass| of(pass, &|r| format!("{:.0e}", r.photon_balance.abs())),
            ),
        ],
    )
}

/// Tabulate what the passes through an amplifier did, below a row for the medium as the pump left it.
fn pass_energies_table(passes: &AmplifierPasses) -> HtmlTableTemplate {
    let energy = |value: Energy| format_quantity(joule, value);
    let factor = |value: Option<f64>| value.map_or_else(|| NO_VALUE.into(), |v| format!("{v:.3}"));
    let mut table = pass_table(
        "What each pass did",
        &passes.passes,
        &[
            (
                "Energy in",
                "energy of the light in the medium, behind the face it enters by",
                &|pass| energy(pass.energy_in),
            ),
            (
                "Energy out",
                "energy of the light in the medium, in front of the face it leaves by",
                &|pass| energy(pass.energy_out),
            ),
            ("Gain", "energy out divided by energy in", &|pass| {
                factor(pass.gain())
            }),
            (
                "Small signal gain G₀",
                "gain the pass found in the center of the light, at the reference wavelength and \
                 without the absorption of the host material",
                &|pass| factor(pass.small_signal_gain),
            ),
            (
                "Extracted",
                "energy the light took from the ions, also what the host material absorbed of it",
                &|pass| energy(pass.extracted),
            ),
            (
                "Stored energy left",
                "energy stored in the medium behind the pass, counted at the reference wavelength; \
                 it also falls as excited ions decay",
                &|pass| energy(pass.stored_energy_left),
            ),
        ],
    );
    let mut pumped = vec![NO_VALUE.to_owned(); table.columns.len()];
    if let [first, .., last] = &mut pumped[..] {
        *first = "pumped".into();
        *last = energy(passes.stored_energy);
    }
    table.rows.insert(0, pumped);
    table
}

/// Convert a [`Proptype`] into an HTML string representation.
///
/// # Errors
/// Returns an error if template rendering fails or the property type cannot be converted to HTML.
pub fn proptype_to_html(
    prop: &Proptype,
    id: &str,
    property_name: &str,
    report_number: usize,
) -> ReporterResult<String> {
    match prop {
        Proptype::String(value) => Ok(escape_html(value)),
        Proptype::I32(value) => Ok(value.to_string()),
        Proptype::F64(value) => Ok(format!("{value:.6}")),
        Proptype::Bool(value) => Ok(value.to_string()),
        Proptype::SpectrometerType(value) => Ok(escape_html(&value.to_string())),
        Proptype::MeterType(value) => Ok(escape_html(&value.to_string())),
        Proptype::Spectrum(spectrum) => {
            render_plotly_prop(spectrum, id, property_name, report_number)
        }
        Proptype::HitMap(hit_map) => render_plotly_prop(hit_map, id, property_name, report_number),
        Proptype::TimeProfile(profile) => {
            render_plotly_prop(profile, id, property_name, report_number)
        }
        Proptype::PulseData(pulse) => render_plotly_prop(pulse, id, property_name, report_number),
        Proptype::SpotDiagram(spot_diagram) => {
            render_plotly_prop(spot_diagram, id, property_name, report_number)
        }
        Proptype::RayPositionHistory(ray_hist) => {
            render_plotly_prop(ray_hist, id, property_name, report_number)
        }
        Proptype::GhostFocusHistory(ghost_hist) => {
            let mut ghost_hist = ghost_hist.clone();
            ghost_hist.plot_view_direction = Some(nalgebra::Vector3::y());
            render_plotly_prop(&ghost_hist, id, property_name, report_number)
        }
        Proptype::WaveFrontData(_) | Proptype::FluenceData(_) | Proptype::InversionMap(_) => {
            let src = format!("data_{report_number}/{id}_{property_name}.png");
            Ok(HtmlImageTemplate { src: &src }.render()?)
        }
        Proptype::NodeReport(report) => {
            Ok(HtmlNodeReport::from_node_report(report, report_number).render()?)
        }
        Proptype::WavefrontDecomposition(decomp) => render_decomposition_html(decomp),
        Proptype::InversionSummary(summary) => render_inversion_html(summary),
        Proptype::AmplifierPasses(passes) => render_passes_html(passes),
        Proptype::Fluence(value) => Ok(format!(
            "{}{}",
            format_value_with_prefix(value.get::<joule_per_square_centimeter>()),
            joule_per_square_centimeter::abbreviation()
        )),
        Proptype::FluenceEstimator(estimator) => Ok(escape_html(&estimator.to_string())),
        Proptype::ProfileMethod(method) => Ok(escape_html(&method.to_string())),
        Proptype::WfLambda(value, wvl) => Ok(format!(
            "{}λ, (λ = {})",
            format_value_with_prefix(*value),
            format_quantity(meter, *wvl)
        )),
        Proptype::Length(value) => Ok(format_quantity(meter, *value)),
        Proptype::Energy(value) => Ok(format_quantity(joule, *value)),
        Proptype::Time(value) => Ok(format_quantity(second, *value)),
        Proptype::OpticShape(optic_shape) => Ok(escape_html(&optic_shape.to_string())),
        Proptype::Material(AssetRef::Inline(mat)) => {
            Ok(escape_html(&format!("{} (v{})", mat.name(), mat.version())))
        }
        Proptype::Material(AssetRef::Id(mat_id)) => Ok(format!("MaterialRef({mat_id})")),
        _ => Err(ReporterError::Html(
            "proptype not supported for html rendering".into(),
        )),
    }
}

/// Convert a node's [`Properties`] into a list of [`HtmlProperty`].
#[must_use]
pub fn format_html_props(
    properties: &Properties,
    id: &str,
    report_number: usize,
) -> Vec<HtmlProperty> {
    let mut html_props: Vec<HtmlProperty> = Vec::new();
    for (name, prop) in properties {
        if let Ok(html_prop_value) = proptype_to_html(prop.prop(), id, name, report_number) {
            html_props.push(HtmlProperty {
                name: name.clone(),
                description: prop.description().to_string(),
                prop_value: html_prop_value,
            });
        } else {
            warn!("Property '{name}' could not be converted to HTML. Skipping.");
        }
    }
    html_props
}

/// Representation of a diagnostic note within an HTML report.
pub struct HtmlReportNote {
    /// Note text message.
    pub message: String,
    /// Bootstrap alert CSS class corresponding to the severity level.
    pub css_class: String,
}

impl From<ReportNote> for HtmlReportNote {
    fn from(note: ReportNote) -> Self {
        let css_class = match note.level {
            ReportLevel::Info => "alert-info",
            ReportLevel::Warning => "alert-warning",
            ReportLevel::Error => "alert-danger",
        };
        Self {
            message: note.message,
            css_class: css_class.to_string(),
        }
    }
}

/// Top-level HTML report template model.
#[derive(Template)]
#[template(path = "html_report.html")]
pub struct HtmlReport {
    opossum_version: String,
    analysis_timestamp: String,
    analysis_type: String,
    description: String,
    /// Optional name of the analyzer that produced this report.
    pub analyzer_name: Option<String>,
    node_reports: Vec<HtmlNodeReport>,
    notes: Vec<HtmlReportNote>,
}

impl HtmlReport {
    /// Creates a new [`HtmlReport`] instance from pre-formatted components.
    #[must_use]
    pub const fn new(
        opossum_version: String,
        analysis_timestamp: String,
        analysis_type: String,
        description: String,
        analyzer_name: Option<String>,
        node_reports: Vec<HtmlNodeReport>,
        notes: Vec<HtmlReportNote>,
    ) -> Self {
        Self {
            opossum_version,
            analysis_timestamp,
            analysis_type,
            description,
            analyzer_name,
            node_reports,
            notes,
        }
    }

    /// Creates a new [`HtmlReport`] from an [`AnalysisReport`].
    ///
    /// # Errors
    /// Returns an error if the report does not contain scenery.
    pub fn from_analysis_report(
        report: &AnalysisReport,
        report_number: usize,
    ) -> ReporterResult<Self> {
        let Some(scenery) = report.scenery() else {
            return Err(ReporterError::InvalidReport("no scenery found".into()));
        };
        let html_node_reports: Vec<HtmlNodeReport> = report
            .node_reports()
            .iter()
            .map(|node_report| HtmlNodeReport::from_node_report(node_report, report_number))
            .collect();
        Ok(Self::new(
            report.opossum_version().to_string(),
            report
                .analysis_timestamp()
                .format("%Y/%m/%d %H:%M")
                .to_string(),
            report.analysis_type().to_string(),
            scenery.node_attr().name().to_string(),
            report.analyzer_name().map(ToString::to_string),
            html_node_reports,
            report
                .notes()
                .iter()
                .map(|n| HtmlReportNote::from(n.clone()))
                .collect(),
        ))
    }

    /// Generate a complete HTML report, including the main HTML file
    /// and all associated data files.
    ///
    /// # Errors
    /// Returns an error if data directory creation, plot export, or HTML writing fails.
    pub fn generate_report_files(
        &self,
        report_path: &Path,
        analysis_report: &AnalysisReport,
        report_number: usize,
    ) -> ReporterResult<()> {
        // 1. Export associated data first
        let data_dir = report_path.join(format!("data_{report_number}"));
        fs::create_dir_all(&data_dir)?;
        for node_report in analysis_report.node_reports() {
            export_node_report_plots(node_report, &data_dir)?;
        }
        // 2. Render and write the main HTML file via compile-time askama template
        let rendered = self.render().map_err(|e| {
            ReporterError::Html(format!("Error rendering html `report` template: {e}"))
        })?;
        let html_path = report_path.join(format!("report_{report_number}.html"));
        fs::write(&html_path, rendered)?;
        info!("Write html report to {}", html_path.display());
        Ok(())
    }
}

/// Structure for storing a node report during HTML conversion.
#[derive(Template)]
#[template(path = "node_report.html")]
pub struct HtmlNodeReport {
    /// Node name.
    pub node_name: String,
    /// Node type.
    pub node_type: String,
    /// Properties of the node.
    pub props: Vec<HtmlProperty>,
    /// UUID of the node (needed for constructing accordion target IDs).
    pub uuid: String,
    /// Show or hide item in report by default.
    pub show_item: bool,
    /// Notes regarding the node.
    pub notes: Vec<HtmlReportNote>,
}

impl HtmlNodeReport {
    /// Create this [`HtmlNodeReport`] from a [`NodeReport`].
    #[must_use]
    pub fn from_node_report(node_report: &NodeReport, report_number: usize) -> Self {
        Self {
            node_name: sanitize_filename(node_report.name()),
            node_type: node_report.node_type().to_string(),
            props: format_html_props(node_report.properties(), node_report.uuid(), report_number),
            uuid: node_report.uuid().to_string(),
            show_item: node_report.show_item(),
            notes: node_report
                .notes()
                .iter()
                .map(|n| HtmlReportNote::from(n.clone()))
                .collect(),
        }
    }

    /// Renders this node report into an HTML string, returning an empty string on failure.
    #[must_use]
    pub fn render_html(&self) -> String {
        self.render().unwrap_or_default()
    }
}

/// Single formatted property entry inside an [`HtmlNodeReport`].
pub struct HtmlProperty {
    /// Property name.
    pub name: String,
    /// Property tooltip description.
    pub description: String,
    /// Pre-rendered HTML value string.
    pub prop_value: String,
}

#[cfg(test)]
mod test {

    use super::*;
    use opossum_core::{
        J_per_m2,
        analyzers::ghostfocus::GhostFocusHistory,
        apertures::OpticShape,
        core_optics::hit_map::{HitMap, fluence_estimator::FluenceEstimator},
        error::OpmResult,
        joule,
        light::Spectrum,
        material::Material,
        meter, nanometer,
        nodes::{
            Metertype, NodeGroup, ProfileMethod, SpectrometerType, SpotDiagramData, WaveFrontMap,
            fluence_detector::fluence_data::FluenceData,
            ray_propagation_visualizer::RayPositionHistories,
        },
        properties::Proptype,
        reporting::{
            analysis_report::AnalysisReport,
            node_report::NodeReport,
            report_note::{ReportLevel, ReportNote},
        },
    };
    use uuid::Uuid;

    #[test]
    fn escape_html_escapes_special_characters() {
        let raw = r#"<script attr="val" single='x'>&</script>"#;
        assert_eq!(
            escape_html(raw),
            "&lt;script attr=&quot;val&quot; single=&#x27;x&#x27;&gt;&amp;&lt;/script&gt;"
        );
        assert_eq!(escape_html("Plain text 123"), "Plain text 123");
    }

    #[test]
    fn html_report_note_from_report_note() {
        let info = HtmlReportNote::from(ReportNote::new(ReportLevel::Info, "info msg"));
        assert_eq!(info.message, "info msg");
        assert_eq!(info.css_class, "alert-info");

        let warn = HtmlReportNote::from(ReportNote::new(ReportLevel::Warning, "warn msg"));
        assert_eq!(warn.message, "warn msg");
        assert_eq!(warn.css_class, "alert-warning");

        let err = HtmlReportNote::from(ReportNote::new(ReportLevel::Error, "err msg"));
        assert_eq!(err.message, "err msg");
        assert_eq!(err.css_class, "alert-danger");
    }

    #[test]
    fn from_node_report_and_render_html() -> OpmResult<()> {
        let mut properties = Properties::default();
        properties.create("test1", "desc1", 1.0.into())?;
        properties.create("test2", "desc2", "<b>bold</b>".into())?;

        let mut report =
            NodeReport::new("test detector", "detector/name", "node-uuid-1", properties);
        report.set_show_item(true);
        report.add_note(ReportNote::new(ReportLevel::Warning, "Check alignment"));

        let html_report = HtmlNodeReport::from_node_report(&report, 0);
        assert_eq!(html_report.node_name, "detector_name");
        assert_eq!(html_report.node_type, "test detector");
        assert_eq!(html_report.uuid, "node-uuid-1");
        assert!(html_report.show_item);
        assert_eq!(html_report.notes.len(), 1);
        assert_eq!(html_report.notes[0].css_class, "alert-warning");

        let html_props = &html_report.props;
        assert_eq!(html_props.len(), 2);
        assert_eq!(html_props[0].name, "test1");
        assert_eq!(html_props[0].description, "desc1");
        assert_eq!(html_props[0].prop_value, "1.000000");
        assert_eq!(html_props[1].prop_value, "&lt;b&gt;bold&lt;/b&gt;");

        let rendered = html_report.render_html();
        assert!(rendered.contains("id=\"node-uuid-1\""));
        assert!(rendered.contains("accordion-collapse collapse show"));
        assert!(rendered.contains("detector_name"));
        assert!(rendered.contains("Check alignment"));
        assert!(rendered.contains("alert-warning"));
        Ok(())
    }

    #[test]
    fn format_html_props_skips_unsupported_properties() -> OpmResult<()> {
        let mut properties = Properties::default();
        properties.create("valid_str", "A string", "hello".into())?;
        // Proptype::BoolVec or other non-renderable variants are skipped gracefully
        properties.create("valid_int", "An int", 42_i32.into())?;

        let formatted = format_html_props(&properties, "node_1", 2);
        assert_eq!(formatted.len(), 2);
        assert_eq!(formatted[0].name, "valid_str");
        assert_eq!(formatted[0].prop_value, "hello");
        assert_eq!(formatted[1].name, "valid_int");
        assert_eq!(formatted[1].prop_value, "42");
        Ok(())
    }

    #[test]
    fn test_proptype_to_html_primitives_and_units() -> ReporterResult<()> {
        assert_eq!(
            proptype_to_html(&Proptype::String("A & B".into()), "id", "prop", 0)?,
            "A &amp; B"
        );
        assert_eq!(
            proptype_to_html(&Proptype::I32(-14), "id", "prop", 0)?,
            "-14"
        );
        assert_eq!(
            proptype_to_html(&Proptype::F64(-3.1415926537), "id", "prop", 0)?,
            "-3.141593"
        );
        assert_eq!(
            proptype_to_html(&Proptype::Bool(true), "id", "prop", 0)?,
            "true"
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::SpectrometerType(SpectrometerType::HR2000),
                "id",
                "prop",
                0
            )?,
            "Ocean Optics HR2000"
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::MeterType(Metertype::IdealEnergyMeter),
                "id",
                "prop",
                0
            )?,
            "ideal energy meter"
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::ProfileMethod(ProfileMethod::Incoherent),
                "id",
                "prop",
                0
            )?,
            "Incoherent"
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::FluenceEstimator(FluenceEstimator::Voronoi),
                "id",
                "prop",
                0
            )?,
            "Voronoi"
        );
        assert_eq!(
            proptype_to_html(&Proptype::OpticShape(OpticShape::Open), "id", "prop", 0)?,
            escape_html(&OpticShape::Open.to_string())
        );
        assert_eq!(
            proptype_to_html(&Proptype::from(Material::default()), "id", "prop", 0)?,
            "Default Glass (v0)"
        );
        let material_id = Uuid::nil();
        assert_eq!(
            proptype_to_html(
                &Proptype::Material(AssetRef::<Material>::Id(material_id)),
                "id",
                "prop",
                0
            )?,
            format!("MaterialRef({material_id})")
        );
        assert_eq!(
            proptype_to_html(&Proptype::Fluence(J_per_m2!(1.234567)), "id", "prop", 0)?,
            " 123.457 μJ/cm²"
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::WfLambda(0.123456, nanometer!(1054.0)),
                "id",
                "prop",
                0
            )?,
            " 123.456 mλ, (λ =    1.054 μm)"
        );
        assert_eq!(
            proptype_to_html(&Proptype::Length(meter!(0.12345678)), "id", "prop", 0)?,
            " 123.457 mm"
        );
        assert_eq!(
            proptype_to_html(&Proptype::Energy(joule!(0.12345678)), "id", "prop", 0)?,
            " 123.457 mJ"
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::Time(uom::si::f64::Time::new::<second>(1.2345678e-12)),
                "id",
                "prop",
                0
            )?,
            "   1.235 ps"
        );
        Ok(())
    }

    #[test]
    fn test_proptype_to_html_images_and_nested_report() -> ReporterResult<()> {
        use nalgebra::{MatrixXx3, Vector3};
        use opossum_core::nodes::ray_propagation_visualizer::RayPositionHistorySpectrum;

        let expected_png = "<img src=\"data_3/nodeA_field.png\" class=\"img-fluid\" style=\"max-height: 500pt;\" alt=\"measurement data\"/>";
        let expected_empty_plotly = "<em>No plot data available</em>";

        assert_eq!(
            proptype_to_html(
                &Proptype::WaveFrontData(WaveFrontMap::default()),
                "nodeA",
                "field",
                3
            )?,
            expected_png
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::FluenceData(FluenceData::default()),
                "nodeA",
                "field",
                3
            )?,
            expected_png
        );

        let spectrum_html = proptype_to_html(
            &Proptype::Spectrum(Spectrum::default()),
            "nodeA",
            "field",
            3,
        )?;
        assert!(spectrum_html.contains("opossum-plotly-container"));
        assert!(spectrum_html.contains("id=\"plotly_3_nodeA_field\""));
        assert!(spectrum_html.contains("Plotly.newPlot(\"plotly_3_nodeA_field\""));

        assert_eq!(
            proptype_to_html(&Proptype::HitMap(HitMap::default()), "nodeA", "field", 3)?,
            expected_empty_plotly
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::SpotDiagram(SpotDiagramData::default()),
                "nodeA",
                "field",
                3
            )?,
            expected_empty_plotly
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::PulseData(opossum_core::nodes::PulseData::default()),
                "nodeA",
                "field",
                3
            )?,
            expected_empty_plotly
        );
        let profile = opossum_core::nodes::TimeProfile {
            samples: vec![(
                uom::si::f64::Time::new::<second>(0.0),
                uom::si::f64::Power::new::<uom::si::power::watt>(1.0),
            )],
            ..opossum_core::nodes::TimeProfile::default()
        };
        assert!(
            proptype_to_html(&Proptype::TimeProfile(profile), "nodeA", "field", 3)?
                .contains("Plotly.newPlot(\"plotly_3_nodeA_field\"")
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::RayPositionHistory(RayPositionHistories {
                    rays_pos_history: vec![],
                    plot_view_direction: None,
                    ray_transparency: 1.0
                }),
                "nodeA",
                "field",
                3
            )?,
            expected_empty_plotly
        );
        assert_eq!(
            proptype_to_html(
                &Proptype::GhostFocusHistory(GhostFocusHistory::default()),
                "nodeA",
                "field",
                3
            )?,
            expected_empty_plotly
        );

        let ray_line = MatrixXx3::from_row_slice(&[
            meter!(0.0),
            meter!(0.0),
            meter!(0.0),
            meter!(0.0),
            meter!(0.001),
            meter!(0.01),
        ]);
        let hist =
            RayPositionHistorySpectrum::new(vec![ray_line], nanometer!(1000.0), nanometer!(1.0))?;
        let ray_html = proptype_to_html(
            &Proptype::RayPositionHistory(RayPositionHistories {
                rays_pos_history: vec![hist],
                plot_view_direction: Some(Vector3::new(1.0, 0.0, 0.0)),
                ray_transparency: 0.8,
            }),
            "nodeA",
            "rays",
            3,
        )?;
        assert!(ray_html.contains("id=\"plotly_3_nodeA_rays\""));
        assert!(ray_html.contains("Plotly.newPlot(\"plotly_3_nodeA_rays\""));

        // Nested NodeReport renders its own accordion HTML
        let mut sub_props = Properties::default();
        sub_props.create("sub_key", "sub desc", "sub_val".into())?;
        let sub_report = NodeReport::new("sub_type", "SubNode", "sub-uuid", sub_props);
        let nested_html =
            proptype_to_html(&Proptype::NodeReport(sub_report), "parent_id", "nested", 3)?;
        assert!(nested_html.contains("SubNode"));
        assert!(nested_html.contains("sub_key"));
        assert!(nested_html.contains("sub_val"));

        Ok(())
    }

    /// The inversion of an amplifier is a table of all its quantities in the units the editor shows
    /// them in. A medium whose crystal axis misses it lacks the two on the axis and says why.
    #[test]
    fn an_inversion_is_a_table_of_its_quantities() -> ReporterResult<()> {
        use opossum_core::gain::AxisSummary;
        use uom::si::f64::{ReciprocalLength, VolumetricNumberDensity};

        let mut summary = InversionSummary {
            reference_wavelength: nanometer!(794.0),
            peak_density: VolumetricNumberDensity::new::<per_cubic_centimeter>(1.4876e18),
            peak_fraction: 0.04467,
            peak_gain_coefficient: ReciprocalLength::new::<reciprocal_centimeter>(0.34657),
            saturation_fluence: J_per_m2!(1.0736e4),
            stored_energy: joule!(0.7442),
            axis: Some(AxisSummary {
                gain: 2.0,
                stored_fluence: J_per_m2!(7.4416e3),
            }),
        };
        let table = |summary| proptype_to_html(&Proptype::InversionSummary(summary), "", "", 0);
        let html = table(summary)?;
        for (label, value) in [
            ("Reference wavelength", "794.000 nm"),
            ("Excited ions at the pump peak", "4.467 %"),
            ("Their density", "1.488e18 cm⁻³"),
            ("Gain coefficient at the pump peak", "0.347 1/cm"),
            ("Saturation fluence", "1.074 J/cm²"),
            ("Stored energy", "744.200 mJ"),
            ("Axial gain G₀", "2.000"),
            ("Stored fluence on the axis", "0.744 J/cm²"),
        ] {
            let (_, behind) = html
                .split_once(&format!("<td>{label}</td>"))
                .unwrap_or_else(|| panic!("'{label}' is missing in {html}"));
            let row = behind.split("</tr>").next().unwrap_or_default();
            assert!(row.contains(value), "{label}: {row}");
        }
        assert!(!html.contains("no axial gain"), "{html}");

        summary.axis = None;
        let html = table(summary)?;
        assert!(html.contains("Stored energy"), "{html}");
        assert!(!html.contains("on the axis"), "{html}");
        assert!(html.contains("no axial gain"), "{html}");
        Ok(())
    }

    /// The passes of an amplifier are a table: first the medium as pumped, then a row for each pass.
    /// A second table tells how reliable each is, unless none of them depletes the medium. A pass
    /// without light has no gain and nothing to rely on.
    #[test]
    fn the_passes_of_an_amplifier_are_two_tables() -> ReporterResult<()> {
        let pass = PassSummary {
            energy_in: joule!(0.005),
            energy_out: joule!(0.009),
            small_signal_gain: Some(1.98765),
            extracted: joule!(0.0042),
            stored_energy_left: joule!(0.74),
            reliability: Some(PassReliability {
                rays_per_cell: 5.04,
                cells_per_radius: 6.38,
                slices: 57,
                photon_balance: -3.2e-16,
            }),
        };
        let dark = PassSummary {
            energy_in: joule!(0.0),
            energy_out: joule!(0.0),
            small_signal_gain: None,
            extracted: joule!(0.0),
            reliability: None,
            ..pass
        };
        // The rows of each table, without its head.
        let tables = |passes: Vec<PassSummary>| -> ReporterResult<Vec<Vec<Vec<String>>>> {
            let stored_energy = joule!(0.7442);
            let passes = AmplifierPasses {
                stored_energy,
                passes,
            };
            let html = proptype_to_html(&Proptype::AmplifierPasses(passes), "", "", 0)?;
            let cell = |cell: &str| Some(cell.split_once('>')?.1.split_once('<')?.0.trim().into());
            let row = |row: &str| row.split("<td").skip(1).filter_map(cell).collect();
            let rows = |table: &str| table.split("<tr>").skip(2).map(row).collect();
            Ok(html.split("<table").skip(1).map(rows).collect())
        };
        assert_eq!(tables(vec![dark])?.len(), 1);
        let both = tables(vec![pass, dark])?;
        let [energies, reliability] = &both[..] else {
            panic!("expected two tables: {both:?}");
        };
        assert_eq!(
            *reliability,
            [
                ["1", "5.0", "6.4", "57", "3e-16"],
                ["2", "–", "–", "–", "–"]
            ]
        );
        assert_eq!(
            *energies,
            [
                ["pumped", "–", "–", "–", "–", "–", "744.200 mJ"],
                [
                    "1",
                    "5.000 mJ",
                    "9.000 mJ",
                    "1.800",
                    "1.988",
                    "4.200 mJ",
                    "740.000 mJ"
                ],
                ["2", "0.000 J", "0.000 J", "–", "–", "0.000 J", "740.000 mJ"],
            ]
        );
        Ok(())
    }

    /// A map of the inversion is an image in the HTML report, and the file it refers to is written
    /// with the report.
    #[test]
    fn an_inversion_map_is_an_image_of_the_report() -> ReporterResult<()> {
        use opossum_core::{gain::InversionMap, gain::MappedQuantity, millimeter};

        let map = InversionMap {
            horizontal: millimeter!(0.0)..millimeter!(20.0),
            vertical: millimeter!(-5.0)..millimeter!(5.0),
            quantity: MappedQuantity::ExcitedShare {
                cells: nalgebra::DMatrix::from_element(4, 4, Some(0.05)),
                full_scale: 0.05,
            },
        };
        let mut properties = Properties::default();
        properties.create("Excited ions after pumping", "", map.into())?;
        let report = NodeReport::new("lens", "head", "uuid-head", properties);
        let directory = tempfile::tempdir()?;
        let images = directory.path().join("data_2");
        fs::create_dir(&images)?;
        export_node_report_plots(&report, &images)?;
        let props = format_html_props(report.properties(), report.uuid(), 2);
        let html = &props[0].prop_value;
        let (_, source) = html.split_once("src=\"").expect("the map is an image");
        let source = source.split('"').next().unwrap_or_default();
        assert!(directory.path().join(source).is_file(), "{source}");
        Ok(())
    }

    /// A ghost focus history is plotted as seen from above, so its vertical axis shows x.
    #[test]
    fn a_ghost_focus_history_is_plotted_from_above() -> ReporterResult<()> {
        let ray = nalgebra::MatrixXx3::from_row_slice(&meter!(0.0, 0.0, 0.0, 1.0, 2.0, 10.0));
        let history = GhostFocusHistory {
            rays_pos_history: vec![vec![vec![ray]]],
            ..Default::default()
        };
        let html = proptype_to_html(&history.into(), "global", "propagation", 0)?;
        assert!(html.contains("position in mm (z axis)"));
        assert!(html.contains("position in mm (x axis)"));
        Ok(())
    }

    #[test]
    fn html_report_from_analysis_report_and_generate_files() -> ReporterResult<()> {
        // 1. Report without scenery must return InvalidReport
        let empty_report = AnalysisReport::default();
        let err = HtmlReport::from_analysis_report(&empty_report, 0);
        assert!(matches!(err, Err(ReporterError::InvalidReport(_))));

        // 2. Complete report with scenery, analyzer name, notes, and node reports
        let mut scenery = NodeGroup::new("Test Optical Setup");
        scenery.set_expand_view(true)?;
        let mut report = AnalysisReport::new("Energy".to_string());
        report.set_scenery(scenery);
        report.set_analyzer_name(Some("Main Energy Analyzer".to_string()));
        report.add_note(ReportNote::new(ReportLevel::Info, "Simulation converged"));

        let mut node_props = Properties::default();
        node_props.create("Energy", "Measured pulse energy", joule!(1.5).into())?;
        let node_rep = NodeReport::new("EnergyMeter", "Detector 1", "det-1", node_props);
        report.add_node_report(node_rep);

        let html_report = HtmlReport::from_analysis_report(&report, 1)?;
        assert_eq!(html_report.description, "Test Optical Setup");
        assert_eq!(
            html_report.analyzer_name.as_deref(),
            Some("Main Energy Analyzer")
        );
        assert_eq!(html_report.notes.len(), 1);
        assert_eq!(html_report.node_reports.len(), 1);

        let temp_dir = tempfile::tempdir()?;
        html_report.generate_report_files(temp_dir.path(), &report, 1)?;

        let data_dir = temp_dir.path().join("data_1");
        let html_file = temp_dir.path().join("report_1.html");
        assert!(data_dir.is_dir());
        assert!(html_file.is_file());

        let html_content = fs::read_to_string(&html_file)?;
        assert!(html_content.contains("<svg"));
        assert!(!html_content.contains("src=\"Logo_square.svg\""));
        assert!(html_content.contains("Test Optical Setup"));
        assert!(html_content.contains("Test Optical Setup"));
        assert!(html_content.contains("Main Energy Analyzer"));
        assert!(html_content.contains("Simulation converged"));
        assert!(html_content.contains("Detector 1"));
        assert!(html_content.contains("1.500 J"));
        Ok(())
    }
}
