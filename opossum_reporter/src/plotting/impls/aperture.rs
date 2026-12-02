//! [`Plottable`] implementation for [`Aperture`].

use super::super::{
    AxisScaling, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries, PlotType, Plottable,
};
use crate::ReporterResult;
use nalgebra::{Matrix2xX, MatrixXx2, Point2, Point3};
use opossum_core::{
    apertures::{
        Aperture, ApertureShape, CircleShape, GaussianShape, PolygonShape, RectangleShape,
        StackShape,
    },
    meter,
    prelude::Isometry,
    utils::math_distribution_functions::ellipse,
};
use plotters::style::RGBAColor;
use uom::si::length::millimeter;

fn plot_circle(conf: CircleShape, isometry: Option<&Isometry>) -> ReporterResult<Vec<PlotSeries>> {
    let (trans_x, trans_y) = isometry.map_or((0.0, 0.0), |iso| {
        (
            iso.translation().x.get::<millimeter>(),
            iso.translation().y.get::<millimeter>(),
        )
    });
    let circle_points = ellipse(
        (trans_x, trans_y),
        (
            conf.radius().get::<millimeter>(),
            conf.radius().get::<millimeter>(),
        ),
        100,
    )?;
    let plt_dat = PlotData::Dim2 {
        xy_data: Matrix2xX::from_vec(
            circle_points
                .iter()
                .flat_map(|p| vec![p.x, p.y])
                .collect::<Vec<f64>>(),
        )
        .transpose(),
    };
    Ok(vec![PlotSeries::new(
        &plt_dat,
        RGBAColor(0, 0, 0, 1.),
        Some("Aperture".to_owned()),
    )])
}

fn plot_rectangle(
    conf: &RectangleShape,
    isometry: Option<&Isometry>,
    legend_mode: LegendMode,
) -> Vec<PlotSeries> {
    let mut points = [
        Point2::new(conf.width() / 2., conf.height() / 2.),
        Point2::new(-conf.width() / 2., conf.height() / 2.),
        Point2::new(-conf.width() / 2., -conf.height() / 2.),
        Point2::new(conf.width() / 2., -conf.height() / 2.),
    ];
    for p in &mut points {
        if let Some(iso) = isometry {
            let transformed_p = iso.transform_point(&Point3::new(p.x, p.y, meter!(0.0)));
            p.x = transformed_p.x;
            p.y = transformed_p.y;
        }
    }
    let plt_data_points = points
        .iter()
        .flat_map(|p| vec![p.x.get::<millimeter>(), p.y.get::<millimeter>()])
        .collect::<Vec<f64>>();
    let plt_dat = PlotData::Dim2 {
        xy_data: Matrix2xX::<f64>::from_vec(plt_data_points).transpose(),
    };
    let series_label = (legend_mode == LegendMode::Show).then(|| "Aperture".to_owned());
    vec![PlotSeries::new(
        &plt_dat,
        RGBAColor(0, 0, 0, 1.),
        series_label,
    )]
}

fn plot_polygon(
    conf: &PolygonShape,
    isometry: Option<&Isometry>,
    legend_mode: LegendMode,
) -> Vec<PlotSeries> {
    let mut xy_data = MatrixXx2::from_element(conf.points().len(), 0.0);
    for (row, p) in conf.points().iter().enumerate() {
        let transformed_p = isometry.map_or_else(
            || Point3::new(p.x, p.y, meter!(0.0)),
            |iso| iso.transform_point(&Point3::new(p.x, p.y, meter!(0.0))),
        );
        xy_data[(row, 0)] = transformed_p.x.get::<millimeter>();
        xy_data[(row, 1)] = transformed_p.y.get::<millimeter>();
    }
    let series_label = (legend_mode == LegendMode::Show).then(|| "Aperture".to_owned());
    vec![PlotSeries::new(
        &PlotData::Dim2 { xy_data },
        RGBAColor(0, 0, 0, 1.0),
        series_label,
    )]
}

fn plot_gaussian(
    conf: &GaussianShape,
    isometry: Option<&Isometry>,
) -> ReporterResult<Vec<PlotSeries>> {
    let (trans_x, trans_y) = isometry.map_or((0.0, 0.0), |iso| {
        (
            iso.translation().x.get::<millimeter>(),
            iso.translation().y.get::<millimeter>(),
        )
    });
    let circle_points = ellipse(
        (trans_x, trans_y),
        (
            conf.sigma().0.get::<millimeter>() * 2.,
            conf.sigma().1.get::<millimeter>() * 2.,
        ),
        100,
    )?;
    let xy_data = Matrix2xX::from_vec(
        circle_points
            .iter()
            .flat_map(|p| vec![p.x, p.y])
            .collect::<Vec<f64>>(),
    )
    .transpose();
    Ok(vec![PlotSeries::new(
        &PlotData::Dim2 { xy_data },
        RGBAColor(0, 0, 0, 1.),
        Some("Gaussian Aperture 2-sigma".to_owned()),
    )])
}

