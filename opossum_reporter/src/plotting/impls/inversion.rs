//! [`Plottable`] implementation for [`InversionMap`].

use super::super::{
    AxLims, AxisScaling, BoundsMargin, LegendMode, PlotArgs, PlotData, PlotParameters, PlotSeries,
    PlotSizing, PlotType, Plottable,
};
use crate::ReporterResult;
use nalgebra::{DMatrix, DVector};
use opossum_core::{
    gain::{InversionMap, MappedQuantity},
    utils::to_f64,
};
use plotters::style::RGBAColor;
use std::ops::Range;
use uom::si::{f64::Length, length::millimeter, radiant_exposure::joule_per_square_centimeter};

/// Returns the centers of `count` cells across a range in mm, and of one more at either end.
fn framed_centers(range: &Range<Length>, count: usize) -> DVector<f64> {
    let width = (range.end - range.start) / to_f64(count);
    DVector::from_fn(count + 2, |index, _| {
        (range.start + width * (to_f64(index) - 0.5)).get::<millimeter>()
    })
}

impl Plottable for InversionMap {
    /// A map across the beam is sized to the proportions of the medium, one along the axis is not: a
    /// thin disk would only be a line.
    fn add_plot_specific_params(&self, plt_params: &mut PlotParameters) -> ReporterResult<()> {
        let full_scale = match &self.quantity {
            MappedQuantity::StoredFluence { full_scale, .. } => {
                plt_params
                    .set(&PlotArgs::XLabel("x position (mm)".into()))?
                    .set(&PlotArgs::YLabel("y position (mm)".into()))?
                    .set(&PlotArgs::CBarLabel("stored fluence (J/cm²)".into()))?
                    .set(&PlotArgs::PlotAutoSize(PlotSizing::Auto))?;
                full_scale.get::<joule_per_square_centimeter>()
            }
            MappedQuantity::ExcitedShare { full_scale, .. } => {
                plt_params
                    .set(&PlotArgs::XLabel("z position (mm)".into()))?
                    .set(&PlotArgs::YLabel("x position (mm)".into()))?
                    .set(&PlotArgs::CBarLabel("excited ions (%)".into()))?
                    .set(&PlotArgs::PlotSize((800, 500)))?
                    .set(&PlotArgs::AxisEqual(AxisScaling::Independent))?;
                100.0 * full_scale
            }
        };
        // Without excited ions any scale from zero shows that there are none.
        let top = if full_scale > 0.0 { full_scale } else { 1.0 };
        plt_params
            .set(&PlotArgs::ExpandBounds(BoundsMargin::Exact))?
            .set(&PlotArgs::ZLim(AxLims::new(0.0, top)))?;
        Ok(())
    }

    fn get_plot_type(&self, plt_params: &PlotParameters) -> PlotType {
        PlotType::ColorMesh(plt_params.clone())
    }

