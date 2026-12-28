#![warn(missing_docs)]
//! Maps of the inversion of a medium: how much is stored across the beam, and how it is distributed
//! along the crystal axis.
use super::inversion_field::InversionField;
use crate::{
    properties::Proptype,
    types::SiScalarSchema,
    utils::{to_f64, try_f64_to_usize},
};
use nalgebra::DMatrix;
use num_traits::Zero;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use uom::si::f64::{Energy, Length, RadiantExposure, VolumetricNumberDensity};

/// A map of the inversion of a medium, cell by cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InversionMap {
    /// What the cells cover along the horizontal axis of the map, in the optic's frame.
    #[schemars(with = "Range<SiScalarSchema>")]
    pub horizontal: Range<Length>,
    /// What the cells cover along the vertical axis of the map, in the optic's frame.
    #[schemars(with = "Range<SiScalarSchema>")]
    pub vertical: Range<Length>,
    /// What the map shows.
    pub quantity: MappedQuantity,
}

/// What an [`InversionMap`] shows.
///
/// The cells have a row for each step along the vertical axis of the map and a column for each along
/// the horizontal one. A cell without medium has no value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum MappedQuantity {
    /// The energy stored per area through the whole medium along the crystal axis, over x
    /// (horizontal) and y (vertical). A cell at the rim counts only the medium in it, so the map adds
    /// up to the stored energy.
    StoredFluence {
        /// The value of each cell.
        #[schemars(with = "(Vec<Option<SiScalarSchema>>, usize, usize)")]
        cells: DMatrix<Option<RadiantExposure>>,
        /// The value at the top of the color scale, the same for all maps to be compared.
        #[schemars(with = "SiScalarSchema")]
        full_scale: RadiantExposure,
    },
    /// The share of the dopant ions that is excited, in the plane y = 0, over z (horizontal) and x
    /// (vertical).
    ExcitedShare {
        /// The value of each cell.
        #[schemars(with = "(Vec<Option<f64>>, usize, usize)")]
        cells: DMatrix<Option<f64>>,
        /// The value at the top of the color scale, the same for all maps to be compared.
        full_scale: f64,
    },
}

impl InversionMap {
    /// Map the energy stored per area in two states of a medium, on one color scale.
    ///
    /// # Arguments
    ///
    /// * `states` - the share of excited ions in the two states, on the same grid.
    /// * `photon` - the energy an excited ion stores.
    /// * `dopant_density` - the density of all dopant ions.
    #[must_use]
    pub fn stored_fluence(
        states: [&InversionField; 2],
        photon: Energy,
        dopant_density: VolumetricNumberDensity,
    ) -> [Self; 2] {
        let (nx, ny, nz) = states[0].dimensions();
        let fully_excited_cell = photon * dopant_density * states[0].cell_widths().z;
        let maps = states.map(|field| {
            DMatrix::from_fn(ny, nx, |j, i| {
                let (excited, medium) = field.excited_and_total_medium((0..nz).map(|k| (i, j, k)));
                (medium > 0.0).then(|| fully_excited_cell * excited)
            })
        });
        let full_scale = highest(&maps);
        let bounds = states[0].bounds();
        maps.map(|cells| Self {
            horizontal: bounds.x_range(),
            vertical: bounds.y_range(),
            quantity: MappedQuantity::StoredFluence { cells, full_scale },
        })
    }
    /// Map the share of excited ions in the plane y = 0 in two states of a medium, on one color
    /// scale.
    ///
    /// Where that plane is the border of two rows of cells, as on a grid with an even number of them,
    /// the map shows the mean over the medium in both.
    ///
    /// # Arguments
    ///
    /// * `states` - the share of excited ions in the two states, on the same grid.
    #[must_use]
    pub fn excited_share(states: [&InversionField; 2]) -> [Self; 2] {
        let (nx, ny, nz) = states[0].dimensions();
        let bounds = states[0].bounds();
        let y = bounds.y_range();
        let rows_below = ((Length::zero() - y.start) / (y.end - y.start)).value * to_f64(ny);
        // Both are the same row, unless the plane is the border of two.
        let rows = [rows_below.ceil() - 1.0, rows_below.floor()].map(try_f64_to_usize);
        let maps = states.map(|field| {
            DMatrix::from_fn(nx, nz, |i, k| {
                let cells = rows.into_iter().flatten().map(|j| (i, j, k));
                let (excited, medium) = field.excited_and_total_medium(cells);
                (medium > 0.0).then(|| excited / medium)
            })
        });
        let full_scale = highest(&maps);
        maps.map(|cells| Self {
            horizontal: bounds.z_range(),
            vertical: bounds.x_range(),
            quantity: MappedQuantity::ExcitedShare { cells, full_scale },
        })
    }
}
impl From<InversionMap> for Proptype {
    fn from(value: InversionMap) -> Self {
        Self::InversionMap(value)
    }
}

