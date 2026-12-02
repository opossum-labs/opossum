#![warn(missing_docs)]
//! Trait definition for data structures that can be rendered as plots.

use super::{
    data::PlotSeries,
    parameters::{LegendMode, PlotArgs, PlotParameters, PltBackEnd},
    renderer::PlotType,
};
use crate::ReporterResult;
use image::RgbImage;
use plotters::style::RGBAColor;
use std::path::Path;

/// Trait for adding the capability to generate a 2D or 3D plot from a data structure.
pub trait Plottable {
    /// Builds the [`PlotSeries`] vector (data, colors, legend labels) for the given [`PlotType`].
    ///
    /// # Errors
    /// Returns an error if series extraction or projection fails.
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>>;

    /// Renders this plottable item using the specified output directory, file stem, and backend.
    ///
    /// Returns `Ok(Some(RgbImage))` when using [`PltBackEnd::Buf`], `Ok(None)` when written to a
    /// file, or `Ok(None)` if no plot series exist.
    ///
    /// # Errors
    /// Returns an error if configuring parameters, building plot series, or rendering fails.
    fn to_plot(
        &self,
        f_dir: &Path,
        f_stem: &str,
        backend: PltBackEnd,
    ) -> ReporterResult<Option<RgbImage>> {
        let mut plt_params = PlotParameters::default();
        if backend != PltBackEnd::Buf {
            let file_ext = if backend == PltBackEnd::SVG {
                "svg"
            } else {
                "png"
            };
            plt_params
                .set(&PlotArgs::FDir(f_dir.into()))?
                .set(&PlotArgs::FName(format!("{f_stem}.{file_ext}")))?;
        }
        plt_params.set(&PlotArgs::Backend(backend))?;
        self.add_plot_specific_params(&mut plt_params)?;
        let mut plt_type = self.get_plot_type(&plt_params);
        let mut plt_series_opt =
            self.get_plot_series(&mut plt_type, plt_params.get_legend_mode())?;
        if let Some(plt_series) = &mut plt_series_opt
            && plt_series.len() == 1
        {
            let c = colorous::CATEGORY10[0];
            plt_series[0].color = RGBAColor(c.r, c.g, c.b, plt_series[0].color.3);
        }
        plt_series_opt.map_or(Ok(None), |plt_series| plt_type.plot(&plt_series))
    }

    /// Applies type-specific defaults (labels, axis scaling, figure dimensions) to `plt_params`.
    ///
    /// # Errors
    /// Returns an error if setting a plot parameter fails validation.
    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()>;

    /// Selects the appropriate [`PlotType`] variant for this data structure.
    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType;
    /// Renders this plottable item as an interactive Plotly HTML snippet (`<div>` + `<script>`).
    ///
    /// Returns `Ok(None)` if no plot series exist.
    ///
    /// # Errors
    /// Returns an error if configuring parameters, building plot series, or Plotly serialization fails.
    fn to_plotly_html(&self, div_id: &str) -> ReporterResult<Option<String>> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::Backend(PltBackEnd::Plotly))?;
        self.add_plot_specific_params(&mut plt_params)?;
        let mut plt_type = self.get_plot_type(&plt_params);
        let mut plt_series_opt =
            self.get_plot_series(&mut plt_type, plt_params.get_legend_mode())?;
        if let Some(plt_series) = &mut plt_series_opt
            && plt_series.len() == 1
        {
            let c = colorous::CATEGORY10[0];
            plt_series[0].color = RGBAColor(c.r, c.g, c.b, plt_series[0].color.3);
        }
        match plt_series_opt {
            Some(plt_series) => {
                let snippet = super::plotly_renderer::render_plotly_html_snippet(
                    &plt_type,
                    &plt_series,
                    div_id,
                )?;
                Ok(Some(snippet))
            }
            None => Ok(None),
        }
    }
}
