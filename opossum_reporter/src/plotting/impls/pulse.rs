//! [`Plottable`] implementations for the pulse of a pulse monitor: its [`TimeProfile`] and its
//! [`PulseData`] samples over wavelength.
//!
//! Both plots count time from the first arrival, so the same pulse reads alike in both and
//! picoseconds stay visible after nanoseconds of flight. The profile begins a little before it.

use super::super::{
    AxisScaling, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries, PlotType, Plottable,
};
use crate::ReporterResult;
use nalgebra::MatrixXx2;
use opossum_core::{
    nodes::{PulseData, TimeProfile},
    utils::unit_format::{get_exponent_for_base_unit_in_e3_steps, get_prefix_for_base_unit},
};
use plotters::style::RGBAColor;
use uom::si::{f64::Time, length::nanometer};

/// Returns the factor from seconds to the display unit for times spread over `span`, and the axis
/// label in that unit.
fn time_axis(span: Time) -> (f64, String) {
    let exponent = get_exponent_for_base_unit_in_e3_steps(span.value);
    (
        10_f64.powi(-exponent),
        format!(
            "time after first arrival in {}s",
            get_prefix_for_base_unit(span.value)
        ),
    )
}

impl Plottable for TimeProfile {
    /// One line series through the points of the profile as its display shows them (see
    /// [`TimeProfile::displayed`]), the time counted from the arrival of the first ray.
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let points = self.displayed();
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return Ok(None);
        };
        let (scale, label) = time_axis(last.0 - first.0);
        plt_type.set_plot_param(&PlotArgs::XLabel(label))?;
        let mut data = MatrixXx2::zeros(points.len());
        for (row, (time, power)) in points.iter().enumerate() {
            data[(row, 0)] = (*time - self.first_arrival).value * scale;
            data[(row, 1)] = power.value;
        }
        Ok(Some(vec![PlotSeries::new(
            &PlotData::Dim2 { xy_data: data },
            RGBAColor(255, 0, 0, 1.),
            None,
        )]))
    }

    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        plt_params
            .set(&PlotArgs::YLabel("power in W".into()))?
            .set(&PlotArgs::PlotSize((1200, 800)))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Independent))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::Line2D(plt_params.clone())
    }
}

impl Plottable for PulseData {
    /// One scatter series: every ray as a point (wavelength, arrival time).
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let last = self.samples.iter().map(|s| s.time).reduce(Time::max);
        let (Some(first), Some(last)) = (self.first_arrival(), last) else {
            return Ok(None);
        };
        let (scale, label) = time_axis(last - first);
        plt_type.set_plot_param(&PlotArgs::YLabel(label))?;
        let mut data = MatrixXx2::zeros(self.samples.len());
        for (row, sample) in self.samples.iter().enumerate() {
            data[(row, 0)] = sample.wavelength.get::<nanometer>();
            data[(row, 1)] = (sample.time - first).value * scale;
        }
        Ok(Some(vec![PlotSeries::new(
            &PlotData::Dim2 { xy_data: data },
            RGBAColor(255, 0, 0, 1.),
            None,
        )]))
    }

    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        plt_params
            .set(&PlotArgs::XLabel("wavelength in nm".into()))?
            .set(&PlotArgs::PlotSize((1200, 800)))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Independent))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::Scatter2D(plt_params.clone())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::plotting::{PltBackEnd, parameters::PlotParameters};
    use opossum_core::{
        joule, nanometer,
        nodes::{ProfileDisplay, PulseSample},
    };
    use std::path::Path;
    use uom::si::{f64::Power, power::watt, time::picosecond};

    fn ps(value: f64) -> Time {
        Time::new::<picosecond>(value)
    }
    fn series_data(plottable: &impl Plottable) -> ReporterResult<(PlotType, MatrixXx2<f64>)> {
        let mut params = PlotParameters::default();
        plottable.add_plot_specific_params(&mut params)?;
        let mut plt_type = plottable.get_plot_type(&params);
        let series = plottable
            .get_plot_series(&mut plt_type, LegendMode::default())?
            .expect("a series");
        let PlotData::Dim2 { xy_data } = series[0].get_plot_series_data() else {
            panic!("2D data expected");
        };
        Ok((plt_type, xy_data.clone()))
    }
    /// A step of 2 W from 1001 to 1003 ps, the first ray at 1001.5 ps. As steps its four points are
    /// drawn at −0.5 and 1.5 ps from that arrival; as midpoints, the default, the curve runs from
    /// zero at −0.5 ps through 2 W at 0.5 ps to zero at 1.5 ps.
    #[test]
    fn the_profile_is_plotted_as_its_display_shows_it() -> ReporterResult<()> {
        let mut profile = TimeProfile {
            samples: vec![
                (ps(1001.0), Power::new::<watt>(0.0)),
                (ps(1001.0), Power::new::<watt>(2.0)),
                (ps(1003.0), Power::new::<watt>(2.0)),
                (ps(1003.0), Power::new::<watt>(0.0)),
            ],
            midpoints: vec![
                (ps(1001.0), Power::new::<watt>(0.0)),
                (ps(1002.0), Power::new::<watt>(2.0)),
                (ps(1003.0), Power::new::<watt>(0.0)),
            ],
            display: ProfileDisplay::Exact,
            first_arrival: ps(1001.5),
        };
        let cases = [
            (
                ProfileDisplay::Exact,
                vec![(-0.5, 0.0), (-0.5, 2.0), (1.5, 2.0), (1.5, 0.0)],
            ),
            (
                ProfileDisplay::Midpoints,
                vec![(-0.5, 0.0), (0.5, 2.0), (1.5, 0.0)],
            ),
        ];
        for (display, expected) in cases {
            profile.display = display;
            let (plt_type, data) = series_data(&profile)?;
            assert!(matches!(plt_type, PlotType::Line2D(_)));
            assert_eq!(data.nrows(), expected.len());
            for (row, (x, y)) in expected.into_iter().enumerate() {
                approx::assert_relative_eq!(data[(row, 0)], x, epsilon = 1e-9);
                approx::assert_relative_eq!(data[(row, 1)], y);
            }
        }
        assert!(profile.to_plotly_html("div")?.is_some());
        Ok(())
    }
    /// Samples spread over 6 ps are plotted in ps after the earliest one, over wavelength in nm.
    #[test]
    fn the_samples_are_plotted_as_time_over_wavelength() -> ReporterResult<()> {
        let pulse = PulseData {
            samples: vec![
                PulseSample {
                    time: ps(2006.0),
                    wavelength: nanometer!(1050.0),
                    energy: joule!(1.0),
                },
                PulseSample {
                    time: ps(2000.0),
                    wavelength: nanometer!(1060.0),
                    energy: joule!(1.0),
                },
            ],
        };
        let (_, data) = series_data(&pulse)?;
        approx::assert_relative_eq!(data[(0, 0)], 1050.0, epsilon = 1e-9);
        approx::assert_relative_eq!(data[(0, 1)], 6.0, epsilon = 1e-9);
        approx::assert_relative_eq!(data[(1, 1)], 0.0);
        assert_eq!(
            time_axis(ps(6.0)).1,
            "time after first arrival in ps".to_string()
        );
        assert!(
            pulse
                .to_plot(Path::new("."), "unused", PltBackEnd::Buf)?
                .is_some()
        );
        Ok(())
    }
    #[test]
    fn nothing_to_plot_without_samples() -> ReporterResult<()> {
        assert!(TimeProfile::default().to_plotly_html("div")?.is_none());
        assert!(PulseData::default().to_plotly_html("div")?.is_none());
        Ok(())
    }
}
