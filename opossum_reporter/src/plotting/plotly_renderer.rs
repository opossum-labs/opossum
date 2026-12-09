#![warn(missing_docs)]
//! Interactive `plotly`-based HTML snippet renderer for [`PlotType`] and [`PlotSeries`].

use super::{
    data::{PlotData, PlotSeries},
    parameters::{AxisScaling, LegendMode, PlotParameters},
    renderer::PlotType,
};
use crate::{ReporterError, ReporterResult};
use plotly::{
    Bar, Layout, Plot as PlotlyChart, Scatter,
    color::Rgba,
    common::{Line, Marker, Mode},
    layout::{Axis, DragMode, ItemSizing, Legend},
};
use plotters::style::RGBAColor;

/// Converts a `plotters` [`RGBAColor`] into a `plotly` [`Rgba`] color.
fn to_plotly_rgba(c: RGBAColor) -> Rgba {
    Rgba::new(c.0, c.1, c.2, c.3)
}

/// Renders [`PlotType`] and its [`PlotSeries`] into an inline HTML `<div>` + `<script>` block
/// using Plotly.js (assuming `plotly.min.js` is loaded in the page `<head>`).
///
/// # Errors
/// Returns an error if the chart geometry is unsupported for interactive 2D plotting or JSON serialization fails.
pub fn render_plotly_html_snippet(
    plt_type: &PlotType,
    plt_series_vec: &[PlotSeries],
    div_id: &str,
) -> ReporterResult<String> {
    let params = plt_type.get_plot_params();

    let mut chart = PlotlyChart::new();
    let mut custom_bar_widths: Vec<Vec<f64>> = Vec::new();

    match plt_type {
        PlotType::Line2D(_) => add_line_2d_traces(&mut chart, plt_series_vec),
        PlotType::Histogram2D(_) => {
            custom_bar_widths = add_histogram_2d_traces(&mut chart, plt_series_vec);
        }
        PlotType::Scatter2D(_) => add_scatter_2d_traces(&mut chart, plt_series_vec),
        PlotType::MultiLine2D(_) => add_multiline_2d_traces(&mut chart, plt_series_vec),
        _ => {
            return Err(ReporterError::Plot(
                "PlotType is not supported by the interactive Plotly backend".into(),
            ));
        }
    }

    let layout = build_plotly_layout(params);
    chart.set_layout(layout);

    let mut chart_val = serde_json::to_value(&chart)
        .map_err(|e| ReporterError::Plot(format!("Failed to serialize Plotly chart: {e}")))?;

    // Plotly.js natively supports per-bar variable widths (`width: [w0, w1, ...]`),
    // while `plotly::Bar::width` in Rust 0.14 only accepts a scalar `f64`.
    if !custom_bar_widths.is_empty()
        && let Some(traces) = chart_val
            .get_mut("data")
            .and_then(serde_json::Value::as_array_mut)
    {
        for (trace_val, widths) in traces.iter_mut().zip(custom_bar_widths) {
            if let Some(obj) = trace_val.as_object_mut() {
                obj.insert("width".to_string(), serde_json::json!(widths));
            }
        }
    }

    let chart_json = serde_json::to_string(&chart_val)
        .map_err(|e| ReporterError::Plot(format!("Failed to serialize Plotly chart: {e}")))?;

    let safe_div_id = div_id.replace('"', "_");
    let html = format!(
        r#"<div id="{safe_div_id}" style="width: 100%; height: 550px;"></div>
<script>
(function() {{
  const figure = {chart_json};
  const config = {{
    responsive: true,
    displaylogo: false,
    scrollZoom: true
  }};
  Plotly.newPlot("{safe_div_id}", figure.data, figure.layout, config);
}})();
</script>"#
    );

    Ok(html)
}

