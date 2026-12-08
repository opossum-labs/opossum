//! [`Plottable`] implementations for [`RayPositionHistories`] and [`GhostFocusHistory`].

use super::super::{
    AxLims, AxisScaling, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries, PlotSizing,
    PlotType, Plottable,
};
use crate::{ReporterError, ReporterResult};
use nalgebra::{MatrixXx2, Vector3};
use opossum_core::{
    analyzers::ghostfocus::GhostFocusHistory,
    nodes::ray_propagation_visualizer::RayPositionHistories,
};
use plotters::style::RGBAColor;
use uom::si::length::{millimeter, nanometer};

/// Returns the labels of the horizontal and the vertical axis of a ray plot, so that the plot names
/// the coordinates it shows.
///
/// # Arguments
/// * `view_direction` - the direction the plot is seen along.
///
/// # Returns
/// The labels, without a coordinate if the plot is seen along none of the coordinate axes.
fn axis_labels(view_direction: Option<Vector3<f64>>) -> (String, String) {
    let seen_along = |axis: Vector3<f64>| {
        view_direction
            .is_some_and(|direction| direction.normalize().cross(&axis).norm() < f64::EPSILON)
    };
    let (horizontal, vertical) = if seen_along(Vector3::x()) {
        (" (z axis)", " (y axis)")
    } else if seen_along(Vector3::y()) {
        (" (z axis)", " (x axis)")
    } else if seen_along(Vector3::z()) {
        (" (x axis)", " (y axis)")
    } else {
        ("", "")
    };
    (
        format!("position in mm{horizontal}"),
        format!("position in mm{vertical}"),
    )
}

impl Plottable for RayPositionHistories {
    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        let num_series = self.rays_pos_history.len();
        let legend_mode = if num_series > 1 && num_series <= 5 {
            LegendMode::Show
        } else {
            LegendMode::Hide
        };
        let (x_label, y_label) = axis_labels(self.plot_view_direction);
        plt_params
            .set(&PlotArgs::XLabel(x_label))?
            .set(&PlotArgs::YLabel(y_label))?
            .set(&PlotArgs::PlotSize((1200, 1200)))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Equal))?
            .set(&PlotArgs::PlotAutoSize(PlotSizing::Auto))?
            .set(&PlotArgs::Legend(legend_mode))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::MultiLine2D(plt_params.clone())
    }

    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        if self.rays_pos_history.is_empty() {
            return Ok(None);
        }
        let num_series = self.rays_pos_history.len();
        let mut sorted_indices: Vec<usize> = (0..num_series).collect();
        sorted_indices.sort_by(|&a, &b| {
            self.rays_pos_history[a]
                .get_center_wavelength()
                .partial_cmp(self.rays_pos_history[b].get_center_wavelength())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let min_wvl = self.rays_pos_history[sorted_indices[0]]
            .get_center_wavelength()
            .get::<nanometer>();
        let max_wvl = self.rays_pos_history[sorted_indices[num_series - 1]]
            .get_center_wavelength()
            .get::<nanometer>();
        let wvl_span = max_wvl - min_wvl;
        let use_colorbar = if num_series > 5 {
            plt_type.set_plot_param(&PlotArgs::CBarLabel("wavelength (nm)".into()))?;
            plt_type.set_plot_param(&PlotArgs::PlotSize((1370, 1200)))?;
            let z_lim = if wvl_span.abs() < f64::EPSILON {
                AxLims::new(min_wvl - 0.5, max_wvl + 0.5)
            } else {
                AxLims::new(min_wvl, max_wvl)
            };
            plt_type.set_plot_param(&PlotArgs::ZLim(z_lim))?;
            plt_type.set_plot_param(&PlotArgs::Legend(LegendMode::Hide))?;
            true
        } else {
            false
        };
        let color_grad = colorous::TURBO;
        let wvl_range = if num_series <= 1 || wvl_span.abs() < f64::EPSILON {
            1.0
        } else {
            wvl_span * 2.0
        };
        let Some(plot_view_direction) = self.plot_view_direction else {
            return Err(ReporterError::Plot(
                "cannot get plot series for raypropagationvisualizer, plot_view_direction not defined".into(),
            ));
        };
        let mut plt_series = Vec::<PlotSeries>::with_capacity(num_series);
        for &idx in &sorted_indices {
            let ray_pos_hist = &self.rays_pos_history[idx];
            let wvl = ray_pos_hist.get_center_wavelength().get::<nanometer>();
            let grad_val = 0.42 + (wvl - min_wvl) / wvl_range;
            let rgbcolor = color_grad.eval_continuous(grad_val);
            let projected_positions = ray_pos_hist.project_to_plane(plot_view_direction)?;
            let mut proj_pos_mm = Vec::<MatrixXx2<f64>>::with_capacity(projected_positions.len());
            for ray_pos in &projected_positions {
                proj_pos_mm.push(MatrixXx2::from_vec(
                    ray_pos
                        .iter()
                        .map(uom::si::f64::Length::get::<millimeter>)
                        .collect::<Vec<f64>>(),
                ));
            }
            let plt_data = PlotData::MultiDim2 {
                vec_of_xy_data: proj_pos_mm,
            };
            let series_label = if legend_mode == LegendMode::Show && !use_colorbar && num_series > 1
            {
                Some(format!("{wvl:.1} nm"))
            } else {
                None
            };
            plt_series.push(PlotSeries::new(
                &plt_data,
                RGBAColor(rgbcolor.r, rgbcolor.g, rgbcolor.b, self.ray_transparency),
                series_label,
            ));
        }
        match plt_type {
            PlotType::MultiLine2D(_) => Ok(Some(plt_series)),
            _ => Ok(None),
        }
    }
}

