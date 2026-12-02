//! [`Plottable`] implementation for [`Spectrum`].

use super::super::{
    AxisScaling, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries, PlotType, Plottable,
};
use crate::ReporterResult;
use nalgebra::MatrixXx2;
use opossum_core::light::Spectrum;
use plotters::style::RGBAColor;

impl Plottable for Spectrum {
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let data = self.data();
        let mut spec_mat = MatrixXx2::zeros(data.len());
        for (i, s) in data.iter().enumerate() {
            spec_mat[(i, 0)] = s.0 * 1000.0;
            spec_mat[(i, 1)] = s.1;
        }
        match plt_type {
            PlotType::Line2D(_) | PlotType::Scatter2D(_) | PlotType::Histogram2D(_) => {
                let plt_series = PlotSeries::new(
                    &PlotData::Dim2 { xy_data: spec_mat },
                    RGBAColor(255, 0, 0, 1.),
                    None,
                );
                Ok(Some(vec![plt_series]))
            }
            _ => Ok(None),
        }
    }

    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        plt_params
            .set(&PlotArgs::XLabel("wavelength in nm".into()))?
            .set(&PlotArgs::YLabel("spectrum in arb. units".into()))?
            .set(&PlotArgs::PlotSize((1200, 800)))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Independent))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::Histogram2D(plt_params.clone())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::PltBackEnd;
    use opossum_core::nanometer;
    use std::path::Path;

    #[test]
    fn spectrum_plottable_renders_buffer() -> ReporterResult<()> {
        let mut spec = Spectrum::new(nanometer!(500.0)..nanometer!(520.0), nanometer!(1.0))?;
        spec.add_lorentzian_peak(nanometer!(510.0), nanometer!(2.0), 1.0)?;
        let img = spec.to_plot(Path::new("."), "unused", PltBackEnd::Buf)?;
        assert!(img.is_some());
        Ok(())
    }
}
