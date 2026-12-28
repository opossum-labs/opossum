#![warn(missing_docs)]
//! Plotting infrastructure and [`Plottable`] implementations for optical data types.

pub mod ax_lims;
pub mod data;
pub mod impls;
pub mod parameters;
pub mod plotly_renderer;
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
        Proptype::WaveFrontData(wavefront_error_map) => {
            wavefront_error_map.to_plot(report_path, id, PltBackEnd::Bitmap)?;
        }
        Proptype::InversionMap(map) => {
            map.to_plot(report_path, id, PltBackEnd::Bitmap)?;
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
    use opossum_core::{
        distributions::position::Hexapolar, joule, light::Rays, millimeter, nanometer,
        properties::Properties, utils::geom_transformation::Isometry,
    };

    #[test]
    fn export_node_report_plots_writes_files() -> ReporterResult<()> {
        let mut spec = opossum_core::light::Spectrum::new(
            nanometer!(500.0)..nanometer!(510.0),
            nanometer!(1.0),
        )?;
        spec.add_lorentzian_peak(nanometer!(505.0), nanometer!(1.0), 1.0)?;

        let mut rays = Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(5.0), 2)?,
        )?;
        rays.attach_mesh()?;
        let fluence = rays.calc_fluence_at_position(&Isometry::identity())?;

        let mut props = Properties::default();
        props.create("Spectrum", "Measured spectrum", Proptype::Spectrum(spec))?;
        props.create(
            "Fluence",
            "Measured fluence",
            Proptype::FluenceData(fluence),
        )?;
        props.create("IgnoredString", "Non-plottable", "text".into())?;

        let report = NodeReport::new("Detector", "Det1", "uuid-det", props);
        let temp_dir = tempfile::tempdir()?;
        export_node_report_plots(&report, temp_dir.path())?;

        // FluenceData is still exported as a PNG file
        assert!(temp_dir.path().join("uuid-det_Fluence.png").is_file());
        // Spectrum is rendered inline via Plotly, so no SVG file is written
        assert!(!temp_dir.path().join("uuid-det_Spectrum.svg").is_file());
        Ok(())
    }
}
