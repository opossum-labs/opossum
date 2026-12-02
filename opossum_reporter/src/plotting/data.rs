#![warn(missing_docs)]
//! Plot data containers ([`PlotData`]) and styled series descriptors ([`PlotSeries`]).

use super::{
    AxLims,
    parameters::{BoundsMargin, PlotBounds},
};
use crate::{ReporterError, ReporterResult};
use nalgebra::{DMatrix, DVector, DVectorView, MatrixXx2, MatrixXx3};
use opossum_core::utils::{
    filter_data::get_min_max_filter_nonfinite, griddata::triangulate_scatter_data,
};
use plotters::style::RGBAColor;

/// Enum holding raw numerical data structured for different plot geometries.
#[derive(Debug, Clone)]
pub enum PlotData {
    /// Pairwise 2D data `(x, y)` for scatter, line, and histogram plots.
    Dim2 {
        /// Matrix with `N` rows and 2 columns `(x, y)`.
        xy_data: MatrixXx2<f64>,
    },
    /// Collection of pairwise 2D trajectories for multi-line plots.
    MultiDim2 {
        /// Vector of `N x 2` `(x, y)` matrices.
        vec_of_xy_data: Vec<MatrixXx2<f64>>,
    },
    /// Collection of 3D trajectories for 3D multi-line plots.
    MultiDim3 {
        /// Vector of `N x 3` `(x, y, z)` matrices.
        vec_of_xyz_data: Vec<MatrixXx3<f64>>,
    },
    /// Gridded 2D scalar field data for colormesh plots.
    ColorMesh {
        /// X-axis grid coordinates (`N` entries).
        x_dat_n: DVector<f64>,
        /// Y-axis grid coordinates (`M` entries).
        y_dat_m: DVector<f64>,
        /// Z-values matrix with `M` rows and `N` columns.
        z_dat_nxm: DMatrix<f64>,
    },
    /// Triangulated 3D surface mesh.
    TriangulatedSurface {
        /// Triangle vertex index triplets (`K x 3`).
        triangle_idx: MatrixXx3<usize>,
        /// Vertex 3D coordinates (`N x 3`).
        xyz_dat: MatrixXx3<f64>,
    },
}

impl PlotData {
    /// Creates a new [`PlotData::Dim2`] variant.
    ///
    /// # Errors
    /// Returns an error if `xy_data` is empty.
    pub fn new_dim2(xy_data: MatrixXx2<f64>) -> ReporterResult<Self> {
        if xy_data.is_empty() {
            Err(ReporterError::Plot(
                "No data provided! Cannot create PlotData::Dim2!".into(),
            ))
        } else {
            Ok(Self::Dim2 { xy_data })
        }
    }

    /// Creates a new [`PlotData::MultiDim2`] variant.
    ///
    /// # Errors
    /// Returns an error if `vec_of_xy_data` is empty.
    pub fn new_multi_dim2(vec_of_xy_data: Vec<MatrixXx2<f64>>) -> ReporterResult<Self> {
        if vec_of_xy_data.is_empty() {
            Err(ReporterError::Plot(
                "No data provided! Cannot create `PlotData::MultiDim2`!".into(),
            ))
        } else {
            Ok(Self::MultiDim2 { vec_of_xy_data })
        }
    }

    /// Creates a new [`PlotData::MultiDim3`] variant.
    ///
    /// # Errors
    /// Returns an error if `vec_of_xyz_data` is empty.
    pub fn new_multi_dim3(vec_of_xyz_data: Vec<MatrixXx3<f64>>) -> ReporterResult<Self> {
        if vec_of_xyz_data.is_empty() {
            Err(ReporterError::Plot(
                "No data provided! Cannot create `PlotData::MultiDim3`!".into(),
            ))
        } else {
            Ok(Self::MultiDim3 { vec_of_xyz_data })
        }
    }