    /// Returns the cells of the map in a frame of empty ones: a color mesh does not show its
    /// outermost cells, and needs two to tell how wide they are.
    fn get_plot_series(
        &self,
        _plt_type: &mut PlotType,
        _legend_mode: LegendMode,
    ) -> ReporterResult<Option<Vec<PlotSeries>>> {
        let cells = match &self.quantity {
            MappedQuantity::StoredFluence { cells, .. } => {
                cells.map(|cell| cell.map(|fluence| fluence.get::<joule_per_square_centimeter>()))
            }
            MappedQuantity::ExcitedShare { cells, .. } => {
                cells.map(|cell| cell.map(|share| 100.0 * share))
            }
        };
        let (rows, columns) = cells.shape();
        let framed = DMatrix::from_fn(rows + 2, columns + 2, |row, column| {
            let cell = row.checked_sub(1).zip(column.checked_sub(1));
            cell.and_then(|cell| *cells.get(cell)?).unwrap_or(f64::NAN)
        });
        let mesh = PlotData::new_colormesh(
            framed_centers(&self.horizontal, columns),
            framed_centers(&self.vertical, rows),
            framed,
        )?;
        Ok(Some(vec![PlotSeries::new(
            &mesh,
            RGBAColor(255, 0, 0, 1.),
            None,
        )]))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{ReporterError, plotting::PltBackEnd};
    use image::RgbImage;
    use opossum_core::{J_per_cm2, millimeter};
    use std::path::Path;

    /// A map over 10 mm × 10 mm across the beam with the given values in J/cm².
    fn across(cells: DMatrix<Option<f64>>, full_scale: f64) -> InversionMap {
        InversionMap {
            horizontal: millimeter!(-5.0)..millimeter!(5.0),
            vertical: millimeter!(-5.0)..millimeter!(5.0),
            quantity: MappedQuantity::StoredFluence {
                cells: cells.map(|cell| cell.map(|fluence| J_per_cm2!(fluence))),
                full_scale: J_per_cm2!(full_scale),
            },
        }
    }
    /// A map along the axis of a disk, 100 mm across and 5 mm thick, with the given shares.
    fn along(cells: DMatrix<Option<f64>>, full_scale: f64) -> InversionMap {
        InversionMap {
            horizontal: millimeter!(0.0)..millimeter!(5.0),
            vertical: millimeter!(-50.0)..millimeter!(50.0),
            quantity: MappedQuantity::ExcitedShare { cells, full_scale },
        }
    }
    fn image_of(map: &InversionMap) -> ReporterResult<RgbImage> {
        map.to_plot(Path::new("."), "map", PltBackEnd::Buf)?
            .ok_or_else(|| ReporterError::Plot("no image".into()))
    }
    /// The number of pixels in the color of the given share of the full scale, and their mean column
    /// and row from the upper left.
    fn painted(image: &RgbImage, share: f64) -> (f64, f64, f64) {
        let color = colorous::TURBO.eval_continuous(share);
        let (mut count, mut column, mut row) = (0.0, 0.0, 0.0);
        for (x, y, pixel) in image.enumerate_pixels() {
            if pixel.0 == [color.r, color.g, color.b] {
                count += 1.0;
                column += f64::from(x);
                row += f64::from(y);
            }
        }
        (count, column / count, row / count)
    }

    /// Every cell is shown in full, at its place: x (or z) grows to the right, y (or x) upwards. Two
    /// cells in either direction paint a quarter of the plot each.
    ///
    /// A quarter has some 300 × 200 pixels at least, and each of its borders may lie one pixel off:
    /// 2/300 + 2/200 = 1.7 %. The color bar shows each color as well, in one of its 100 steps, which
    /// is at most 8 of its less than 100 columns wide: 800 of 60 000 pixels or 1.3 %. Together 3 %.
    #[test]
    fn every_cell_is_shown_in_full() -> ReporterResult<()> {
        let shares = [0.2, 0.4, 0.6, 0.8];
        // Column by column: the lower and the upper left cell, then those to the right.
        let cells = |scale: f64| DMatrix::from_fn(2, 2, |j, i| Some(scale * shares[2 * i + j]));
        for map in [across(cells(2.0), 2.0), along(cells(0.1), 0.1)] {
            let image = image_of(&map)?;
            let [lower_left, upper_left, lower_right, upper_right] =
                shares.map(|share| painted(&image, share));
            for other in [upper_left, lower_right, upper_right] {
                let ratio = other.0 / lower_left.0;
                assert!((ratio - 1.0).abs() < 0.03, "{ratio}");
            }
            assert!(lower_left.0 > 6e4, "{lower_left:?}");
            assert!(lower_left.1 + 100.0 < lower_right.1);
            assert!(upper_left.1 + 100.0 < upper_right.1);
            assert!(upper_left.2 + 100.0 < lower_left.2);
            assert!(upper_right.2 + 100.0 < lower_right.2);
        }
        Ok(())
    }

    /// A report is not lost over a map: a medium of one cell, one without excited ions, and a plane
    /// that misses the medium are drawn as well.
    #[test]
    fn a_map_with_little_to_show_is_drawn() -> ReporterResult<()> {
        for (shape, value) in [
            ((1, 1), Some(0.5)),
            ((1, 1), Some(0.0)),
            ((1, 8), Some(0.0)),
            ((8, 1), Some(0.5)),
            ((4, 4), None),
        ] {
            let cells = DMatrix::from_element(shape.0, shape.1, value);
            let full_scale = value.unwrap_or_default();
            for map in [across(cells.clone(), full_scale), along(cells, full_scale)] {
                let image = image_of(&map)?;
                let share = if full_scale > 0.0 { 1.0 } else { 0.0 };
                let (count, ..) = painted(&image, share);
                // The color bar alone paints less than 1000 pixels in one color.
                assert_eq!(count > 1e5, value.is_some(), "{shape:?}: {count}");
            }
        }
        Ok(())
    }
}
