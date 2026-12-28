#![warn(missing_docs)]
//! The population inversion of an active medium, discretised over the [`Body`] it fills.
//!
//! A pumped medium is not pumped uniformly: the inversion varies across the volume, and every pass
//! of a beam draws it down where that beam actually went. An [`InversionField`] is where that state
//! lives. It is the single interface between the two sides of the amplification: whatever pumps the
//! medium writes into it, and whatever [`GainModel`](super::GainModel) extracts energy from the
//! medium reads out of it. Neither side has to know the other, and the field survives between
//! passes, which is what makes a multi-pass amplifier more than a repeated single pass.
//!
//! **What a cell holds** is the normalized inversion `β ∈ [0, 1]`: the local fraction of the peak
//! inversion the pump produces, dimensionless and carrying no spectroscopy. A pump source deposits
//! only this shape; the magnitude — and, with it, the sign that tells an amplifying medium from an
//! absorbing one — lives on the [`GainModel`](super::GainModel), which turns `β` into a gain
//! coefficient (`g = peak_gain_coefficient · β` for the monochromatic model). Keeping the field
//! spectroscopy-free is what lets every gain model read the very same `β` and apply its own physics
//! to it: the small-signal model reads `β = 0` as transparency, the spectral model as absorption by
//! ions that are not excited, without the pump having to know which asked. A model that computes with
//! absolute populations rescales the shape once, when it builds the inversion: its cells hold the
//! share of the dopant ions that is excited (see [`Inversion::Population`]).
//!
//! As long as the light does not deplete it, a spatially uniform inversion needs no field at all —
//! see [`Inversion`], which can carry it as a single number.
//!
//! **The grid** is Cartesian and lives entirely in the optic's own frame, so it follows the
//! component when that is moved or tilted instead of sampling it on a staircase. A round edge, a
//! curved or a tilted face cuts some cells, and [`InversionField::filled_fraction`] says how much of
//! a cell is medium. The populations are those of the medium in the cell, so they do not depend on
//! how much of it there is.
//!
//! *Entirely* in the optic's frame means the field stores **nothing about where that optic is**.
//! Where a node stands is the node's own business, kept in its
//! [`Isometry`](crate::utils::geom_transformation::Isometry) and its alignment, and a copy of it in a
//! field that outlives a single pass would silently go stale the moment the node is moved. Instead
//! everything here — the filled fractions, the bounds, the populations — stays valid under any
//! placement, and [`InversionField::cell_at`] takes its point already expressed in the optic's frame.
//!
//! The grid is built **once**, in [`InversionField::from_body`]: that is where all the geometry is
//! evaluated, so every later read or write is a plain index into an owned, mutable array rather than
//! a fresh query against the body.

use super::population::Population;
use crate::{
    error::{OpmResult, OpossumError},
    geometry::body::{Body, BoundingBox},
    light::Ray,
    utils::math_utils::{to_f64, try_f64_to_usize},
};
use nalgebra::{DMatrix, Point3, Vector3};
use num_traits::Zero;
use rayon::prelude::*;
use std::ops::Range;
use uom::si::{
    energy::joule,
    f64::{Energy, Length, Volume},
    length::nanometer,
};

/// How many points along each axis of a cell tell how much of it is medium.
const POINTS_PER_CELL: usize = 4;

/// The index of one cell of an [`InversionField`], counted along x, y and z.
pub type CellIndex = (usize, usize, usize);

/// The inversion a prepared medium presents to a [`GainModel`](super::GainModel).
///
/// A pump either fills the medium uniformly or shapes it. For a small-signal gain, the uniform case
/// does not need a grid at all — its gain is `peak · β · L` over the exact chord `L` through the body
/// — so it is carried as a single number rather than paid for as a field of identical cells. A model
/// whose light depletes the medium needs the grid for any pump. An *unpumped* medium is a state of its
/// own, distinct from a model that reads no inversion at all (`Option::None` in the body of a node,
/// see [`Body::inversion`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Inversion {
    /// A spatially constant normalized inversion `β` over the whole body: an unpumped medium is
    /// `Uniform(0.0)`, a uniformly pumped one `Uniform(1.0)`.
    Uniform(f64),
    /// A normalized inversion `β` resolved on a grid, as a shaped pump produces it.
    Field(InversionField),
    /// The share of the dopant ions that is excited, for a model that computes with absolute
    /// populations.
    Population(Box<Population>),
}
impl Inversion {
    /// Return the absolute population of excited ions, or `None` for an inversion that is only a
    /// shape.
    #[must_use]
    pub const fn as_population(&self) -> Option<&Population> {
        match self {
            Self::Population(population) => Some(population),
            Self::Uniform(_) | Self::Field(_) => None,
        }
    }
}

/// The inversion of an active medium, sampled on a grid over the medium's [`Body`].
///
/// See the [module documentation](self) for what a cell holds and which frame the grid lives in.
#[derive(Debug, Clone, PartialEq)]
pub struct InversionField {
    /// normalized inversion β: one transversal plane per longitudinal step
    slices: Vec<DMatrix<f64>>,
    /// the share of each cell of each plane that lies within the body, from 0 to 1
    filled: Vec<DMatrix<f64>>,
    /// the extent the grid spans, in the optic's frame — the body's own bounding box
    bounds: BoundingBox,
}

