#![warn(missing_docs)]
//! Trait for adding the possibility to generate a (x/y) plot of an element.

pub mod ax_lims;
pub mod impls;
pub use ax_lims::AxLims;

use crate::error::{ReporterError, ReporterResult};
use approx::relative_ne;
use colorous::Gradient;
use image::RgbImage;
use itertools::{Itertools, izip};
use log::warn;
use nalgebra::{
    DMatrix, DVector, DVectorView, Matrix3xX, MatrixXx1, MatrixXx2, MatrixXx3, Vector3,
};
use num_traits::ToPrimitive;
use opossum_core::utils::{
    filter_data::get_min_max_filter_nonfinite,
    griddata::{linspace, triangulate_scatter_data},
};
use opossum_core::{
    properties::{Property, Proptype},
    reporting::NodeReport,
};

use plotters::{
    backend::DrawingBackend,
    backend::PixelFormat,
    chart::{ChartBuilder, ChartContext, LabelAreaPosition, MeshStyle, SeriesLabelPosition},
    coord::{Shift, cartesian::Cartesian2d, ranged3d::Cartesian3d, types::RangedCoordf64},
    element::{Circle, PathElement, Polygon, Rectangle},
    prelude::{BitMapBackend, DrawingArea, IntoDrawingArea, SVGBackend},
    series::LineSeries,
    style::{BLACK, Color, IntoFont, RGBAColor, ShapeStyle, WHITE},
};

use std::{env::current_dir, path::Path, path::PathBuf};

///Enum to define the type of plot that should be created
#[derive(Debug)]
pub enum PlotType {
    ///Scatter plot in two dimensions for pairwise data
    Scatter2D(PlotParameters),
    // ///Scatter plot in three dimensions for 3D data
    // Scatter3D,
    ///Line plot in two dimensions for pairwise data
    Line2D(PlotParameters),
    ///Histogram plot in two dimensions for pairwise data
    Histogram2D(PlotParameters),
    // ///Line plot in three dimensions for 3D data
    // Line3D,
    ///Line plot for multiple lines, e.g. rays, in two dimensions with pairwise data
    MultiLine2D(PlotParameters),
    ///Line plot for multiple lines, e.g. rays, in three dimensions with 3D data
    MultiLine3D(PlotParameters),
    ///2D color plot of gridded data with color representing the amplitude over an x-y grid
    ColorMesh(PlotParameters),
    /// 3D surface plot of ungridded data
    TriangulatedSurface(PlotParameters),
}
impl PlotType {
    const fn get_plot_params(&self) -> &PlotParameters {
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

    fn draw_colorbar<'a, B: DrawingBackend>(
        root: &'a DrawingArea<B, Shift>,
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
        _triangle_normals: &MatrixXx3<f64>,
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
                    (z_dat[(y_idx, x_idx)] - z_min) / z_span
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
                triangle_face_normals: triangle_normals,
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
                    triangle_normals,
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
    /// This method creates a plot.
    ///
    /// # Attributes
    /// - `plt_series`: slice of plot series. See [`PlotSeries`]
    ///
    /// # Returns
    /// This method returns an [`ReporterResult<Option<RgbImage>>`]. It is `None` if a new file
    /// (such as svg, png, bmp or jpg) is created, or `Some(RgbImage)` if written to a buffer.
    ///
    /// # Errors
    /// Returns an error if plot parameters contradict each other, the backend fails,
    /// or rendering into the drawing area fails.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn plot(&self, plt_series: &[PlotSeries]) -> ReporterResult<Option<RgbImage>> {
        let params = self.get_plot_params();
        params.check_backend_file_ext_compatibility()?;
        let path = params.get_fpath();
        let mut plot = Plot::new(plt_series, params);
        if plot.auto_size {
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
        }
    }

    /// This method creates a plot in a WASM environment (`PltBackEnd::Buf` only).
    ///
    /// # Errors
    /// Returns an error if a file-based backend is requested on WASM or rendering fails.
    #[cfg(target_arch = "wasm32")]
    pub fn plot(&self, plt_series: &[PlotSeries]) -> ReporterResult<Option<RgbImage>> {
        let params = self.get_plot_params();
        let mut plot = Plot::new(plt_series, params);
        if plot.auto_size {
            plot.auto_size();
        }
        plot.add_margin_to_figure_size(self);
        match params.get_backend() {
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
            PltBackEnd::Bitmap | PltBackEnd::SVG => Err(ReporterError::Plot(
                "File-based plotting (Bitmap/SVG) is not supported in a WASM environment. Use 'PltBackEnd::Buf' instead.".into(),
            )),
        }
    }
    /// This method sets a plot argument ([`PlotArgs`]) to [`PlotParameters`] which is stored in this [`PlotType`].
    ///
    /// # Attributes
    /// - `plt_arg`: plot argument [`PlotArgs`]
    ///
    /// # Errors
    /// This method errors if the `set()` function fails.
    ///
    /// # Returns
    /// This method returns a mutable reference to the changed [`PlotType`].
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

#[derive(Debug, Clone)]
///Enum to define the type of plot that should be created
pub enum PlotData {
    ///[`PlotData`] for [`PlotType::Scatter2D`], [`PlotType::Line2D`], and [`PlotType::Histogram2D`]
    Dim2 {
        /// Pairwise 2D data (e.g. x, y data), structured as Matrix with N rows and two columns (x,y)
        xy_data: MatrixXx2<f64>,
    },
    ///[`PlotData`] for `PlotType::Scatter3D` & `PlotType::Line3D`
    Dim3 {
        ///Triplet 3D data (e.g. x, y, z data), structured as Matrix with N rows and three columns (x,y,z)
        xyz_data: MatrixXx3<f64>,
    },
    ///[`PlotData`] for [`PlotType::MultiLine2D`]
    MultiDim2 {
        /// Vector of pairwise 2D data (e.g. x, y data), structured as Vector filled with Matrices with N rows and two columns (x,y)
        vec_of_xy_data: Vec<MatrixXx2<f64>>,
    },
    ///[`PlotData`] for [`PlotType::MultiLine3D`]
    MultiDim3 {
        ///Vector of triplet 3D data (e.g. x, y, z data), structured as Vector filled with Matrices with N rows and three columns (x,y,z)
        vec_of_xyz_data: Vec<MatrixXx3<f64>>,
    },
    /// [`PlotData`] for [`PlotType::ColorMesh`]
    /// Data to create a 2d colormesh plot. Vector with N entries for x, Vector with M entries for y and a Matrix with nxm entries for the colordata
    ColorMesh {
        /// xdata: Vector with `N` entries
        x_dat_n: DVector<f64>,
        /// ydata: Vector with `M` entries
        y_dat_m: DVector<f64>,
        /// zdata: Matrix with nxm entries for the color
        z_dat_nxm: DMatrix<f64>,
    },
    /// [`PlotData`] for [`PlotType::TriangulatedSurface`]
    TriangulatedSurface {
        ///Matrix with 3 columns and N rows that is filled with the indices that correspond to the data points that ave been triangulated
        triangle_idx: MatrixXx3<usize>,
        /// - Matrix with 3 columns and N rows that hold the x,y,z data
        xyz_dat: MatrixXx3<f64>,
        ///normal vectors of each triangle
        triangle_face_normals: MatrixXx3<f64>,
    },
}

impl PlotData {
    /// Creates a new [`PlotData::Dim2`] enum variant
    ///
    /// # Errors
    /// This function will return an error if the length of the input matrix is zero
    pub fn new_dim2(xy_data: MatrixXx2<f64>) -> ReporterResult<Self> {
        if xy_data.is_empty() {
            Err(ReporterError::Plot(
                "No data provided! Cannot create PlotData::Dim2!".into(),
            ))
        } else {
            Ok(Self::Dim2 { xy_data })
        }
    }
    /// Creates a new [`PlotData::Dim3`] enum variant
    ///
    /// # Errors
    /// This function will return an error if the length of the input matrix is zero
    pub fn new_dim3(xyz_data: MatrixXx3<f64>) -> ReporterResult<Self> {
        if xyz_data.is_empty() {
            Err(ReporterError::Plot(
                "No data provided! Cannot create PlotData::Dim3!".into(),
            ))
        } else {
            Ok(Self::Dim3 { xyz_data })
        }
    }

    /// Creates a new [`PlotData::MultiDim2`] enum variant
    ///
    /// # Errors
    /// This function will return an error if the length of the input vector is zero
    pub fn new_multi_dim2(vec_of_xy_data: Vec<MatrixXx2<f64>>) -> ReporterResult<Self> {
        if vec_of_xy_data.is_empty() {
            Err(ReporterError::Plot(
                "No data provided! Cannot create `PlotData::MultiDim2`!".into(),
            ))
        } else {
            Ok(Self::MultiDim2 { vec_of_xy_data })
        }
    }
    /// Creates a new [`PlotData::MultiDim3`] enum variant
    ///
    /// # Errors
    /// This function will return an error if the length of the input vector is zero
    pub fn new_multi_dim3(vec_of_xyz_data: Vec<MatrixXx3<f64>>) -> ReporterResult<Self> {
        if vec_of_xyz_data.is_empty() {
            Err(ReporterError::Plot(
                "No data provided! Cannot create `PlotData::MultiDim3`!".into(),
            ))
        } else {
            Ok(Self::MultiDim3 { vec_of_xyz_data })
        }
    }

    /// Creates a new [`PlotData::ColorMesh`] enum variant
    ///
    /// # Errors
    /// This function will return an error if
    /// - the length of x data: `x_dat_n` is zero
    /// - the length of y data: `y_dat_m` is zero
    /// - the length of z data: `z_dat_nxm` is zero
    /// - the shape of the data sets does not match
    pub fn new_colormesh(
        x_dat_n: DVector<f64>,
        y_dat_m: DVector<f64>,
        z_dat_nxm: DMatrix<f64>,
    ) -> ReporterResult<Self> {
        if x_dat_n.is_empty() {
            return Err(ReporterError::Plot(
                "No x-data provided! Cannot create `PlotData::Colormesh`!".into(),
            ));
        }
        if y_dat_m.is_empty() {
            return Err(ReporterError::Plot(
                "No y-data provided! Cannot create `PlotData::Colormesh`!".into(),
            ));
        }
        if z_dat_nxm.is_empty() {
            return Err(ReporterError::Plot(
                "No z-data provided! Cannot create `PlotData::Colormesh`!".into(),
            ));
        }
        if x_dat_n.len() != z_dat_nxm.shape().1 || y_dat_m.len() != z_dat_nxm.shape().0 {
            return Err(ReporterError::Plot(
                "shape of x, y and z does not match! z must be x.len() columns and y.len() rows!"
                    .into(),
            ));
        }
        Ok(Self::ColorMesh {
            x_dat_n,
            y_dat_m,
            z_dat_nxm,
        })
    }