    /// Creates a new [`PlotData::ColorMesh`] variant.
    ///
    /// # Errors
    /// Returns an error if any input is empty or `z_dat_nxm` dimensions do not match `(y_dat_m.len(), x_dat_n.len())`.
    pub fn new_colormesh(
        x_dat_n: DVector<f64>,
        y_dat_m: DVector<f64>,
        z_dat_nxm: DMatrix<f64>,
    ) -> ReporterResult<Self> {
        if x_dat_n.is_empty() {
            return Err(ReporterError::Plot(
                "No x-data provided! Cannot create `PlotData::Colormesh`!".into(),
            ));
        }
        if y_dat_m.is_empty() {
            return Err(ReporterError::Plot(
                "No y-data provided! Cannot create `PlotData::Colormesh`!".into(),
            ));
        }
        if z_dat_nxm.is_empty() {
            return Err(ReporterError::Plot(
                "No z-data provided! Cannot create `PlotData::Colormesh`!".into(),
            ));
        }
        if x_dat_n.len() != z_dat_nxm.shape().1 || y_dat_m.len() != z_dat_nxm.shape().0 {
            return Err(ReporterError::Plot(
                "shape of x, y and z does not match! z must be x.len() columns and y.len() rows!"
                    .into(),
            ));
        }
        Ok(Self::ColorMesh {
            x_dat_n,
            y_dat_m,
            z_dat_nxm,
        })
    }

    fn validate_triangle_indices(
        num_points: usize,
        triangle_idx: &MatrixXx3<usize>,
        triangle_face_normals_opt: Option<&MatrixXx3<f64>>,
    ) -> ReporterResult<()> {
        if let Some(normals) = triangle_face_normals_opt
            && triangle_idx.nrows() != normals.nrows()
        {
            return Err(ReporterError::Plot(
                "Shapes of triangle indices and face normals does not match! Cannot create `PlotData::TriangulatedSurface`!"
                    .into(),
            ));
        }
        let max_idx = triangle_idx.iter().copied().max().unwrap_or(0);
        if max_idx >= num_points {
            return Err(ReporterError::Plot(
                "Maximum triangle index is larger than number of points! Cannot create `PlotData::TriangulatedSurface`!"
                    .into(),
            ));
        }
        Ok(())
    }

    /// Creates a new [`PlotData::TriangulatedSurface`] variant.
    ///
    /// # Errors
    /// Returns an error if `xyz_dat` is empty, triangulation fails, or triangle indices are invalid.
    pub fn new_triangulatedsurface(
        xyz_dat: &MatrixXx3<f64>,
        triangle_idx_opt: Option<&MatrixXx3<usize>>,
        triangle_face_normals_opt: Option<&MatrixXx3<f64>>,
    ) -> ReporterResult<Self> {
        if xyz_dat.is_empty() {
            return Err(ReporterError::Plot(
                "No xyz-data provided! Cannot create `PlotData::TriangulatedSurface`!".into(),
            ));
        }
        let triangle_idx = if let Some(idx) = triangle_idx_opt {
            Self::validate_triangle_indices(xyz_dat.nrows(), idx, triangle_face_normals_opt)?;
            idx.clone()
        } else {
            let triangulated = triangulate_scatter_data(xyz_dat)?;
            Self::validate_triangle_indices(
                xyz_dat.nrows(),
                &triangulated,
                triangle_face_normals_opt,
            )?;
            triangulated
        };
        Ok(Self::TriangulatedSurface {
            triangle_idx,
            xyz_dat: xyz_dat.clone(),
        })
    }

    /// Computes `(min, max)` value pairs per axis, ignoring non-finite values.
    #[must_use]
    pub fn get_axes_min_max_values(&self) -> Vec<Option<(f64, f64)>> {
        match self {
            Self::Dim2 { xy_data } => vec![
                get_min_max_filter_nonfinite(xy_data.column(0).into()),
                get_min_max_filter_nonfinite(xy_data.column(1).into()),
            ],
            Self::ColorMesh {
                x_dat_n,
                y_dat_m,
                z_dat_nxm,
            } => {
                let z_flat =
                    DVector::from_vec(z_dat_nxm.into_iter().copied().collect::<Vec<f64>>());
                vec![
                    get_min_max_filter_nonfinite(DVectorView::from(x_dat_n).into()),
                    get_min_max_filter_nonfinite(DVectorView::from(y_dat_m).into()),
                    get_min_max_filter_nonfinite(z_flat.column(0).into()),
                ]
            }
            Self::MultiDim3 { vec_of_xyz_data } => {
                if vec_of_xyz_data.is_empty() {
                    return vec![None, None, None];
                }
                Self::multi_matrix_bounds(
                    vec_of_xyz_data.iter().map(|m| (3, m.as_slice(), m.nrows())),
                )
            }
            Self::MultiDim2 { vec_of_xy_data } => {
                if vec_of_xy_data.is_empty() {
                    return vec![None, None];
                }
                Self::multi_matrix_bounds(
                    vec_of_xy_data.iter().map(|m| (2, m.as_slice(), m.nrows())),
                )
            }
            Self::TriangulatedSurface { xyz_dat, .. } => vec![
                get_min_max_filter_nonfinite(xyz_dat.column(0).into()),
                get_min_max_filter_nonfinite(xyz_dat.column(1).into()),
                get_min_max_filter_nonfinite(xyz_dat.column(2).into()),
            ],
        }
    }

