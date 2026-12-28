#![warn(missing_docs)]
//! `plotters`-based rendering backend for [`PlotType`] and [`Plot`].

use super::{
    AxLims,
    data::{PlotData, PlotSeries},
    parameters::{
        AxisScaling, BoundsMargin, ColorBar, LabelDescription, LabelPos, PlotArgs, PlotBounds,
        PlotParameters, PlotSizing, PltBackEnd,
    },
};
use crate::{ReporterError, ReporterResult};
use approx::relative_ne;
use colorous::Gradient;
use image::RgbImage;
use itertools::izip;
use log::warn;
use nalgebra::{DMatrix, DVector, DVectorView, MatrixXx1, MatrixXx3, Vector3};
use num_traits::ToPrimitive;
use opossum_core::utils::griddata::linspace;
use plotters::{
    backend::{DrawingBackend, PixelFormat},
    chart::{ChartBuilder, ChartContext, MeshStyle, SeriesLabelPosition},
    coord::{Shift, cartesian::Cartesian2d, ranged3d::Cartesian3d, types::RangedCoordf64},
    element::{Circle, PathElement, Polygon, Rectangle},
    prelude::{BitMapBackend, DrawingArea, IntoDrawingArea, SVGBackend},
    series::LineSeries,
    style::{BLACK, Color, IntoFont, RGBAColor, ShapeStyle, WHITE},
};

/// Enum defining the chart geometry and holding its [`PlotParameters`].
#[derive(Debug)]
pub enum PlotType {
    /// Scatter plot in two dimensions for pairwise data.
    Scatter2D(PlotParameters),
    /// Line plot in two dimensions for pairwise data.
    Line2D(PlotParameters),
    /// Step histogram plot in two dimensions for pairwise data.
    Histogram2D(PlotParameters),
    /// Multi-line plot in two dimensions (e.g., 2D ray projections).
    MultiLine2D(PlotParameters),
    /// Multi-line plot in three dimensions (e.g., 3D ray trajectories).
    MultiLine3D(PlotParameters),
    /// 2D colormesh plot of gridded scalar data over an x-y grid.
    ColorMesh(PlotParameters),
    /// 3D triangulated surface plot of ungridded scatter data.
    TriangulatedSurface(PlotParameters),
}

impl PlotType {
    /// Returns a shared reference to the embedded [`PlotParameters`].
    #[must_use]
    pub const fn get_plot_params(&self) -> &PlotParameters {
        match self {
            Self::ColorMesh(p)
            | Self::Scatter2D(p)
            | Self::Line2D(p)
            | Self::Histogram2D(p)
            | Self::MultiLine3D(p)
            | Self::MultiLine2D(p)
            | Self::TriangulatedSurface(p) => p,
        }
    }

    const fn get_plot_params_mut(&mut self) -> &mut PlotParameters {
        match self {
            Self::ColorMesh(p)
            | Self::Scatter2D(p)
            | Self::Line2D(p)
            | Self::Histogram2D(p)
            | Self::MultiLine3D(p)
            | Self::MultiLine2D(p)
            | Self::TriangulatedSurface(p) => p,
        }
    }

    fn map_plotters_err<E: std::fmt::Display>(err: E) -> ReporterError {
        ReporterError::Plot(format!("Plotters rendering error: {err}"))
    }

    fn grid_axis_bounds(axis: &DVector<f64>) -> ReporterResult<AxLims> {
        let len = axis.len();
        if len >= 2 {
            let dist_start = axis[1] - axis[0];
            let dist_end = axis[len - 1] - axis[len - 2];
            AxLims::new(axis[0] + dist_start / 2.0, axis[len - 1] - dist_end / 2.0)
                .ok_or_else(|| ReporterError::Plot("Invalid grid axis limits for ColorMesh".into()))
        } else if len == 1 {
            AxLims::create_useful_axlims(axis[0], axis[0])
                .ok_or_else(|| ReporterError::Plot("Invalid single-point axis limit".into()))
        } else {
            Err(ReporterError::Plot(
                "Empty axis vector for ColorMesh".into(),
            ))
        }
    }

    fn draw_colorbar<B: DrawingBackend>(
        root: &DrawingArea<B, Shift>,
        plt: &Plot,
        z_bounds: AxLims,
        steps: usize,
    ) -> ReporterResult<DrawingArea<B, Shift>> {
        let split_pixel = plt.fig_size.0.saturating_sub(170);
        let (main_root, cbar_root) = root.split_horizontally(split_pixel);
        // Draw colorbar first; otherwise the x-label of the main plot gets cropped.
        let mut chart = Self::create_2d_plot_chart(
            &cbar_root,
            AxLims { min: 0.0, max: 1.0 },
            z_bounds,
            &[
                LabelDescription::new("", plt.label[0].label_pos),
                plt.cbar.label.clone(),
            ],
            true,
            false,
        )?;
        let num_steps = steps.max(2);
        let c_dat = linspace(z_bounds.min, z_bounds.max, num_steps)?;
        let d_mat = DMatrix::<f64>::from_columns(&[c_dat.clone(), c_dat.clone()]);
        let x_ax = DVector::<f64>::from_vec(vec![0.0, 1.0]);
        Self::draw_2d_colormesh(&mut chart, &x_ax, &c_dat, &d_mat, &plt.cbar.cmap, z_bounds)?;
        Ok(main_root)
    }

    fn create_plot<B: DrawingBackend>(
        &self,
        backend: &DrawingArea<B, Shift>,
        plot: &mut Plot,
    ) -> ReporterResult<()> {
        plot.define_axes_bounds();
        backend.fill(&WHITE).map_err(Self::map_plotters_err)?;
        match self {
            Self::ColorMesh(_) => Self::plot_color_mesh(plot, backend),
            Self::TriangulatedSurface(_) => Self::plot_triangulated_surface(plot, backend),
            Self::Scatter2D(_) => Self::plot_2d_scatter(plot, backend),
            Self::Line2D(_) => Self::plot_2d_line(plot, backend),
            Self::Histogram2D(_) => Self::plot_2d_histogram(plot, backend),
            Self::MultiLine3D(_) => Self::plot_3d_multi_line(plot, backend),
            Self::MultiLine2D(_) => Self::plot_2d_multi_line(plot, backend),
        }
    }