impl InversionField {
    /// Lay a grid of the given size over the given [`Body`] and start it out unpumped.
    ///
    /// This is the one place geometry is evaluated: the body's
    /// [`bounding_box`](Body::bounding_box) gives the domain, and points in every cell are tested
    /// against [`contains`](Body::contains) once to record how much of it is medium. Every later
    /// access is a plain index.
    ///
    /// The resolution is an argument rather than a property of the node the body came from: nothing
    /// reads the field yet, so there is nobody to configure it for.
    ///
    /// # Arguments
    ///
    /// - `body`: the volume the field is defined over
    /// - `dimensions`: the number of cells along the body's x, y and z axis
    ///
    /// # Returns
    ///
    /// A field spanning the body's bounding box, with every cell at zero normalized inversion.
    ///
    /// # Errors
    ///
    /// This function returns an error if any of the three dimensions is zero — a grid without cells
    /// has no extent to interpret its ranges against — or if the body cannot state its bounding box.
    pub fn from_body(body: &dyn Body, dimensions: CellIndex) -> OpmResult<Self> {
        let (nx, ny, nz) = dimensions;
        if nx == 0 || ny == 0 || nz == 0 {
            return Err(OpossumError::Other(
                "an inversion field needs at least one cell along each of its axes".into(),
            ));
        }
        let bounds = body.bounding_box()?;
        // Only needed to ask the body where it is - the grid that comes out of it is expressed in
        // the body's own frame and does not keep the placement around.
        let placement = body.isometry();
        let (x_range, y_range, z_range) = (bounds.x_range(), bounds.y_range(), bounds.z_range());
        // Asking a body for many points takes long, so the transversal planes are asked in parallel.
        let filled = (0..nz)
            .into_par_iter()
            .map(|k| {
                // `DMatrix::from_vec` reads its data column by column, and one column of a
                // transversal plane collects the cells sharing an x position. This is the layout
                // `FluenceData` uses for its own transversal field, where the columns count x and
                // the rows count y.
                let mut fractions = Vec::with_capacity(nx * ny);
                for i in 0..nx {
                    for j in 0..ny {
                        // The points of a cell are the centers of the cells of a finer grid.
                        fractions.push(sampled_fraction(|divisions, (u, v, w)| {
                            let point = Point3::new(
                                cell_center(&x_range, nx * divisions, i * divisions + u),
                                cell_center(&y_range, ny * divisions, j * divisions + v),
                                cell_center(&z_range, nz * divisions, k * divisions + w),
                            );
                            body.contains(&placement.transform_point(&point))
                        }));
                    }
                }
                DMatrix::from_vec(ny, nx, fractions)
            })
            .collect();
        let slices = vec![DMatrix::from_element(ny, nx, 0.0); nz];
        Ok(Self {
            slices,
            filled,
            bounds,
        })
    }
    /// Return the extent this [`InversionField`] spans.
    ///
    /// This is the body's own [`bounding_box`](Body::bounding_box), kept as the grid was laid out
    /// over it, and it is stated in the optic's frame like everything else here. Anything evaluating
    /// a profile over the medium needs it: a distribution that decays from a face of the body has to
    /// know where that face is.
    ///
    /// # Returns
    ///
    /// The box the grid covers.
    #[must_use]
    pub const fn bounds(&self) -> BoundingBox {
        self.bounds
    }
    /// Return the number of cells of this [`InversionField`] along its x, y and z axis.
    ///
    /// # Returns
    ///
    /// The size of the grid, which is what was asked of [`InversionField::from_body`].
    #[must_use]
    pub fn dimensions(&self) -> CellIndex {
        self.slices.first().map_or((0, 0, 0), |slice| {
            (slice.ncols(), slice.nrows(), self.slices.len())
        })
    }
    /// Return the volume of a single cell of this [`InversionField`].
    ///
    /// All cells are the same size. Geometry only — the normalized inversion the cells carry is
    /// dimensionless, but the cell volume is what an energy balance over the medium starts from.
    ///
    /// # Returns
    ///
    /// The volume one cell occupies.
    #[must_use]
    pub fn cell_volume(&self) -> Volume {
        let widths = self.cell_widths();
        widths.x * widths.y * widths.z
    }
    /// Return the widths of a cell of this [`InversionField`] along the body's x, y and z axis.
    pub(crate) fn cell_widths(&self) -> Vector3<Length> {
        let (nx, ny, nz) = self.dimensions();
        Vector3::new(
            extent(&self.bounds.x_range()) / to_f64(nx),
            extent(&self.bounds.y_range()) / to_f64(ny),
            extent(&self.bounds.z_range()) / to_f64(nz),
        )
    }
    /// Return how much of the given cell is medium.
    ///
    /// The grid spans the body's bounding box, which is larger than the body itself wherever that is
    /// not a box: a cell may lie outside the body, or be cut by its rim or one of its faces.
    ///
    /// The share is counted from 4 × 4 × 4 points in the cell. A hollow or a tip of the medium that
    /// lies between them is not resolved.
    ///
    /// # Arguments
    ///
    /// - `cell`: the cell to be read
    ///
    /// # Returns
    ///
    /// The share of the cell's volume that lies inside the body, from 0 to 1; 0 if the cell is not
    /// part of the grid at all.
    #[must_use]
    pub fn filled_fraction(&self, cell: CellIndex) -> f64 {
        let (i, j, k) = cell;
        self.filled
            .get(k)
            .and_then(|slice| slice.get((j, i)))
            .copied()
            .unwrap_or(0.0)
    }
    /// Return the volume of the medium in a cell that a ray crosses.
    ///
    /// A ray can cross the medium in a cell where it touches none of the points that
    /// [`InversionField::filled_fraction`] counts. Such a cell holds the medium of one point, so
    /// that the light in it always meets some.
    ///
    /// # Arguments
    ///
    /// - `cell`: the cell the ray crosses
    ///
    /// # Returns
    ///
    /// The volume of the medium in the cell, at least that of one point.
    pub(crate) fn crossed_volume(&self, cell: CellIndex) -> Volume {
        let one_point = 1.0 / to_f64(POINTS_PER_CELL.pow(3));
        self.cell_volume() * self.filled_fraction(cell).max(one_point)
    }
    /// Return the normalized inversion β stored in the given cell.
    ///
    /// # Arguments
    ///
    /// - `cell`: the cell to be read
    ///
    /// # Returns
    ///
    /// The normalized inversion of the medium in the cell, or `None` if the cell is not part of the
    /// grid. How much medium that is, or whether there is any, is what
    /// [`InversionField::filled_fraction`] says.
    #[must_use]
    pub fn population(&self, cell: CellIndex) -> Option<f64> {
        let (i, j, k) = cell;
        self.slices.get(k)?.get((j, i)).copied()
    }
    /// Write the normalized inversion β of the given cell.
    ///
    /// # Arguments
    ///
    /// - `cell`: the cell to be written
    /// - `population`: the normalized inversion to store
    ///
    /// # Errors
    ///
    /// This function returns an error if the cell is not part of the grid. Writing a cell that lies
    /// outside the body is *not* an error: how much medium a cell holds is a question for
    /// [`InversionField::filled_fraction`], and a producer sweeping a region should not have to be
    /// right about the body's outline to be allowed to write.
    pub fn set_population(&mut self, cell: CellIndex, population: f64) -> OpmResult<()> {
        let (i, j, k) = cell;
        let Some(entry) = self
            .slices
            .get_mut(k)
            .and_then(|slice| slice.get_mut((j, i)))
        else {
            return Err(OpossumError::Other(format!(
                "the cell {cell:?} is not part of an inversion field of the size {:?}",
                self.dimensions()
            )));
        };
        *entry = population;
        Ok(())
    }
    /// Multiply the population of every cell by the given factor.
    ///
    /// # Arguments
    ///
    /// - `factor`: what one unit of the present populations amounts to in the new ones
    pub(crate) fn rescale(&mut self, factor: f64) {
        for slice in &mut self.slices {
            *slice *= factor;
        }
    }
    /// Return the cell the given point falls into.
    ///
    /// This is what connects the grid back to the rest of the simulation: a ray hits the medium
    /// somewhere, and this says which cell that somewhere is.
    ///
    /// # Arguments
    ///
    /// - `local_point`: the point to be located, given **in the frame of the optic** the medium
    ///   belongs to. A caller holding a global point — a ray position, say — inverse transforms it
    ///   by the node's [`effective_node_iso`](crate::core_optics::OpticNodeExt::effective_node_iso)
    ///   first. The field does not do that itself on purpose: it would have to keep a copy of a
    ///   placement it does not own and cannot notice changing.
    ///
    /// # Returns
    ///
    /// The index of the cell containing the point, or `None` if the point lies outside the grid.
    ///
    /// A point whose `cells_from_start` is exactly equal to the cell count (i.e. it lands
    /// precisely on the upper boundary of the grid) is clamped to the last cell on that axis so
    /// that a DDA traversal starting at the far face still covers the full grid. Points strictly
    /// outside the boundary (where `cells_from_start > count`, so `floor` exceeds `count` or
    /// equals it only with a fractional remainder) still return `None`.
    #[must_use]
    pub fn cell_at(&self, local_point: &Point3<Length>) -> Option<CellIndex> {
        let (nx, ny, nz) = self.dimensions();
        let index = |position: Length, range: &Range<Length>, count: usize| {
            let cells_from_start = ((position - range.start) / extent(range)).value * to_f64(count);
            let index = try_f64_to_usize(cells_from_start.floor())?;
            if index < count {
                Some(index)
            } else if index == count && (cells_from_start - to_f64(count)).abs() < f64::EPSILON {
                // Exactly at the upper boundary: clamp to the last cell so that a ray
                // starting at the far face can still enter the DDA traversal.
                count.checked_sub(1)
            } else {
                None
            }
        };
        Some((
            index(local_point.x, &self.bounds.x_range(), nx)?,
            index(local_point.y, &self.bounds.y_range(), ny)?,
            index(local_point.z, &self.bounds.z_range(), nz)?,
        ))
    }
    /// Return the center of the given cell.
    ///
    /// The exact inverse of [`InversionField::cell_at`], and the direction anything writing into the
    /// field needs: a pump profile is a function of position, so it has to be told where the cell it
    /// is about to fill actually sits. It always lies within the bounds of the medium, also for a
    /// cell the body only cuts.
    ///
    /// # Arguments
    ///
    /// - `cell`: the cell to locate
    ///
    /// # Returns
    ///
    /// The center of the cell **in the frame of the optic** the medium belongs to — the same frame
    /// [`InversionField::cell_at`] expects its point in — or `None` if the cell is not part of the
    /// grid.
    #[must_use]
    pub fn cell_center(&self, cell: CellIndex) -> Option<Point3<Length>> {
        let (nx, ny, nz) = self.dimensions();
        let (i, j, k) = cell;
        if i >= nx || j >= ny || k >= nz {
            return None;
        }
        Some(Point3::new(
            cell_center(&self.bounds.x_range(), nx, i),
            cell_center(&self.bounds.y_range(), ny, j),
            cell_center(&self.bounds.z_range(), nz, k),
        ))
    }