    fn multi_matrix_bounds<'a>(
        matrices: impl Iterator<Item = (usize, &'a [f64], usize)>,
    ) -> Vec<Option<(f64, f64)>> {
        let mut min_max: Option<(Vec<f64>, Vec<f64>)> = None;
        for (cols, slice, rows) in matrices {
            let (min, max) = min_max
                .get_or_insert_with(|| (vec![f64::INFINITY; cols], vec![f64::NEG_INFINITY; cols]));
            for col in 0..cols {
                let col_slice = &slice[col * rows..(col + 1) * rows];
                if let Some((ax_min, ax_max)) =
                    get_min_max_filter_nonfinite(DVectorView::from_slice(col_slice, rows).into())
                {
                    min[col] = min[col].min(ax_min);
                    max[col] = max[col].max(ax_max);
                }
            }
        }
        let Some((min, max)) = min_max else {
            return vec![];
        };
        min.into_iter()
            .zip(max)
            .map(|(lo, hi)| (lo.is_finite() && hi.is_finite()).then_some((lo, hi)))
            .collect()
    }

    /// Derives [`PlotBounds`] from the underlying data values and optional margin expansion.
    #[must_use]
    pub(crate) fn define_data_based_axes_bounds(&self, margin: BoundsMargin) -> PlotBounds {
        let ax_min_max_vals = self.get_axes_min_max_values();
        let mut axlims = Vec::<Option<AxLims>>::with_capacity(ax_min_max_vals.len());
        for min_max_vals_opt in &ax_min_max_vals {
            if let Some((min, max)) = min_max_vals_opt {
                axlims.push(AxLims::create_useful_axlims(*min, *max));
            } else {
                axlims.push(AxLims::new(0., 1.));
            }
        }
        if margin == BoundsMargin::Expand {
            for axlim in axlims.iter_mut().flatten() {
                axlim.expand_lim_range_by_factor(1.1);
            }
        }
        let mut axlim_opt = [None; 3];
        for (i, lim) in axlims.iter().enumerate() {
            axlim_opt[i] = *lim;
        }
        PlotBounds::new(axlim_opt[0], axlim_opt[1], axlim_opt[2])
    }
}

/// Struct holding data, color, and optional legend label for a single plotted series.
#[derive(Clone, Debug)]
pub struct PlotSeries {
    pub(crate) data: PlotData,
    pub(crate) color: RGBAColor,
    pub(crate) series_label: Option<String>,
}

impl PlotSeries {
    /// Creates a new [`PlotSeries`].
    #[must_use]
    pub fn new(data: &PlotData, color: RGBAColor, series_label: Option<String>) -> Self {
        Self {
            data: data.clone(),
            color,
            series_label,
        }
    }

    /// Sets the color of this [`PlotSeries`].
    pub const fn set_series_color(&mut self, color: RGBAColor) {
        self.color = color;
    }

    /// Returns the color of this [`PlotSeries`].
    #[must_use]
    pub const fn get_series_color(&self) -> &RGBAColor {
        &self.color
    }

    /// Sets the legend label of this [`PlotSeries`].
    pub fn set_series_label(&mut self, label: String) {
        self.series_label = Some(label);
    }

    /// Returns the legend label of this [`PlotSeries`].
    #[must_use]
    pub fn get_series_label(&self) -> Option<String> {
        self.series_label.clone()
    }

    /// Replaces the underlying [`PlotData`] of this [`PlotSeries`].
    pub fn set_plot_series_data(&mut self, data: &PlotData) {
        self.data = data.clone();
    }