    /// Creates a new [`PlotData::TriangulatedSurface`] enum variant
    ///
    /// # Errors
    /// This function will return an error if
    /// - the length of xyz data: `xyz_dat` is zero
    /// - no axis bounds for x or y can be determined
    #[allow(clippy::too_many_lines)]
    pub fn new_triangulatedsurface(
        xyz_dat: &MatrixXx3<f64>,
        triangle_idx_opt: Option<&MatrixXx3<usize>>,
        triangle_face_normals_opt: Option<&MatrixXx3<f64>>,
    ) -> ReporterResult<Self> {
        if xyz_dat.is_empty() {
            return Err(ReporterError::Plot(
                "No xyz-data provided! Cannot create `PlotData::TriangulatedSurface`!".into(),
            ));
        }
        if let (Some(triangle_idx), Some(triangle_face_normals)) =
            (triangle_idx_opt, triangle_face_normals_opt)
        {
            if triangle_idx.shape().0 != triangle_face_normals.shape().0 {
                Err(ReporterError::Plot("Shapes of triangle indices and face normals does not match! Cannot create `PlotData::TriangulatedSurface`!"        .into()))
            } else if triangle_idx.iter().fold(0, |arg0, idx| *idx.max(&arg0))
                > xyz_dat.shape().0 - 1
            {
                Err(ReporterError::Plot("Maximum triangle index is larger than number of points! Cannot create `PlotData::TriangulatedSurface`!"        .into()))
            } else {
                Ok(Self::TriangulatedSurface {
                    triangle_idx: triangle_idx.clone(),
                    xyz_dat: xyz_dat.clone(),
                    triangle_face_normals: triangle_face_normals.clone(),
                })
            }
        } else if let Some(triangle_idx) = triangle_idx_opt {
            if triangle_idx.iter().fold(0, |arg0, idx| *idx.max(&arg0)) > xyz_dat.shape().0 - 1 {
                Err(ReporterError::Plot("Maximum triangle index is larger than number of points! Cannot create `PlotData::TriangulatedSurface`!"        .into()))
            } else {
                let triangle_face_normals = Matrix3xX::from_vec(
                    triangle_idx
                        .row_iter()
                        .flat_map(|tri_idx| {
                            let p1 = xyz_dat.row(tri_idx[0]);
                            let p2 = xyz_dat.row(tri_idx[1]);
                            let p3 = xyz_dat.row(tri_idx[2]);
                            let normal = ((p2 - p1).cross(&(p3 - p1))).normalize();
                            [normal[0], normal[1], normal[2]]
                        })
                        .collect_vec(),
                )
                .transpose();
                Ok(Self::TriangulatedSurface {
                    triangle_idx: triangle_idx.clone(),
                    xyz_dat: xyz_dat.clone(),
                    triangle_face_normals,
                })
            }
        } else {
            Self::new_triangulatedsurface(xyz_dat, Some(&triangulate_scatter_data(xyz_dat)?), None)
        }
    }
}

impl PlotData {
    /// Gets the minimum and maximum values of all axes
    /// # Returns
    /// This method returns a vector of tuples [`Vec<Option<(f64, f64)>>`], where the tuple contains (min, max) if these values could be determined and None if not
    #[must_use]
    pub fn get_axes_min_max_values(&self) -> Vec<Option<(f64, f64)>> {
        match self {
            Self::Dim2 { xy_data } => vec![
                get_min_max_filter_nonfinite(xy_data.column(0).into()),
                get_min_max_filter_nonfinite(xy_data.column(1).into()),
            ],
            Self::Dim3 { xyz_data: xyz_dat } | Self::TriangulatedSurface { xyz_dat, .. } => vec![
                get_min_max_filter_nonfinite(xyz_dat.column(0).into()),
                get_min_max_filter_nonfinite(xyz_dat.column(1).into()),
                get_min_max_filter_nonfinite(xyz_dat.column(2).into()),
            ],
            Self::ColorMesh {
                x_dat_n,
                y_dat_m,
                z_dat_nxm,
            } => {
                let z_flat =
                    DVector::from_vec(z_dat_nxm.into_iter().copied().collect::<Vec<f64>>());
                vec![
                    get_min_max_filter_nonfinite(DVectorView::from(x_dat_n).into()),
                    get_min_max_filter_nonfinite(DVectorView::from(y_dat_m).into()),
                    get_min_max_filter_nonfinite(z_flat.column(0).into()),
                ]
            }
            Self::MultiDim3 { vec_of_xyz_data } => {
                if vec_of_xyz_data.is_empty() {
                    return vec![None, None, None];
                }
                let num_cols = vec_of_xyz_data[0].row(0).len();
                let mut max = vec![f64::NEG_INFINITY; num_cols];
                let mut min = vec![f64::INFINITY; num_cols];
                for d in vec_of_xyz_data {
                    for col in 0..num_cols {
                        if let Some((ax_min, ax_max)) =
                            get_min_max_filter_nonfinite(d.column(col).into())
                        {
                            min[col] = min[col].min(ax_min);
                            max[col] = max[col].max(ax_max);
                        }
                    }
                }

                let mut ax_lim_vec = Vec::<Option<(f64, f64)>>::with_capacity(num_cols);
                for col in 0..num_cols {
                    if !min[col].is_finite() || !max[col].is_finite() {
                        ax_lim_vec.push(None);
                    } else {
                        ax_lim_vec.push(Some((min[col], max[col])));
                    }
                }
                ax_lim_vec
            }

            Self::MultiDim2 { vec_of_xy_data } => {
                if vec_of_xy_data.is_empty() {
                    return vec![None, None];
                }
                let num_cols = vec_of_xy_data[0].row(0).len();
                let mut max = vec![f64::NEG_INFINITY; num_cols];
                let mut min = vec![f64::INFINITY; num_cols];
                for d in vec_of_xy_data {
                    for col in 0..num_cols {
                        if let Some((ax_min, ax_max)) =
                            get_min_max_filter_nonfinite(d.column(col).into())
                        {
                            min[col] = min[col].min(ax_min);
                            max[col] = max[col].max(ax_max);
                        }
                    }
                }

                let mut ax_lim_vec = Vec::<Option<(f64, f64)>>::with_capacity(num_cols);
                for col in 0..num_cols {
                    if !min[col].is_finite() || !max[col].is_finite() {
                        ax_lim_vec.push(None);
                    } else {
                        ax_lim_vec.push(Some((min[col], max[col])));
                    }
                }
                ax_lim_vec
            }
        }
    }

    /// Defines the plot-axes bounds of this [`PlotData`].
    /// # Attributes
    /// - `expand_flag`: true if the ax bounds should expand by +- 10%, such that the data is not on the edge of the plot. false for no expansion
    /// # Returns
    /// This function returns a Vector of optional [`AxLims`]
    /// # Panics
    /// This function panics if the `expand_lims` function fails. As this only happens for a non-normal number this cannnot happen here.
    #[must_use]
    fn define_data_based_axes_bounds(&self, expand_flag: bool) -> PlotBounds {
        let ax_min_max_vals = self.get_axes_min_max_values();
        let mut axlims = Vec::<Option<AxLims>>::with_capacity(ax_min_max_vals.len());
        //check if the limits are useful for visualization
        for min_max_vals_opt in &ax_min_max_vals {
            if let Some((min, max)) = min_max_vals_opt {
                axlims.push(AxLims::create_useful_axlims(*min, *max));
            } else {
                axlims.push(AxLims::new(0., 1.));
            }
        }

        if expand_flag {
            for axlim in axlims.iter_mut().flatten() {
                axlim.expand_lim_range_by_factor(1.1);
            }
        }
        let mut axlim_opt = [None; 3];
        for (i, lim) in axlims.iter().enumerate() {
            axlim_opt[i] = *lim;
        }

        PlotBounds::new(axlim_opt[0], axlim_opt[1], axlim_opt[2])
    }
}

/// Trait for adding the possibility to generate a (x/y) plot of an element.
pub trait Plottable {
    /// This method must be implemented in order to retrieve the plot data, plot color and data label.
    /// As the plot data may differ, the implementation must be done for each kind of plot type [`PlotType`]
    /// # Attributes
    /// - `plt_type`: plot type to be used. See [`PlotType`]
    /// - `legend`: boolean to decide wether to show a legend or not
    /// # Returns
    /// This method returns an [`ReporterResult<Option<PlotSeries>>`]. Whether Some(PlotData) or None is returned depends on the individual implementation
    /// # Errors
    /// Whether an error is thrown depends on the individual implementation of the method
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        legend: bool,
    ) -> ReporterResult<Option<Vec<PlotSeries>>>;

    /// This method handles the plot creation for a specific data type or node type
    /// # Attributes
    /// - `f_dir`: path to the file directory
    /// - `f_stem`: name of the file without file extension: `f_dir/f_stem.file_extension`
    /// - `img_size`: the size of the image in pixels: (width, height)
    /// - `backend`: used backend to create the plot. See [`PltBackEnd`]
    /// # Errors
    /// Whether an error is thrown depends on the individual implementation of the method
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
            self.get_plot_series(&mut plt_type, plt_params.get_legend_flag())?;

        if let Some(plt_series) = &mut plt_series_opt
            && plt_series.len() == 1
        {
            let c = colorous::CATEGORY10[0];
            plt_series[0].color = RGBAColor(c.r, c.g, c.b, plt_series[0].color.3);
        }
        plt_series_opt.map_or(Ok(None), |plt_series| plt_type.plot(&plt_series))
    }

    /// This method must be implemented in order to create a plot.
    /// As the plot data may differ, the implementation must be done for each kind of plot
    /// # Returns
    /// This method returns the [`PlotParameters`] of this [`Plot`]
    /// # Errors
    /// This method errors if setting a plot parameter fails
    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()>;

    /// This method must be implemented in order to create a plot.
    /// As the plot type may differ, the implementation must be done for each kind of plot
    /// # Returns
    /// This method returns the [`PlotType`] of this [`Plot`]
    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType;
}

///Enum to describe which type of plotting backend should be used
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PltBackEnd {
    /// `BitmapBackend`. Used to create .png, .bmp, .jpg
    #[default]
    Bitmap,
    /// `SVGBackend`. Used to create .svg
    SVG,
    /// Buffered Backend. Used to buffer the image data into an image buffer.
    Buf,
}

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

///Struct to hold the color gradient information of a [`ColorBar`]
#[derive(Debug, Clone, Copy)]
pub struct CGradient {
    gradient: Gradient,
}

impl CGradient {
    /// Returns the gradient of this [`CGradient`].
    #[must_use]
    pub const fn get_gradient(&self) -> Gradient {
        self.gradient
    }
}
impl Default for CGradient {
    fn default() -> Self {
        Self {
            gradient: colorous::TURBO,
        }
    }
}

///Enum to hold the information to position an axis label
#[derive(Debug, Eq, PartialEq, Clone, Copy, Default)]
pub enum LabelPos {
    ///Label on the top. Only for x axis
    Top,
    ///Label on the bottom. Only for x axis
    Bottom,
    ///Label on the left. Only for y axis
    #[default]
    Left,
    ///Label on the right. Only for y axis
    Right,
}

impl From<LabelPos> for LabelAreaPosition {
    fn from(val: LabelPos) -> Self {
        match val {
            LabelPos::Top => Self::Top,
            LabelPos::Bottom => Self::Bottom,
            LabelPos::Left => Self::Left,
            LabelPos::Right => Self::Right,
        }
    }
}

///Struct to hold the information to describe and set up an axis label
#[derive(Clone)]
pub struct LabelDescription {
    label: String,
    label_pos: LabelPos,
}
impl LabelDescription {
    /// Creates a new [`LabelDescription`].
    /// # Attributes
    /// - `label`: text to be shown as label
    /// - `label_pos`: position of the label. See [`LabelPos`]
    /// # Returns
    /// This method returns a new `LabelDescription` struct
    #[must_use]
    pub fn new(label: &str, label_pos: LabelPos) -> Self {
        Self {
            label: label.to_owned(),
            label_pos,
        }
    }

    /// Sets the label position of this [`LabelDescription`].
    /// # Attributes
    /// - `pos`: position of the label. See [`LabelPos`]
    pub const fn set_label_pos(&mut self, pos: LabelPos) {
        self.label_pos = pos;
    }

    /// Sets the label of this [`LabelDescription`].
    /// # Attributes
    /// - `txt`: text to be shown as label
    pub fn set_label(&mut self, txt: &str) {
        txt.clone_into(&mut self.label);
    }
}

///Struct to hold the information to set up a colorbar
#[derive(Clone)]
pub struct ColorBar {
    cmap: Gradient,
    label: LabelDescription,
}
impl ColorBar {
    /// Creates a new [`ColorBar`].
    /// /// # Attributes
    /// - `cmap`: [`Gradient`] to be used in the colorbar
    /// - `label`: text to be shown as label
    /// - `label_pos`: position of the label. See [`LabelPos`]
    /// # Returns
    /// This method returns a new colorbar struct
    #[must_use]
    pub fn new(cmap: Gradient, label: &str, label_pos: LabelPos) -> Self {
        Self {
            cmap,
            label: LabelDescription::new(label, label_pos),
        }
    }

    /// Sets the label of this [`ColorBar`].
    /// # Attributes
    /// - `pos`: position of the label. See [`LabelPos`]
    pub const fn set_pos(&mut self, pos: LabelPos) {
        self.label.set_label_pos(pos);
    }

    /// Sets the label of this [`ColorBar`].
    /// # Attributes
    /// - `txt`: text to be shown as label
    pub fn set_label(&mut self, txt: &str) {
        self.label.set_label(txt);
    }
}