    fn draw_line_2d<'a, 'b, T: DrawingBackend + 'a + 'b>(
        chart: &'a mut ChartContext<'b, T, Cartesian2d<RangedCoordf64, RangedCoordf64>>,
        x: &DVectorView<'_, f64>,
        y: &DVectorView<'_, f64>,
        line_color: RGBAColor,
        label: Option<String>,
    ) -> ReporterResult<()> {
        let series_anno = chart
            .draw_series(LineSeries::new(
                izip!(x, y).map(|xy| (*xy.0, *xy.1)),
                line_color,
            ))
            .map_err(Self::map_plotters_err)?;
        if let Some(l) = label {
            let label_color =
                RGBAColor(line_color.0, line_color.1, line_color.2, 1.0).stroke_width(8);
            series_anno
                .label(&l)
                .legend(move |(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], label_color));
        }
        Ok(())
    }

    fn draw_histogram_2d<'a, 'b, T: DrawingBackend + 'a + 'b>(
        chart: &'a mut ChartContext<'b, T, Cartesian2d<RangedCoordf64, RangedCoordf64>>,
        x: &DVectorView<'_, f64>,
        y: &DVectorView<'_, f64>,
        line_color: RGBAColor,
        label: Option<String>,
    ) -> ReporterResult<()> {
        let points: Vec<(f64, f64)> = x.iter().zip(y.iter()).map(|(&x, &y)| (x, y)).collect();
        let (Some(&first_point), Some(&last_point)) = (points.first(), points.last()) else {
            return Ok(());
        };
        let mut hist_points = Vec::with_capacity(points.len() * 2 + 2);
        hist_points.push((first_point.0, 0.0));
        for point_pair in points.windows(2) {
            hist_points.push(point_pair[0]);
            hist_points.push((point_pair[1].0, point_pair[0].1));
        }
        hist_points.push(last_point);
        hist_points.push((last_point.0, 0.0));
        let series_anno = chart
            .draw_series(LineSeries::new(hist_points, line_color))
            .map_err(Self::map_plotters_err)?;
        if let Some(l) = label {
            let label_color =
                RGBAColor(line_color.0, line_color.1, line_color.2, 1.0).stroke_width(8);
            series_anno
                .label(&l)
                .legend(move |(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], label_color));
        }
        Ok(())
    }

    fn draw_line_3d<T: DrawingBackend>(
        chart: &mut ChartContext<
            '_,
            T,
            Cartesian3d<RangedCoordf64, RangedCoordf64, RangedCoordf64>,
        >,
        x: &DVectorView<'_, f64>,
        y: &DVectorView<'_, f64>,
        z: &DVectorView<'_, f64>,
        line_color: RGBAColor,
        label: Option<String>,
    ) -> ReporterResult<()> {
        let series_anno = chart
            .draw_series(LineSeries::new(
                izip!(x, y, z).map(|xyz| (*xyz.0, *xyz.1, *xyz.2)),
                line_color,
            ))
            .map_err(Self::map_plotters_err)?;
        if let Some(l) = label {
            series_anno
                .label(&l)
                .legend(move |(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], line_color));
        }
        Ok(())
    }

    fn draw_points<'a, 'b, T: DrawingBackend + 'a + 'b>(
        chart: &'a mut ChartContext<'b, T, Cartesian2d<RangedCoordf64, RangedCoordf64>>,
        x: &DVectorView<'_, f64>,
        y: &DVectorView<'_, f64>,
        marker_color: RGBAColor,
        label: Option<String>,
    ) -> ReporterResult<()> {
        let series_anno = chart
            .draw_series(izip!(x, y).map(|x| {
                Circle::new(
                    (*x.0, *x.1),
                    3,
                    Into::<ShapeStyle>::into(marker_color).filled(),
                )
            }))
            .map_err(Self::map_plotters_err)?;
        if let Some(l) = label {
            series_anno.label(&l).legend(move |(x, y)| {
                Circle::new((x, y), 3, Into::<ShapeStyle>::into(marker_color).filled())
            });
        }
        Ok(())
    }

    fn draw_triangle_surf<T: DrawingBackend>(
        chart: &mut ChartContext<
            '_,
            T,
            Cartesian3d<RangedCoordf64, RangedCoordf64, RangedCoordf64>,
        >,
        triangle_index: &MatrixXx3<usize>,
        x: &DVectorView<'_, f64>,
        y: &DVectorView<'_, f64>,
        z: &DVectorView<'_, f64>,
        triangle_color: RGBAColor,
    ) -> ReporterResult<()> {
        let fill_series = triangle_index.row_iter().map(|idx| {
            Polygon::new(
                vec![
                    (x[idx[0]], y[idx[0]], z[idx[0]]),
                    (x[idx[1]], y[idx[1]], z[idx[1]]),
                    (x[idx[2]], y[idx[2]], z[idx[2]]),
                ],
                Into::<ShapeStyle>::into(triangle_color).filled(),
            )
        });
        chart
            .draw_series(fill_series)
            .map_err(Self::map_plotters_err)?;
        let edge_series = triangle_index.row_iter().map(|idx| {
            PathElement::new(
                vec![
                    (x[idx[0]], y[idx[0]], z[idx[0]]),
                    (x[idx[1]], y[idx[1]], z[idx[1]]),
                    (x[idx[2]], y[idx[2]], z[idx[2]]),
                ],
                ShapeStyle {
                    color: RGBAColor(0, 0, 0, 1.0),
                    filled: false,
                    stroke_width: 1,
                },
            )
        });
        chart
            .draw_series(edge_series)
            .map_err(Self::map_plotters_err)?;
        Ok(())
    }

    /// Draws the cells of a color mesh. One whose value is not finite stays blank.
    ///
    /// # Arguments
    ///
    /// * `chart` - the chart to draw into.
    /// * `x_ax`, `y_ax` - the centers of the cells along both axes.
    /// * `z_dat` - the value of each cell, a row per center along y.
    /// * `cmap`, `cbounds` - the colors and the values their ends stand for.
    ///
    /// # Errors
    ///
    /// This function returns an error if the backend fails to draw.
    fn draw_2d_colormesh<T: DrawingBackend>(
        chart: &mut ChartContext<'_, T, Cartesian2d<RangedCoordf64, RangedCoordf64>>,
        x_ax: &MatrixXx1<f64>,
        y_ax: &MatrixXx1<f64>,
        z_dat: &DMatrix<f64>,
        cmap: &Gradient,
        cbounds: AxLims,
    ) -> ReporterResult<()> {
        let (z_shape_rows, z_shape_cols) = z_dat.shape();
        if z_shape_rows != y_ax.len() || z_shape_cols != x_ax.len() {
            warn!("Shapes of x, y and z do not match!");
            return Ok(());
        }
        let z_min = cbounds.min;
        let z_span = cbounds.max - z_min;
        let yy_points = y_ax.len();
        let xx_points = x_ax.len();
        let mut rect_vec = Vec::<Rectangle<(f64, f64)>>::with_capacity(yy_points * xx_points);
        for y_idx in 0..yy_points {
            let y_center = y_ax[y_idx];
            let y_dist = if yy_points == 1 {
                1.0
            } else if y_idx == yy_points - 1 {
                y_ax[y_idx] - y_ax[y_idx - 1]
            } else {
                y_ax[y_idx + 1] - y_center
            };
            for x_idx in 0..xx_points {
                let value = z_dat[(y_idx, x_idx)];
                if !value.is_finite() {
                    continue;
                }
                let x_center = x_ax[x_idx];
                let x_dist = if xx_points == 1 {
                    1.0
                } else if x_idx == xx_points - 1 {
                    x_ax[x_idx] - x_ax[x_idx - 1]
                } else {
                    x_ax[x_idx + 1] - x_center
                };
                let norm_val = if z_span.abs() < f64::EPSILON {
                    0.0
                } else {
                    (value - z_min) / z_span
                };
                let cor = cmap.eval_continuous(norm_val);
                let color = RGBAColor(cor.r, cor.g, cor.b, 1.0);
                rect_vec.push(Rectangle::new(
                    [
                        (x_center - x_dist / 2.0, y_center + y_dist / 2.0),
                        (x_center + x_dist / 2.0, y_center - y_dist / 2.0),
                    ],
                    Into::<ShapeStyle>::into(color).filled(),
                ));
            }
        }
        chart
            .draw_series(rect_vec)
            .map_err(Self::map_plotters_err)?;
        Ok(())
    }

    fn config_series_label_2d<'a, 'b, T: DrawingBackend + 'a + 'b>(
        chart: &'a mut ChartContext<'b, T, Cartesian2d<RangedCoordf64, RangedCoordf64>>,
    ) -> ReporterResult<()> {
        chart
            .configure_series_labels()
            .position(SeriesLabelPosition::UpperLeft)
            .legend_area_size(50)
            .background_style(BLACK.mix(0.05))
            .border_style(BLACK)
            .label_font(("Calibri", 30).into_font())
            .draw()
            .map_err(Self::map_plotters_err)
    }

    fn config_series_label_3d<'a, 'b, T: DrawingBackend + 'a + 'b>(
        chart: &'a mut ChartContext<
            'b,
            T,
            Cartesian3d<RangedCoordf64, RangedCoordf64, RangedCoordf64>,
        >,
    ) -> ReporterResult<()> {
        chart
            .configure_series_labels()
            .position(SeriesLabelPosition::UpperLeft)
            .legend_area_size(50)
            .background_style(BLACK.mix(0.05))
            .border_style(BLACK)
            .label_font(("Calibri", 30).into_font())
            .draw()
            .map_err(Self::map_plotters_err)
    }

    fn plot_2d_line<B: DrawingBackend>(
        plt: &Plot,
        root: &DrawingArea<B, Shift>,
    ) -> ReporterResult<()> {
        if let Some(plt_series_vec) = plt.get_plot_series_vec() {
            let (Some(x_bounds), Some(y_bounds)) = (plt.bounds.x, plt.bounds.y) else {
                return Err(ReporterError::Plot("Missing x or y axis bounds".into()));
            };
            let mut chart =
                Self::create_2d_plot_chart(root, x_bounds, y_bounds, &plt.label, true, true)?;
            let mut label_flag = false;
            for plt_series in plt_series_vec {
                if let PlotData::Dim2 { xy_data } = plt_series.get_plot_series_data() {
                    Self::draw_line_2d(
                        &mut chart,
                        &xy_data.column(0),
                        &xy_data.column(1),
                        *plt_series.get_series_color(),
                        plt_series.get_series_label(),
                    )?;
                    label_flag |= plt_series.get_series_label().is_some();
                } else {
                    warn!(
                        "Wrong PlotData stored for this plot type! Must use Dim2! Not all series will be plotted!"
                    );
                }
            }
            if label_flag {
                Self::config_series_label_2d(&mut chart)?;
            }
        } else {
            warn!("No plot series defined! Cannot create plot!!");
        }
        root.present().map_err(Self::map_plotters_err)
    }

    fn plot_2d_histogram<B: DrawingBackend>(
        plt: &Plot,
        root: &DrawingArea<B, Shift>,
    ) -> ReporterResult<()> {
        if let Some(plt_series_vec) = plt.get_plot_series_vec() {
            let (Some(x_bounds), Some(y_bounds)) = (plt.bounds.x, plt.bounds.y) else {
                return Err(ReporterError::Plot("Missing x or y axis bounds".into()));
            };
            let mut chart =
                Self::create_2d_plot_chart(root, x_bounds, y_bounds, &plt.label, true, true)?;
            let mut label_flag = false;
            for plt_series in plt_series_vec {
                if let PlotData::Dim2 { xy_data } = plt_series.get_plot_series_data() {
                    Self::draw_histogram_2d(
                        &mut chart,
                        &xy_data.column(0),
                        &xy_data.column(1),
                        *plt_series.get_series_color(),
                        plt_series.get_series_label(),
                    )?;
                    label_flag |= plt_series.get_series_label().is_some();
                } else {
                    warn!(
                        "Wrong PlotData stored for this plot type! Must use Dim2! Not all series will be plotted!"
                    );
                }
            }
            if label_flag {
                Self::config_series_label_2d(&mut chart)?;
            }
        } else {
            warn!("No plot series defined! Cannot create plot!");
        }
        root.present().map_err(Self::map_plotters_err)
    }

    fn plot_2d_scatter<B: DrawingBackend>(
        plt: &Plot,
        root: &DrawingArea<B, Shift>,
    ) -> ReporterResult<()> {
        if let Some(plt_series_vec) = plt.get_plot_series_vec() {
            let root = if let Some(z_bounds) = plt.bounds.z
                && plt_series_vec.len() > 5
            {
                Self::draw_colorbar(root, plt, z_bounds, plt_series_vec.len())?
            } else {
                root.clone()
            };
            let (Some(x_bounds), Some(y_bounds)) = (plt.bounds.x, plt.bounds.y) else {
                return Err(ReporterError::Plot("Missing x or y axis bounds".into()));
            };
            let mut chart =
                Self::create_2d_plot_chart(&root, x_bounds, y_bounds, &plt.label, true, true)?;
            let mut label_flag = false;
            for plt_series in plt_series_vec {
                if let PlotData::Dim2 { xy_data } = plt_series.get_plot_series_data() {
                    Self::draw_points(
                        &mut chart,
                        &xy_data.column(0),
                        &xy_data.column(1),
                        *plt_series.get_series_color(),
                        plt_series.get_series_label(),
                    )?;
                    label_flag |= plt_series.get_series_label().is_some();
                } else {
                    warn!(
                        "Wrong PlotData stored for this plot type! Must use Dim2! Not all series will be plotted!"
                    );
                }
            }
            if label_flag {
                Self::config_series_label_2d(&mut chart)?;
            }
        } else {
            warn!("No plot series defined! Cannot create plot!!");
        }
        root.present().map_err(Self::map_plotters_err)
    }

    fn plot_2d_multi_line<B: DrawingBackend>(
        plt: &Plot,
        root: &DrawingArea<B, Shift>,
    ) -> ReporterResult<()> {
        if let Some(plt_series_vec) = plt.get_plot_series_vec() {
            let root = if let Some(z_bounds) = plt.bounds.z
                && plt_series_vec.len() > 5
            {
                Self::draw_colorbar(root, plt, z_bounds, plt_series_vec.len())?
            } else {
                root.clone()
            };
            let (Some(x_bounds), Some(y_bounds)) = (plt.bounds.x, plt.bounds.y) else {
                return Err(ReporterError::Plot("Missing x or y axis bounds".into()));
            };
            let mut label_flag = false;
            let mut chart =
                Self::create_2d_plot_chart(&root, x_bounds, y_bounds, &plt.label, true, true)?;
            for plt_series in plt_series_vec {
                if let PlotData::MultiDim2 { vec_of_xy_data } = plt_series.get_plot_series_data() {
                    let color = plt_series.get_series_color();
                    for (i, line_dat) in vec_of_xy_data.iter().enumerate() {
                        let label = if i == 0 {
                            label_flag |= plt_series.get_series_label().is_some();
                            plt_series.get_series_label()
                        } else {
                            None
                        };
                        Self::draw_line_2d(
                            &mut chart,
                            &line_dat.column(0),
                            &line_dat.column(1),
                            *color,
                            label,
                        )?;
                    }
                } else {
                    warn!(
                        "Wrong PlotData stored for this plot type! Must use MultiDim2! Not all series will be plotted!"
                    );
                }
            }
            if label_flag {
                Self::config_series_label_2d(&mut chart)?;
            }
            root.present().map_err(Self::map_plotters_err)?;
        } else {
            warn!("No plot series defined! Cannot create plot!");
        }
        Ok(())
    }

    fn plot_3d_multi_line<B: DrawingBackend>(
        plt: &Plot,
        root: &DrawingArea<B, Shift>,
    ) -> ReporterResult<()> {
        if let Some(plt_series_vec) = plt.get_plot_series_vec() {
            let mut label_flag = false;
            let mut chart = Self::create_3d_plot_chart(root, plt)?;
            for plt_series in plt_series_vec {
                if let PlotData::MultiDim3 { vec_of_xyz_data } = plt_series.get_plot_series_data() {
                    for (i, line_dat) in vec_of_xyz_data.iter().enumerate() {
                        let label = if i == 0 {
                            label_flag |= plt_series.get_series_label().is_some();
                            plt_series.get_series_label()
                        } else {
                            None
                        };
                        Self::draw_line_3d(
                            &mut chart,
                            &line_dat.column(0),
                            &line_dat.column(2),
                            &line_dat.column(1),
                            RGBAColor(255, 0, 0, 0.3),
                            label,
                        )?;
                    }
                } else {
                    warn!(
                        "Wrong PlotData stored for this plot type! Must use MultiDim3! Not all series will be plotted!"
                    );
                }
            }
            if label_flag {
                Self::config_series_label_3d(&mut chart)?;
            }
        } else {
            warn!("No plot series defined! Cannot create plot!");
        }
        Ok(())
    }

    fn plot_triangulated_surface<B: DrawingBackend>(
        plt: &Plot,
        root: &DrawingArea<B, Shift>,
    ) -> ReporterResult<()> {
        if let Some(plt_series_vec) = plt.get_plot_series_vec()
            && let Some(first_series) = plt_series_vec.first()
        {
            if plt_series_vec.len() > 1 {
                warn!(
                    "For this type of plot only one series can be plotted at a time. Only the first series will be used!"
                );
            }
            if let PlotData::TriangulatedSurface {
                triangle_idx,
                xyz_dat,
            } = first_series.get_plot_series_data()
            {
                let mut chart = Self::create_3d_plot_chart(root, plt)?;
                Self::draw_triangle_surf(
                    &mut chart,
                    triangle_idx,
                    &xyz_dat.column(0),
                    &xyz_dat.column(1),
                    &xyz_dat.column(2),
                    first_series.color,
                )?;
            } else {
                warn!(
                    "Wrong PlotData stored for this plot type! Must use TriangulatedSurface! Not all series will be plotted!"
                );
            }
        } else {
            warn!("No plot series defined! Cannot create plot!");
        }
        Ok(())
    }

    fn plot_color_mesh<B: DrawingBackend>(
        plt: &Plot,
        root: &DrawingArea<B, Shift>,
    ) -> ReporterResult<()> {
        if let Some(plt_series_vec) = plt.get_plot_series_vec()
            && let Some(first_series) = plt_series_vec.first()
        {
            if plt_series_vec.len() > 1 {
                warn!(
                    "For this type of plot only one series can be plotted at a time. Only the first series will be used!"
                );
            }
            if let PlotData::ColorMesh {
                x_dat_n,
                y_dat_m,
                z_dat_nxm,
            } = first_series.get_plot_series_data()
            {
                let Some(z_bounds) = plt.bounds.z else {
                    return Err(ReporterError::Plot(
                        "Missing z axis bounds for ColorMesh".into(),
                    ));
                };
                let main_root = Self::draw_colorbar(root, plt, z_bounds, 100)?;
                let x_bounds = Self::grid_axis_bounds(x_dat_n)?;
                let y_bounds = Self::grid_axis_bounds(y_dat_m)?;
                let mut chart = Self::create_2d_plot_chart(
                    &main_root, x_bounds, y_bounds, &plt.label, true, true,
                )?;
                Self::draw_2d_colormesh(
                    &mut chart,
                    x_dat_n,
                    y_dat_m,
                    z_dat_nxm,
                    &plt.cbar.cmap,
                    z_bounds,
                )?;
            } else {
                warn!(
                    "Wrong PlotData stored for this plot type! Must use ColorMesh! Not all series will be plotted!"
                );
            }
        } else {
            warn!("No plot series defined! Cannot create plot!");
        }
        root.present().map_err(Self::map_plotters_err)
    }

    fn create_3d_plot_chart<'a, T: DrawingBackend>(
        root: &'a DrawingArea<T, Shift>,
        plot: &Plot,
    ) -> ReporterResult<
        ChartContext<'a, T, Cartesian3d<RangedCoordf64, RangedCoordf64, RangedCoordf64>>,
    > {
        let (Some(x_bounds), Some(y_bounds), Some(z_bounds)) =
            (plot.bounds.x, plot.bounds.y, plot.bounds.z)
        else {
            return Err(ReporterError::Plot("Missing 3D axis bounds".into()));
        };
        let mut chart = ChartBuilder::on(root)
            .margin(20)
            .set_all_label_area_size(100)
            .build_cartesian_3d(
                x_bounds.min..x_bounds.max,
                y_bounds.min..y_bounds.max,
                z_bounds.min..z_bounds.max,
            )
            .map_err(Self::map_plotters_err)?;
        chart.with_projection(
            |mut pb: plotters::coord::ranged3d::ProjectionMatrixBuilder| {
                pb.pitch = 0.0;
                pb.yaw = 0.0;
                pb.scale = 0.7;
                pb.into_matrix()
            },
        );
        chart
            .configure_axes()
            .draw()
            .map_err(Self::map_plotters_err)?;
        Ok(chart)
    }

    fn tick_formatter(range: core::ops::Range<f64>) -> impl Fn(&f64) -> String {
        let max_abs = range.end.abs().max(range.start.abs());
        let log_val = if max_abs > 0.0 && max_abs.is_finite() {
            max_abs.log10().floor().to_i32().unwrap_or(0)
        } else {
            0
        };
        move |v: &_| match log_val {
            -3 | -2 => format!("{v:.3}"),
            -1 | 0 => format!("{v:.2}"),
            1 => format!("{v:.1}"),
            2 => format!("{v:.0}"),
            _ => format!("{v}"),
        }
    }

    fn create_2d_plot_chart<'a, T: DrawingBackend>(
        root: &'a DrawingArea<T, Shift>,
        x_bounds: AxLims,
        y_bounds: AxLims,
        label_desc: &[LabelDescription; 2],
        y_ax: bool,
        x_ax: bool,
    ) -> ReporterResult<ChartContext<'a, T, Cartesian2d<RangedCoordf64, RangedCoordf64>>> {
        let mut chart_builder = ChartBuilder::on(root);
        chart_builder.margin(30).margin_top(40).margin_left(10);
        if y_ax {
            let pixel_margin = Self::calc_pixel_margin(y_bounds);
            chart_builder.set_label_area_size(label_desc[1].label_pos.into(), 21 + pixel_margin);
            if LabelPos::Right == label_desc[1].label_pos && (pixel_margin < 72) {
                chart_builder.margin_right(82 - pixel_margin);
            } else if LabelPos::Left == label_desc[1].label_pos && (pixel_margin < 72) {
                chart_builder.margin_left(82 - pixel_margin);
            }
        }
        chart_builder.set_label_area_size(label_desc[0].label_pos.into(), 65);
        let mut chart = chart_builder
            .build_cartesian_2d(x_bounds.min..x_bounds.max, y_bounds.min..y_bounds.max)
            .map_err(Self::map_plotters_err)?;
        let x_format = Self::tick_formatter(chart.x_range());
        let y_format = Self::tick_formatter(chart.y_range());
        let mut mesh = chart.configure_mesh();
        mesh.x_labels(5).y_labels(5);
        mesh.x_label_formatter(&x_format)
            .y_label_formatter(&y_format);
        Self::set_or_disable_axis_desc([x_ax, y_ax], label_desc, &mut mesh);
        mesh.label_style(("sans-serif", 30).into_font())
            .draw()
            .map_err(Self::map_plotters_err)?;
        Ok(chart)
    }

    fn set_or_disable_axis_desc<T: DrawingBackend>(
        ax: [bool; 2],
        label_desc: &[LabelDescription; 2],
        mesh: &mut MeshStyle<'_, '_, RangedCoordf64, RangedCoordf64, T>,
    ) {
        if ax[1] {
            mesh.y_desc(&label_desc[1].label);
        } else {
            mesh.disable_y_axis();
        }
        if ax[0] {
            mesh.x_desc(&label_desc[0].label);
        } else {
            mesh.disable_x_axis();
        }
    }

    /// Renders `plt_series` into a file or in-memory buffer depending on [`PltBackEnd`].
    ///
    /// Returns `Ok(None)` when written to disk, or `Ok(Some(RgbImage))` when using [`PltBackEnd::Buf`].
    ///
    /// # Errors
    /// Returns an error if plot parameters conflict, the backend fails, or drawing fails.
    pub fn plot(&self, plt_series: &[PlotSeries]) -> ReporterResult<Option<RgbImage>> {
        let params = self.get_plot_params();
        let path = params.get_fpath();
        let mut plot = Plot::new(plt_series, params);
        if plot.sizing == PlotSizing::Auto {
            plot.auto_size();
        }
        plot.add_margin_to_figure_size(self);
        match params.get_backend() {
            PltBackEnd::Bitmap => {
                let backend = BitMapBackend::new(&path, plot.fig_size).into_drawing_area();
                self.create_plot(&backend, &mut plot)?;
                Ok(None)
            }
            PltBackEnd::SVG => {
                let backend = SVGBackend::new(&path, plot.fig_size).into_drawing_area();
                self.create_plot(&backend, &mut plot)?;
                Ok(None)
            }
            PltBackEnd::Buf => {
                let mut image_buffer = vec![
                    0;
                    (plot.fig_size.0 * plot.fig_size.1) as usize
                        * plotters::backend::RGBPixel::PIXEL_SIZE
                ];
                {
                    let backend = BitMapBackend::with_buffer(&mut image_buffer, plot.fig_size)
                        .into_drawing_area();
                    self.create_plot(&backend, &mut plot)?;
                }
                let img = RgbImage::from_raw(plot.fig_size.0, plot.fig_size.1, image_buffer)
                    .ok_or_else(|| ReporterError::Plot("image buffer size too small".into()))?;
                Ok(Some(img))
            }
            PltBackEnd::Plotly => Err(ReporterError::Plot(
                "Interactive Plotly output is rendered as HTML via `Plottable::to_plotly_html`, not `PlotType::plot`.".into(),
            )),
        }
    }

    /// Updates a [`PlotArgs`] parameter on the embedded [`PlotParameters`].
    ///
    /// # Errors
    /// Returns an error if [`PlotParameters::set`] fails validation.
    pub fn set_plot_param(&mut self, plt_arg: &PlotArgs) -> ReporterResult<&mut Self> {
        let plt_params = self.get_plot_params_mut();
        plt_params.set(plt_arg)?;
        Ok(self)
    }

    fn calc_pixel_margin(bounds: AxLims) -> u32 {
        let log_val = |v: f64| {
            if relative_ne!(v.abs(), 0.0) && v.is_finite() {
                v.abs().log10().floor().to_i32().unwrap_or(-1)
            } else {
                -1
            }
        };
        let mut digits_min = match log_val(bounds.min) {
            -3 | -2 => 5,
            _ => 4,
        };
        let mut digits_max = match log_val(bounds.max) {
            -3 | -2 => 5,
            _ => 4,
        };
        digits_min += i32::from(bounds.min.is_sign_negative());
        digits_max += i32::from(bounds.max.is_sign_negative());
        let digits = digits_max.max(digits_min).max(1).to_u32().unwrap_or(4);
        digits * 13 + 20
    }
}

