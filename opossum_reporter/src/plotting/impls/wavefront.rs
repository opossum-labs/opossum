//! [`Plottable`] implementation for [`WaveFrontMap`].

use super::super::{
    AxLims, AxisScaling, BoundsMargin, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries,
    PlotSizing, PlotType, Plottable,
};
use crate::ReporterResult;
use nalgebra::{DVector, DVectorView, MatrixXx2, MatrixXx3};
use opossum_core::{
    nodes::WaveFrontMap,
    utils::griddata::{create_linspace_axes, grid_interpolate_3d_scatter_data},
};
use plotters::style::RGBAColor;

impl Plottable for WaveFrontMap {
    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        let min_x = self.x().iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let max_x = self.x().iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let range_x = max_x - min_x;
        let min_y = self.y().iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let max_y = self.y().iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let range_y = max_y - min_y;
        let eps = 1e-12;
        if range_x > eps && range_y > eps {
            plt_params
                .set(&PlotArgs::XLabel("x position in mm".into()))?
                .set(&PlotArgs::YLabel("y position in mm".into()))?
                .set(&PlotArgs::CBarLabel("wavefront error in λ".into()))?
                .set(&PlotArgs::ExpandBounds(BoundsMargin::Exact))?
                .set(&PlotArgs::AxisEqual(AxisScaling::Equal))?
                .set(&PlotArgs::PlotAutoSize(PlotSizing::Auto))?;
        } else if range_x > eps {
            plt_params
                .set(&PlotArgs::XLabel("x position in mm".into()))?
                .set(&PlotArgs::YLabel("wavefront error in λ".into()))?
                .set(&PlotArgs::PlotSize((1200, 800)))?
                .set(&PlotArgs::AxisEqual(AxisScaling::Independent))?;
        } else if range_y > eps {
            plt_params
                .set(&PlotArgs::XLabel("y position in mm".into()))?
                .set(&PlotArgs::YLabel("wavefront error in λ".into()))?
                .set(&PlotArgs::PlotSize((1200, 800)))?
                .set(&PlotArgs::AxisEqual(AxisScaling::Independent))?;
        }
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        let min_x = self.x().iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let max_x = self.x().iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let range_x = max_x - min_x;
        let min_y = self.y().iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let max_y = self.y().iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let range_y = max_y - min_y;
        let eps = 1e-12;
        if range_x > eps && range_y > eps {
            let mut plt_type = PlotType::ColorMesh(plt_params.clone());
            let legend_mode = plt_params.get_legend_mode();
            if let Some(plt_series) = &self
                .get_plot_series(&mut plt_type, legend_mode)
                .unwrap_or(None)
                && !plt_series.is_empty()
            {
                let ranges = plt_series[0].define_data_based_axes_bounds(BoundsMargin::Exact);
                let z_bounds = ranges
                    .get_z_bounds()
                    .unwrap_or_else(|| AxLims::new(-0.5e-3, 0.5e-3).unwrap());
                if z_bounds.min > -1e-3 && z_bounds.max < 1e-3 {
                    _ = plt_type.set_plot_param(&PlotArgs::ZLim(Some(AxLims {
                        min: -1e-3,
                        max: 1e-3,
                    })));
                }
            }
            plt_type
        } else {
            PlotType::Line2D(plt_params.clone())
        }
    }

    fn get_plot_series(
        &self,
        _plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let min_x = self.x().iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let max_x = self.x().iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let range_x = max_x - min_x;
        let min_y = self.y().iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let max_y = self.y().iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        let range_y = max_y - min_y;
        let eps = 1e-12;
        if range_x <= eps && range_y <= eps {
            log::warn!("Wavefront data has zero dimension in X and Y. Cannot plot.");
            return Ok(None);
        }
        if range_x <= eps || range_y <= eps {
            let mut data: Vec<(f64, f64)> = if range_x > eps {
                self.x()
                    .iter()
                    .zip(self.opd().iter())
                    .map(|(&x, &z)| (x, z))
                    .collect()
            } else {
                self.y()
                    .iter()
                    .zip(self.opd().iter())
                    .map(|(&y, &z)| (y, z))
                    .collect()
            };
            data.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let mut mat = MatrixXx2::zeros(data.len());
            for (i, (coord, val)) in data.iter().enumerate() {
                mat[(i, 0)] = *coord;
                mat[(i, 1)] = *val;
            }
            let plt_series = PlotSeries::new(
                &PlotData::Dim2 { xy_data: mat },
                RGBAColor(255, 0, 0, 1.),
                None,
            );
            return Ok(Some(vec![plt_series]));
        }
        if let (Ok((x_interp, _)), Ok((y_interp, _))) = (
            create_linspace_axes(
                DVectorView::from(&DVector::from_vec(self.x().to_vec())),
                100,
            ),
            create_linspace_axes(
                DVectorView::from(&DVector::from_vec(self.y().to_vec())),
                100,
            ),
        ) {
            let scattered_data = MatrixXx3::from_columns(&[
                DVector::from_vec(self.x().to_vec()),
                DVector::from_vec(self.y().to_vec()),
                DVector::from_vec(self.opd().to_vec()),
            ]);
            if let Ok((interp_dat, _)) =
                grid_interpolate_3d_scatter_data(&scattered_data, &x_interp, &y_interp)
            {
                let plt_data = PlotData::ColorMesh {
                    x_dat_n: x_interp,
                    y_dat_m: y_interp,
                    z_dat_nxm: interp_dat,
                };
                let plt_series = PlotSeries::new(&plt_data, RGBAColor(255, 0, 0, 1.), None);
                Ok(Some(vec![plt_series]))
            } else {
                log::warn!(
                    "Could not create interpolated wavefront map for plotting! Returning no plot data."
                );
                Ok(None)
            }
        } else {
            log::warn!("Could not create axes from provided data! Returning no plot data.");
            Ok(None)
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::PltBackEnd;
    use opossum_core::nanometer;
    use std::path::Path;

    #[test]
    fn wavefront_map_plottable_0d_1d_and_2d() -> ReporterResult<()> {
        let wf_empty = WaveFrontMap::default();
        assert!(
            wf_empty
                .to_plot(Path::new("."), "wf0", PltBackEnd::Buf)?
                .is_none()
        );

        let wf_1d_x = WaveFrontMap::new(
            &MatrixXx3::from_row_slice(&[-1.0, 0.0, 0.1, 0.0, 0.0, 0.0, 1.0, 0.0, 0.1]),
            nanometer!(1000.0),
        )?;
        let mut params_1d = PlotParameters::default();
        wf_1d_x.add_plot_specific_params(&mut params_1d)?;
        assert!(matches!(
            wf_1d_x.get_plot_type(&params_1d),
            PlotType::Line2D(_)
        ));
        assert!(
            wf_1d_x
                .to_plot(Path::new("."), "wf1x", PltBackEnd::Buf)?
                .is_some()
        );

        let wf_1d_y = WaveFrontMap::new(
            &MatrixXx3::from_row_slice(&[0.0, -1.0, 0.2, 0.0, 0.0, 0.0, 0.0, 1.0, -0.2]),
            nanometer!(1000.0),
        )?;
        assert!(
            wf_1d_y
                .to_plot(Path::new("."), "wf1y", PltBackEnd::Buf)?
                .is_some()
        );

        let wf_2d = WaveFrontMap::new(
            &MatrixXx3::from_row_slice(&[
                -1.0, -1.0, 0.0, 1.0, -1.0, 1e-4, -1.0, 1.0, -1e-4, 1.0, 1.0, 0.0,
            ]),
            nanometer!(1000.0),
        )?;
        let mut params_2d = PlotParameters::default();
        wf_2d.add_plot_specific_params(&mut params_2d)?;
        assert!(matches!(
            wf_2d.get_plot_type(&params_2d),
            PlotType::ColorMesh(_)
        ));
        assert!(
            wf_2d
                .to_plot(Path::new("."), "wf2d", PltBackEnd::Buf)?
                .is_some()
        );
        Ok(())
    }
}