impl Default for ColorBar {
    /// Creates a new [`ColorBar`] struct with default values
    fn default() -> Self {
        Self {
            cmap: colorous::TURBO,
            label: LabelDescription::new("", LabelPos::Right),
        }
    }
}

/// Struct to hold the plot boundaries of the plot in the x, y, z axes.
/// The values may also be None. Then, reasonable boundaries are chosen automatically
#[derive(Clone, Default)]
pub struct PlotBounds {
    x: Option<AxLims>,
    y: Option<AxLims>,
    z: Option<AxLims>,
}

impl PlotBounds {
    /// Creates a new [`PlotBounds`] struct
    #[must_use]
    pub const fn new(x: Option<AxLims>, y: Option<AxLims>, z: Option<AxLims>) -> Self {
        Self { x, y, z }
    }

    /// Joins another [`PlotBounds`] struct into the existing one by setting the corresponding minimum or maximum values of the axis to the new max or new min
    /// # Attributes
    /// - `plot_bounds`: [`PlotBounds`] struct to integrate
    pub fn join(&mut self, plot_bounds: &Self) {
        if let Some(x_bounds) = &mut self.x {
            x_bounds.join_opt(plot_bounds.x);
        } else {
            self.x = plot_bounds.x;
        }
        if let Some(y_bounds) = &mut self.y {
            y_bounds.join_opt(plot_bounds.y);
        } else {
            self.y = plot_bounds.y;
        }
        if let Some(z_bounds) = &mut self.z {
            z_bounds.join_opt(plot_bounds.z);
        } else {
            self.z = plot_bounds.z;
        }
    }

    /// Returns the x boundary values of these [`PlotBounds`]
    #[must_use]
    pub const fn get_x_bounds(&self) -> Option<AxLims> {
        self.x
    }

    /// Returns the x boundary range of these [`PlotBounds`]
    #[must_use]
    pub fn get_x_range(&self) -> Option<f64> {
        self.x.map(|x| x.max - x.min)
    }

    /// Returns the y boundary values of these [`PlotBounds`]
    #[must_use]
    pub const fn get_y_bounds(&self) -> Option<AxLims> {
        self.y
    }

    /// Returns the y boundary range of these [`PlotBounds`]
    #[must_use]
    pub fn get_y_range(&self) -> Option<f64> {
        self.y.map(|y| y.max - y.min)
    }

    /// Returns the z boundary values of these [`PlotBounds`]
    #[must_use]
    pub const fn get_z_bounds(&self) -> Option<AxLims> {
        self.z
    }

    /// Returns the z boundary range of these [`PlotBounds`]
    #[must_use]
    pub fn get_z_range(&self) -> Option<f64> {
        self.z.map(|z| z.max - z.min)
    }
}

/// Holds all necessary plot parameters with strongly-typed fields and sensible defaults.
#[derive(Debug, Clone)]
pub struct PlotParameters {
    backend: PltBackEnd,
    x_label: String,
    x_label_pos: LabelPos,
    y_label: String,
    y_label_pos: LabelPos,
    cbar_label: String,
    cbar_label_pos: LabelPos,
    x_lim: Option<AxLims>,
    y_lim: Option<AxLims>,
    z_lim: Option<AxLims>,
    axis_equal: bool,
    plot_auto_size: bool,
    expand_bounds: bool,
    cmap: CGradient,
    f_dir: PathBuf,
    f_name: String,
    plot_size: (u32, u32),
    view_direction_3d: Vector3<f64>,
    legend: bool,
}

impl Default for PlotParameters {
    /// Creates a new [`PlotParameters`] struct filled with default values:
    /// - `backend`: `PltBackEnd::Bitmap`
    /// - `x_label`: `"x"` (`LabelPos::Bottom`)
    /// - `y_label`: `"y"` (`LabelPos::Left`)
    /// - `cbar_label`: `"z value"` (`LabelPos::Right`)
    /// - `x_lim`, `y_lim`, `z_lim`: `None`
    /// - `axis_equal`: `true`
    /// - `plot_auto_size`: `false`
    /// - `expand_bounds`: `true`
    /// - `cmap`: `CGradient::default()` (`colorous::TURBO`)
    /// - `f_dir`: current working directory
    /// - `f_name`: `"opossum_default_plot_{i}.png"` (first unused index)
    /// - `plot_size`: `(800, 800)`
    /// - `view_direction_3d`: `Vector3::new(-1.0, -1.0, -1.0)`
    /// - `legend`: `true`
    fn default() -> Self {
        let (f_dir, f_name) = Self::create_unused_filename_dir();
        Self {
            backend: PltBackEnd::Bitmap,
            x_label: "x".into(),
            x_label_pos: LabelPos::Bottom,
            y_label: "y".into(),
            y_label_pos: LabelPos::Left,
            cbar_label: "z value".into(),
            cbar_label_pos: LabelPos::Right,
            x_lim: None,
            y_lim: None,
            z_lim: None,
            axis_equal: true,
            plot_auto_size: false,
            expand_bounds: true,
            cmap: CGradient::default(),
            f_dir,
            f_name,
            plot_size: (800, 800),
            view_direction_3d: Vector3::new(-1.0, -1.0, -1.0),
            legend: true,
        }
    }
}

impl PlotParameters {
    /// Creates a default directory and an unused default filename in the current working directory.
    fn create_unused_filename_dir() -> (PathBuf, String) {
        let cur_dir = current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut i = 0;
        loop {
            let fname = format!("opossum_default_plot_{i}.png");
            if !cur_dir.join(&fname).exists() {
                return (cur_dir, fname);
            }
            i += 1;
        }
    }

    /// Creates a new [`PlotParameters`] struct and applies the passed [`PlotArgs`].
    /// Other parameters remain at their default values.
    ///
    /// # Errors
    /// Returns an error if any provided [`PlotArgs`] fails validation.
    pub fn new(plt_args: &[PlotArgs]) -> ReporterResult<Self> {
        let mut plt_params = Self::default();
        for plt_arg in plt_args {
            plt_params.set(plt_arg)?;
        }
        Ok(plt_params)
    }

    /// Returns the x-axis label.
    #[must_use]
    pub fn get_x_label(&self) -> &str {
        &self.x_label
    }

    /// Returns the y-axis label.
    #[must_use]
    pub fn get_y_label(&self) -> &str {
        &self.y_label
    }

    /// Returns the 3D view direction vector.
    #[must_use]
    pub const fn get_3d_view(&self) -> Vector3<f64> {
        self.view_direction_3d
    }

    /// Returns the position of the y-axis label.
    #[must_use]
    pub const fn get_y_label_pos(&self) -> LabelPos {
        self.y_label_pos
    }

    /// Returns the position of the x-axis label.
    #[must_use]
    pub const fn get_x_label_pos(&self) -> LabelPos {
        self.x_label_pos
    }

    /// Returns the configured [`PltBackEnd`].
    #[must_use]
    pub const fn get_backend(&self) -> &PltBackEnd {
        &self.backend
    }

    /// Returns the colorbar gradient [`CGradient`].
    #[must_use]
    pub const fn get_cmap(&self) -> CGradient {
        self.cmap
    }

    /// Returns the colorbar label.
    #[must_use]
    pub fn get_cbar_label(&self) -> &str {
        &self.cbar_label
    }

    /// Returns the position of the colorbar label.
    #[must_use]
    pub const fn get_cbar_label_pos(&self) -> LabelPos {
        self.cbar_label_pos
    }

    /// Returns the output file name.
    #[must_use]
    pub fn get_fname(&self) -> &str {
        &self.f_name
    }

    /// Returns the full output file path (`f_dir.join(f_name)`).
    #[must_use]
    pub fn get_fpath(&self) -> PathBuf {
        self.f_dir.join(&self.f_name)
    }

    /// Returns the output directory.
    #[must_use]
    pub fn get_fdir(&self) -> &Path {
        &self.f_dir
    }

    /// Returns the x-axis limits.
    #[must_use]
    pub const fn get_xlim(&self) -> Option<AxLims> {
        self.x_lim
    }

    /// Returns the y-axis limits.
    #[must_use]
    pub const fn get_ylim(&self) -> Option<AxLims> {
        self.y_lim
    }

    /// Returns the z-axis limits.
    #[must_use]
    pub const fn get_zlim(&self) -> Option<AxLims> {
        self.z_lim
    }

    /// Returns whether equal axis scaling is enabled.
    #[must_use]
    pub const fn get_axis_equal_flag(&self) -> bool {
        self.axis_equal
    }

    /// Returns whether automatic plot sizing is enabled.
    #[must_use]
    pub const fn get_auto_size_flag(&self) -> bool {
        self.plot_auto_size
    }

    /// Returns whether axis limits should be expanded by a margin.
    #[must_use]
    pub const fn get_expand_bounds_flag(&self) -> bool {
        self.expand_bounds
    }

    /// Returns the plot dimensions `(width, height)` in pixels.
    #[must_use]
    pub const fn get_plotsize(&self) -> (u32, u32) {
        self.plot_size
    }

    /// Returns whether the legend should be displayed.
    #[must_use]
    pub const fn get_legend_flag(&self) -> bool {
        self.legend
    }

    fn check_ax_lim_validity(ax_lim_opt: Option<&AxLims>) -> bool {
        ax_lim_opt.is_none_or(|args| AxLims::check_validity(*args))
    }

    fn check_plot_arg_validity(plt_arg: &PlotArgs) -> bool {
        match plt_arg {
            PlotArgs::XLabelPos(xlabel_pos) => {
                matches!(xlabel_pos, LabelPos::Bottom | LabelPos::Top)
            }
            PlotArgs::YLabelPos(label_pos) | PlotArgs::CBarLabelPos(label_pos) => {
                matches!(label_pos, LabelPos::Left | LabelPos::Right)
            }
            PlotArgs::XLim(lim_opt) | PlotArgs::YLim(lim_opt) | PlotArgs::ZLim(lim_opt) => {
                Self::check_ax_lim_validity(lim_opt.as_ref())
            }
            PlotArgs::PlotSize(plotsize) => plotsize.0 > 0 && plotsize.1 > 0,
            PlotArgs::FDir(fdir) => fdir.exists(),
            PlotArgs::FName(fname) => {
                Self::check_file_ext_validity(fname, &["jpg", "png", "bmp", "svg"])
            }
            _ => true,
        }
    }

    fn check_file_ext_validity(fname: &str, valid_exts: &[&str]) -> bool {
        Path::new(fname)
            .extension()
            .is_some_and(|ext| valid_exts.iter().any(|v| ext.eq_ignore_ascii_case(v)))
    }

    /// Validates and sets a [`PlotArgs`] value on this [`PlotParameters`] instance.
    ///
    /// # Errors
    /// Returns an error if the argument value fails validation.
    pub fn set(&mut self, plt_arg: &PlotArgs) -> ReporterResult<&mut Self> {
        if !Self::check_plot_arg_validity(plt_arg) {
            return Err(ReporterError::Plot(format!(
                "Parameter of plot argument \"{plt_arg:?}\" is invalid and could not be set!"
            )));
        }
        match plt_arg {
            PlotArgs::XLabel(v) => v.clone_into(&mut self.x_label),
            PlotArgs::YLabel(v) => v.clone_into(&mut self.y_label),
            PlotArgs::XLabelPos(v) => self.x_label_pos = *v,
            PlotArgs::YLabelPos(v) => self.y_label_pos = *v,
            PlotArgs::CMap(v) => self.cmap = *v,
            PlotArgs::XLim(v) => self.x_lim = *v,
            PlotArgs::YLim(v) => self.y_lim = *v,
            PlotArgs::ZLim(v) => self.z_lim = *v,
            PlotArgs::AxisEqual(v) => self.axis_equal = *v,
            PlotArgs::PlotAutoSize(v) => self.plot_auto_size = *v,
            PlotArgs::ExpandBounds(v) => self.expand_bounds = *v,
            PlotArgs::PlotSize(v) => self.plot_size = *v,
            PlotArgs::CBarLabelPos(v) => self.cbar_label_pos = *v,
            PlotArgs::CBarLabel(v) => v.clone_into(&mut self.cbar_label),
            PlotArgs::FDir(v) => v.clone_into(&mut self.f_dir),
            PlotArgs::FName(v) => v.clone_into(&mut self.f_name),
            PlotArgs::Backend(v) => self.backend = v.clone(),
            PlotArgs::ViewDirection3D(v) => self.view_direction_3d = *v,
            PlotArgs::Legend(v) => self.legend = *v,
        }
        Ok(self)
    }