/// Internal plot state combining resolved bounds, figure dimensions, labels, and series.
#[derive(Clone)]
pub struct Plot {
    label: [LabelDescription; 2],
    cbar: ColorBar,
    pub(crate) bounds: PlotBounds,
    axis_scaling: AxisScaling,
    sizing: PlotSizing,
    bounds_margin: BoundsMargin,
    size: (u32, u32),
    fig_size: (u32, u32),
    pl_series: Option<Vec<PlotSeries>>,
    _view_3d: Vector3<f64>,
}

impl Plot {
    /// Creates a new [`Plot`] from plot series and [`PlotParameters`].
    #[must_use]
    pub fn new(plt_series: &[PlotSeries], plt_params: &PlotParameters) -> Self {
        let mut plot = Self::from(plt_params);
        plot.add_plot_series(plt_series, false);
        plot
    }

    fn add_margin_to_figure_size(&mut self, plt_type: &PlotType) {
        let height_add: u32 = 65 + 70;
        let mut width_add: u32 = 0;
        let mut add_left = 10;
        let mut add_right = 30;
        let pixel_margin = PlotType::calc_pixel_margin(self.bounds.y.unwrap_or(AxLims {
            min: -0.5,
            max: 0.5,
        }));
        if LabelPos::Right == self.label[1].label_pos {
            add_right += 21 + pixel_margin;
            if pixel_margin < 72 {
                add_right = 82 - pixel_margin;
            }
        }
        if LabelPos::Left == self.label[1].label_pos {
            add_left += 21 + pixel_margin;
            if pixel_margin < 72 {
                add_left = 82 - pixel_margin;
            }
        }
        width_add += add_right + add_left;
        if let PlotType::ColorMesh(_) = plt_type {
            width_add += 170;
        }
        self.fig_size.0 += width_add;
        self.fig_size.1 += height_add;
    }

