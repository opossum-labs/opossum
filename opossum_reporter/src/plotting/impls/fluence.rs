//! [`Plottable`] implementation for [`FluenceData`].

use super::super::{
    AxisScaling, BoundsMargin, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries,
    PlotSizing, PlotType, Plottable,
};
use crate::ReporterResult;
use nalgebra::DMatrix;
use opossum_core::nodes::fluence_detector::fluence_data::FluenceData;
use plotters::style::RGBAColor;
use uom::si::{length::millimeter, radiant_exposure::joule_per_square_centimeter};

impl Plottable for FluenceData {
    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        plt_params
            .set(&PlotArgs::XLabel("x position (mm)".into()))?
            .set(&PlotArgs::YLabel("y position (mm)".into()))?
            .set(&PlotArgs::CBarLabel("fluence (J/cm²)".into()))?
            .set(&PlotArgs::PlotSize((800, 800)))?
            .set(&PlotArgs::ExpandBounds(BoundsMargin::Exact))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Equal))?
            .set(&PlotArgs::PlotAutoSize(PlotSizing::Auto))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::ColorMesh(plt_params.clone())
    }

    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let (nrows, ncols) = self.interp_distribution().shape();
        match plt_type {
            PlotType::ColorMesh(_) => {
                let (x, y) = self.grid().points();
                let plt_data = PlotData::ColorMesh {
                    x_dat_n: x.map(|x| x.get::<millimeter>()),
                    y_dat_m: y.map(|y| y.get::<millimeter>()),
                    z_dat_nxm: DMatrix::from_iterator(
                        nrows,
                        ncols,
                        self.interp_distribution()
                            .iter()
                            .map(uom::si::f64::RadiantExposure::get::<joule_per_square_centimeter>),
                    ),
                };
                let plt_series = PlotSeries::new(&plt_data, RGBAColor(255, 0, 0, 1.), None);
                Ok(Some(vec![plt_series]))
            }
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::PltBackEnd;
    use opossum_core::{
        distributions::position::Hexapolar, joule, light::Rays, millimeter, nanometer,
        utils::geom_transformation::Isometry,
    };
    use std::path::Path;

    #[test]
    fn fluence_plottable_renders_buffer() -> ReporterResult<()> {
        let mut rays = Rays::new_uniform_collimated(
            nanometer!(1053.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(5.0), 3)?,
        )?;
        rays.attach_mesh()?;
        let fluence = rays.calc_fluence_at_position(&Isometry::identity())?;
        assert!(
            fluence
                .to_plot(Path::new("."), "fluence", PltBackEnd::Buf)?
                .is_some()
        );
        Ok(())
    }
}
