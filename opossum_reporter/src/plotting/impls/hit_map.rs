//! [`Plottable`] implementation for [`HitMap`].

use super::super::{
    AxLims, AxisScaling, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries, PlotSizing,
    PlotType, Plottable,
};
use crate::ReporterResult;
use nalgebra::{DVector, MatrixXx2, Point2};
use opossum_core::{
    core_optics::hit_map::{HitMap, rays_hit_map::HitPoint},
    utils::unit_format::{
        get_exponent_for_base_unit_in_e3_steps, get_prefix_for_base_unit,
        get_unit_value_as_length_with_format_by_exponent,
    },
};
use plotters::style::RGBAColor;
use uom::si::f64::Length;

impl Plottable for HitMap {
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        if self.hit_map().is_empty() {
            return Ok(None);
        }
        let mut plt_series = Vec::<PlotSeries>::with_capacity(self.hit_map().len());
        let mut xy_positions = Vec::<Vec<Point2<Length>>>::with_capacity(self.hit_map().len());
        let mut x_max = f64::NEG_INFINITY;
        let mut y_max = f64::NEG_INFINITY;
        let mut x_min = f64::INFINITY;
        let mut y_min = f64::INFINITY;
        for (i, bounced_ray_bundles) in self.hit_map().iter().enumerate() {
            xy_positions.push(Vec::<Point2<Length>>::new());
            for rays_hitmap in bounced_ray_bundles.hit_map().values() {
                for p in rays_hitmap.hit_points().iter().map(HitPoint::position) {
                    xy_positions[i].push(Point2::new(p.x, p.y));
                    x_max = x_max.max(p.x.value);
                    y_max = y_max.max(p.y.value);
                    x_min = x_min.min(p.x.value);
                    y_min = y_min.min(p.y.value);
                }
            }
        }
        let x_abs_max = x_max.abs().max(x_min.abs());
        let y_abs_max = y_max.abs().max(y_min.abs());
        let x_exponent = get_exponent_for_base_unit_in_e3_steps(x_abs_max);
        let y_exponent = get_exponent_for_base_unit_in_e3_steps(y_abs_max);
        let x_prefix = get_prefix_for_base_unit(x_abs_max);
        let y_prefix = get_prefix_for_base_unit(y_abs_max);
        plt_type.set_plot_param(&PlotArgs::XLabel(format!("x position ({x_prefix}m)")))?;
        plt_type.set_plot_param(&PlotArgs::YLabel(format!("y position ({y_prefix}m)")))?;
        for (i, xy_pos) in xy_positions.iter().enumerate() {
            if xy_pos.is_empty() {
                continue;
            }
            let x_vals = xy_pos
                .iter()
                .map(|p| get_unit_value_as_length_with_format_by_exponent(p.x, x_exponent))
                .collect::<Vec<f64>>();
            let y_vals = xy_pos
                .iter()
                .map(|p| get_unit_value_as_length_with_format_by_exponent(p.y, y_exponent))
                .collect::<Vec<f64>>();
            let data = PlotData::Dim2 {
                xy_data: MatrixXx2::from_columns(&[
                    DVector::from_vec(x_vals),
                    DVector::from_vec(y_vals),
                ]),
            };
            let gradient = colorous::TURBO;
            let c = if self.hit_map().len() > 10 {
                gradient.eval_rational(i, self.hit_map().len())
            } else {
                colorous::CATEGORY10[i]
            };
            let label = format!("Bounce: {i}");
            plt_series.push(PlotSeries::new(
                &data,
                RGBAColor(c.r, c.g, c.b, 1.),
                Some(label),
            ));
        }
        x_max *= f64::powi(10.0, -x_exponent);
        y_max *= f64::powi(10.0, -y_exponent);
        x_min *= f64::powi(10.0, -x_exponent);
        y_min *= f64::powi(10.0, -y_exponent);
        let x_diff = x_max - x_min;
        let y_diff = y_max - y_min;
        let x_limits = AxLims::create_useful_axlims(
            0.1f64.mul_add(-x_diff, x_min),
            0.1f64.mul_add(x_diff, x_max),
        );
        let y_limits = AxLims::create_useful_axlims(
            0.1f64.mul_add(-y_diff, y_min),
            0.1f64.mul_add(y_diff, y_max),
        );
        plt_type.set_plot_param(&PlotArgs::XLim(x_limits))?;
        plt_type.set_plot_param(&PlotArgs::YLim(y_limits))?;
        Ok(Some(plt_series))
    }

    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        plt_params
            .set(&PlotArgs::AxisEqual(AxisScaling::Equal))?
            .set(&PlotArgs::PlotAutoSize(PlotSizing::Auto))?
            .set(&PlotArgs::PlotSize((800, 800)))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::Scatter2D(plt_params.clone())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::PltBackEnd;
    use nalgebra::Point3;
    use opossum_core::{joule, millimeter};
    use std::path::Path;
    use uuid::Uuid;

    #[test]
    fn hitmap_plottable_and_distinct_axis_prefixes() -> ReporterResult<()> {
        let empty_hm = HitMap::default();
        assert!(
            empty_hm
                .to_plot(Path::new("."), "hm_empty", PltBackEnd::Buf)?
                .is_none()
        );

        let mut hm = HitMap::default();
        let p1 = HitPoint::new(
            Point3::new(millimeter!(-5.0), millimeter!(-0.5), Length::default()),
            joule!(0.5),
        )?;
        let p2 = HitPoint::new(
            Point3::new(millimeter!(-1.0), millimeter!(-0.1), Length::default()),
            joule!(0.5),
        )?;
        let src_id = Uuid::new_v4();
        hm.add_to_hitmap(p1, 0, src_id, None)?;
        hm.add_to_hitmap(p2, 0, src_id, None)?;

        let mut params = PlotParameters::default();
        hm.add_plot_specific_params(&mut params)?;
        let mut plt_type = hm.get_plot_type(&params);
        let series = hm.get_plot_series(&mut plt_type, LegendMode::Hide)?;
        assert!(series.is_some());
        assert_eq!(plt_type.get_plot_params().get_x_label(), "x position (mm)");
        assert_eq!(plt_type.get_plot_params().get_y_label(), "y position (μm)");
        assert!(hm.to_plot(Path::new("."), "hm", PltBackEnd::Buf)?.is_some());
        Ok(())
    }
}