    /// Appends `plt_series` to this [`Plot`] and updates axis bounds if needed.
    pub fn add_plot_series(&mut self, plt_series: &[PlotSeries], join_bounds: bool) {
        if let Some(stored_plt_series) = &mut self.pl_series {
            for series in plt_series {
                stored_plt_series.push(series.clone());
            }
        } else {
            self.pl_series = Some(plt_series.to_vec());
        }
        let mut bounds = PlotBounds::default();
        for series in plt_series {
            bounds.join(&series.define_data_based_axes_bounds(self.bounds_margin));
        }
        if join_bounds {
            self.bounds = bounds;
        } else {
            if self.bounds.get_x_bounds().is_none() {
                self.bounds.x = bounds.get_x_bounds();
            }
            if self.bounds.get_y_bounds().is_none() {
                self.bounds.y = bounds.get_y_bounds();
            }
            if self.bounds.get_z_bounds().is_none() {
                self.bounds.z = bounds.get_z_bounds();
            }
        }
    }

    /// Returns a reference to the stored vector of [`PlotSeries`].
    #[must_use]
    pub const fn get_plot_series_vec(&self) -> Option<&Vec<PlotSeries>> {
        self.pl_series.as_ref()
    }

    fn set_xy_axes_ranges_equal(&mut self) {
        let (plot_width, plot_height) = &mut self.size;
        let x_range = self.bounds.get_x_range();
        let y_range = self.bounds.get_y_range();
        if let (Some(x_range), Some(y_range), Some(x_bounds), Some(y_bounds)) =
            (x_range, y_range, &mut self.bounds.x, &mut self.bounds.y)
        {
            if (y_range / x_range).log10().abs() > 1. {
                warn!(
                    "Too large difference in axes limits! Axes ranges won't be set to equal to avoid too strong plot distortion"
                );
            } else {
                let points_per_pixel_x = x_range / plot_width.to_f64().unwrap();
                let points_per_pixel_y = y_range / plot_height.to_f64().unwrap();
                let ratio_xy = points_per_pixel_x / points_per_pixel_y;
                if x_range > y_range {
                    y_bounds.expand_lim_range_by_factor(ratio_xy);
                } else {
                    x_bounds.expand_lim_range_by_factor(1. / ratio_xy);
                }
            }
        } else if x_range.is_some() {
            self.bounds.y = self.bounds.x;
        } else if y_range.is_some() {
            self.bounds.x = self.bounds.y;
        }
    }