/// Return the highest value in any of the maps, or zero if there is none above it.
///
/// Light can also excite ions, in a medium that absorbs, so the pumped medium does not always hold
/// it.
fn highest<V: Copy + PartialOrd + Zero + 'static>(maps: &[DMatrix<Option<V>>]) -> V
where
    Option<V>: nalgebra::Scalar,
{
    maps.iter()
        .flat_map(DMatrix::iter)
        .flatten()
        .fold(
            V::zero(),
            |highest, &value| if value > highest { value } else { highest },
        )
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        apertures::{Outline, RectangleShape},
        degree,
        error::OpmResult,
        gain::{
            AnalyticPump, LambertBeerProfile, LongitudinalProfile, PumpDirection,
            TransversalProfile,
            inversion_field::{CellIndex, cells},
            spectral::test::{block, disk, flat},
        },
        geometry::{Extruded, Face, SurfaceShape},
        joule,
        material::Material,
        millimeter, reciprocal_centimeter,
        utils::geom_transformation::Isometry,
    };
    use approx::assert_relative_eq;
    use uom::si::volumetric_number_density::per_cubic_meter;

    /// The dopant density of the test medium.
    fn doped() -> VolumetricNumberDensity {
        VolumetricNumberDensity::new::<per_cubic_meter>(2e25)
    }
    /// The values of a map in SI units, `None` where there is no medium, and the top of its scale.
    fn values(map: &InversionMap) -> (DMatrix<Option<f64>>, f64) {
        match &map.quantity {
            MappedQuantity::StoredFluence { cells, full_scale } => (
                cells.map(|cell| cell.map(|fluence| fluence.value)),
                full_scale.value,
            ),
            MappedQuantity::ExcitedShare { cells, full_scale } => (cells.clone(), *full_scale),
        }
    }
    /// A field over the body whose cells hold what `share` returns for them.
    fn field_of(
        body: &Extruded,
        dimensions: CellIndex,
        share: impl Fn(CellIndex) -> f64,
    ) -> OpmResult<InversionField> {
        let mut field = InversionField::from_body(body, dimensions)?;
        for cell in cells(dimensions) {
            field.set_population(cell, share(cell))?;
        }
        Ok(field)
    }

    /// The map across a disk adds up to the energy stored in it, `hν·N_tot·Σ share·V_medium`, for
    /// any distribution, also in the cells the rim cuts. With all ions excited, a cell full of medium
    /// holds `hν·N_tot·L` over the length L. Rounding: 10⁻¹².
    ///
    /// The share grows twice as fast along y as along x, which tells the rows from the columns.
    #[test]
    fn the_map_across_adds_up_to_the_stored_energy() -> OpmResult<()> {
        let body = disk(20.0, Material::default())?;
        let dimensions = (32, 32, 4);
        let full = field_of(&body, dimensions, |_| 1.0)?;
        let uneven = field_of(&body, dimensions, |(i, j, k)| {
            to_f64(i + 2 * j + 3 * k) / 200.0
        })?;
        let photon = joule!(2.5e-19);
        let cell_area = (0.01 / 32.0_f64).powi(2);
        let maps = InversionMap::stored_fluence([&full, &uneven], photon, doped());
        for (map, field) in maps.iter().zip([&full, &uneven]) {
            let (cells, _) = values(map);
            let stored = (photon * doped() * field.volume_integral()).value;
            let mapped = cells.iter().flatten().sum::<f64>() * cell_area;
            assert_relative_eq!(mapped, stored, max_relative = 1e-12);
            // The corners of the grid lie outside the disk.
            assert_eq!(cells[(0, 0)], None);
        }
        let of_full = 2.5e-19 * 2e25 * 0.02;
        let (cells, _) = values(&maps[0]);
        assert_relative_eq!(cells[(16, 16)].unwrap(), of_full, max_relative = 1e-12);
        let (cells, _) = values(&maps[1]);
        let step_to = |cell: (usize, usize)| cells[cell].unwrap() - cells[(16, 16)].unwrap();
        for (cell, units) in [((16, 17), 1.0), ((17, 16), 2.0)] {
            assert_relative_eq!(step_to(cell), units * of_full / 200.0, max_relative = 1e-12);
        }
        Ok(())
    }

    /// Along the axis, the map falls as the light of the pump does, `exp(−α·z)` at the center of each
    /// cell, here with α = 2 /cm over 10 mm, and it is the same at every x. Rounding: 10⁻¹².
    #[test]
    fn the_map_along_the_axis_falls_with_the_pump() -> OpmResult<()> {
        let body = block(Material::default())?;
        let mut field = InversionField::from_body(&body, (3, 4, 8))?;
        AnalyticPump::new(
            TransversalProfile::Flat,
            LongitudinalProfile::LambertBeer(LambertBeerProfile::new(
                reciprocal_centimeter!(2.0),
                PumpDirection::Forward,
            )?),
        )
        .deposit_shape(&mut field)?;
        let [map, _] = InversionMap::excited_share([&field, &field]);
        for (range, (start, end)) in [
            (&map.horizontal, (0.0, 0.01)),
            (&map.vertical, (-0.005, 0.005)),
        ] {
            assert_relative_eq!(range.start.value, start, epsilon = 1e-14);
            assert_relative_eq!(range.end.value, end, epsilon = 1e-14);
        }
        let (cells, full_scale) = values(&map);
        assert_eq!(cells.shape(), (3, 8));
        for i in 0..3 {
            for k in 0..8 {
                let centimeters = (to_f64(k) + 0.5) / 8.0;
                let expected = (-2.0 * centimeters).exp();
                assert_relative_eq!(cells[(i, k)].unwrap(), expected, max_relative = 1e-12);
            }
        }
        assert_relative_eq!(full_scale, (-0.125_f64).exp(), max_relative = 1e-12);
        Ok(())
    }

    /// The map along the axis shows the row of cells y = 0 runs through, and the mean of two rows if
    /// it runs between them. Behind a tilted face only one of the two may still hold medium; the
    /// other holds a number as well, which must not count.
    ///
    /// The rear face, tilted by 10° about x, reaches 0.88 mm further on one side of a medium of 10 mm
    /// height and 10 mm length. The last of 16 cells begins at 10.2 mm, behind the face everywhere on
    /// the other side.
    #[test]
    fn the_map_along_the_axis_shows_the_medium_at_its_plane() -> OpmResult<()> {
        let body = block(Material::default())?;
        for (shares, expected) in [(&[0.2, 0.6][..], 0.4), (&[0.1, 0.5, 0.8][..], 0.5)] {
            let field = field_of(&body, (1, shares.len(), 1), |(_, j, _)| shares[j])?;
            let [map, _] = InversionMap::excited_share([&field, &field]);
            let (cells, _) = values(&map);
            assert_relative_eq!(cells[(0, 0)].unwrap(), expected, max_relative = 1e-12);
        }

        let rear = Isometry::new(millimeter!(0.0, 0.0, 10.0), degree!(10.0, 0.0, 0.0))?;
        let wedge = Extruded::new(
            Isometry::identity(),
            Face::new(SurfaceShape::Plane, Isometry::identity()),
            Face::new(SurfaceShape::Plane, rear),
            Outline::new(
                RectangleShape::new(millimeter!(10.0), millimeter!(10.0))?,
                None,
            )?,
            flat(3e-19, 0.0, 3e19)?,
        )?;
        let shares = [0.2, 0.6];
        let field = field_of(&wedge, (1, 2, 16), |(_, j, _)| shares[j])?;
        let filled = [0, 1].map(|j| field.filled_fraction((0, j, 15)));
        let further = usize::from(filled[1] > filled[0]);
        assert!(filled[further] > 0.0 && filled[1 - further] == 0.0);
        let [map, _] = InversionMap::excited_share([&field, &field]);
        let (cells, _) = values(&map);
        assert_relative_eq!(cells[(0, 0)].unwrap(), 0.4, max_relative = 1e-12);
        assert_relative_eq!(
            cells[(0, 15)].unwrap(),
            shares[further],
            max_relative = 1e-12
        );
        Ok(())
    }

    /// Both states share the scale up to the highest value of either: of the pumped medium where light
    /// takes from it, and of the later one where light excites an unpumped medium.
    #[test]
    fn two_states_share_one_scale() -> OpmResult<()> {
        let body = block(Material::default())?;
        let of = |share| field_of(&body, (2, 2, 2), move |_| share);
        for (before, after, highest) in [(0.5, 0.3, 0.5), (0.0, 0.2, 0.2), (0.0, 0.0, 0.0)] {
            let (before, after) = (of(before)?, of(after)?);
            let photon = joule!(2.5e-19);
            for map in InversionMap::excited_share([&before, &after]) {
                assert_relative_eq!(values(&map).1, highest, max_relative = 1e-12);
            }
            for map in InversionMap::stored_fluence([&before, &after], photon, doped()) {
                let fluence = 2.5e-19 * 2e25 * 0.01 * highest;
                assert_relative_eq!(values(&map).1, fluence, max_relative = 1e-12);
            }
        }
        Ok(())
    }
}