/// Builds the Plotly layout of a plot: axis titles, explicit limits if set, and equal axis
/// scaling if the plot parameters ask for it, so that the HTML report shows what they describe.
///
/// # Arguments
/// * `params` - the parameters of the plot.
///
/// # Returns
/// The layout; with [`AxisScaling::Equal`] the y axis is anchored to the x axis at a ratio of 1.
fn build_plotly_layout(params: &PlotParameters) -> Layout {
    let mut x_axis = Axis::new()
        .title(params.get_x_label())
        .zero_line(true)
        .show_grid(true);

    let mut y_axis = Axis::new()
        .title(params.get_y_label())
        .zero_line(true)
        .show_grid(true);

    // Only set explicit ranges if explicitly requested via PlotArgs; otherwise let Plotly autoscale
    if let Some(x_lim) = params.get_xlim() {
        x_axis = x_axis.range(vec![x_lim.min, x_lim.max]);
    } else {
        x_axis = x_axis.auto_range(true);
    }

    if let Some(y_lim) = params.get_ylim() {
        y_axis = y_axis.range(vec![y_lim.min, y_lim.max]);
    } else {
        y_axis = y_axis.auto_range(true);
    }

    if params.get_axis_scaling() == AxisScaling::Equal {
        y_axis = y_axis.scale_anchor("x").scale_ratio(1.0);
    }

    let show_legend = params.get_legend_mode() == LegendMode::Show;
    let legend = Legend::new().item_sizing(ItemSizing::Constant);

    Layout::new()
        .x_axis(x_axis)
        .y_axis(y_axis)
        .show_legend(show_legend)
        .legend(legend)
        .drag_mode(DragMode::Zoom)
        .bar_gap(0.0)
        .auto_size(true)
}

fn add_line_2d_traces(chart: &mut PlotlyChart, series_vec: &[PlotSeries]) {
    for series in series_vec {
        if let PlotData::Dim2 { xy_data } = series.get_plot_series_data() {
            let x: Vec<f64> = xy_data.column(0).iter().copied().collect();
            let y: Vec<f64> = xy_data.column(1).iter().copied().collect();
            let color = to_plotly_rgba(*series.get_series_color());

            let mut trace = Scatter::new(x, y)
                .mode(Mode::Lines)
                .line(Line::new().color(color).width(2.0));

            if let Some(label) = series.get_series_label() {
                trace = trace.name(label).show_legend(true);
            } else {
                trace = trace.show_legend(false);
            }
            chart.add_trace(trace);
        }
    }
}

fn add_histogram_2d_traces(chart: &mut PlotlyChart, series_vec: &[PlotSeries]) -> Vec<Vec<f64>> {
    let mut all_widths = Vec::with_capacity(series_vec.len());

    for series in series_vec {
        if let PlotData::Dim2 { xy_data } = series.get_plot_series_data() {
            let n = xy_data.nrows();
            if n == 0 {
                continue;
            }

            let mut bin_centers = Vec::with_capacity(n);
            let mut bin_heights = Vec::with_capacity(n);
            let mut bin_widths = Vec::with_capacity(n);
            let mut hover_texts = Vec::with_capacity(n);

            if n == 1 {
                let x0 = xy_data[(0, 0)];
                let y0 = xy_data[(0, 1)];
                bin_centers.push(x0);
                bin_heights.push(y0);
                bin_widths.push(1.0);
                hover_texts.push(format!("{x0:.3} nm: {y0:.4}"));
            } else {
                // Each interval [x_i, x_{i+1}] forms a bin with value y_i and variable width (x_{i+1} - x_i),
                // matching the step-histogram semantics in `PlotType::draw_histogram_2d`.
                for i in 0..(n - 1) {
                    let x_left = xy_data[(i, 0)];
                    let x_right = xy_data[(i + 1, 0)];
                    let width = (x_right - x_left).abs();
                    let center = f64::midpoint(x_left, x_right);
                    let height = xy_data[(i, 1)];

                    bin_centers.push(center);
                    bin_heights.push(height);
                    bin_widths.push(width);
                    hover_texts.push(format!("[{x_left:.3}, {x_right:.3}] nm: {height:.4}"));
                }
            }

            let raw_color = *series.get_series_color();
            let border_color = Rgba::new(raw_color.0, raw_color.1, raw_color.2, 1.0);
            let fill_color = Rgba::new(raw_color.0, raw_color.1, raw_color.2, 0.75);

            let mut trace = Bar::new(bin_centers, bin_heights)
                .hover_text_array(hover_texts)
                .hover_info(plotly::common::HoverInfo::Text)
                .marker(
                    Marker::new()
                        .color(fill_color)
                        .line(Line::new().color(border_color).width(1.0)),
                );

            if let Some(label) = series.get_series_label() {
                trace = trace.name(label).show_legend(true);
            } else {
                trace = trace.show_legend(false);
            }
            chart.add_trace(trace);
            all_widths.push(bin_widths);
        }
    }

    all_widths
}