fn plot_stack(
    conf: &StackShape,
    plt_type: &mut PlotType,
    legend_mode: LegendMode,
) -> ReporterResult<Vec<PlotSeries>> {
    let mut aperture_series_vec = Vec::<PlotSeries>::with_capacity(conf.apertures().len());
    for aperture in conf.apertures() {
        if let Some(plt_series_vec) = aperture.get_plot_series(plt_type, legend_mode)? {
            aperture_series_vec.extend(plt_series_vec);
        }
    }
    Ok(aperture_series_vec)
}

impl Plottable for Aperture {
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let iso = self.isometry();
        match plt_type {
            PlotType::Line2D(_) | PlotType::Scatter2D(_) => match self.shape() {
                ApertureShape::Open => Ok(None),
                ApertureShape::BinaryCircle(conf) => Ok(Some(plot_circle(*conf, iso)?)),
                ApertureShape::BinaryRectangle(conf) => {
                    Ok(Some(plot_rectangle(conf, iso, legend_mode)))
                }
                ApertureShape::BinaryPolygon(conf) => {
                    Ok(Some(plot_polygon(conf, iso, legend_mode)))
                }
                ApertureShape::Gaussian(conf) => Ok(Some(plot_gaussian(conf, iso)?)),
                ApertureShape::Stack(conf) => Ok(Some(plot_stack(conf, plt_type, legend_mode)?)),
            },
            _ => Ok(None),
        }
    }

    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        plt_params
            .set(&PlotArgs::XLabel("position in mm".into()))?
            .set(&PlotArgs::YLabel("position in mm".into()))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Equal))?
            .set(&PlotArgs::PlotSize((800, 800)))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::Line2D(plt_params.clone())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::PltBackEnd;
    use opossum_core::{apertures::ApertureType, millimeter};
    use std::path::Path;

    #[test]
    fn aperture_plottable_all_shapes() -> ReporterResult<()> {
        let open = Aperture::default();
        assert!(
            open.to_plot(Path::new("."), "open", PltBackEnd::Buf)?
                .is_none()
        );
        let circle = Aperture::new_circle(millimeter!(5.0), ApertureType::Hole, None)?;
        assert!(
            circle
                .to_plot(Path::new("."), "circle", PltBackEnd::Buf)?
                .is_some()
        );
        let rect = Aperture::new_rectangle(
            millimeter!(4.0),
            millimeter!(6.0),
            ApertureType::Hole,
            None,
            None,
        )?;
        assert!(
            rect.to_plot(Path::new("."), "rect", PltBackEnd::Buf)?
                .is_some()
        );
        let poly = Aperture::new_polygon(
            vec![
                Point2::new(millimeter!(-1.0), millimeter!(-1.0)),
                Point2::new(millimeter!(1.0), millimeter!(-1.0)),
                Point2::new(millimeter!(0.0), millimeter!(1.0)),
            ],
            ApertureType::Hole,
            None,
            None,
        )?;
        assert!(
            poly.to_plot(Path::new("."), "poly", PltBackEnd::Buf)?
                .is_some()
        );
        let gauss = Aperture::new_gaussian(
            (millimeter!(2.0), millimeter!(3.0)),
            ApertureType::Hole,
            None,
            None,
        )?;
        assert!(
            gauss
                .to_plot(Path::new("."), "gauss", PltBackEnd::Buf)?
                .is_some()
        );
        let stack = Aperture::new_stack(vec![circle, rect], ApertureType::Hole, None, None)?;
        assert!(
            stack
                .to_plot(Path::new("."), "stack", PltBackEnd::Buf)?
                .is_some()
        );
        Ok(())
    }

    #[test]
    fn binary_polygon_applies_isometry_and_respects_legend() -> ReporterResult<()> {
        let poly = Aperture::new_polygon(
            vec![
                Point2::new(millimeter!(-1.0), millimeter!(-1.0)),
                Point2::new(millimeter!(1.0), millimeter!(-1.0)),
                Point2::new(millimeter!(0.0), millimeter!(1.0)),
            ],
            ApertureType::Hole,
            Some(Point2::new(millimeter!(10.0), millimeter!(-5.0))),
            None,
        )?;
        let mut params = PlotParameters::default();
        poly.add_plot_specific_params(&mut params)?;
        let mut plt_type = poly.get_plot_type(&params);
        let series = poly
            .get_plot_series(&mut plt_type, LegendMode::Hide)?
            .expect("expected polygon plot series");
        assert_eq!(series.len(), 1);
        assert!(series[0].get_series_label().is_none());
        if let PlotData::Dim2 { xy_data } = series[0].get_plot_series_data() {
            approx::assert_relative_eq!(xy_data[(0, 0)], 9.0);
            approx::assert_relative_eq!(xy_data[(0, 1)], -6.0);
            approx::assert_relative_eq!(xy_data[(2, 0)], 10.0);
            approx::assert_relative_eq!(xy_data[(2, 1)], -4.0);
        } else {
            panic!("expected PlotData::Dim2");
        }
        Ok(())
    }
}