    /// Checks compatibility between the chosen [`PltBackEnd`] and the configured file extension.
    ///
    /// # Errors
    /// Returns an error if the file extension does not match the selected backend.
    #[cfg(not(target_arch = "wasm32"))]
    fn check_backend_file_ext_compatibility(&self) -> ReporterResult<()> {
        match self.backend {
            PltBackEnd::Bitmap => {
                if Self::check_file_ext_validity(&self.f_name, &["png", "bmp", "jpg"]) {
                    Ok(())
                } else {
                    Err(ReporterError::Plot(
                        "Incompatible file extension for DrawingBackend: BitmapBackend! Choose \".jpg\", \".bmp\" or \".png\" for this type of backend!".into(),
                    ))
                }
            }
            PltBackEnd::SVG => {
                if Self::check_file_ext_validity(&self.f_name, &["svg"]) {
                    Ok(())
                } else {
                    Err(ReporterError::Plot(
                        "Incompatible file extension for DrawingBackend: SVGBackend! Choose \".svg\" for this type of backend!".into(),
                    ))
                }
            }
            PltBackEnd::Buf => Ok(()),
        }
    }
}

/// Struct that holds all necessary attributes to describe a plot series
#[derive(Clone, Debug)]
pub struct PlotSeries {
    data: PlotData,
    color: RGBAColor,
    series_label: Option<String>,
}

impl PlotSeries {
    #[must_use]
    /// creates a new [`PlotSeries`]
    /// # Attributes
    /// - `data`: reference to a [`PlotData`] enum variant
    /// - `color`: [`RGBAColor`] of the series
    /// - `series_label`: optional label of this [`PlotSeries`]. Will be shown in a legend, if provided
    /// # Returns
    /// This function returns a [`PlotSeries`] struct
    pub fn new(data: &PlotData, color: RGBAColor, series_label: Option<String>) -> Self {
        Self {
            data: data.clone(),
            color,
            series_label,
        }
    }

    /// Sets the color of this [`PlotSeries`]
    pub const fn set_series_color(&mut self, color: RGBAColor) {
        self.color = color;
    }
    /// gets the color of this [`PlotSeries`]
    #[must_use]
    pub const fn get_series_color(&self) -> &RGBAColor {
        &self.color
    }

    /// Sets the series label of this [`PlotSeries`]
    pub fn set_series_label(&mut self, label: String) {
        self.series_label = Some(label);
    }
    /// gets the series label of this [`PlotSeries`]
    #[must_use]
    pub fn get_series_label(&self) -> Option<String> {
        self.series_label.clone()
    }

    /// Sets the data of this [`PlotSeries`]
    pub fn set_plot_series_data(&mut self, data: &PlotData) {
        self.data = data.clone();
    }
    /// gets the data of this [`PlotSeries`]
    #[must_use]
    pub const fn get_plot_series_data(&self) -> &PlotData {
        &self.data
    }

    /// defines the axis bouns of this [`PlotSeries`].
    /// Basically just wraps the same function for the plot data
    #[must_use]
    pub fn define_data_based_axes_bounds(&self, expand_flag: bool) -> PlotBounds {
        self.get_plot_series_data()
            .define_data_based_axes_bounds(expand_flag)
    }
}

/// Struct that holds all necessary attributes to create a plot, such as [`PlotData`], [`PlotBounds`] etc
#[derive(Clone)]
pub struct Plot {
    label: [LabelDescription; 2],
    cbar: ColorBar,
    bounds: PlotBounds,
    ax_equal: bool,
    auto_size: bool,
    expand_bounds: bool,
    size: (u32, u32),
    fig_size: (u32, u32),
    pl_series: Option<Vec<PlotSeries>>,
    _view_3d: Vector3<f64>,
}