    fn auto_size(&mut self) {
        let (plot_width, plot_height) = &mut self.size;
        let x_range = self.bounds.get_x_range();
        let y_range = self.bounds.get_y_range();
        if let (Some(x_range), Some(y_range)) = (x_range, y_range) {
            let ratio_dat_xy = x_range / y_range;
            let ratio_plot_xy = plot_width.to_f64().unwrap() / plot_height.to_f64().unwrap();
            let ratio_dat_plot_xy = ratio_dat_xy / ratio_plot_xy;
            if x_range > y_range {
                *plot_height = (plot_height.to_f64().unwrap() * 1.1 / ratio_dat_plot_xy)
                    .to_u32()
                    .unwrap();
            } else {
                *plot_width = (plot_width.to_f64().unwrap() * 1.1 * ratio_dat_plot_xy)
                    .to_u32()
                    .unwrap();
            }
            if *plot_width < 300 {
                *plot_width = 300;
            }
            self.fig_size.0 = *plot_width;
            if *plot_height < 300 {
                *plot_height = 300;
            }
            self.fig_size.1 = *plot_height;
        }
    }

    /// Computes missing axis bounds from the plot series and applies equal-axis scaling if enabled.
    pub fn define_axes_bounds(&mut self) {
        if let Some(plot_series) = &self.pl_series {
            if plot_series.is_empty() {
                warn!("No plot series defined! Cannot define axes bounds!");
            } else {
                let mut plt_bounds_series = PlotBounds::default();
                for series in plot_series {
                    plt_bounds_series
                        .join(&series.define_data_based_axes_bounds(self.bounds_margin));
                }
                if self.bounds.get_x_bounds().is_none() {
                    self.bounds.x = plt_bounds_series.get_x_bounds();
                }
                if self.bounds.get_y_bounds().is_none() {
                    self.bounds.y = plt_bounds_series.get_y_bounds();
                }
                if self.bounds.get_z_bounds().is_none() {
                    self.bounds.z = plt_bounds_series.get_z_bounds();
                }
                if self.axis_scaling == AxisScaling::Equal {
                    self.set_xy_axes_ranges_equal();
                }
            }
        } else {
            warn!("No plot series defined! Cannot define axes bounds!");
        }
    }
}