    /// Walk a ray through the grid cell by cell, returning each traversed cell paired with the
    /// exact arc length the ray spends inside it (Amanatides–Woo grid traversal).
    ///
    /// The ray is expressed **in the field's own frame** (the optic's local frame). The caller
    /// transforms the global ray origin and direction into that frame before calling this method —
    /// [`Body::isometry`] supplies the transform, and the body's own
    /// [`Isometry::inverse_transform_point`](crate::utils::geom_transformation::Isometry::inverse_transform_point)
    /// and
    /// [`Isometry::inverse_transform_vector_f64`](crate::utils::geom_transformation::Isometry::inverse_transform_vector_f64)
    /// apply it.
    ///
    /// `direction` **must be unit length** so that the parametric distances in the walk directly
    /// equal arc lengths: `position_at_t = origin + direction * t`. The caller is responsible for
    /// normalising; this method does not check.
    ///
    /// The return value is an owned `Vec` rather than a borrowing iterator, so that a model can walk
    /// all rays of a pass first and change the cells of the field afterwards — the same rationale as
    /// [`cells`].
    ///
    /// # Arguments
    ///
    /// - `origin`: start of the ray, in the optic's local frame.
    /// - `direction`: unit direction vector (dimensionless).
    ///
    /// # Returns
    ///
    /// A list of `(cell, path_length)` pairs in traversal order. The cells are the unique grid
    /// cells the ray passes through; the arc lengths sum to the total chord of the ray through the
    /// grid's bounding box (clipped so that points behind the origin are excluded). Returns an
    /// empty list if the ray misses the grid entirely, if `t_exit ≤ t_enter`, or if the grid has
    /// no cells along any axis.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn traverse(
        &self,
        origin: &Point3<Length>,
        direction: &Vector3<f64>,
    ) -> Vec<(CellIndex, Length)> {
        use uom::si::length::meter;

        let (nx, ny, nz) = self.dimensions();
        if nx == 0 || ny == 0 || nz == 0 {
            return Vec::new();
        }

        let x_range = self.bounds.x_range();
        let y_range = self.bounds.y_range();
        let z_range = self.bounds.z_range();

        // All t-values are in SI metres; direction is unit so t equals arc length in metres.
        let cell_w = [
            extent(&x_range).value / to_f64(nx),
            extent(&y_range).value / to_f64(ny),
            extent(&z_range).value / to_f64(nz),
        ];
        let lo = [
            x_range.start.value,
            y_range.start.value,
            z_range.start.value,
        ];
        let org = [origin.x.value, origin.y.value, origin.z.value];
        let dir = [direction.x, direction.y, direction.z];

        let Some((t_bounds, t_exit)) = self.clip(origin, direction) else {
            return Vec::new();
        };
        // The walk begins no earlier than the ray does.
        let t_enter = t_bounds.max(0.0);
        if t_enter >= t_exit {
            return Vec::new();
        }

        // The cell the ray enters first. The entry lies on the boundary of the grid or inside it, so
        // only rounding can put it outside, where it would belong to no cell.
        let entry_on = |position: Length, component: f64, range: &Range<Length>| {
            (position + component * Length::new::<meter>(t_enter))
                .max(range.start)
                .min(range.end)
        };
        let entry = Point3::new(
            entry_on(origin.x, dir[0], &x_range),
            entry_on(origin.y, dir[1], &y_range),
            entry_on(origin.z, dir[2], &z_range),
        );
        let Some(start_cell) = self.cell_at(&entry) else {
            return Vec::new();
        };

        let counts = [nx, ny, nz];
        let mut cell = <[_; 3]>::from(start_cell);

        // Per-axis DDA state (all in metres from the ray origin).
        // `t_max[a]` = t at which the ray next crosses a boundary on axis a.
        // `t_delta[a]` = distance between consecutive boundaries on axis a.
        // Both stay at INFINITY for axes the ray does not traverse (dir[a] == 0).
        let mut t_max = [f64::INFINITY; 3];
        let mut t_delta = [f64::INFINITY; 3];
        // step direction per axis: +1 forward, -1 backward, 0 parallel (never advanced)
        let mut step_dir = [0i32; 3];

        for a in 0..3 {
            if dir[a] > 0.0 {
                step_dir[a] = 1;
                t_max[a] = (cell_w[a].mul_add(to_f64(cell[a] + 1), lo[a]) - org[a]) / dir[a];
                t_delta[a] = cell_w[a] / dir[a];
            } else if dir[a] < 0.0 {
                step_dir[a] = -1;
                t_max[a] = (cell_w[a].mul_add(to_f64(cell[a]), lo[a]) - org[a]) / dir[a];
                t_delta[a] = cell_w[a] / (-dir[a]);
            }
        }

        let mut result = Vec::new();
        let mut t_cur = t_enter;

        loop {
            // Advance along the axis whose next boundary is closest.
            let a = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
                0
            } else if t_max[1] <= t_max[2] {
                1
            } else {
                2
            };

            let t_step = t_max[a].min(t_exit);
            let ds = t_step - t_cur;
            if ds > 0.0 {
                result.push((cell.into(), Length::new::<meter>(ds)));
            }
            t_cur = t_step;
            if t_cur >= t_exit {
                break;
            }

            // Move to the neighbouring cell and update the next-boundary distance.
            if step_dir[a] == 1 {
                let new_idx = cell[a] + 1;
                if new_idx >= counts[a] {
                    break;
                }
                cell[a] = new_idx;
            } else {
                // step_dir[a] == -1 (never 0 since t_max[a] < INFINITY here)
                if cell[a] == 0 {
                    break;
                }
                cell[a] -= 1;
            }
            t_max[a] += t_delta[a];
        }

        result
    }
    /// Return the cells a ray crosses inside the body, each with the length the ray travels in it.
    ///
    /// This is the walk every grid-based gain model integrates over: a model weights each length
    /// with its own gain per length at the population of the cell. The lengths are clipped to the
    /// chord through the body, so a cell cut by a curved surface counts only with the part inside
    /// the medium. In a cell that is not all medium, the midpoint of the clipped part decides
    /// whether the ray meets the medium there.
    ///
    /// # Arguments
    ///
    /// * `body` - the body this field was laid over: its placement, its chord and its outline.
    /// * `ray` - the ray, starting where it enters the body.
    ///
    /// # Returns
    ///
    /// The pairs (cell, length) in the order the ray crosses the cells. The list is empty if the
    /// ray has no direction or does not pass through the body.
    pub(crate) fn segments_along(&self, body: &dyn Body, ray: &Ray) -> Vec<(CellIndex, Length)> {
        use uom::si::length::meter;

        // The walk needs a unit direction, so that parametric distances equal arc lengths.
        let direction = ray.direction();
        let norm = direction.norm();
        if !norm.is_normal() {
            return Vec::new();
        }
        let iso = body.isometry();
        let local_origin = iso.inverse_transform_point(&ray.position());
        let local_dir = iso.inverse_transform_vector_f64(&(direction / norm));
        // t = 0 at the entrance surface, where the refracted ray starts, t_body_exit at the exit.
        let t_body_exit = match body.path_length_inside(ray) {
            Some(chord) if chord.value > 0.0 => chord.value,
            _ => return Vec::new(),
        };
        let cells = self.traverse(&local_origin, &local_dir);
        let mut segments = Vec::with_capacity(cells.len());
        let mut t_cur = 0.0_f64;
        for (cell, ds) in cells {
            let (t_start, t_end) = (t_cur, t_cur + ds.value);
            t_cur = t_end;
            let (t_lo, t_hi) = (t_start.max(0.0), t_end.min(t_body_exit));
            if t_hi <= t_lo {
                continue;
            }
            // Asking the body takes long, and a filled cell needs no asking.
            let meets_medium = || {
                let t_mid = f64::midpoint(t_lo, t_hi);
                let displacement = local_dir.map(|v| Length::new::<meter>(v * t_mid));
                body.contains(&iso.transform_point(&(local_origin + displacement)))
            };
            if self.filled_fraction(cell) >= 1.0 || meets_medium() {
                segments.push((cell, Length::new::<meter>(t_hi - t_lo)));
            }
        }
        segments
    }
    /// Return the integral of β along the crystal axis and the length of that axis in the body.
    ///
    /// The crystal axis runs through the middle of the aperture along the body's local z axis, from
    /// where it enters the body to where it leaves it. It is what an axial gain refers to, because
    /// before a trace no beam is known.
    ///
    /// # Arguments
    ///
    /// * `body` - the body this field was laid over.
    ///
    /// # Returns
    ///
    /// The pair (∫β ds, length) along the axis.
    ///
    /// # Errors
    ///
    /// This function returns an error if the axis does not pass through the body.
    pub(crate) fn along_axis(&self, body: &dyn Body) -> OpmResult<(Length, Length)> {
        self.along_line(body, &Point3::origin(), &Vector3::z())
            .ok_or_else(|| {
                OpossumError::Other("the crystal axis does not pass through the medium".into())
            })
    }
    /// Return the integral of β along a straight line and the length of that line in the body.
    ///
    /// The line has no beginning: it is followed from where it enters the body to where it leaves it,
    /// wherever on it the given point lies.
    ///
    /// # Arguments
    ///
    /// * `body` - the body this field was laid over.
    /// * `point` - a point of the line, in the optic's frame.
    /// * `direction` - the unit direction of the line, in the optic's frame.
    ///
    /// # Returns
    ///
    /// The pair (∫β ds, length) along the line, or `None` if it does not pass through the body.
    pub(super) fn along_line(
        &self,
        body: &dyn Body,
        point: &Point3<Length>,
        direction: &Vector3<f64>,
    ) -> Option<(Length, Length)> {
        use uom::si::length::meter;

        // The entrance is searched coarsely, then refined by bisection to well below a nanometer.
        const SAMPLES: usize = 64;
        const BISECTIONS: usize = 60;
        let iso = body.isometry();
        let (t_enter, t_exit) = self.clip(point, direction)?;
        let on_line =
            |t: f64| iso.transform_point(&(point + direction.map(|c| Length::new::<meter>(c * t))));
        let at = |i: usize| (t_exit - t_enter).mul_add(to_f64(i) / to_f64(SAMPLES), t_enter);
        let first_inside = (0..=SAMPLES).find(|i| body.contains(&on_line(at(*i))))?;
        let mut inside = at(first_inside);
        if first_inside > 0 {
            let mut outside = at(first_inside - 1);
            for _ in 0..BISECTIONS {
                let middle = f64::midpoint(outside, inside);
                if body.contains(&on_line(middle)) {
                    inside = middle;
                } else {
                    outside = middle;
                }
            }
        }
        let line = Ray::new(
            on_line(inside),
            iso.transform_vector_f64(direction),
            // the walk does not depend on the colour or the energy of the ray
            Length::new::<nanometer>(1000.0),
            Energy::new::<joule>(1.0),
        )
        .ok()?;
        let length = body.path_length_inside(&line)?;
        let beta_length = self
            .segments_along(body, &line)
            .into_iter()
            .filter_map(|(cell, ds)| Some(ds * self.population(cell)?))
            .fold(Length::zero(), |sum, beta_length| sum + beta_length);
        Some((beta_length, length))
    }
    /// Return where a line enters and leaves the box the grid spans.
    ///
    /// # Arguments
    ///
    /// * `origin`, `direction` - as for [`InversionField::traverse`].
    ///
    /// # Returns
    ///
    /// The two distances from the origin along the line in meters, negative behind it, or `None` if
    /// the line misses the box or has no direction.
    fn clip(&self, origin: &Point3<Length>, direction: &Vector3<f64>) -> Option<(f64, f64)> {
        let ranges = [
            self.bounds.x_range(),
            self.bounds.y_range(),
            self.bounds.z_range(),
        ];
        let (mut enters, mut leaves) = (f64::NEG_INFINITY, f64::INFINITY);
        for ((range, start), component) in ranges.iter().zip(&origin.coords).zip(direction) {
            if *component == 0.0 {
                // The line runs along this side of the box: all of it lies between the ends or none.
                if range.contains(start) {
                    continue;
                }
                return None;
            }
            let to = |end: Length| (end - *start).value / component;
            let (one, other) = (to(range.start), to(range.end));
            enters = enters.max(one.min(other));
            leaves = leaves.min(one.max(other));
        }
        (enters < leaves && leaves.is_finite()).then_some((enters, leaves))
    }
    /// Return the integral of β over the medium, `Σ β · V_cell` weighted with how much of each cell
    /// is medium.
    ///
    /// It is what a stored energy refers to: the volume the medium would fill if it were excited
    /// everywhere to the peak of the pump.
    #[must_use]
    pub(crate) fn volume_integral(&self) -> Volume {
        self.cell_volume() * self.excited_and_total_medium(cells(self.dimensions())).0
    }
    /// Add up how much medium the given cells hold and how much of it is excited.
    ///
    /// # Arguments
    ///
    /// * `cells` - the cells; one that is not part of the grid holds no medium.
    ///
    /// # Returns
    ///
    /// The sum of β, weighted with how much of each cell is medium, and the medium, both counted in
    /// full cells.
    pub(super) fn excited_and_total_medium(
        &self,
        cells: impl Iterator<Item = CellIndex>,
    ) -> (f64, f64) {
        cells
            .filter_map(|cell| Some((self.population(cell)?, self.filled_fraction(cell))))
            .fold((0.0, 0.0), |(excited, medium), (beta, filled)| {
                (beta.mul_add(filled, excited), medium + filled)
            })
    }
}