impl Plot {
    /// creates a new [`Plot`]
    /// # Attributes
    /// - `plt_series`: reference to a [`PlotSeries`]
    /// - `plt_params`: reference to [`PlotParameters`]
    /// # Returns
    /// This function returns a [`Plot`] struct
    /// # Errors
    /// This method returns an error the [`Plot`] can not be created from [`PlotParameters`].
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
        let pixel_margin = PlotType::calc_pixel_margin(self.bounds.y.unwrap_or_else(|| AxLims {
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

    /// Adds another [`PlotSeries`] to the [`Plot`] struct
    /// # Attributes
    /// - `plt_series_vec`: Vector of [`PlotSeries`] structs that should be added
    /// - `define_bounds`: flag to define if the plot boundaries should be updated according to the new plots series data. true to re-evaluate, false otherwise
    pub fn add_plot_series(&mut self, plt_series: &[PlotSeries], join_bounds: bool) {
        if let Some(stored_plt_series) = &mut self.pl_series {
            for plt_series in plt_series {
                stored_plt_series.push(plt_series.clone());
            }
        } else {
            self.pl_series = Some(plt_series.to_vec());
        }

        let mut bounds = PlotBounds::default();
        for plt_series in plt_series {
            bounds.join(&plt_series.define_data_based_axes_bounds(self.expand_bounds));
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

    /// Returns a reference to the vector of [`PlotSeries`] of this [`Plot`]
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
            //minimum size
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

    /// Defines the axes bounds of this [`Plot`] if the limit is not already defined by the initial [`PlotParameters`].
    ///
    /// # Errors
    /// - if `define_data_based_axes_bounds` fails
    ///
    /// # Warns
    /// - if `plot_series` is empty
    /// - if `self.plot_series` is None
    pub fn define_axes_bounds(&mut self) {
        if let Some(plot_series) = &self.pl_series {
            if plot_series.is_empty() {
                warn!("No plot series defined! Cannot define axes bounds!");
            } else {
                let mut plt_bounds_series = PlotBounds::default();
                for plt_series in plot_series {
                    plt_bounds_series
                        .join(&plt_series.define_data_based_axes_bounds(self.expand_bounds));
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
                if self.ax_equal {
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
            ax_equal: plt_params.get_axis_equal_flag(),
            auto_size: plt_params.get_auto_size_flag(),
            expand_bounds: plt_params.get_expand_bounds_flag(),
            size: plt_params.get_plotsize(),
            fig_size: plt_params.get_plotsize(),
            pl_series: None,
            _view_3d: plt_params.get_3d_view(),
        }
    }
}

///Enum to hold all Arguments that are necessary to describe a plot
#[derive(Debug, Clone)]
pub enum PlotArgs {
    ///Label of the x axis. Holds a String
    XLabel(String),
    ///Label of the y axis. Holds a String
    YLabel(String),
    ///Position of the x label. Holds a [`LabelPos`] enum
    XLabelPos(LabelPos),
    ///Position of the y label. Holds a [`LabelPos`] enum
    YLabelPos(LabelPos),
    ///Colormap of the Data Points. Holds a [`CGradient`] struct
    CMap(CGradient),
    ///Label of the colorbar. Holds a String
    CBarLabel(String),
    ///Position of the colorbar label. Holds a [`LabelPos`] enum
    CBarLabelPos(LabelPos),
    ///Boundaries of the x axis. If not defined, the inserted plot data will be used to get a reasonable boundary. Holds an [`Option<AxLims>`]
    XLim(Option<AxLims>),
    ///Boundaries of the y axis. If not defined, the inserted plot data will be used to get a reasonable boundary. Holds an [`Option<AxLims>`]
    YLim(Option<AxLims>),
    ///Boundaries of the z axis. If not defined, the inserted plot data will be used to get a reasonable boundary. Holds an [`Option<AxLims>`]
    ZLim(Option<AxLims>),
    ///defines wheter the axis bounds should be equal or not
    AxisEqual(bool),
    ///defines wheter the plot size should be set automatically
    PlotAutoSize(bool),
    ///defines wheter the axis bounds should expand or not
    ExpandBounds(bool),
    ///image size in pixels. Holds an `(usize, usize)` tuple
    PlotSize((u32, u32)),
    ///Path to the save directory of the image. Only necessary if the data is not written into a buffer. Holds a String
    FDir(PathBuf),
    ///Name of the file to be written. Holds a String
    FName(String),
    ///Plotting backend that should be used. Holds a [`PltBackEnd`] enum
    Backend(PltBackEnd),
    ///Vector of the viewpoint for a 3d plot
    ViewDirection3D(Vector3<f64>),
    ///Define to show the legend or not. default true
    Legend(bool),
}

#[cfg(test)]
mod test {
    use super::*;
    use approx::{assert_relative_eq, relative_eq};
    use opossum_core::properties::Properties;
    use tempfile::NamedTempFile;

    fn check_logs(level: log::Level, expected_warnings: Vec<&str>) {
        testing_logger::validate(|captured_logs| {
            let captured_logs: Vec<_> = captured_logs.iter().filter(|l| l.level == level).collect();
            assert_eq!(
                captured_logs.len(),
                expected_warnings.len(),
                "expected # of warnings do not match: {} != {}. Got warnings: {:?}",
                captured_logs.len(),
                expected_warnings.len(),
                captured_logs
                    .iter()
                    .map(|l| l.body.as_str())
                    .collect::<Vec<_>>()
            );
            for log in captured_logs.iter().zip(expected_warnings.clone()) {
                assert_eq!(log.0.body, log.1);
            }
        });
    }
    #[test]
    fn add_plot_series() -> ReporterResult<()> {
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

        plt.add_plot_series(&vec![plt_series1], true);

        let x_bounds = plt.bounds.get_x_bounds().unwrap();
        let y_bounds = plt.bounds.get_y_bounds().unwrap();
        let z_bounds = plt.bounds.get_z_bounds();

        assert_relative_eq!(x_bounds.min, -0.1);
        assert_relative_eq!(x_bounds.max, 2.1);
        assert_relative_eq!(y_bounds.min, 2.9);
        assert_relative_eq!(y_bounds.max, 5.1);

        assert!(z_bounds.is_none());

        let plt_series_vec = plt.get_plot_series_vec();
        assert!(plt_series_vec.is_some());

        let plt_series_vec = plt_series_vec.unwrap();
        if let PlotData::Dim2 { xy_data } = &plt_series_vec[0].data {
            let datx = DVector::from_vec(vec![0., 1., 2.]);
            assert_relative_eq!(xy_data.column(0), DVectorView::from(datx.as_slice()));
            let daty = DVector::from_vec(vec![3., 4., 5.]);
            assert_relative_eq!(xy_data.column(1), DVectorView::from(daty.as_slice()));
        }

        assert_eq!(
            RGBAColor(255, 0, 0, 1.),
            *plt_series_vec[0].get_series_color()
        );
        assert_eq!(
            "series_label1".to_owned(),
            plt_series_vec[0].get_series_label().unwrap()
        );

        plt.add_plot_series(&vec![plt_series2], false);
        let x_bounds = plt.bounds.get_x_bounds().unwrap();
        let y_bounds = plt.bounds.get_y_bounds().unwrap();

        assert_relative_eq!(x_bounds.min, -0.1);
        assert_relative_eq!(x_bounds.max, 2.1);
        assert_relative_eq!(y_bounds.min, 2.9);
        assert_relative_eq!(y_bounds.max, 5.1);

        plt.add_plot_series(&vec![plt_series3], true);
        let x_bounds = plt.bounds.get_x_bounds().unwrap();
        let y_bounds = plt.bounds.get_y_bounds().unwrap();

        assert_relative_eq!(x_bounds.min, 3.9);
        assert_relative_eq!(x_bounds.max, 6.1);
        assert!(relative_eq!(
            y_bounds.min,
            -1.5,
            max_relative = 2. * f64::EPSILON
        ));
        assert_relative_eq!(y_bounds.max, 9.5);

        let plt_series_vec = plt.get_plot_series_vec().unwrap();

        assert_eq!(
            RGBAColor(0, 255, 0, 1.),
            *plt_series_vec[1].get_series_color()
        );
        assert!(plt_series_vec[1].get_series_label().is_none());

        assert_eq!(
            RGBAColor(0, 0, 255, 1.),
            *plt_series_vec[2].get_series_color()
        );
        assert!(plt_series_vec[2].get_series_label().is_none());
        Ok(())
    }
    #[test]
    fn join_axlims() {
        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(-1., 2.).unwrap();
        axlim1.join(axlim2);
        assert_relative_eq!(axlim1.min, -1.);
        assert_relative_eq!(axlim1.max, 2.);

        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(0., 2.).unwrap();
        axlim1.join(axlim2);
        assert_relative_eq!(axlim1.min, 0.);
        assert_relative_eq!(axlim1.max, 2.);

        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(-10., 1.).unwrap();
        axlim1.join(axlim2);
        assert_relative_eq!(axlim1.min, -10.);
        assert_relative_eq!(axlim1.max, 1.);
    }
    #[test]
    fn join_opt_axlims() {
        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(-1., 2.);
        axlim1.join_opt(axlim2);
        assert_relative_eq!(axlim1.min, -1.);
        assert_relative_eq!(axlim1.max, 2.);

        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(0., 2.);
        axlim1.join_opt(axlim2);
        assert_relative_eq!(axlim1.min, 0.);
        assert_relative_eq!(axlim1.max, 2.);

        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(-10., 1.);
        axlim1.join_opt(axlim2);
        assert_relative_eq!(axlim1.min, -10.);
        assert_relative_eq!(axlim1.max, 1.);
    }
    #[test]
    fn get_x_bounds() {
        assert_eq!(PlotBounds::new(None, None, None).get_x_bounds(), None);
        let x = PlotBounds::new(AxLims::new(0., 1.), None, None).get_x_bounds();
        assert!(x.is_some());
        assert_relative_eq!(x.unwrap().min, 0.);
        assert_relative_eq!(x.unwrap().max, 1.);
    }
    #[test]
    fn get_y_bounds() {
        assert_eq!(PlotBounds::new(None, None, None).get_y_bounds(), None);
        let y = PlotBounds::new(None, AxLims::new(0., 1.), None).get_y_bounds();
        assert!(y.is_some());
        assert_relative_eq!(y.unwrap().min, 0.);
        assert_relative_eq!(y.unwrap().max, 1.);
    }
    #[test]
    fn get_z_bounds() {
        assert_eq!(PlotBounds::new(None, None, None).get_z_bounds(), None);
        let z = PlotBounds::new(None, None, AxLims::new(0., 1.)).get_z_bounds();
        assert!(z.is_some());
        assert_relative_eq!(z.unwrap().min, 0.);
        assert_relative_eq!(z.unwrap().max, 1.);
    }
    #[test]
    fn get_x_range() {
        assert_eq!(PlotBounds::new(None, None, None).get_x_range(), None);
        let x = PlotBounds::new(AxLims::new(0., 1.), None, None).get_x_range();
        assert!(x.is_some());
        assert_relative_eq!(x.unwrap(), 1.);
    }
    #[test]
    fn get_y_range() {
        assert_eq!(PlotBounds::new(None, None, None).get_y_range(), None);
        let y = PlotBounds::new(None, AxLims::new(0., 1.), None).get_y_range();
        assert!(y.is_some());
        assert_relative_eq!(y.unwrap(), 1.);
    }
    #[test]
    fn get_z_range() {
        assert_eq!(PlotBounds::new(None, None, None).get_z_range(), None);
        let z = PlotBounds::new(None, None, AxLims::new(0., 1.)).get_z_range();
        assert!(z.is_some());
        assert_relative_eq!(z.unwrap(), 1.);
    }
    #[test]
    fn new_plotbounds() {
        let _ = PlotBounds::new(None, None, None);
        let _ = PlotBounds::new(AxLims::new(0., 1.), None, None);
        let _ = PlotBounds::new(AxLims::new(0., f64::NEG_INFINITY), None, None);
        let _ = PlotBounds::new(AxLims::new(0., f64::INFINITY), None, None);
        let _ = PlotBounds::new(AxLims::new(0., f64::NAN), None, None);

        let _ = PlotBounds::new(None, AxLims::new(0., 1.), None);
        let _ = PlotBounds::new(None, AxLims::new(0., f64::NEG_INFINITY), None);
        let _ = PlotBounds::new(None, AxLims::new(0., f64::INFINITY), None);
        let _ = PlotBounds::new(None, AxLims::new(0., f64::NAN), None);

        let _ = PlotBounds::new(None, None, AxLims::new(0., 1.));
        let _ = PlotBounds::new(None, None, AxLims::new(0., f64::NEG_INFINITY));
        let _ = PlotBounds::new(None, None, AxLims::new(0., f64::INFINITY));
        let _ = PlotBounds::new(None, None, AxLims::new(0., f64::NAN));
    }

    #[test]
    fn default_plot_bounds() {
        let plt_bounds = PlotBounds::default();
        assert!(plt_bounds.x.is_none());
        assert!(plt_bounds.y.is_none());
        assert!(plt_bounds.z.is_none());
    }
    #[test]
    fn join_plot_bounds_none() {
        let mut plt_bounds = PlotBounds::new(
            Some(AxLims::new(0., 1.).unwrap()),
            Some(AxLims::new(0., 1.).unwrap()),
            Some(AxLims::new(0., 1.).unwrap()),
        );
        let plt_bounds_default = PlotBounds::default();
        plt_bounds.join(&plt_bounds_default);

        assert_relative_eq!(plt_bounds.x.unwrap().min, 0.);
        assert_relative_eq!(plt_bounds.x.unwrap().max, 1.);
        assert_relative_eq!(plt_bounds.y.unwrap().min, 0.);
        assert_relative_eq!(plt_bounds.y.unwrap().max, 1.);
        assert_relative_eq!(plt_bounds.z.unwrap().min, 0.);
        assert_relative_eq!(plt_bounds.z.unwrap().max, 1.);
    }
    #[test]
    fn join_plot_bounds_larger_bounds() {
        let mut plt_bounds1 = PlotBounds::new(
            Some(AxLims::new(0., 1.).unwrap()),
            Some(AxLims::new(0., 1.).unwrap()),
            Some(AxLims::new(0., 1.).unwrap()),
        );
        let plt_bounds2 = PlotBounds::new(
            Some(AxLims::new(-1., 2.).unwrap()),
            Some(AxLims::new(-1., 2.).unwrap()),
            Some(AxLims::new(-1., 2.).unwrap()),
        );
        plt_bounds1.join(&plt_bounds2);

        assert_relative_eq!(plt_bounds1.x.unwrap().min, -1.);
        assert_relative_eq!(plt_bounds1.x.unwrap().max, 2.);
        assert_relative_eq!(plt_bounds1.y.unwrap().min, -1.);
        assert_relative_eq!(plt_bounds1.y.unwrap().max, 2.);
        assert_relative_eq!(plt_bounds1.z.unwrap().min, -1.);
        assert_relative_eq!(plt_bounds1.z.unwrap().max, 2.);
    }
    #[test]
    fn join_plot_bounds_smaller_bounds() {
        let mut plt_bounds1 = PlotBounds::new(
            Some(AxLims::new(0., 1.).unwrap()),
            Some(AxLims::new(0., 1.).unwrap()),
            Some(AxLims::new(0., 1.).unwrap()),
        );
        let plt_bounds2 = PlotBounds::new(
            Some(AxLims::new(0.5, 2.).unwrap()),
            Some(AxLims::new(0.5, 2.).unwrap()),
            Some(AxLims::new(0.5, 2.).unwrap()),
        );
        plt_bounds1.join(&plt_bounds2);

        assert_relative_eq!(plt_bounds1.x.unwrap().min, 0.);
        assert_relative_eq!(plt_bounds1.x.unwrap().max, 2.);
        assert_relative_eq!(plt_bounds1.y.unwrap().min, 0.);
        assert_relative_eq!(plt_bounds1.y.unwrap().max, 2.);
        assert_relative_eq!(plt_bounds1.z.unwrap().min, 0.);
        assert_relative_eq!(plt_bounds1.z.unwrap().max, 2.);
    }
    #[test]
    fn default_plot_params() -> ReporterResult<()> {
        let plt_params = PlotParameters::default();
        assert_eq!(plt_params.get_backend(), &PltBackEnd::Bitmap);
        assert_eq!(plt_params.get_x_label(), "x".to_owned());
        assert_eq!(plt_params.get_x_label_pos(), LabelPos::Bottom);
        assert_eq!(plt_params.get_y_label(), "y".to_owned());
        assert_eq!(plt_params.get_y_label_pos(), LabelPos::Left);
        assert_eq!(plt_params.get_cbar_label(), "z value".to_owned());
        assert_eq!(plt_params.get_cbar_label_pos(), LabelPos::Right);
        assert_eq!(plt_params.get_xlim(), None);
        assert_eq!(plt_params.get_ylim(), None);
        assert_eq!(plt_params.get_zlim(), None);
        assert_eq!(
            format!("{:?}", plt_params.get_cmap().get_gradient()),
            "Gradient(Turbo)".to_owned()
        );
        assert_eq!(plt_params.get_fdir(), current_dir().unwrap());
        assert_eq!(
            plt_params.get_fname(),
            "opossum_default_plot_0.png".to_string()
        );
        assert_eq!(plt_params.get_plotsize(), (800, 800));
        Ok(())
    }
    #[test]
    fn new_plot_params() -> ReporterResult<()> {
        let plt_args = vec![
            PlotArgs::XLabel("new x test".into()),
            PlotArgs::XLabelPos(LabelPos::Top),
        ];

        let plt_params = PlotParameters::new(&plt_args)?;

        assert_eq!(plt_params.get_x_label(), "new x test".to_owned());
        assert_eq!(plt_params.get_x_label_pos(), LabelPos::Top);
        Ok(())
    }
    #[test]
    fn plot_params_set_invalid() {
        let mut plt_params = PlotParameters::default();
        assert!(
            plt_params
                .set(&PlotArgs::FName("test.invalidfileext".to_owned()))
                .is_err()
        );
    }
    #[test]
    fn plot_params_backend() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;
        assert_eq!(plt_params.get_backend(), &PltBackEnd::Buf);
        Ok(())
    }
    #[test]
    fn plot_params_xlabel() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::XLabel("x test".into()))?;
        assert_eq!(plt_params.get_x_label(), "x test".to_owned());
        Ok(())
    }
    #[test]
    fn plot_params_xlabelpos() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::XLabelPos(LabelPos::Top))?;
        assert_eq!(plt_params.get_x_label_pos(), LabelPos::Top);
        Ok(())
    }
    #[test]
    fn plot_params_ylabel() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::YLabel("y test".into()))?;
        assert_eq!(plt_params.get_y_label(), "y test".to_owned());
        Ok(())
    }
    #[test]
    fn plot_params_ylabelpos() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::YLabelPos(LabelPos::Right))?;
        assert_eq!(plt_params.get_y_label_pos(), LabelPos::Right);
        Ok(())
    }
    #[test]
    fn plot_params_cbarlabel() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::CBarLabel("cbar test".into()))?;
        assert_eq!(plt_params.get_cbar_label(), "cbar test".to_owned());
        Ok(())
    }
    #[test]
    fn plot_params_cbarlabelpos() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::CBarLabelPos(LabelPos::Left))?;
        assert_eq!(plt_params.get_cbar_label_pos(), LabelPos::Left);
        Ok(())
    }
    #[test]
    fn plot_params_cmap() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::CMap(CGradient {
            gradient: colorous::TURBO,
        }))?;
        assert_eq!(
            format!("{:?}", plt_params.get_cmap().get_gradient()),
            "Gradient(Turbo)".to_owned()
        );
        Ok(())
    }
    #[test]
    fn plot_params_ax_lims() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::XLim(Some(AxLims { min: 0., max: 1. })))?;
        assert_eq!(plt_params.get_xlim(), Some(AxLims { min: 0., max: 1. }));
        plt_params.set(&PlotArgs::XLim(None))?;
        assert_eq!(plt_params.get_xlim(), None);

        plt_params.set(&PlotArgs::YLim(Some(AxLims { min: 0., max: 1. })))?;
        assert_eq!(plt_params.get_ylim(), Some(AxLims { min: 0., max: 1. }));
        plt_params.set(&PlotArgs::YLim(None))?;
        assert_eq!(plt_params.get_ylim(), None);

        plt_params.set(&PlotArgs::ZLim(Some(AxLims { min: 0., max: 1. })))?;
        assert_eq!(plt_params.get_zlim(), Some(AxLims { min: 0., max: 1. }));
        plt_params.set(&PlotArgs::ZLim(None))?;
        assert_eq!(plt_params.get_zlim(), None);
        Ok(())
    }
    #[test]
    fn plot_params_fdir() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        let current_dir = current_dir().unwrap();
        plt_params.set(&PlotArgs::FDir(current_dir.clone()))?;
        assert_eq!(plt_params.get_fdir(), current_dir);
        Ok(())
    }
    #[test]
    fn plot_params_fname() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::FName("test_name.png".to_owned()))?;
        assert_eq!(plt_params.get_fname(), "test_name.png".to_owned());
        Ok(())
    }
    #[test]
    fn plot_params_fpath() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::FName("test_name.png".to_owned()))?;
        let path = plt_params.get_fdir().join(plt_params.get_fname());

        assert_eq!(plt_params.get_fpath(), path);
        Ok(())
    }
    #[test]
    fn get_plot_params() {
        let plt_params = PlotParameters::default();

        let mut plt_type = PlotType::ColorMesh(plt_params.clone());
        let _ = plt_type.get_plot_params();
        let _ = plt_type.get_plot_params_mut();

        let mut plt_type = PlotType::Scatter2D(plt_params.clone());
        let _ = plt_type.get_plot_params();
        let _ = plt_type.get_plot_params_mut();

        let mut plt_type = PlotType::Line2D(plt_params);
        let _ = plt_type.get_plot_params();
        let _ = plt_type.get_plot_params_mut();
    }
    #[test]
    fn plt_type_set_get_plot_param() -> ReporterResult<()> {
        let plt_params = PlotParameters::default();
        let mut plt_type = PlotType::ColorMesh(plt_params);

        plt_type.set_plot_param(&PlotArgs::Backend(PltBackEnd::Buf))?;

        assert_eq!(plt_type.get_plot_params().get_backend(), &PltBackEnd::Buf);
        Ok(())
    }
    #[test]
    fn plot_from_plotparams() -> ReporterResult<()> {
        let plt_params = PlotParameters::default();
        let plot = Plot::from(&plt_params);

        assert_eq!(plot.bounds.x, plt_params.get_xlim());
        assert_eq!(plot.bounds.y, plt_params.get_ylim());
        assert_eq!(plot.bounds.z, plt_params.get_zlim());
        assert_eq!(plot.label[0].label, plt_params.get_x_label());
        assert_eq!(plot.label[1].label, plt_params.get_y_label());
        assert_eq!(plot.label[0].label_pos, plt_params.get_x_label_pos());
        assert_eq!(plot.label[1].label_pos, plt_params.get_y_label_pos());
        assert!(plot.pl_series.is_none());
        assert_eq!(
            format!("{:?}", plot.cbar.cmap),
            format!("{:?}", plt_params.get_cmap().get_gradient())
        );
        assert_eq!(plot.cbar.label.label, plt_params.get_cbar_label());
        assert_eq!(plot.cbar.label.label_pos, plt_params.get_cbar_label_pos());
        assert_eq!(plot.size, plt_params.get_plotsize());
        Ok(())
    }

    #[test]
    fn check_ax_lim_opt_validity() {
        assert!(!PlotParameters::check_ax_lim_validity(Some(&AxLims {
            min: f64::INFINITY,
            max: 1.
        })));
        assert!(PlotParameters::check_ax_lim_validity(Some(&AxLims {
            min: 0.,
            max: 1.
        })));
        assert!(PlotParameters::check_ax_lim_validity(None));
    }
    #[test]
    fn check_plot_arg_validity_xlabel_pos() {
        assert!(PlotParameters::check_plot_arg_validity(
            &PlotArgs::XLabelPos(LabelPos::Bottom)
        ));
        assert!(PlotParameters::check_plot_arg_validity(
            &PlotArgs::XLabelPos(LabelPos::Top)
        ));
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::XLabelPos(LabelPos::Left)
        ));
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::XLabelPos(LabelPos::Right)
        ));
    }
    #[test]
    fn check_plot_arg_validity_ylabel_pos() {
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::YLabelPos(LabelPos::Bottom)
        ));
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::YLabelPos(LabelPos::Top)
        ));
        assert!(PlotParameters::check_plot_arg_validity(
            &PlotArgs::YLabelPos(LabelPos::Left)
        ));
        assert!(PlotParameters::check_plot_arg_validity(
            &PlotArgs::YLabelPos(LabelPos::Right)
        ));
    }
    #[test]
    fn check_plot_arg_validity_lims() {
        //already covered in other test, as here only a function is called which is already tested
        assert!(PlotParameters::check_plot_arg_validity(&PlotArgs::XLim(
            None
        )));
    }
    #[test]
    fn check_plot_arg_validity_plotsize() {
        //already covered in other test, as here only a function is called which is already tested
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::PlotSize((0, 0))
        ));
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::PlotSize((0, 1))
        ));
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::PlotSize((1, 0))
        ));
        assert!(PlotParameters::check_plot_arg_validity(
            &PlotArgs::PlotSize((1, 1))
        ));
    }
    #[test]
    fn check_plot_arg_validity_fname() {
        assert!(!PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "invalid.pdf".to_owned()
        )));
        assert!(!PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "invalid.abc".to_owned()
        )));
        assert!(PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "valid.jpg".to_owned()
        )));
        assert!(PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "valid.png".to_owned()
        )));
        assert!(PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "valid.bmp".to_owned()
        )));
        assert!(PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "valid.svg".to_owned()
        )));
        assert!(PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "valid.sVg".to_owned()
        )));
        assert!(PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "valid.test.sVg".to_owned()
        )));
    }
    #[test]
    fn check_backend_fpath_compatibility_test() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());

        plt_params.set(&PlotArgs::FName("test.bmp".to_owned()))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());

        plt_params.set(&PlotArgs::FName("test.jpg".to_owned()))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());

        plt_params.set(&PlotArgs::FName("test.svg".to_owned()))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_err());

        plt_params.set(&PlotArgs::Backend(PltBackEnd::SVG))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());

        plt_params.set(&PlotArgs::FName("test.bmp".to_owned()))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_err());

        plt_params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());

        //Result is an error, but Buf is fine with everything
        assert!(
            plt_params
                .set(&PlotArgs::FName("test.abcdefghijkelemenop".to_owned()))
                .is_err()
        );
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());
        Ok(())
    }

    #[test]
    fn new_plot() -> ReporterResult<()> {
        let plt_params = PlotParameters::default();
        let x = linspace(0., 2., 3)?;
        let y = linspace(3., 5., 3)?;
        let plt_series_dim2 = PlotSeries::new(
            &PlotData::new_dim2(MatrixXx2::from_columns(&[x, y])).unwrap(),
            RGBAColor(0, 0, 0, 1.),
            None,
        );

        let plot = Plot::new(&vec![plt_series_dim2], &plt_params);
        assert!(plot.get_plot_series_vec().is_some());

        if let Some(vec) = plot.get_plot_series_vec()
            && let PlotData::Dim2 { xy_data } = vec[0].get_plot_series_data()
        {
            assert!((xy_data[(0, 0)] - 0.).abs() < f64::EPSILON);
            assert!((xy_data[(0, 1)] - 3.).abs() < f64::EPSILON)
        }
        Ok(())
    }
    #[test]
    fn get_series_labels_test() -> ReporterResult<()> {
        //define test data
        let x = linspace(0., 2., 3)?;
        let y = DVector::from_vec(vec![2., 0., 1.7]);
        let z = linspace(2., 4., 3)?;
        let z_mat = x.clone() * y.clone().transpose();

        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z.clone()]);

        //define PlotSeries
        let plt_series_dim2 = PlotSeries::new(
            &PlotData::new_dim2(dat_2d)?,
            RGBAColor(0, 0, 0, 1.),
            Some("dim2".to_owned()),
        );
        let plt_series_dim3 = PlotSeries::new(
            &PlotData::new_dim3(dat_3d.clone())?,
            RGBAColor(0, 0, 0, 1.),
            Some("dim3".to_owned()),
        );
        let plt_series_colormesh = PlotSeries::new(
            &PlotData::new_colormesh(x.clone(), y.clone(), z_mat.clone())?,
            RGBAColor(0, 0, 0, 1.),
            Some("colormesh".to_owned()),
        );
        let plt_series_surf_triangle = PlotSeries::new(
            &PlotData::new_triangulatedsurface(&dat_3d, None, None)?,
            RGBAColor(0, 0, 0, 1.),
            Some("tri_surf".to_owned()),
        );

        assert_eq!(
            plt_series_dim2.get_series_label().unwrap(),
            "dim2".to_owned()
        );
        assert_eq!(
            plt_series_dim3.get_series_label().unwrap(),
            "dim3".to_owned()
        );
        assert_eq!(
            plt_series_colormesh.get_series_label().unwrap(),
            "colormesh".to_owned()
        );
        assert_eq!(
            plt_series_surf_triangle.get_series_label().unwrap(),
            "tri_surf".to_owned()
        );
        Ok(())
    }
    #[test]
    fn get_axes_min_max_values_test() -> ReporterResult<()> {
        let x = linspace(0., 2., 3)?;
        let y = DVector::from_vec(vec![2., 0., 1.7]);
        let z = linspace(2., 4., 3)?;
        let z_mat = x.clone() * y.clone().transpose();

        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z.clone()]);

        let plt_dat_dim2 = PlotData::new_dim2(dat_2d)?;
        let min_max = plt_dat_dim2.get_axes_min_max_values();
        assert_relative_eq!(min_max[0].unwrap().0, 0.0);
        assert_relative_eq!(min_max[0].unwrap().1, 2.0);
        assert_relative_eq!(min_max[1].unwrap().0, 0.0);
        assert_relative_eq!(min_max[1].unwrap().1, 2.0);
        assert_eq!(min_max.len(), 2);

        let plt_dat_dim3 = PlotData::new_dim3(dat_3d.clone())?;
        let min_max = plt_dat_dim3.get_axes_min_max_values();
        assert_relative_eq!(min_max[0].unwrap().0, 0.0);
        assert_relative_eq!(min_max[0].unwrap().1, 2.0);
        assert_relative_eq!(min_max[1].unwrap().0, 0.0);
        assert_relative_eq!(min_max[1].unwrap().1, 2.0);
        assert_relative_eq!(min_max[2].unwrap().0, 2.);
        assert_relative_eq!(min_max[2].unwrap().1, 4.);

        let plt_dat_colormesh = PlotData::new_colormesh(x.clone(), y.clone(), z_mat.clone())?;
        let min_max: Vec<Option<(f64, f64)>> = plt_dat_colormesh.get_axes_min_max_values();
        assert_relative_eq!(min_max[0].unwrap().0, 0.0);
        assert_relative_eq!(min_max[0].unwrap().1, 2.0);
        assert_relative_eq!(min_max[1].unwrap().0, 0.0);
        assert_relative_eq!(min_max[1].unwrap().1, 2.0);
        assert_relative_eq!(min_max[2].unwrap().0, -0.0);
        assert_relative_eq!(min_max[2].unwrap().1, 4.0);

        let plt_dat_surf_triangle = PlotData::new_triangulatedsurface(&dat_3d, None, None)?;
        let min_max: Vec<Option<(f64, f64)>> = plt_dat_surf_triangle.get_axes_min_max_values();
        assert_relative_eq!(min_max[0].unwrap().0, 0.0);
        assert_relative_eq!(min_max[0].unwrap().1, 2.0);
        assert_relative_eq!(min_max[1].unwrap().0, 0.0);
        assert_relative_eq!(min_max[1].unwrap().1, 2.0);
        assert_relative_eq!(min_max[2].unwrap().0, 2.);
        assert_relative_eq!(min_max[2].unwrap().1, 4.);
        Ok(())
    }
    #[test]
    fn define_data_based_axes_bounds_test() -> ReporterResult<()> {
        let x = linspace(0., 2., 3)?;
        let y = DVector::from_vec(vec![2., 0., 1.7]);
        let z = linspace(2., 4., 3)?;
        let z_mat = x.clone() * y.clone().transpose();

        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z.clone()]);

        let plt_dat_dim2 = PlotData::new_dim2(dat_2d)?;
        let axlims = plt_dat_dim2.define_data_based_axes_bounds(true);
        assert_relative_eq!(axlims.x.unwrap().min, -0.1);
        assert_relative_eq!(axlims.x.unwrap().max, 2.1);
        assert_relative_eq!(axlims.y.unwrap().min, -0.1);
        assert_relative_eq!(axlims.y.unwrap().max, 2.1);
        assert!(axlims.z.is_none());

        let plt_dat_dim3 = PlotData::new_dim3(dat_3d.clone())?;
        let axlims = plt_dat_dim3.define_data_based_axes_bounds(true);
        assert_relative_eq!(axlims.x.unwrap().min, -0.1);
        assert_relative_eq!(axlims.x.unwrap().max, 2.1);
        assert_relative_eq!(axlims.y.unwrap().min, -0.1);
        assert_relative_eq!(axlims.y.unwrap().max, 2.1);
        assert_relative_eq!(axlims.z.unwrap().min, 1.9);
        assert_relative_eq!(axlims.z.unwrap().max, 4.1);

        let plt_dat_colormesh = PlotData::new_colormesh(x.clone(), y.clone(), z_mat.clone())?;
        let axlims = plt_dat_colormesh.define_data_based_axes_bounds(true);
        assert_relative_eq!(axlims.x.unwrap().min, -0.1);
        assert_relative_eq!(axlims.x.unwrap().max, 2.1);
        assert_relative_eq!(axlims.y.unwrap().min, -0.1);
        assert_relative_eq!(axlims.y.unwrap().max, 2.1);
        assert_relative_eq!(axlims.z.unwrap().min, -0.2);
        assert_relative_eq!(axlims.z.unwrap().max, 4.2);

        let plt_dat_tri_surf = PlotData::new_triangulatedsurface(&dat_3d, None, None)?;
        let axlims = plt_dat_tri_surf.define_data_based_axes_bounds(true);
        assert_relative_eq!(axlims.x.unwrap().min, -0.1);
        assert_relative_eq!(axlims.x.unwrap().max, 2.1);
        assert_relative_eq!(axlims.y.unwrap().min, -0.1);
        assert_relative_eq!(axlims.y.unwrap().max, 2.1);
        assert_relative_eq!(axlims.z.unwrap().min, 1.9);
        assert_relative_eq!(axlims.z.unwrap().max, 4.1);
        Ok(())
    }
    /// Triangulated from its points alone, a surface covers the hull of its points once.
    #[test]
    fn a_surface_from_points_alone_covers_their_hull() -> ReporterResult<()> {
        let mut points = Vec::new();
        for i in 0..4 {
            for j in 0..3 {
                points.extend([f64::from(i), f64::from(j), 0.0]);
            }
        }
        points.extend([0.5, 0.7, 0.0, 2.2, 1.4, 0.0]);
        let xyz = MatrixXx3::from_row_slice(&points);
        let PlotData::TriangulatedSurface {
            triangle_idx,
            xyz_dat,
            ..
        } = PlotData::new_triangulatedsurface(&xyz, None, None)?
        else {
            return Err(ReporterError::Plot("no triangulated surface".into()));
        };
        let area: f64 = triangle_idx
            .row_iter()
            .map(|t| {
                let (a, b, c) = (xyz_dat.row(t[0]), xyz_dat.row(t[1]), xyz_dat.row(t[2]));
                (b[0] - a[0])
                    .mul_add(c[1] - a[1], -(b[1] - a[1]) * (c[0] - a[0]))
                    .abs()
                    / 2.0
            })
            .sum();
        // the hull reaches from 0 to 3 along x and from 0 to 2 along y
        assert_relative_eq!(area, 6.0);
        Ok(())
    }
    #[test]
    fn define_plot_axes_bounds() -> ReporterResult<()> {
        //define test data
        let x = linspace(0., 2., 3)?;
        let y = DVector::from_vec(vec![2., 0., 1.7]);
        let z = linspace(2., 4., 3)?;
        let z_mat = x.clone() * y.clone().transpose();

        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z.clone()]);

        //define PlotSeries
        let plt_series_dim2 =
            PlotSeries::new(&PlotData::new_dim2(dat_2d)?, RGBAColor(0, 0, 0, 1.), None);
        let plt_series_dim3 = PlotSeries::new(
            &PlotData::new_dim3(dat_3d.clone())?,
            RGBAColor(0, 0, 0, 1.),
            None,
        );
        let plt_series_colormesh = PlotSeries::new(
            &PlotData::new_colormesh(x.clone(), y.clone(), z_mat.clone())?,
            RGBAColor(0, 0, 0, 1.),
            None,
        );
        let plt_series_surf_triangle = PlotSeries::new(
            &PlotData::new_triangulatedsurface(&dat_3d, None, None)?,
            RGBAColor(0, 0, 0, 1.),
            None,
        );

        let mut plot = Plot::from(&PlotParameters::default());
        testing_logger::setup();
        plot.define_axes_bounds();
        check_logs(
            log::Level::Warn,
            vec!["No plot series defined! Cannot define axes bounds!"],
        );
        let mut plot = Plot::new(&vec![plt_series_dim2], &PlotParameters::default());
        plot.define_axes_bounds();
        assert_relative_eq!(plot.bounds.x.unwrap().min, -0.1);
        assert_relative_eq!(plot.bounds.x.unwrap().max, 2.1);
        assert_relative_eq!(plot.bounds.y.unwrap().min, -0.1);
        assert_relative_eq!(plot.bounds.y.unwrap().max, 2.1);
        assert!(plot.bounds.z.is_none());

        let mut plot = Plot::new(&vec![plt_series_dim3], &PlotParameters::default());
        plot.define_axes_bounds();
        assert_relative_eq!(plot.bounds.x.unwrap().min, -0.1);
        assert_relative_eq!(plot.bounds.x.unwrap().max, 2.1);
        assert_relative_eq!(plot.bounds.y.unwrap().min, -0.1);
        assert_relative_eq!(plot.bounds.y.unwrap().max, 2.1);
        assert_relative_eq!(plot.bounds.z.unwrap().min, 1.9);
        assert_relative_eq!(plot.bounds.z.unwrap().max, 4.1);

        let mut plot = Plot::new(&vec![plt_series_colormesh], &PlotParameters::default());
        plot.define_axes_bounds();
        assert_relative_eq!(plot.bounds.x.unwrap().min, -0.1);
        assert_relative_eq!(plot.bounds.x.unwrap().max, 2.1);
        assert_relative_eq!(plot.bounds.y.unwrap().min, -0.1);
        assert_relative_eq!(plot.bounds.y.unwrap().max, 2.1);
        assert_relative_eq!(plot.bounds.z.unwrap().min, -0.2);
        assert_relative_eq!(plot.bounds.z.unwrap().max, 4.2);

        let mut plot = Plot::new(&vec![plt_series_surf_triangle], &PlotParameters::default());
        plot.define_axes_bounds();
        assert_relative_eq!(plot.bounds.x.unwrap().min, -0.1);
        assert_relative_eq!(plot.bounds.x.unwrap().max, 2.1);
        assert_relative_eq!(plot.bounds.y.unwrap().min, -0.1);
        assert_relative_eq!(plot.bounds.y.unwrap().max, 2.1);
        assert_relative_eq!(plot.bounds.z.unwrap().min, 1.9);
        assert_relative_eq!(plot.bounds.z.unwrap().max, 4.1);
        Ok(())
    }
    #[test]
    fn colorbar_new() {
        let colorbar = ColorBar::new(colorous::TURBO, "fancy label", LabelPos::Right);
        assert_eq!(format!("{:?}", colorbar.cmap), "Gradient(Turbo)".to_owned());
        assert_eq!(colorbar.label.label, "fancy label".to_owned());
        assert_eq!(colorbar.label.label_pos, LabelPos::Right);
    }
    #[test]
    fn colorbar_default() {
        let colorbar = ColorBar::default();
        assert_eq!(format!("{:?}", colorbar.cmap), "Gradient(Turbo)".to_owned());
        assert_eq!(colorbar.label.label, "".to_owned());
        assert_eq!(colorbar.label.label_pos, LabelPos::Right);
    }
    #[test]
    fn colorbar_set_label() {
        let mut colorbar = ColorBar::default();
        colorbar.set_label("labeltest");
        assert_eq!(colorbar.label.label, "labeltest".to_owned());
    }
    #[test]
    fn colorbar_set_pos() {
        let mut colorbar = ColorBar::default();
        colorbar.set_pos(LabelPos::Top);
        assert_eq!(colorbar.label.label_pos, LabelPos::Top);
    }
    #[test]
    fn labeldescription_new() {
        let l_desc = LabelDescription::new("test", LabelPos::Bottom);
        assert_eq!(l_desc.label_pos, LabelPos::Bottom);
        assert_eq!(l_desc.label, "test".to_owned());
    }
    #[test]
    fn cgradient_default() {
        let c_grad = CGradient::default();
        assert_eq!(
            format!("{:?}", c_grad.gradient),
            "Gradient(Turbo)".to_owned()
        );
    }
    #[test]
    fn cgradient_get_gradient() {
        let c_grad = CGradient::default();
        assert_eq!(
            format!("{:?}", c_grad.get_gradient()),
            "Gradient(Turbo)".to_owned()
        );
    }
    #[test]
    fn calc_pixel_margin_test() {
        let axlims = AxLims::new(1e-4, 2e-4).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 72);

        let axlims = AxLims::new(-2e-4, -1e-4).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);

        let axlims = AxLims::new(1e-3, 2e-3).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);

        let axlims = AxLims::new(-2e-3, -1e-3).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 98);

        let axlims = AxLims::new(1e-2, 2e-2).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);

        let axlims = AxLims::new(-2e-2, -1e-2).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 98);

        let axlims = AxLims::new(1e-1, 2e-1).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 72);

        let axlims = AxLims::new(-2e-1, -1e-1).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);

        let axlims = AxLims::new(1e-0, 2e-0).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 72);

        let axlims = AxLims::new(-2e-0, -1e-0).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);

        let axlims = AxLims::new(1e1, 2e1).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 72);

        let axlims = AxLims::new(-2e1, -1e1).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);

        let axlims = AxLims::new(1e2, 2e2).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 72);

        let axlims = AxLims::new(-2e2, -1e2).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);

        let axlims = AxLims::new(1e3, 2e3).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 72);

        let axlims = AxLims::new(-2e3, -1e3).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);

        let axlims = AxLims::new(1e4, 2e4).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 72);

        let axlims = AxLims::new(-2e4, -1e4).unwrap();
        assert!(PlotType::calc_pixel_margin(axlims) == 85);
    }

    #[test]
    fn create_plots_png_test() -> ReporterResult<()> {
        //define test data
        let x = DVector::from_vec(vec![0., -3., 20., 15.]);
        let y = DVector::from_vec(vec![10., -13., 25., 5.]);
        let z = linspace(4., 5., 4)?;
        let z_mat = x.clone() * y.clone().transpose();

        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z.clone()]);

        //define PlotData
        let plt_series_dim2 =
            PlotSeries::new(&PlotData::new_dim2(dat_2d)?, RGBAColor(0, 0, 0, 1.), None);
        let plt_series_colormesh = PlotSeries::new(
            &PlotData::new_colormesh(x.clone(), y.clone(), z_mat.clone())?,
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
        PlotType::Line2D(plt_params.clone()).plot(&vec![plt_series_dim2.clone()])?;
        PlotType::ColorMesh(plt_params.clone()).plot(&vec![plt_series_colormesh])?;
        PlotType::Scatter2D(plt_params.clone()).plot(&vec![plt_series_dim2])?;
        PlotType::TriangulatedSurface(plt_params.clone()).plot(&vec![plt_series_surf_triangle])?;
        Ok(())
    }
    #[test]
    fn create_plots_svg_test() -> ReporterResult<()> {
        //define test data
        let x = DVector::from_vec(vec![0., -3., 20., 15.]);
        let y = DVector::from_vec(vec![10., -13., 25., 5.]);
        let z = linspace(4., 5., 4)?;
        let z_mat = x.clone() * y.clone().transpose();

        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z.clone()]);

        //define PlotData
        let plt_series_dim2 =
            PlotSeries::new(&PlotData::new_dim2(dat_2d)?, RGBAColor(0, 0, 0, 1.), None);
        let plt_series_colormesh = PlotSeries::new(
            &PlotData::new_colormesh(x.clone(), y.clone(), z_mat.clone())?,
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
        plt_params
            .set(&PlotArgs::FDir(path.path().parent().unwrap().into()))?
            .set(&PlotArgs::Backend(PltBackEnd::SVG))?
            .set(&PlotArgs::FName("test.svg".into()))?;
        PlotType::Line2D(plt_params.clone()).plot(&vec![plt_series_dim2.clone()])?;
        PlotType::ColorMesh(plt_params.clone()).plot(&vec![plt_series_colormesh])?;
        PlotType::Scatter2D(plt_params.clone()).plot(&vec![plt_series_dim2])?;
        PlotType::TriangulatedSurface(plt_params.clone()).plot(&vec![plt_series_surf_triangle])?;
        Ok(())
    }
    #[test]
    fn create_plots_buffer_test() -> ReporterResult<()> {
        //define test data
        let x = DVector::from_vec(vec![0., -3., 20., 15.]);
        let y = DVector::from_vec(vec![10., -13., 25., 5.]);
        let z = linspace(4., 5., 4)?;
        let z_mat = x.clone() * y.clone().transpose();

        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z.clone()]);

        //define PlotData
        let plt_series_dim2 = PlotSeries::new(
            &PlotData::Dim2 { xy_data: dat_2d },
            RGBAColor(0, 0, 0, 1.),
            None,
        );
        let plt_series_colormesh = PlotSeries::new(
            &PlotData::ColorMesh {
                x_dat_n: x.clone(),
                y_dat_m: y.clone(),
                z_dat_nxm: z_mat.clone(),
            },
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
        plt_params
            .set(&PlotArgs::FDir(path.path().parent().unwrap().into()))?
            .set(&PlotArgs::Backend(PltBackEnd::Buf))?;
        PlotType::Line2D(plt_params.clone()).plot(&vec![plt_series_dim2.clone()])?;
        PlotType::ColorMesh(plt_params.clone()).plot(&vec![plt_series_colormesh])?;
        PlotType::Scatter2D(plt_params.clone()).plot(&vec![plt_series_dim2])?;
        PlotType::TriangulatedSurface(plt_params.clone()).plot(&vec![plt_series_surf_triangle])?;
        Ok(())
    }
    #[test]
    fn plot_data_constructors_validation() -> ReporterResult<()> {
        // Empty inputs must fail
        assert!(PlotData::new_dim2(MatrixXx2::zeros(0)).is_err());
        assert!(PlotData::new_dim3(MatrixXx3::zeros(0)).is_err());
        assert!(PlotData::new_multi_dim2(vec![]).is_err());
        assert!(PlotData::new_multi_dim3(vec![]).is_err());

        let x = DVector::from_vec(vec![0.0, 1.0, 2.0]);
        let y = DVector::from_vec(vec![0.0, 1.0]);
        assert!(
            PlotData::new_colormesh(DVector::zeros(0), y.clone(), DMatrix::zeros(2, 0)).is_err()
        );
        assert!(
            PlotData::new_colormesh(x.clone(), DVector::zeros(0), DMatrix::zeros(0, 3)).is_err()
        );
        assert!(PlotData::new_colormesh(x.clone(), y.clone(), DMatrix::zeros(0, 0)).is_err());
        // Mismatched shape: z must be (y.len(), x.len()) = (2, 3)
        assert!(PlotData::new_colormesh(x.clone(), y.clone(), DMatrix::zeros(3, 2)).is_err());
        assert!(PlotData::new_colormesh(x, y, DMatrix::zeros(2, 3)).is_ok());

        // TriangulatedSurface validation
        assert!(PlotData::new_triangulatedsurface(&MatrixXx3::zeros(0), None, None).is_err());
        let xyz = MatrixXx3::from_row_slice(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        // Out-of-bounds vertex index (3 >= 3 points)
        let bad_idx = MatrixXx3::from_row_slice(&[0, 1, 3]);
        assert!(PlotData::new_triangulatedsurface(&xyz, Some(&bad_idx), None).is_err());
        // Mismatched normals row count
        let good_idx = MatrixXx3::from_row_slice(&[0, 1, 2]);
        let bad_normals = MatrixXx3::zeros(2);
        assert!(
            PlotData::new_triangulatedsurface(&xyz, Some(&good_idx), Some(&bad_normals)).is_err()
        );
        // Valid explicit indices without normals computes unit normal along +z
        let surf = PlotData::new_triangulatedsurface(&xyz, Some(&good_idx), None)?;
        if let PlotData::TriangulatedSurface {
            triangle_face_normals,
            ..
        } = surf
        {
            assert_relative_eq!(triangle_face_normals[(0, 0)], 0.0);
            assert_relative_eq!(triangle_face_normals[(0, 1)], 0.0);
            assert_relative_eq!(triangle_face_normals[(0, 2)], 1.0);
        }
        Ok(())
    }

    #[test]
    fn multi_dim_axes_min_max_values() -> ReporterResult<()> {
        let m2_a = MatrixXx2::from_row_slice(&[-2.0, 10.0, 3.0, 5.0]);
        let m2_b = MatrixXx2::from_row_slice(&[1.0, -4.0, 8.0, 12.0]);
        let multi2 = PlotData::new_multi_dim2(vec![m2_a, m2_b])?;
        let bounds2 = multi2.get_axes_min_max_values();
        assert_eq!(bounds2.len(), 2);
        assert_relative_eq!(bounds2[0].unwrap().0, -2.0);
        assert_relative_eq!(bounds2[0].unwrap().1, 8.0);
        assert_relative_eq!(bounds2[1].unwrap().0, -4.0);
        assert_relative_eq!(bounds2[1].unwrap().1, 12.0);

        let m3_a = MatrixXx3::from_row_slice(&[0.0, 1.0, -5.0, 2.0, 3.0, 4.0]);
        let m3_b = MatrixXx3::from_row_slice(&[-1.0, 6.0, 2.0, 5.0, 0.0, 9.0]);
        let multi3 = PlotData::new_multi_dim3(vec![m3_a, m3_b])?;
        let bounds3 = multi3.get_axes_min_max_values();
        assert_eq!(bounds3.len(), 3);
        assert_relative_eq!(bounds3[0].unwrap().0, -1.0);
        assert_relative_eq!(bounds3[0].unwrap().1, 5.0);
        assert_relative_eq!(bounds3[1].unwrap().0, 0.0);
        assert_relative_eq!(bounds3[1].unwrap().1, 6.0);
        assert_relative_eq!(bounds3[2].unwrap().0, -5.0);
        assert_relative_eq!(bounds3[2].unwrap().1, 9.0);
        Ok(())
    }

    #[test]
    fn plot_auto_size_and_axis_equal() -> ReporterResult<()> {
        // Wide data (x range 10, y range 2) adjusts plot_height
        let mut params = PlotParameters::default();
        params
            .set(&PlotArgs::XLim(AxLims::new(0.0, 10.0)))?
            .set(&PlotArgs::YLim(AxLims::new(0.0, 2.0)))?
            .set(&PlotArgs::PlotSize((1000, 1000)))?;
        let mut wide_plot = Plot::from(&params);
        wide_plot.auto_size();
        assert_eq!(wide_plot.fig_size.0, 1000);
        assert!(wide_plot.fig_size.1 < 1000 && wide_plot.fig_size.1 >= 300);

        // Tall data (x range 2, y range 10) adjusts plot_width
        params
            .set(&PlotArgs::XLim(AxLims::new(0.0, 2.0)))?
            .set(&PlotArgs::YLim(AxLims::new(0.0, 10.0)))?
            .set(&PlotArgs::PlotSize((1000, 1000)))?;
        let mut tall_plot = Plot::from(&params);
        tall_plot.auto_size();
        assert!(tall_plot.fig_size.0 < 1000 && tall_plot.fig_size.0 >= 300);
        assert_eq!(tall_plot.fig_size.1, 1000);

        // Extreme aspect ratio (> 10x) leaves axes unequal to prevent distortion
        params
            .set(&PlotArgs::XLim(AxLims::new(0.0, 100.0)))?
            .set(&PlotArgs::YLim(AxLims::new(0.0, 1.0)))?;
        let mut distorted_plot = Plot::from(&params);
        distorted_plot.set_xy_axes_ranges_equal();
        assert_relative_eq!(distorted_plot.bounds.get_x_range().unwrap(), 100.0);
        assert_relative_eq!(distorted_plot.bounds.get_y_range().unwrap(), 1.0);
        Ok(())
    }

    #[test]
    fn create_histogram_and_multiline_plots_buffer() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        plt_params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;

        // Histogram2D with legend
        let hist_mat = MatrixXx2::from_row_slice(&[400.0, 0.2, 410.0, 0.9, 420.0, 0.4]);
        let hist_series = PlotSeries::new(
            &PlotData::new_dim2(hist_mat)?,
            RGBAColor(200, 0, 0, 1.0),
            Some("Spectrum".into()),
        );
        let hist_img = PlotType::Histogram2D(plt_params.clone()).plot(&vec![hist_series])?;
        assert!(hist_img.is_some());

        // MultiLine2D with > 5 series and ZLim triggers colorbar split
        let mut multi_params = plt_params;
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
        let multi_img = PlotType::MultiLine2D(multi_params).plot(&series_vec)?;
        assert!(multi_img.is_some());
        Ok(())
    }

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
    #[test]
    fn tick_formatter_and_pixel_margin_handle_zero_and_nonfinite() {
        let fmt_zero = PlotType::tick_formatter(0.0..0.0);
        assert_eq!(fmt_zero(&0.0), "0.00");

        let fmt_inf = PlotType::tick_formatter(0.0..f64::INFINITY);
        assert_eq!(fmt_inf(&1.5), "1.50");

        let zero_bounds = AxLims { min: 0.0, max: 0.0 };
        assert_eq!(PlotType::calc_pixel_margin(zero_bounds), 72);

        let nan_bounds = AxLims {
            min: f64::NAN,
            max: f64::NAN,
        };
        assert_eq!(PlotType::calc_pixel_margin(nan_bounds), 72);
    }

    #[test]
    fn colormesh_single_point_and_constant_z_do_not_panic() -> ReporterResult<()> {
        let x = DVector::from_vec(vec![2.0]);
        let y = DVector::from_vec(vec![3.0]);
        let z = DMatrix::from_element(1, 1, 5.0);

        let series = PlotSeries::new(
            &PlotData::new_colormesh(x, y, z)?,
            RGBAColor(0, 0, 0, 1.0),
            None,
        );
        let mut params = PlotParameters::default();
        params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;

        let img = PlotType::ColorMesh(params).plot(&[series])?;
        assert!(img.is_some());
        assert!(PlotType::grid_axis_bounds(&DVector::zeros(0)).is_err());
        Ok(())
    }

    #[test]
    fn plotting_empty_series_and_empty_histogram_do_not_panic() -> ReporterResult<()> {
        let mut params = PlotParameters::default();
        params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;

        // Without explicit XLim/YLim, an empty series slice returns a clean error instead of panicking
        assert!(PlotType::Line2D(params.clone()).plot(&[]).is_err());
        assert!(PlotType::Histogram2D(params.clone()).plot(&[]).is_err());
        assert!(PlotType::Scatter2D(params.clone()).plot(&[]).is_err());
        assert!(PlotType::MultiLine2D(params.clone()).plot(&[]).is_err());

        // With explicit bounds, empty series and 0-point Histogram2D render cleanly
        params
            .set(&PlotArgs::XLim(AxLims::new(0.0, 1.0)))?
            .set(&PlotArgs::YLim(AxLims::new(0.0, 1.0)))?;

        assert!(PlotType::Line2D(params.clone()).plot(&[])?.is_some());
        assert!(PlotType::Scatter2D(params.clone()).plot(&[])?.is_some());
        assert!(PlotType::MultiLine2D(params.clone()).plot(&[])?.is_some());

        let empty_series = PlotSeries::new(
            &PlotData::Dim2 {
                xy_data: MatrixXx2::zeros(0),
            },
            RGBAColor(0, 0, 0, 1.0),
            Some("empty".into()),
        );
        assert!(
            PlotType::Histogram2D(params)
                .plot(&[empty_series])?
                .is_some()
        );
        Ok(())
    }
}
