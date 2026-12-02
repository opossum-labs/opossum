#![warn(missing_docs)]
//! Plotting infrastructure and [`Plottable`] implementations for optical data types.

pub mod ax_lims;
pub mod data;
pub mod impls;
pub mod parameters;
pub mod plottable;
pub mod renderer;

pub use ax_lims::AxLims;
pub use data::{PlotData, PlotSeries};
pub use parameters::{
    AxisScaling, BoundsMargin, CGradient, ColorBar, LabelDescription, LabelPos, LegendMode,
    PlotArgs, PlotBounds, PlotParameters, PlotSizing, PltBackEnd,
};
pub use plottable::Plottable;
pub use renderer::{Plot, PlotType};

use crate::ReporterResult;
use opossum_core::{
    properties::{Property, Proptype},
    reporting::NodeReport,
};
use std::path::Path;

/// Export plottable property data to a report directory.
///
/// # Errors
/// Returns an error if plot generation or saving fails.
pub fn export_property_plot(prop: &Property, report_path: &Path, id: &str) -> ReporterResult<()> {
    match prop.prop() {
        Proptype::FluenceData(fluence) => {
            fluence.to_plot(report_path, id, PltBackEnd::Bitmap)?;
        }
        Proptype::Spectrum(spectrum) => {
            spectrum.to_plot(report_path, id, PltBackEnd::SVG)?;
        }
        Proptype::RayPositionHistory(ray_hist) => {
            ray_hist.to_plot(report_path, id, PltBackEnd::SVG)?;
        }
        Proptype::GhostFocusHistory(ghost_hist) => {
            let mut ghost_hist = ghost_hist.clone();
            ghost_hist.plot_view_direction = Some(nalgebra::vector![1.0, 0.0, 0.0]);
            ghost_hist.to_plot(report_path, id, PltBackEnd::SVG)?;
        }
        Proptype::WaveFrontData(wavefront_error_map) => {
            wavefront_error_map.to_plot(report_path, id, PltBackEnd::Bitmap)?;
        }
        Proptype::HitMap(hit_map) => {
            hit_map.to_plot(report_path, id, PltBackEnd::SVG)?;
        }
        Proptype::SpotDiagram(spot_diagram) => {
            spot_diagram.to_plot(report_path, id, PltBackEnd::SVG)?;
        }
        Proptype::NodeReport(sub_report) => {
            export_node_report_plots(sub_report, report_path)?;
        }
        _ => {}
    }
    Ok(())
}

/// Export all plottable properties of a node report to a report directory.
///
/// # Errors
/// Returns an error if plot generation fails.
pub fn export_node_report_plots(
    node_report: &NodeReport,
    report_path: &Path,
) -> ReporterResult<()> {
    for (prop_id, prop) in node_report
        .properties()
        .props_with_report_id_iter(node_report.uuid())
    {
        export_property_plot(prop, report_path, &prop_id)?;
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;
    use opossum_core::properties::Properties;

    #[test]
    fn export_node_report_plots_writes_files() -> ReporterResult<()> {
        let mut spec = opossum_core::light::Spectrum::new(
            opossum_core::nanometer!(500.0)..opossum_core::nanometer!(510.0),
            opossum_core::nanometer!(1.0),
        )?;
        spec.add_lorentzian_peak(
            opossum_core::nanometer!(505.0),
            opossum_core::nanometer!(1.0),
            1.0,
        )?;
        let mut props = Properties::default();
        props.create("Spectrum", "Measured spectrum", Proptype::Spectrum(spec))?;
        props.create("IgnoredString", "Non-plottable", "text".into())?;
        let report = NodeReport::new("Spectrometer", "Spec1", "uuid-spec", props);
        let temp_dir = tempfile::tempdir()?;
        export_node_report_plots(&report, temp_dir.path())?;
        assert!(temp_dir.path().join("uuid-spec_Spectrum.svg").is_file());
        Ok(())
    }
}