impl Plottable for GhostFocusHistory {
    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        let (x_label, y_label) = axis_labels(self.plot_view_direction);
        plt_params
            .set(&PlotArgs::XLabel(x_label))?
            .set(&PlotArgs::YLabel(y_label))?
            .set(&PlotArgs::PlotSize((1200, 1200)))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Equal))?
            .set(&PlotArgs::PlotAutoSize(PlotSizing::Auto))?
            .set(&PlotArgs::Legend(LegendMode::Show))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::MultiLine2D(plt_params.clone())
    }

    fn get_plot_series(
        &self,
        _plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        if self.rays_pos_history.is_empty() {
            return Ok(None);
        }
        let Some(plot_view_direction) = self.plot_view_direction else {
            return Err(ReporterError::Plot(
                "cannot get plot series for raypropagationvisualizer, plot_view_direction not defined".into(),
            ));
        };
        let projected_positions = self.project_to_plane(plot_view_direction)?;
        let mut plt_series = Vec::<PlotSeries>::with_capacity(projected_positions.len());
        for (i, bounce_positions) in projected_positions.iter().enumerate() {
            let mut proj_pos_mm = Vec::<MatrixXx2<f64>>::with_capacity(projected_positions.len());
            for rays_in_bounce in bounce_positions {
                for ray_pos in rays_in_bounce {
                    proj_pos_mm.push(MatrixXx2::from_vec(
                        ray_pos
                            .iter()
                            .map(uom::si::f64::Length::get::<millimeter>)
                            .collect::<Vec<f64>>(),
                    ));
                }
            }
            let gradient = colorous::TURBO;
            let c = if projected_positions.len() > 10 {
                gradient.eval_rational(i, projected_positions.len())
            } else {
                colorous::CATEGORY10[i]
            };
            let plt_data = PlotData::MultiDim2 {
                vec_of_xy_data: proj_pos_mm,
            };
            let series_label = format!("Bounce: {i}");
            plt_series.push(PlotSeries::new(
                &plt_data,
                RGBAColor(c.r, c.g, c.b, 0.6),
                Some(series_label),
            ));
        }
        Ok(Some(plt_series))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::PltBackEnd;
    use nalgebra::MatrixXx3;
    use opossum_core::{
        millimeter, nanometer, nodes::ray_propagation_visualizer::RayPositionHistorySpectrum,
    };
    use std::path::Path;

    #[test]
    fn ray_and_ghost_focus_histories_validation() -> ReporterResult<()> {
        let empty_ray_hist = RayPositionHistories {
            rays_pos_history: vec![],
            plot_view_direction: None,
            ray_transparency: 1.0,
        };
        assert!(
            empty_ray_hist
                .to_plot(Path::new("."), "rh_empty", PltBackEnd::Buf)?
                .is_none()
        );
        let empty_ghost = GhostFocusHistory::default();
        assert!(
            empty_ghost
                .to_plot(Path::new("."), "gh_empty", PltBackEnd::Buf)?
                .is_none()
        );

        let ray_line = MatrixXx3::from_row_slice(&[
            millimeter!(0.0),
            millimeter!(0.0),
            millimeter!(0.0),
            millimeter!(0.0),
            millimeter!(1.0),
            millimeter!(10.0),
        ]);
        let hist =
            RayPositionHistorySpectrum::new(vec![ray_line], nanometer!(1000.0), nanometer!(1.0))?;
        let missing_dir = RayPositionHistories {
            rays_pos_history: vec![hist],
            plot_view_direction: None,
            ray_transparency: 0.5,
        };
        assert!(
            missing_dir
                .to_plot(Path::new("."), "rh_err", PltBackEnd::Buf)
                .is_err()
        );

        let valid_dir = RayPositionHistories {
            plot_view_direction: Some(Vector3::new(1.0, 0.0, 0.0)),
            ..missing_dir
        };
        assert!(
            valid_dir
                .to_plot(Path::new("."), "rh_ok", PltBackEnd::Buf)?
                .is_some()
        );
        Ok(())
    }
    /// Both ray plots label their axes after the coordinates seen from the view direction. Seen
    /// along none of the coordinate axes, they name none.
    #[test]
    fn the_axes_are_labeled_after_the_coordinates_shown() -> ReporterResult<()> {
        let along = |axis: &str| format!("position in mm ({axis} axis)");
        for (view_direction, x_label, y_label) in [
            (Vector3::x(), along("z"), along("y")),
            (2.0 * Vector3::y(), along("z"), along("x")),
            (Vector3::z(), along("x"), along("y")),
            (
                Vector3::new(1.0, 1.0, 0.0),
                "position in mm".into(),
                "position in mm".into(),
            ),
        ] {
            let rays = RayPositionHistories {
                rays_pos_history: vec![],
                plot_view_direction: Some(view_direction),
                ray_transparency: 1.0,
            };
            let ghosts = GhostFocusHistory {
                plot_view_direction: Some(view_direction),
                ..Default::default()
            };
            for plot in [&rays as &dyn Plottable, &ghosts] {
                let mut params = PlotParameters::default();
                plot.add_plot_specific_params(&mut params)?;
                assert_eq!(params.get_x_label(), x_label);
                assert_eq!(params.get_y_label(), y_label);
            }
        }
        Ok(())
    }
}