    /// Returns a reference to the underlying [`PlotData`].
    #[must_use]
    pub const fn get_plot_series_data(&self) -> &PlotData {
        &self.data
    }

    /// Computes data-based axis bounds for this series.
    #[must_use]
    pub(crate) fn define_data_based_axes_bounds(&self, margin: BoundsMargin) -> PlotBounds {
        self.get_plot_series_data()
            .define_data_based_axes_bounds(margin)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use approx::assert_relative_eq;
    use opossum_core::utils::griddata::linspace;

    #[test]
    fn get_series_labels_test() -> ReporterResult<()> {
        let x = linspace(0., 2., 3)?;
        let y = DVector::from_vec(vec![2., 0., 1.7]);
        let z = linspace(2., 4., 3)?;
        let z_mat = x.clone() * y.clone().transpose();
        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z]);

        let plt_series_dim2 = PlotSeries::new(
            &PlotData::new_dim2(dat_2d)?,
            RGBAColor(0, 0, 0, 1.),
            Some("dim2".to_owned()),
        );
        let plt_series_colormesh = PlotSeries::new(
            &PlotData::new_colormesh(x, y, z_mat)?,
            RGBAColor(0, 0, 0, 1.),
            Some("colormesh".to_owned()),
        );
        let plt_series_surf_triangle = PlotSeries::new(
            &PlotData::new_triangulatedsurface(&dat_3d, None, None)?,
            RGBAColor(0, 0, 0, 1.),
            Some("tri_surf".to_owned()),
        );