/// Iterate over every cell of a grid of the given size.
///
/// This takes the dimensions rather than the field itself on purpose: a producer walks the cells
/// *while writing into them*, and an iterator borrowing the field would rule that out.
///
/// # Arguments
///
/// - `dimensions`: the size of the grid, as reported by [`InversionField::dimensions`]
///
/// # Returns
///
/// Every cell index of that grid, once.
pub fn cells(dimensions: CellIndex) -> impl Iterator<Item = CellIndex> {
    let (nx, ny, nz) = dimensions;
    (0..nx).flat_map(move |i| (0..ny).flat_map(move |j| (0..nz).map(move |k| (i, j, k))))
}

/// Return how much of a cell is medium.
///
/// Most cells lie fully inside or outside a body, so the outermost points and the center are asked
/// first, and only where they disagree all of them.
///
/// # Arguments
///
/// - `is_medium`: whether the medium is found at a point of the cell, given by how many parts each
///   axis of the cell is divided into and which of the parts the point is the center of
///
/// # Returns
///
/// The share of the points that lie in the medium, from 0 to 1.
fn sampled_fraction(is_medium: impl Fn(usize, CellIndex) -> bool) -> f64 {
    let center = is_medium(1, (0, 0, 0));
    let outermost = |i: usize| i * (POINTS_PER_CELL - 1);
    if cells((2, 2, 2)).all(|(u, v, w)| {
        is_medium(POINTS_PER_CELL, (outermost(u), outermost(v), outermost(w))) == center
    }) {
        return if center { 1.0 } else { 0.0 };
    }
    let points = (POINTS_PER_CELL, POINTS_PER_CELL, POINTS_PER_CELL);
    let in_medium = cells(points)
        .filter(|point| is_medium(POINTS_PER_CELL, *point))
        .count();
    to_f64(in_medium) / to_f64(cells(points).count())
}

