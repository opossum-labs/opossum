//! [`Plottable`] implementation for [`SpotDiagramData`].

use super::super::{
    AxLims, AxisScaling, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries, PlotSizing,
    PlotType, Plottable,
};
use crate::ReporterResult;
use nalgebra::{DVector, MatrixXx2};
use opossum_core::{
    nodes::SpotDiagramData,
    utils::unit_format::{
        get_exponent_for_base_unit_in_e3_steps, get_prefix_for_base_unit,
        get_unit_value_as_length_with_format_by_exponent,
    },
};
use plotters::style::RGBAColor;
use uom::si::length::{meter, nanometer};

impl Plottable for SpotDiagramData {
    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        plt_params
            .set(&PlotArgs::XLabel("x position (m)".into()))?
            .set(&PlotArgs::YLabel("y position (m)".into()))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Equal))?
            .set(&PlotArgs::PlotAutoSize(PlotSizing::Auto))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::Scatter2D(plt_params.clone())
    }

    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        if self.is_empty() {
            return Ok(None);
        }
        let num_series = self.series.len();
        let use_colorbar = if num_series > 5 {
            plt_type.set_plot_param(&PlotArgs::CBarLabel("wavelength (nm)".into()))?;
            plt_type.set_plot_param(&PlotArgs::PlotSize((970, 800)))?;
            plt_type.set_plot_param(&PlotArgs::ZLim(AxLims::new(
                self.series[0].wavelength.get::<nanometer>(),
                self.series[num_series - 1].wavelength.get::<nanometer>(),
            )))?;
            true
        } else {
            false
        };
        let color_grad = colorous::TURBO;
        let wvl_span =
            (self.series[num_series - 1].wavelength - self.series[0].wavelength).get::<nanometer>();
        let wvl_range = if num_series <= 1 || wvl_span.abs() < f64::EPSILON {
            1.0
        } else {
            wvl_span * 2.0
        };
        let mut x_max = f64::NEG_INFINITY;
        let mut y_max = f64::NEG_INFINITY;
        for s in &self.series {
            for &(x, y) in &s.spots {
                x_max = x_max.max(x.get::<meter>().abs());
                y_max = y_max.max(y.get::<meter>().abs());
            }
        }
        let min_window = self.series[0].wavelength.get::<meter>() / 2.0;
        x_max = x_max.max(min_window);
        y_max = y_max.max(min_window);
        let x_exponent = get_exponent_for_base_unit_in_e3_steps(x_max);
        let y_exponent = get_exponent_for_base_unit_in_e3_steps(y_max);
        let x_prefix = get_prefix_for_base_unit(x_max);
        let y_prefix = get_prefix_for_base_unit(y_max);
        plt_type.set_plot_param(&PlotArgs::XLabel(format!("x in {x_prefix}m")))?;
        plt_type.set_plot_param(&PlotArgs::YLabel(format!("y in {y_prefix}m")))?;
        let mut plt_series = Vec::<PlotSeries>::with_capacity(num_series);
        for s in &self.series {
            if s.spots.is_empty() {
                continue;
            }
            let grad_val =
                0.42 + (s.wavelength - self.series[0].wavelength).get::<nanometer>() / wvl_range;
            let rgbcolor = color_grad.eval_continuous(grad_val);
            let x_vals: Vec<f64> = s
                .spots
                .iter()
                .map(|(x, _)| get_unit_value_as_length_with_format_by_exponent(*x, x_exponent))
                .collect();
            let y_vals: Vec<f64> = s
                .spots
                .iter()
                .map(|(_, y)| get_unit_value_as_length_with_format_by_exponent(*y, y_exponent))
                .collect();
            let data = PlotData::Dim2 {
                xy_data: MatrixXx2::from_columns(&[
                    DVector::from_vec(x_vals),
                    DVector::from_vec(y_vals),
                ]),
            };
            let series_label = if legend_mode == LegendMode::Show && !use_colorbar {
                Some(format!("{:.1} nm", s.wavelength.get::<nanometer>()))
            } else {
                None
            };
            plt_series.push(PlotSeries::new(
                &data,
                RGBAColor(rgbcolor.r, rgbcolor.g, rgbcolor.b, 1.0),
                series_label,
            ));
        }
        x_max *= f64::powi(10.0, -x_exponent);
        y_max *= f64::powi(10.0, -y_exponent);
        plt_type.set_plot_param(&PlotArgs::XLim(AxLims::new(-x_max * 1.1, 1.1 * x_max)))?;
        plt_type.set_plot_param(&PlotArgs::YLim(AxLims::new(-y_max * 1.1, 1.1 * y_max)))?;
        match plt_type {
            PlotType::Scatter2D(_) => Ok(Some(plt_series)),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::PltBackEnd;
    use std::path::Path;

    #[test]
    fn empty_spot_diagram_returns_none() -> ReporterResult<()> {
        let empty_spot = SpotDiagramData::default();
        assert!(
            empty_spot
                .to_plot(Path::new("."), "spot_empty", PltBackEnd::Buf)?
                .is_none()
        );
        Ok(())
    }
}