        assert_eq!(plt_series_dim2.get_series_label().unwrap(), "dim2");
        assert_eq!(
            plt_series_colormesh.get_series_label().unwrap(),
            "colormesh"
        );
        assert_eq!(
            plt_series_surf_triangle.get_series_label().unwrap(),
            "tri_surf"
        );
        Ok(())
    }

    #[test]
    fn get_axes_min_max_and_bounds_test() -> ReporterResult<()> {
        let x = linspace(0., 2., 3)?;
        let y = DVector::from_vec(vec![2., 0., 1.7]);
        let z = linspace(2., 4., 3)?;
        let z_mat = x.clone() * y.clone().transpose();
        let dat_2d = MatrixXx2::from_columns(&[x.clone(), y.clone()]);
        let dat_3d = MatrixXx3::from_columns(&[x.clone(), y.clone(), z]);

        let plt_dat_dim2 = PlotData::new_dim2(dat_2d)?;
        let min_max = plt_dat_dim2.get_axes_min_max_values();
        assert_relative_eq!(min_max[0].unwrap().0, 0.0);
        assert_relative_eq!(min_max[0].unwrap().1, 2.0);
        assert_relative_eq!(min_max[1].unwrap().0, 0.0);
        assert_relative_eq!(min_max[1].unwrap().1, 2.0);

        let axlims = plt_dat_dim2.define_data_based_axes_bounds(BoundsMargin::Expand);
        assert_relative_eq!(axlims.x.unwrap().min, -0.1);
        assert_relative_eq!(axlims.x.unwrap().max, 2.1);
        assert!(axlims.z.is_none());

        let plt_dat_colormesh = PlotData::new_colormesh(x, y, z_mat)?;
        let axlims = plt_dat_colormesh.define_data_based_axes_bounds(BoundsMargin::Expand);
        assert_relative_eq!(axlims.z.unwrap().min, -0.2);
        assert_relative_eq!(axlims.z.unwrap().max, 4.2);

        let plt_dat_tri_surf = PlotData::new_triangulatedsurface(&dat_3d, None, None)?;
        let axlims = plt_dat_tri_surf.define_data_based_axes_bounds(BoundsMargin::Expand);
        assert_relative_eq!(axlims.z.unwrap().min, 1.9);
        assert_relative_eq!(axlims.z.unwrap().max, 4.1);
        Ok(())
    }

    #[test]
    fn plot_data_constructors_validation() -> ReporterResult<()> {
        assert!(PlotData::new_dim2(MatrixXx2::zeros(0)).is_err());
        assert!(PlotData::new_multi_dim2(vec![]).is_err());
        assert!(PlotData::new_multi_dim3(vec![]).is_err());

        let x = DVector::from_vec(vec![0.0, 1.0, 2.0]);
        let y = DVector::from_vec(vec![0.0, 1.0]);
        assert!(
            PlotData::new_colormesh(DVector::zeros(0), y.clone(), DMatrix::zeros(2, 0)).is_err()
        );
        assert!(
            PlotData::new_colormesh(x.clone(), DVector::zeros(0), DMatrix::zeros(0, 3)).is_err()
        );
        assert!(PlotData::new_colormesh(x.clone(), y.clone(), DMatrix::zeros(0, 0)).is_err());
        assert!(PlotData::new_colormesh(x.clone(), y.clone(), DMatrix::zeros(3, 2)).is_err());
        assert!(PlotData::new_colormesh(x, y, DMatrix::zeros(2, 3)).is_ok());

        assert!(PlotData::new_triangulatedsurface(&MatrixXx3::zeros(0), None, None).is_err());
        let xyz = MatrixXx3::from_row_slice(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let bad_idx = MatrixXx3::from_row_slice(&[0, 1, 3]);
        assert!(PlotData::new_triangulatedsurface(&xyz, Some(&bad_idx), None).is_err());

        let good_idx = MatrixXx3::from_row_slice(&[0, 1, 2]);
        let bad_normals = MatrixXx3::zeros(2);
        assert!(
            PlotData::new_triangulatedsurface(&xyz, Some(&good_idx), Some(&bad_normals)).is_err()
        );
        Ok(())
    }

    #[test]
    fn a_surface_from_points_alone_covers_their_hull() -> ReporterResult<()> {
        let mut points = Vec::new();
        for i in 0..4 {
            for j in 0..3 {
                points.extend([f64::from(i), f64::from(j), 0.0]);
            }
        }
        points.extend([0.5, 0.7, 0.0, 2.2, 1.4, 0.0]);
        let xyz = MatrixXx3::from_row_slice(&points);
        let PlotData::TriangulatedSurface {
            triangle_idx,
            xyz_dat,
        } = PlotData::new_triangulatedsurface(&xyz, None, None)?
        else {
            return Err(ReporterError::Plot("no triangulated surface".into()));
        };
        let area: f64 = triangle_idx
            .row_iter()
            .map(|t| {
                let (a, b, c) = (xyz_dat.row(t[0]), xyz_dat.row(t[1]), xyz_dat.row(t[2]));
                (b[0] - a[0])
                    .mul_add(c[1] - a[1], -(b[1] - a[1]) * (c[0] - a[0]))
                    .abs()
                    / 2.0
            })
            .sum();
        assert_relative_eq!(area, 6.0);
        Ok(())
    }

    #[test]
    fn multi_dim_axes_min_max_values() -> ReporterResult<()> {
        let m2_a = MatrixXx2::from_row_slice(&[-2.0, 10.0, 3.0, 5.0]);
        let m2_b = MatrixXx2::from_row_slice(&[1.0, -4.0, 8.0, 12.0]);
        let multi2 = PlotData::new_multi_dim2(vec![m2_a, m2_b])?;
        let bounds2 = multi2.get_axes_min_max_values();
        assert_eq!(bounds2.len(), 2);
        assert_relative_eq!(bounds2[0].unwrap().0, -2.0);
        assert_relative_eq!(bounds2[0].unwrap().1, 8.0);
        assert_relative_eq!(bounds2[1].unwrap().0, -4.0);
        assert_relative_eq!(bounds2[1].unwrap().1, 12.0);

        let m3_a = MatrixXx3::from_row_slice(&[0.0, 1.0, -5.0, 2.0, 3.0, 4.0]);
        let m3_b = MatrixXx3::from_row_slice(&[-1.0, 6.0, 2.0, 5.0, 0.0, 9.0]);
        let multi3 = PlotData::new_multi_dim3(vec![m3_a, m3_b])?;
        let bounds3 = multi3.get_axes_min_max_values();
        assert_eq!(bounds3.len(), 3);
        assert_relative_eq!(bounds3[0].unwrap().0, -1.0);
        assert_relative_eq!(bounds3[0].unwrap().1, 5.0);
        assert_relative_eq!(bounds3[1].unwrap().0, 0.0);
        assert_relative_eq!(bounds3[1].unwrap().1, 6.0);
        assert_relative_eq!(bounds3[2].unwrap().0, -5.0);
        assert_relative_eq!(bounds3[2].unwrap().1, 9.0);
        Ok(())
    }
}