/// Return how far the given range reaches.
///
/// # Arguments
///
/// - `range`: the range to be measured
///
/// # Returns
///
/// The distance between the start and the end of the range.
fn extent(range: &Range<Length>) -> Length {
    range.end - range.start
}

/// Return the center of one cell of an evenly divided range.
///
/// # Arguments
///
/// - `range`: the range covered by all cells together
/// - `count`: the number of cells the range is divided into
/// - `index`: the index of the cell in question
///
/// # Returns
///
/// The position of the center of the cell.
fn cell_center(range: &Range<Length>, count: usize, index: usize) -> Length {
    range.start + extent(range) * ((to_f64(index) + 0.5) / to_f64(count))
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        apertures::{CircleShape, Outline},
        core_optics::{OpticNode, node_attr::NodePositioning},
        degree,
        geometry::{Extruded, Face, GeometryKind, Sphere, SurfaceShape},
        material::Material,
        millimeter,
        nodes::{
            Lens,
            test_helper::helper::{body_of, placed_geometry},
        },
        utils::geom_transformation::Isometry,
    };
    use approx::assert_abs_diff_eq;
    use nalgebra::Vector3;
    use std::f64::consts::PI;
    use uom::si::f64::Angle;

    /// Create a disk of the given thickness and radius, placed by the given isometry.
    fn disk(thickness: Length, radius: Length, placement: Isometry) -> OpmResult<Extruded> {
        let mut disk = Extruded::new(
            Isometry::identity(),
            Face::new(SurfaceShape::Plane, Isometry::identity()),
            Face::new(SurfaceShape::Plane, Isometry::new_along_z(thickness)?),
            Outline::new(CircleShape::new(radius)?, None)?,
            Material::default(),
        )?;
        disk.move_by(&placement);
        Ok(disk)
    }
    #[test]
    fn the_grid_has_the_requested_shape() -> OpmResult<()> {
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (7, 5, 3))?;
        assert_eq!(field.dimensions(), (7, 5, 3));
        // The disk fills its own bounding box in z and spans twice its radius transversally, so
        // the cells come out as that box divided by the requested number of them.
        assert_abs_diff_eq!(
            field.cell_volume().value,
            (millimeter!(10.0) / 7.0 * millimeter!(10.0) / 5.0 * millimeter!(10.0) / 3.0).value,
            epsilon = 1e-18
        );
        Ok(())
    }
    #[test]
    fn a_grid_needs_at_least_one_cell_per_axis() -> OpmResult<()> {
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        for dimensions in [(0, 4, 4), (4, 0, 4), (4, 4, 0)] {
            assert!(InversionField::from_body(&body, dimensions).is_err());
        }
        assert!(InversionField::from_body(&body, (1, 1, 1)).is_ok());
        Ok(())
    }
    #[test]
    fn the_grid_spans_the_bounding_box_of_the_body() -> OpmResult<()> {
        // The field keeps the box it was laid out over, so a profile can ask where a face of the
        // medium is without going back to the body it came from.
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (4, 4, 4))?;
        assert_eq!(field.bounds(), body.bounding_box()?);
        Ok(())
    }
    #[test]
    fn every_cell_center_maps_back_to_its_own_cell() -> OpmResult<()> {
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let dimensions = (7, 5, 3);
        let field = InversionField::from_body(&body, dimensions)?;
        for cell in cells(dimensions) {
            let center = field
                .cell_center(cell)
                .ok_or_else(|| OpossumError::Other(format!("cell {cell:?} has no center")))?;
            assert_eq!(field.cell_at(&center), Some(cell));
        }
        // Points strictly outside the grid return None.
        assert_eq!(field.cell_at(&millimeter!(0.0, 0.0, -0.1)), None);
        // A point exactly on the upper boundary is clamped to the last cell so a DDA ray
        // starting at the far face can still traverse the full grid.
        assert_eq!(field.cell_at(&millimeter!(0.0, 0.0, 10.0)), Some((3, 2, 2)));
        // Points beyond the boundary (cells_from_start > count, not exactly equal) still → None.
        assert_eq!(field.cell_at(&millimeter!(5.1, 0.0, 5.0)), None);
        assert_eq!(field.cell_at(&millimeter!(0.0, -5.1, 5.0)), None);
        Ok(())
    }
    #[test]
    fn a_cell_center_sits_where_the_grid_puts_it() -> OpmResult<()> {
        // The disk spans -5..5 mm transversally and 0..10 mm in z, so with four cells per axis the
        // first cell is centered an eighth of the way in on each of them.
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (4, 4, 4))?;
        let center = field
            .cell_center((0, 0, 0))
            .ok_or_else(|| OpossumError::Other("the first cell has no center".into()))?;
        for (found, expected) in [
            (center.x, millimeter!(-3.75)),
            (center.y, millimeter!(-3.75)),
            (center.z, millimeter!(1.25)),
        ] {
            assert_abs_diff_eq!(found.value, expected.value, epsilon = 1e-15);
        }
        // Cells outside the grid have no center, on every axis.
        for cell in [(4, 0, 0), (0, 4, 0), (0, 0, 4)] {
            assert_eq!(field.cell_center(cell), None);
        }
        Ok(())
    }
    /// The grid spans the box around the disk, so its transversal corners stick out of the round
    /// cross section while its center is well within it, and the rim cuts the cells between them.
    ///
    /// A single cell over the disk of 5 mm radius has its points at ±1.25 mm and ±3.75 mm. Only the
    /// four with both at 3.75 mm lie outside, 5.3 mm from the axis: 12 of 16 are medium.
    #[test]
    fn the_filled_fraction_follows_the_cross_section() -> OpmResult<()> {
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (8, 8, 4))?;
        for (cell, fraction) in [
            ((3, 3, 0), 1.0),
            ((4, 4, 3), 1.0),
            ((0, 0, 0), 0.0),
            ((7, 0, 0), 0.0),
            ((0, 7, 0), 0.0),
            ((7, 7, 3), 0.0),
            // a cell that is not part of the grid at all holds no medium either
            ((8, 0, 0), 0.0),
        ] {
            assert_abs_diff_eq!(field.filled_fraction(cell), fraction);
        }
        let single = InversionField::from_body(&body, (1, 1, 1))?;
        assert_abs_diff_eq!(single.filled_fraction((0, 0, 0)), 0.75);
        Ok(())
    }
    /// A cell a ray crosses always holds some medium for the light to act on: all of the cell in the
    /// middle of a disk, and one of its 64 points in a corner of the grid, where no point counts.
    #[test]
    fn a_crossed_cell_always_holds_some_medium() -> OpmResult<()> {
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (8, 8, 4))?;
        let whole = field.cell_volume();
        assert_eq!(field.crossed_volume((4, 4, 3)), whole);
        assert_eq!(field.crossed_volume((0, 0, 0)), whole / 64.0);
        Ok(())
    }
    /// A round body, 9 mm in radius and 10 mm long on its axis, between the given front and a plane
    /// rear face, both turned by the given angle about the y axis.
    fn rod(front: SurfaceShape, tilt: Angle) -> OpmResult<Extruded> {
        let turned = Isometry::new(
            millimeter!(0.0, 0.0, 0.0),
            Point3::new(degree!(0.0), tilt, degree!(0.0)),
        )?;
        Extruded::new(
            Isometry::identity(),
            Face::new(front, turned),
            Face::new(
                SurfaceShape::Plane,
                Isometry::new_along_z(millimeter!(10.0))?.append(&turned),
            ),
            Outline::new(CircleShape::new(millimeter!(9.0))?, None)?,
            Material::default(),
        )
    }
    /// The cells hold as much medium as the body has volume, whatever faces cut them.
    ///
    /// With r = 9 mm and L = 10 mm on the axis, a rod holds π·r²·L, also between two faces turned
    /// alike, because the length averages to L over the cross section. A convex front of R = 20 mm
    /// takes away what lies beside its cap of the height h = R − √(R² − r²):
    /// π·r²·h − π·h²·(3R − h)/3.
    ///
    /// Tolerance: 48 × 44 cells with 4 points per axis put about N = 184 points across the
    /// diameter. Each of the 2N ends of the point rows misses the rim by up to half a point spacing
    /// d, with a standard deviation of d/√12. The two mirror planes the grid shares with the circle
    /// make four ends alike, so the misses add up to 2·d²·√(2N/12) of the cross section
    /// π·(N·d/2)²: a relative 4.2·10⁻⁴, four of which are 1.7·10⁻³. At the faces the ends spread
    /// evenly over a point spacing and cancel further. One point per cell would miss eight times as
    /// much.
    #[test]
    fn the_cells_hold_the_volume_of_the_body() -> OpmResult<()> {
        let (radius, length, curvature) = (0.009_f64, 0.010_f64, 0.020_f64);
        let cylinder = PI * radius.powi(2) * length;
        let height = curvature - (curvature.powi(2) - radius.powi(2)).sqrt();
        let beside_the_cap =
            PI * radius.powi(2) * height - PI * height.powi(2) * (3.0 * curvature - height) / 3.0;
        let convex = SurfaceShape::Sphere(Sphere::new(millimeter!(20.0))?);
        for (name, body, volume) in [
            ("flat", rod(SurfaceShape::Plane, degree!(0.0))?, cylinder),
            ("turned", rod(SurfaceShape::Plane, degree!(30.0))?, cylinder),
            (
                "convex",
                rod(convex, degree!(0.0))?,
                cylinder - beside_the_cap,
            ),
        ] {
            let held = filled(&body, (48, 44, 16))?.volume_integral().value;
            assert!(
                (held / volume - 1.0).abs() < 1.7e-3,
                "{name}: the cells hold {held} m³ of {volume} m³"
            );
        }
        Ok(())
    }
    #[test]
    fn the_grid_follows_the_frame_of_the_optic() -> OpmResult<()> {
        // Moving and tilting the component must not change the field at all: the grid is laid out
        // in the component's own frame, and the field keeps no record of where that frame is. This
        // is what lets it outlive a pass without going stale when the node is realigned.
        let placement = Isometry::new(
            millimeter!(20.0, -5.0, 100.0),
            Point3::new(degree!(15.0), degree!(-10.0), degree!(30.0)),
        )?;
        let dimensions = (8, 8, 3);
        let upright = InversionField::from_body(
            &disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?,
            dimensions,
        )?;
        let placed = InversionField::from_body(
            &disk(millimeter!(10.0), millimeter!(5.0), placement)?,
            dimensions,
        )?;
        for cell in cells(dimensions) {
            assert_abs_diff_eq!(upright.filled_fraction(cell), placed.filled_fraction(cell));
        }
        // ... and a point of the medium, stated in that frame, lands in the same cell either way
        let on_the_axis = millimeter!(0.0, 0.0, 5.0);
        assert_eq!(upright.cell_at(&on_the_axis), placed.cell_at(&on_the_axis));
        assert!(upright.cell_at(&on_the_axis).is_some());
        Ok(())
    }
    #[test]
    fn a_population_can_be_written_and_read_back() -> OpmResult<()> {
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let mut field = InversionField::from_body(&body, (4, 4, 2))?;
        // A fresh field is unpumped everywhere.
        assert!(cells((4, 4, 2)).all(|cell| field.population(cell) == Some(0.0)));
        let population = 0.7;
        field.set_population((1, 2, 1), population)?;
        assert_eq!(field.population((1, 2, 1)), Some(population));
        // ... and only that one cell changed
        assert_eq!(field.population((2, 1, 1)), Some(0.0));
        // Cells outside the grid can neither be read nor written.
        assert_eq!(field.population((4, 0, 0)), None);
        assert_eq!(field.population((0, 0, 2)), None);
        assert!(field.set_population((0, 0, 2), population).is_err());
        Ok(())
    }
    #[test]
    fn a_field_over_the_volume_of_a_lens() -> OpmResult<()> {
        // The whole point of the exercise: the domain comes from a real component, through the
        // body its own surfaces and optic shape enclose.
        let mut lens = Lens::default();
        lens.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let geometry = placed_geometry(&lens)?;
        let field = InversionField::from_body(body_of(&geometry)?, (9, 9, 5))?;
        assert_eq!(field.dimensions(), (9, 9, 5));
        // the axis of the lens runs through the middle column of cells, which is all medium
        assert!((0..5).all(|k| field.filled_fraction((4, 4, k)) > 0.9));
        // ... while the corners of the box are outside the round optic shape
        assert_abs_diff_eq!(field.filled_fraction((0, 0, 2)), 0.0);
        Ok(())
    }

    // --- traverse tests ---
    //
    // These tests lock the Amanatides–Woo grid-traversal primitive independently of the physics
    // that consume it. Every test checks geometric invariants only (path lengths, cell ordering)
    // — not gain — so they stand regardless of how the gain model evolves.

    #[test]
    fn traverse_on_axis_ray_yields_equal_z_cells() -> OpmResult<()> {
        // An on-axis ray through a (1,1,4) grid must visit exactly four z-cells of equal length.
        // z-range is [0, 10 mm], so each cell is 2.5 mm deep.
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (1, 1, 4))?;
        let origin = millimeter!(0.0, 0.0, -5.0); // starts before the disk
        let direction = Vector3::new(0.0, 0.0, 1.0);
        let segs = field.traverse(&origin, &direction);
        assert_eq!(segs.len(), 4, "expected 4 z-cells, got {:?}", segs);
        for &(_, ds) in &segs {
            assert_abs_diff_eq!(ds.value, millimeter!(2.5).value, epsilon = 1e-12);
        }
        Ok(())
    }

    #[test]
    fn traverse_path_lengths_sum_to_chord() -> OpmResult<()> {
        // For any ray that passes through the grid, the sum of all emitted path lengths must equal
        // the total chord clipped to the bounding box. Checked on-axis and oblique.
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (4, 4, 8))?;

        // On-axis: chord = 10 mm.
        let sum_axis: f64 = field
            .traverse(&millimeter!(0.0, 0.0, -5.0), &Vector3::new(0.0, 0.0, 1.0))
            .iter()
            .map(|&(_, ds)| ds.value)
            .sum();
        assert_abs_diff_eq!(sum_axis, millimeter!(10.0).value, epsilon = 1e-12);

        // 5° oblique (small enough that the ray does not clip against the side of the disk):
        // chord = 10 mm / cos(5°).
        let theta = 5_f64.to_radians();
        let dir = Vector3::new(theta.sin(), 0.0, theta.cos());
        let sum_oblique: f64 = field
            .traverse(&millimeter!(0.0, 0.0, -5.0), &dir)
            .iter()
            .map(|&(_, ds)| ds.value)
            .sum();
        let expected = millimeter!(10.0).value / theta.cos();
        assert_abs_diff_eq!(sum_oblique, expected, epsilon = 1e-10);
        Ok(())
    }

    #[test]
    fn traverse_a_miss_returns_empty() -> OpmResult<()> {
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (4, 4, 4))?;

        // Ray starts past the exit face and continues onward.
        assert!(
            field
                .traverse(&millimeter!(0.0, 0.0, 15.0), &Vector3::new(0.0, 0.0, 1.0))
                .is_empty()
        );

        // Ray passes entirely beside the disk (x too large).
        assert!(
            field
                .traverse(&millimeter!(10.0, 0.0, 5.0), &Vector3::new(0.0, 0.0, 1.0))
                .is_empty()
        );

        // Ray heading in the wrong direction (away from disk).
        assert!(
            field
                .traverse(&millimeter!(0.0, 0.0, -5.0), &Vector3::new(0.0, 0.0, -1.0))
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn traverse_cells_are_visited_in_ray_order() -> OpmResult<()> {
        // For an on-axis ray in +z, consecutive cells must increase the z-index by one.
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (1, 1, 8))?;
        let segs = field.traverse(&millimeter!(0.0, 0.0, -1.0), &Vector3::new(0.0, 0.0, 1.0));
        assert_eq!(segs.len(), 8);
        for w in segs.windows(2) {
            let ((_, _, k0), _) = w[0];
            let ((_, _, k1), _) = w[1];
            assert_eq!(k1, k0 + 1, "z-index must increase by one each step");
        }
        Ok(())
    }

    #[test]
    fn traverse_x_boundary_crossing_gives_exact_path_lengths() -> OpmResult<()> {
        // Two-cell grid in x, ray in +x direction starting inside cell 0.
        // The x-range is [-5, 5] mm so the boundary is at x = 0.
        // Starting at x = -2.5 mm: cell 0 has 2.5 mm remaining, cell 1 has 5 mm.
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (2, 1, 1))?;
        let origin = millimeter!(-2.5, 0.0, 5.0);
        let direction = Vector3::new(1.0, 0.0, 0.0);
        let segs = field.traverse(&origin, &direction);
        assert_eq!(segs.len(), 2, "expected exactly 2 cells: {:?}", segs);
        assert_abs_diff_eq!(segs[0].1.value, millimeter!(2.5).value, epsilon = 1e-12);
        assert_abs_diff_eq!(segs[1].1.value, millimeter!(5.0).value, epsilon = 1e-12);
        // The total equals the clipped chord.
        let total: f64 = segs.iter().map(|&(_, ds)| ds.value).sum();
        assert_abs_diff_eq!(total, millimeter!(7.5).value, epsilon = 1e-12);
        Ok(())
    }

    #[test]
    fn traverse_crossing_at_one_third_is_exact() -> OpmResult<()> {
        // Two x-cells, ray in +x crossing the x=0 boundary after exactly 1/3 of the full chord.
        // x-range = [-5, 5] mm; full chord = 10 mm; boundary at x=0.
        // A ray from x=-5 to x=5 with the boundary at x=0 splits the chord into 5/10 and 5/10.
        // For an unequal split: use a sub-chord. Starting at x=-5 mm (grid entry), going +x:
        //   cell 0 (x∈[-5,0]): ds = 5 mm
        //   cell 1 (x∈[0,5]):  ds = 5 mm
        // For a crossing at 1/3 of the total chord (10 mm), the ray must enter at x=-5 and the
        // boundary must appear at t = 10/3 mm from entry. Use x-range: [-5, 5] with 2 cells.
        // The boundary is at x = 0 = midpoint. To have the boundary at 1/3: shift origin.
        // Origin at x = -10/3 mm ≈ -3.333 mm, direction +x.
        // Remaining in cell 0 from that point: 0 - (-10/3) = 10/3 mm.
        // Cell 1 full width: 5 mm.
        // Total chord (from -10/3 to +5): 5 + 10/3 = 25/3 mm.
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let field = InversionField::from_body(&body, (2, 1, 1))?;
        let x_start = -10.0 / 3.0; // mm — not a cell boundary for the 2-cell grid
        let origin = millimeter!(x_start, 0.0, 5.0);
        let direction = Vector3::new(1.0, 0.0, 0.0);
        let segs = field.traverse(&origin, &direction);
        assert_eq!(segs.len(), 2);
        let ds_a_expected = 10.0 / 3.0; // mm (distance from x_start to x=0)
        let ds_b_expected = 5.0; // mm (x=0 to x=5, full width of cell 1)
        assert_abs_diff_eq!(
            segs[0].1.value,
            millimeter!(ds_a_expected).value,
            epsilon = 1e-12
        );
        assert_abs_diff_eq!(
            segs[1].1.value,
            millimeter!(ds_b_expected).value,
            epsilon = 1e-12
        );
        Ok(())
    }

    /// A field with β = 1 in every cell, also outside the body.
    fn filled(body: &dyn Body, dimensions: CellIndex) -> OpmResult<InversionField> {
        let mut field = InversionField::from_body(body, dimensions)?;
        for cell in cells(dimensions) {
            field.set_population(cell, 1.0)?;
        }
        Ok(field)
    }

    /// Every ray entering a placed disk through either face finds the cells of its whole chord,
    /// starting with the layer at the face it entered through.
    ///
    /// Regression test: moving a start on a face into the frame of the grid rounds it to one side
    /// of the boundary or the other. A start just outside found no cell, and the ray passed the
    /// medium without gain. The coordinates are of order 0.1 m, so their rounding stays near
    /// 10⁻¹⁷ m and the summed lengths agree with the chord to 10⁻¹⁵ m.
    #[test]
    fn a_ray_entering_through_either_face_finds_its_whole_chord() -> OpmResult<()> {
        let placement = Isometry::new(
            millimeter!(20.0, -5.0, 100.0),
            Point3::new(degree!(15.0), degree!(-10.0), degree!(30.0)),
        )?;
        let body = disk(millimeter!(10.0), millimeter!(5.0), placement)?;
        let field = filled(&body, (8, 8, 5))?;
        let mut mismatches = Vec::new();
        for (z, direction, first_layer) in [(0.0, 1.0, 0), (10.0, -1.0, 4)] {
            for (i, j) in (-3..=3).flat_map(|i| (-3..=3).map(move |j| (i, j))) {
                let start = millimeter!(f64::from(i) * 0.9, f64::from(j) * 0.9, z);
                let ray = Ray::new(
                    placement.transform_point(&start),
                    placement.transform_vector_f64(&Vector3::new(0.05, 0.02, direction)),
                    Length::new::<nanometer>(1054.0),
                    Energy::new::<joule>(1.0),
                )?;
                let chord = body
                    .path_length_inside(&ray)
                    .ok_or_else(|| OpossumError::Other("the ray misses the disk".into()))?;
                let segments = field.segments_along(&body, &ray);
                let found = segments
                    .iter()
                    .fold(Length::zero(), |sum, (_, ds)| sum + *ds);
                let layer = segments.first().map(|((_, _, k), _)| *k);
                if (found - chord).value.abs() > 1e-15 || layer != Some(first_layer) {
                    mismatches.push((z, i, j, found.value, chord.value, layer));
                }
            }
        }
        assert!(mismatches.is_empty(), "{mismatches:#?}");
        Ok(())
    }

    /// The crystal axis of a moved and tilted disk 10 mm thick runs through it from face to face:
    /// with β = 1 both the integral and the length are the thickness. The walk sums cell lengths
    /// of order millimeters, so rounding stays near 10⁻¹⁵ m: 10⁻¹² mm.
    #[test]
    fn the_crystal_axis_runs_through_a_placed_disk() -> OpmResult<()> {
        let placement = Isometry::new(
            millimeter!(20.0, -5.0, 100.0),
            Point3::new(degree!(15.0), degree!(-10.0), degree!(30.0)),
        )?;
        let body = disk(millimeter!(10.0), millimeter!(5.0), placement)?;
        let (beta_length, length) = filled(&body, (8, 8, 5))?.along_axis(&body)?;
        assert_abs_diff_eq!(length.value, millimeter!(10.0).value, epsilon = 1e-15);
        assert_abs_diff_eq!(beta_length.value, millimeter!(10.0).value, epsilon = 1e-15);
        Ok(())
    }

    /// Behind a concave front (radius 20 mm, aperture radius 9 mm) the grid starts at the rim,
    /// 2.14 mm before the vertex, so the entrance of the axis has to be searched. The vertex is at
    /// z = 0 and the flat rear face at 10 mm: axis length 10 mm. The bisection ends far below a
    /// nanometer and the walk rounds near 10⁻¹⁵ m: 10⁻¹² mm.
    #[test]
    fn the_crystal_axis_starts_behind_a_concave_front() -> OpmResult<()> {
        let body = Extruded::new(
            Isometry::identity(),
            Face::new(
                SurfaceShape::Sphere(crate::geometry::Sphere::new(millimeter!(-20.0))?),
                Isometry::identity(),
            ),
            Face::new(
                SurfaceShape::Plane,
                Isometry::new_along_z(millimeter!(10.0))?,
            ),
            Outline::new(CircleShape::new(millimeter!(9.0))?, None)?,
            Material::default(),
        )?;
        assert!(body.bounding_box()?.z_range().start < millimeter!(-2.0));
        let (beta_length, length) = filled(&body, (8, 8, 8))?.along_axis(&body)?;
        assert_abs_diff_eq!(length.value, millimeter!(10.0).value, epsilon = 1e-15);
        assert_abs_diff_eq!(beta_length.value, millimeter!(10.0).value, epsilon = 1e-15);
        Ok(())
    }

    /// A line that crosses a placed medium obliquely is followed through all of it, whether the point
    /// it is given by lies in front of the medium, in it or behind it. With β = 1, the integral and
    /// the length are the chord of a ray that comes from far in front, which meets the curved front
    /// and the flat rear face without any search. The coordinates are of order 0.1 m, so rounding
    /// stays near 10⁻¹⁷ m: 10⁻¹⁵ m.
    ///
    /// A line beside the medium has no such integral, and neither has one without a direction.
    #[test]
    fn a_line_is_followed_through_the_whole_medium() -> OpmResult<()> {
        let placement = Isometry::new(
            millimeter!(20.0, -5.0, 100.0),
            Point3::new(degree!(15.0), degree!(-10.0), degree!(30.0)),
        )?;
        let body = Extruded::new(
            placement,
            Face::new(
                SurfaceShape::Sphere(crate::geometry::Sphere::new(millimeter!(-20.0))?),
                Isometry::identity(),
            ),
            Face::new(
                SurfaceShape::Plane,
                Isometry::new_along_z(millimeter!(10.0))?,
            ),
            Outline::new(CircleShape::new(millimeter!(9.0))?, None)?,
            Material::default(),
        )?;
        let field = filled(&body, (8, 8, 8))?;
        let direction = Vector3::new(0.2, 0.1, 1.0).normalize();
        let on_line =
            |mm: f64| millimeter!(1.0, -2.0, 5.0) + direction.map(|c| millimeter!(c * mm));
        let ray = Ray::new(
            placement.transform_point(&on_line(-30.0)),
            placement.transform_vector_f64(&direction),
            Length::new::<nanometer>(1054.0),
            Energy::new::<joule>(1.0),
        )?;
        let chord = body
            .path_length_inside(&ray)
            .expect("the ray hits both faces");
        for mm in [-30.0, 0.0, 30.0] {
            let along = field.along_line(&body, &on_line(mm), &direction);
            let (beta_length, length) = along.expect("the line runs through the medium");
            assert_abs_diff_eq!(length.value, chord.value, epsilon = 1e-15);
            assert_abs_diff_eq!(beta_length.value, chord.value, epsilon = 1e-15);
        }
        let beside = millimeter!(20.0, 0.0, 5.0);
        assert_eq!(field.along_line(&body, &beside, &Vector3::z()), None);
        let nowhere = field.along_line(&body, &on_line(0.0), &Vector3::zeros());
        assert_eq!(nowhere, None);
        Ok(())
    }

    /// The volume integral weights the medium of each cell with its β: β = 0.5 everywhere gives half
    /// of what β = 1 gives, a sum over the same cells: 10⁻¹².
    #[test]
    fn the_volume_integral_weights_the_cells_with_beta() -> OpmResult<()> {
        let body = disk(millimeter!(10.0), millimeter!(5.0), Isometry::identity())?;
        let mut field = InversionField::from_body(&body, (9, 9, 4))?;
        for cell in cells(field.dimensions()) {
            field.set_population(cell, 0.5)?;
        }
        let whole = filled(&body, field.dimensions())?.volume_integral().value;
        assert_abs_diff_eq!(
            field.volume_integral().value,
            0.5 * whole,
            epsilon = 1e-12 * whole
        );
        Ok(())
    }
}