impl From<&PlotParameters> for Plot {
    fn from(plt_params: &PlotParameters) -> Self {
        Self {
            label: [
                LabelDescription::new(plt_params.get_x_label(), plt_params.get_x_label_pos()),
                LabelDescription::new(plt_params.get_y_label(), plt_params.get_y_label_pos()),
            ],
            cbar: ColorBar {
                cmap: plt_params.get_cmap().get_gradient(),
                label: LabelDescription::new(
                    plt_params.get_cbar_label(),
                    plt_params.get_cbar_label_pos(),
                ),
            },
            bounds: PlotBounds::new(
                plt_params.get_xlim(),
                plt_params.get_ylim(),
                plt_params.get_zlim(),
            ),
            axis_scaling: plt_params.get_axis_scaling(),
            sizing: plt_params.get_plot_sizing(),
            bounds_margin: plt_params.get_bounds_margin(),
            size: plt_params.get_plotsize(),
            fig_size: plt_params.get_plotsize(),
            pl_series: None,
            _view_3d: plt_params.get_3d_view(),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use approx::{assert_relative_eq, relative_eq};
    use nalgebra::MatrixXx2;
    use tempfile::NamedTempFile;

    fn check_logs(level: log::Level, expected_warnings: Vec<&str>) {
        testing_logger::validate(|captured_logs| {
            let captured_logs: Vec<_> = captured_logs.iter().filter(|l| l.level == level).collect();
            assert_eq!(captured_logs.len(), expected_warnings.len());
            for log in captured_logs.iter().zip(expected_warnings.clone()) {
                assert_eq!(log.0.body, log.1);
            }
        });
    }

    #[test]
    fn add_plot_series_and_bounds() -> ReporterResult<()> {
        let mut plt = Plot::from(&PlotParameters::default());
        let data1 = &PlotData::Dim2 {
            xy_data: MatrixXx2::from_vec(vec![0., 1., 2., 3., 4., 5.]),
        };
        let data2 = &PlotData::Dim2 {
            xy_data: MatrixXx2::from_vec(vec![4., 5., 6., -10., 8., 10.]),
        };
        let data3 = &PlotData::Dim2 {
            xy_data: MatrixXx2::from_vec(vec![4., 5., 6., -1., 8., 9.]),
        };
        let plt_series1 = PlotSeries::new(
            data1,
            RGBAColor(255, 0, 0, 1.),
            Some("series_label1".to_owned()),
        );
        let plt_series2 = PlotSeries::new(data2, RGBAColor(0, 255, 0, 1.), None);
        let plt_series3 = PlotSeries::new(data3, RGBAColor(0, 0, 255, 1.), None);

        plt.add_plot_series(&[plt_series1], true);
        let x_bounds = plt.bounds.get_x_bounds().unwrap();
        let y_bounds = plt.bounds.get_y_bounds().unwrap();
        assert_relative_eq!(x_bounds.min, -0.1);
        assert_relative_eq!(x_bounds.max, 2.1);
        assert_relative_eq!(y_bounds.min, 2.9);
        assert_relative_eq!(y_bounds.max, 5.1);

        plt.add_plot_series(&[plt_series2], false);
        assert_relative_eq!(plt.bounds.get_x_bounds().unwrap().min, -0.1);

        plt.add_plot_series(&[plt_series3], true);
        assert_relative_eq!(plt.bounds.get_x_bounds().unwrap().min, 3.9);
        assert!(relative_eq!(
            plt.bounds.get_y_bounds().unwrap().min,
            -1.5,
            max_relative = 2. * f64::EPSILON
        ));
        Ok(())
    }

    #[test]
    fn define_plot_axes_bounds_warns_when_empty() {
        let mut plot = Plot::from(&PlotParameters::default());
        testing_logger::setup();
        plot.define_axes_bounds();
        check_logs(
            log::Level::Warn,
            vec!["No plot series defined! Cannot define axes bounds!"],
        );
    }

    #[test]
    fn calc_pixel_margin_test() {
        assert_eq!(
            PlotType::calc_pixel_margin(AxLims::new(1e-4, 2e-4).unwrap()),
            72
        );
        assert_eq!(
            PlotType::calc_pixel_margin(AxLims::new(-2e-4, -1e-4).unwrap()),
            85
        );
        assert_eq!(
            PlotType::calc_pixel_margin(AxLims::new(1e-3, 2e-3).unwrap()),
            85
        );
        assert_eq!(
            PlotType::calc_pixel_margin(AxLims::new(-2e-3, -1e-3).unwrap()),
            98
        );
        assert_eq!(
            PlotType::calc_pixel_margin(AxLims::new(1e2, 2e2).unwrap()),
            72
        );
        assert_eq!(
            PlotType::calc_pixel_margin(AxLims::new(-2e2, -1e2).unwrap()),
            85
        );
    }

    #[test]
    fn create_plots_png_svg_and_buffer_test() -> ReporterResult<()> {
        let x = DVector::from_vec(vec![0., -3., 20., 15.]);
        let y = DVector::from_vec(vec![10., -13., 25., 5.]);
        let z = linspace(4., 5., 4)?;
        let z_mat = x.clone() * y.clone().transpose();
        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z]);

        let plt_series_dim2 =
            PlotSeries::new(&PlotData::new_dim2(dat_2d)?, RGBAColor(0, 0, 0, 1.), None);
        let plt_series_colormesh = PlotSeries::new(
            &PlotData::new_colormesh(x, y, z_mat)?,
            RGBAColor(0, 0, 0, 1.),
            None,
        );
        let plt_series_surf_triangle = PlotSeries::new(
            &PlotData::new_triangulatedsurface(&dat_3d, None, None)?,
            RGBAColor(0, 0, 0, 1.),
            None,
        );

        let mut plt_params = PlotParameters::default();
        let path = NamedTempFile::new().unwrap();
        plt_params.set(&PlotArgs::FDir(path.path().parent().unwrap().into()))?;

        // PNG
        PlotType::Line2D(plt_params.clone()).plot(&[plt_series_dim2.clone()])?;
        PlotType::ColorMesh(plt_params.clone()).plot(&[plt_series_colormesh.clone()])?;
        PlotType::Scatter2D(plt_params.clone()).plot(&[plt_series_dim2.clone()])?;
        PlotType::TriangulatedSurface(plt_params.clone())
            .plot(&[plt_series_surf_triangle.clone()])?;

        // SVG
        plt_params
            .set(&PlotArgs::Backend(PltBackEnd::SVG))?
            .set(&PlotArgs::FName("test.svg".into()))?;
        PlotType::Line2D(plt_params.clone()).plot(&[plt_series_dim2.clone()])?;
        PlotType::ColorMesh(plt_params.clone()).plot(&[plt_series_colormesh.clone()])?;
        PlotType::Scatter2D(plt_params.clone()).plot(&[plt_series_dim2.clone()])?;
        PlotType::TriangulatedSurface(plt_params.clone())
            .plot(&[plt_series_surf_triangle.clone()])?;

        // Buffer
        plt_params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;
        assert!(
            PlotType::Line2D(plt_params.clone())
                .plot(&[plt_series_dim2.clone()])?
                .is_some()
        );
        assert!(
            PlotType::ColorMesh(plt_params.clone())
                .plot(&[plt_series_colormesh])?
                .is_some()
        );
        assert!(
            PlotType::Scatter2D(plt_params.clone())
                .plot(&[plt_series_dim2])?
                .is_some()
        );
        assert!(
            PlotType::TriangulatedSurface(plt_params)
                .plot(&[plt_series_surf_triangle])?
                .is_some()
        );
        Ok(())
    }

