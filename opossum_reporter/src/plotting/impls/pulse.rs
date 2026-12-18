//! [`Plottable`] implementations for the pulse of a pulse monitor: its [`TimeProfile`] and its
//! [`PulseData`] samples over wavelength.
//!
//! Both plots count time from the first arrival, so the same pulse reads alike in both and
//! picoseconds stay visible after nanoseconds of flight.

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
use uom::si::length::nanometer;

/// Returns the factor from seconds to the display unit for times spread over `span` seconds,
/// and the axis label in that unit.
fn time_axis(span: f64) -> (f64, String) {
    let exponent = get_exponent_for_base_unit_in_e3_steps(span);
    (
        10_f64.powi(-exponent),
        format!(
            "time after first arrival in {}s",
            get_prefix_for_base_unit(span)
        ),
    )
}

impl Plottable for TimeProfile {
    /// One histogram series: the bins as consecutive edges, as the histogram plot expects them,
    /// with the energy of each bin on the edge that opens it.
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let (Some(first), Some(last)) = (self.bins.first(), self.bins.last()) else {
            return Ok(None);
        };
        let width = self
            .bins
            .get(1)
            .map_or(0.0, |second| (second.0 - first.0).value);
        let start = first.0.value - width / 2.0;
        let (scale, label) = time_axis(last.0.value + width / 2.0 - start);
        plt_type.set_plot_param(&PlotArgs::XLabel(label))?;
        // A pulse arriving at one instant is a single row: the histogram draws it as one bar.
        let rows = if self.bins.len() == 1 {
            1
        } else {
            self.bins.len() + 1
        };
        let mut data = MatrixXx2::zeros(rows);
        for (row, (time, energy)) in self.bins.iter().enumerate() {
            data[(row, 0)] = (time.value - width / 2.0 - start) * scale;
            data[(row, 1)] = energy.value;
        }
        if rows > self.bins.len() {
            data[(self.bins.len(), 0)] = (last.0.value + width / 2.0 - start) * scale;
        }
        Ok(Some(vec![PlotSeries::new(
            &PlotData::Dim2 { xy_data: data },
            RGBAColor(255, 0, 0, 1.),
            None,
        )]))
    }

    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        plt_params
            .set(&PlotArgs::YLabel("energy per bin in J".into()))?
            .set(&PlotArgs::PlotSize((1200, 800)))?
            .set(&PlotArgs::AxisEqual(AxisScaling::Independent))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::Histogram2D(plt_params.clone())
    }
}

impl Plottable for PulseData {
    /// One scatter series: every ray as a point (wavelength, arrival time).
    fn get_plot_series(
        &self,
        plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let times = self.samples.iter().map(|s| s.time.value);
        let (Some(first), Some(last)) = (times.clone().reduce(f64::min), times.reduce(f64::max))
        else {
            return Ok(None);
        };
        let (scale, label) = time_axis(last - first);
        plt_type.set_plot_param(&PlotArgs::YLabel(label))?;
        let mut data = MatrixXx2::zeros(self.samples.len());
        for (row, sample) in self.samples.iter().enumerate() {
            data[(row, 0)] = sample.wavelength.get::<nanometer>();
            data[(row, 1)] = (sample.time.value - first) * scale;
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
    use opossum_core::{joule, nanometer, nodes::PulseSample};
    use std::path::Path;
    use uom::si::{f64::Time, time::picosecond};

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
    /// Bins at 1001, 1003, 1005 ps (2 ps wide) become the edges 0, 2, 4, 6 ps after the first arrival,
    /// each opening with the energy of its bin.
    #[test]
    fn the_profile_is_plotted_as_bin_edges_from_the_first_arrival() -> ReporterResult<()> {
        let profile = TimeProfile {
            bins: vec![
                (ps(1001.0), joule!(1.0)),
                (ps(1003.0), joule!(2.0)),
                (ps(1005.0), joule!(1.0)),
            ],
        };
        let (_, data) = series_data(&profile)?;
        let expected = [(0.0, 1.0), (2.0, 2.0), (4.0, 1.0), (6.0, 0.0)];
        assert_eq!(data.nrows(), 4);
        for (row, (x, y)) in expected.into_iter().enumerate() {
            approx::assert_relative_eq!(data[(row, 0)], x, epsilon = 1e-9);
            approx::assert_relative_eq!(data[(row, 1)], y);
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
            time_axis(6e-12).1,
            "time after first arrival in ps".to_string()
        );
        assert!(
            pulse
                .to_plot(Path::new("."), "unused", PltBackEnd::Buf)?
                .is_some()
        );
        Ok(())
    }
    /// A pulse arriving at one instant is one bar at time zero, not a bar of zero width.
    #[test]
    fn a_single_bin_is_a_single_row() -> ReporterResult<()> {
        let profile = TimeProfile {
            bins: vec![(ps(1000.0), joule!(3.0))],
        };
        let (_, data) = series_data(&profile)?;
        assert_eq!(data.nrows(), 1);
        approx::assert_relative_eq!(data[(0, 0)], 0.0);
        approx::assert_relative_eq!(data[(0, 1)], 3.0);
        Ok(())
    }
    #[test]
    fn nothing_to_plot_without_bins_or_samples() -> ReporterResult<()> {
        assert!(TimeProfile::default().to_plotly_html("div")?.is_none());
        assert!(PulseData::default().to_plotly_html("div")?.is_none());
        Ok(())
    }
}