fn add_scatter_2d_traces(chart: &mut PlotlyChart, series_vec: &[PlotSeries]) {
    for series in series_vec {
        if let PlotData::Dim2 { xy_data } = series.get_plot_series_data() {
            let x: Vec<f64> = xy_data.column(0).iter().copied().collect();
            let y: Vec<f64> = xy_data.column(1).iter().copied().collect();
            let color = to_plotly_rgba(*series.get_series_color());

            let mut trace = Scatter::new(x, y)
                .mode(Mode::Markers)
                .marker(Marker::new().color(color).size(6));

            if let Some(label) = series.get_series_label() {
                trace = trace.name(label).show_legend(true);
            } else {
                trace = trace.show_legend(false);
            }
            chart.add_trace(trace);
        }
    }
}

fn add_multiline_2d_traces(chart: &mut PlotlyChart, series_vec: &[PlotSeries]) {
    for series in series_vec {
        if let PlotData::MultiDim2 { vec_of_xy_data } = series.get_plot_series_data() {
            let total_points: usize = vec_of_xy_data.iter().map(|m| m.nrows() + 1).sum();
            let mut x_all = Vec::with_capacity(total_points);
            let mut y_all = Vec::with_capacity(total_points);

            // Separate individual ray segments with NaN so Plotly renders all rays
            // of one wavelength/bounce as a single high-performance trace.
            for (idx, line_dat) in vec_of_xy_data.iter().enumerate() {
                if idx > 0 {
                    x_all.push(f64::NAN);
                    y_all.push(f64::NAN);
                }
                x_all.extend(line_dat.column(0).iter().copied());
                y_all.extend(line_dat.column(1).iter().copied());
            }

            let color = to_plotly_rgba(*series.get_series_color());
            let mut trace = Scatter::new(x_all, y_all)
                .mode(Mode::Lines)
                .line(Line::new().color(color).width(1.2))
                .connect_gaps(false);

            if let Some(label) = series.get_series_label() {
                trace = trace.name(label).show_legend(true);
            } else {
                trace = trace.show_legend(false);
            }
            chart.add_trace(trace);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::PlotArgs;
    use nalgebra::MatrixXx2;

    /// Renders a line 1000 times longer than high with the given axis scaling.
    fn render_elongated_line(axis_scaling: AxisScaling) -> ReporterResult<String> {
        let mut params = PlotParameters::default();
        params.set(&PlotArgs::AxisEqual(axis_scaling))?;
        let line = PlotData::new_dim2(MatrixXx2::from_row_slice(&[0.0, 0.0, 1000.0, 1.0]))?;
        let series = PlotSeries::new(&line, RGBAColor(0, 0, 0, 1.0), None);
        render_plotly_html_snippet(&PlotType::Line2D(params), &[series], "test")
    }

    #[test]
    fn equal_axes_are_enforced_even_for_elongated_data() -> ReporterResult<()> {
        let html = render_elongated_line(AxisScaling::Equal)?;
        assert!(html.contains(r#""scaleanchor":"x""#));
        assert!(html.contains(r#""scaleratio":1.0"#));
        Ok(())
    }

    #[test]
    fn independent_axes_are_not_anchored() -> ReporterResult<()> {
        let html = render_elongated_line(AxisScaling::Independent)?;
        assert!(!html.contains("scaleanchor"));
        Ok(())
    }
}