    #[test]
    fn plot_auto_size_and_axis_equal() -> ReporterResult<()> {
        let mut params = PlotParameters::default();
        params
            .set(&PlotArgs::XLim(AxLims::new(0.0, 10.0)))?
            .set(&PlotArgs::YLim(AxLims::new(0.0, 2.0)))?
            .set(&PlotArgs::PlotSize((1000, 1000)))?;
        let mut wide_plot = Plot::from(&params);
        wide_plot.auto_size();
        assert_eq!(wide_plot.fig_size.0, 1000);
        assert!(wide_plot.fig_size.1 < 1000 && wide_plot.fig_size.1 >= 300);

        params
            .set(&PlotArgs::XLim(AxLims::new(0.0, 2.0)))?
            .set(&PlotArgs::YLim(AxLims::new(0.0, 10.0)))?
            .set(&PlotArgs::PlotSize((1000, 1000)))?;
        let mut tall_plot = Plot::from(&params);
        tall_plot.auto_size();
        assert!(tall_plot.fig_size.0 < 1000 && tall_plot.fig_size.0 >= 300);
        assert_eq!(tall_plot.fig_size.1, 1000);

        params
            .set(&PlotArgs::XLim(AxLims::new(0.0, 100.0)))?
            .set(&PlotArgs::YLim(AxLims::new(0.0, 1.0)))?;
        let mut distorted_plot = Plot::from(&params);
        distorted_plot.set_xy_axes_ranges_equal();
        assert_relative_eq!(distorted_plot.bounds.get_x_range().unwrap(), 100.0);
        assert_relative_eq!(distorted_plot.bounds.get_y_range().unwrap(), 1.0);
        Ok(())
    }

    /// A cell without a value stays white, and all others keep their color: two color meshes that
    /// differ in one value only differ where that cell is.
    #[test]
    fn a_cell_without_a_value_stays_blank() -> ReporterResult<()> {
        let image_of = |center: f64| -> ReporterResult<RgbImage> {
            let axis = linspace(0.0, 4.0, 5)?;
            let mut values = DMatrix::from_element(5, 5, 1.0);
            values[(2, 2)] = center;
            let mesh = PlotData::new_colormesh(axis.clone(), axis, values)?;
            let series = PlotSeries::new(&mesh, RGBAColor(0, 0, 0, 1.0), None);
            let params = PlotParameters::new(&[
                PlotArgs::Backend(PltBackEnd::Buf),
                PlotArgs::ZLim(AxLims::new(0.0, 1.0)),
            ])?;
            let image = PlotType::ColorMesh(params).plot(&[series])?;
            image.ok_or_else(|| ReporterError::Plot("no image".into()))
        };
        let (filled, blank) = (image_of(1.0)?, image_of(f64::NAN)?);
        let changed: Vec<_> = filled
            .pixels()
            .zip(blank.pixels())
            .filter(|(filled, blank)| filled != blank)
            .collect();
        assert!(!changed.is_empty());
        // The lines of the axes show through a blank cell in shades of gray.
        for (_, blank) in changed {
            let [r, g, b] = blank.0;
            assert!(r == g && g == b && r > 128, "{blank:?}");
        }
        Ok(())
    }

    #[test]
    fn create_histogram_multiline_and_edge_cases() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;

        let hist_mat = MatrixXx2::from_row_slice(&[400.0, 0.2, 410.0, 0.9, 420.0, 0.4]);
        let hist_series = PlotSeries::new(
            &PlotData::new_dim2(hist_mat)?,
            RGBAColor(200, 0, 0, 1.0),
            Some("Spectrum".into()),
        );
        assert!(
            PlotType::Histogram2D(plt_params.clone())
                .plot(&[hist_series])?
                .is_some()
        );

        let mut multi_params = plt_params.clone();
        multi_params.set(&PlotArgs::ZLim(AxLims::new(500.0, 600.0)))?;
        let mut series_vec = Vec::new();
        for i in 0..6 {
            let offset = f64::from(i);
            let line = MatrixXx2::from_row_slice(&[0.0, offset, 10.0, offset + 1.0]);
            series_vec.push(PlotSeries::new(
                &PlotData::new_multi_dim2(vec![line])?,
                RGBAColor(0, 100, 200, 1.0),
                Some(format!("Series {i}")),
            ));
        }
        assert!(
            PlotType::MultiLine2D(multi_params)
                .plot(&series_vec)?
                .is_some()
        );

        let fmt_zero = PlotType::tick_formatter(0.0..0.0);
        assert_eq!(fmt_zero(&0.0), "0.00");
        let fmt_inf = PlotType::tick_formatter(0.0..f64::INFINITY);
        assert_eq!(fmt_inf(&1.5), "1.50");
        assert_eq!(
            PlotType::calc_pixel_margin(AxLims { min: 0.0, max: 0.0 }),
            72
        );
        assert_eq!(
            PlotType::calc_pixel_margin(AxLims {
                min: f64::NAN,
                max: f64::NAN,
            }),
            72
        );

        let x = DVector::from_vec(vec![2.0]);
        let y = DVector::from_vec(vec![3.0]);
        let z = DMatrix::from_element(1, 1, 5.0);
        let single_cm = PlotSeries::new(
            &PlotData::new_colormesh(x, y, z)?,
            RGBAColor(0, 0, 0, 1.0),
            None,
        );
        assert!(
            PlotType::ColorMesh(plt_params.clone())
                .plot(&[single_cm])?
                .is_some()
        );
        assert!(PlotType::grid_axis_bounds(&DVector::zeros(0)).is_err());

        assert!(PlotType::Line2D(plt_params.clone()).plot(&[]).is_err());
        plt_params
            .set(&PlotArgs::XLim(AxLims::new(0.0, 1.0)))?
            .set(&PlotArgs::YLim(AxLims::new(0.0, 1.0)))?;
        assert!(PlotType::Line2D(plt_params.clone()).plot(&[])?.is_some());
        let empty_series = PlotSeries::new(
            &PlotData::Dim2 {
                xy_data: MatrixXx2::zeros(0),
            },
            RGBAColor(0, 0, 0, 1.0),
            Some("empty".into()),
        );
        assert!(
            PlotType::Histogram2D(plt_params)
                .plot(&[empty_series])?
                .is_some()
        );
        Ok(())
    }
}
