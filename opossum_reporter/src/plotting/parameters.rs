#![warn(missing_docs)]
//! Configuration types, axis bounds, labels, and strongly-typed plot parameters.

use super::AxLims;
use crate::{ReporterError, ReporterResult};
use colorous::Gradient;
use nalgebra::Vector3;
use plotters::chart::LabelAreaPosition;
use std::{
    env::current_dir,
    path::{Path, PathBuf},
};

/// Enum describing which plotting backend should be used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PltBackEnd {
    /// `BitmapBackend`. Used to create `.png`, `.bmp`, `.jpg`.
    #[default]
    Bitmap,
    /// `SVGBackend`. Used to create `.svg`.
    SVG,
    /// Buffered backend. Used to write image data into an in-memory `RgbImage` buffer.
    Buf,
    /// Interactive `Plotly` HTML/JS snippet backend.
    Plotly,
}

/// Controls whether x and y axes enforce an equal aspect ratio.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AxisScaling {
    /// Scale x and y axes equally so circles appear circular.
    #[default]
    Equal,
    /// Scale x and y axes independently to fill the plot area.
    Independent,
}

/// Controls whether figure dimensions adjust automatically to the data aspect ratio.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlotSizing {
    /// Adjust figure width or height dynamically based on axis ranges.
    Auto,
    /// Use the exact configured `plot_size` dimensions.
    #[default]
    Fixed,
}

/// Controls whether automatically computed data bounds receive an extra padding margin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BoundsMargin {
    /// Expand data bounds by 10% so points do not touch the plot border.
    #[default]
    Expand,
    /// Use exact data min/max limits without padding.
    Exact,
}

/// Controls whether a series legend is rendered on the chart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LegendMode {
    /// Show the legend when series labels are present.
    #[default]
    Show,
    /// Suppress the legend.
    Hide,
}

/// Wrapper holding the color gradient information of a [`ColorBar`].
#[derive(Debug, Clone, Copy)]
pub struct CGradient {
    gradient: Gradient,
}

impl CGradient {
    /// Returns the underlying `colorous::Gradient`.
    #[must_use]
    pub const fn get_gradient(&self) -> Gradient {
        self.gradient
    }
}

impl Default for CGradient {
    fn default() -> Self {
        Self {
            gradient: colorous::TURBO,
        }
    }
}

/// Enum defining the position of an axis or colorbar label.
#[derive(Debug, Eq, PartialEq, Clone, Copy, Default)]
pub enum LabelPos {
    /// Label on the top (x-axis only).
    Top,
    /// Label on the bottom (x-axis only).
    Bottom,
    /// Label on the left (y-axis or colorbar).
    #[default]
    Left,
    /// Label on the right (y-axis or colorbar).
    Right,
}

impl From<LabelPos> for LabelAreaPosition {
    fn from(val: LabelPos) -> Self {
        match val {
            LabelPos::Top => Self::Top,
            LabelPos::Bottom => Self::Bottom,
            LabelPos::Left => Self::Left,
            LabelPos::Right => Self::Right,
        }
    }
}

/// Text and placement configuration for a single axis label.
#[derive(Clone, Debug)]
pub struct LabelDescription {
    pub(crate) label: String,
    pub(crate) label_pos: LabelPos,
}

impl LabelDescription {
    /// Creates a new [`LabelDescription`].
    #[must_use]
    pub fn new(label: &str, label_pos: LabelPos) -> Self {
        Self {
            label: label.to_owned(),
            label_pos,
        }
    }

    /// Sets the label position of this [`LabelDescription`].
    pub const fn set_label_pos(&mut self, pos: LabelPos) {
        self.label_pos = pos;
    }

    /// Sets the label text of this [`LabelDescription`].
    pub fn set_label(&mut self, txt: &str) {
        txt.clone_into(&mut self.label);
    }
}

/// Colormap and label configuration for a plot colorbar.
#[derive(Clone, Debug)]
pub struct ColorBar {
    pub(crate) cmap: Gradient,
    pub(crate) label: LabelDescription,
}

impl ColorBar {
    /// Creates a new [`ColorBar`].
    #[must_use]
    pub fn new(cmap: Gradient, label: &str, label_pos: LabelPos) -> Self {
        Self {
            cmap,
            label: LabelDescription::new(label, label_pos),
        }
    }

    /// Sets the label position of this [`ColorBar`].
    pub const fn set_pos(&mut self, pos: LabelPos) {
        self.label.set_label_pos(pos);
    }

    /// Sets the label text of this [`ColorBar`].
    pub fn set_label(&mut self, txt: &str) {
        self.label.set_label(txt);
    }
}

impl Default for ColorBar {
    fn default() -> Self {
        Self {
            cmap: colorous::TURBO,
            label: LabelDescription::new("", LabelPos::Right),
        }
    }
}

/// Holds optional plot boundaries along the x, y, and z axes.
/// When an axis bound is `None`, reasonable boundaries are derived from the plotted data.
#[derive(Clone, Debug, Default)]
pub struct PlotBounds {
    pub(crate) x: Option<AxLims>,
    pub(crate) y: Option<AxLims>,
    pub(crate) z: Option<AxLims>,
}

impl PlotBounds {
    /// Creates a new [`PlotBounds`] struct.
    #[must_use]
    pub const fn new(x: Option<AxLims>, y: Option<AxLims>, z: Option<AxLims>) -> Self {
        Self { x, y, z }
    }

    /// Expands the existing axis limits to encompass another [`PlotBounds`].
    pub fn join(&mut self, plot_bounds: &Self) {
        if let Some(x_bounds) = &mut self.x {
            x_bounds.join_opt(plot_bounds.x);
        } else {
            self.x = plot_bounds.x;
        }
        if let Some(y_bounds) = &mut self.y {
            y_bounds.join_opt(plot_bounds.y);
        } else {
            self.y = plot_bounds.y;
        }
        if let Some(z_bounds) = &mut self.z {
            z_bounds.join_opt(plot_bounds.z);
        } else {
            self.z = plot_bounds.z;
        }
    }

    /// Returns the x-axis boundary limits.
    #[must_use]
    pub const fn get_x_bounds(&self) -> Option<AxLims> {
        self.x
    }

    /// Returns the x-axis boundary span (`max - min`).
    #[must_use]
    pub fn get_x_range(&self) -> Option<f64> {
        self.x.map(|x| x.max - x.min)
    }

    /// Returns the y-axis boundary limits.
    #[must_use]
    pub const fn get_y_bounds(&self) -> Option<AxLims> {
        self.y
    }

    /// Returns the y-axis boundary span (`max - min`).
    #[must_use]
    pub fn get_y_range(&self) -> Option<f64> {
        self.y.map(|y| y.max - y.min)
    }

    /// Returns the z-axis boundary limits.
    #[must_use]
    pub const fn get_z_bounds(&self) -> Option<AxLims> {
        self.z
    }

    /// Returns the z-axis boundary span (`max - min`).
    #[must_use]
    pub fn get_z_range(&self) -> Option<f64> {
        self.z.map(|z| z.max - z.min)
    }
}

/// Enum representing individual configuration arguments for [`PlotParameters`].
#[derive(Debug, Clone)]
pub enum PlotArgs {
    /// Label text of the x-axis.
    XLabel(String),
    /// Label text of the y-axis.
    YLabel(String),
    /// Position of the x-axis label.
    XLabelPos(LabelPos),
    /// Position of the y-axis label.
    YLabelPos(LabelPos),
    /// Colormap gradient for color-mapped plots.
    CMap(CGradient),
    /// Label text of the colorbar.
    CBarLabel(String),
    /// Position of the colorbar label.
    CBarLabelPos(LabelPos),
    /// Explicit boundaries of the x-axis (`None` uses automatic data bounds).
    XLim(Option<AxLims>),
    /// Explicit boundaries of the y-axis (`None` uses automatic data bounds).
    YLim(Option<AxLims>),
    /// Explicit boundaries of the z-axis (`None` uses automatic data bounds).
    ZLim(Option<AxLims>),
    /// Controls equal vs. independent axis scaling.
    AxisEqual(AxisScaling),
    /// Controls automatic vs. fixed figure sizing.
    PlotAutoSize(PlotSizing),
    /// Controls whether automatic data bounds are expanded by a margin.
    ExpandBounds(BoundsMargin),
    /// Image dimensions `(width, height)` in pixels.
    PlotSize((u32, u32)),
    /// Output directory path (used for file-based backends).
    FDir(PathBuf),
    /// Output file name including extension.
    FName(String),
    /// Target rendering backend.
    Backend(PltBackEnd),
    /// Camera viewing direction for 3D plots.
    ViewDirection3D(Vector3<f64>),
    /// Controls legend visibility.
    Legend(LegendMode),
}

/// Holds all necessary plot parameters with strongly-typed fields and sensible defaults.
#[derive(Debug, Clone)]
pub struct PlotParameters {
    backend: PltBackEnd,
    x_label: String,
    x_label_pos: LabelPos,
    y_label: String,
    y_label_pos: LabelPos,
    cbar_label: String,
    cbar_label_pos: LabelPos,
    x_lim: Option<AxLims>,
    y_lim: Option<AxLims>,
    z_lim: Option<AxLims>,
    axis_scaling: AxisScaling,
    plot_sizing: PlotSizing,
    bounds_margin: BoundsMargin,
    cmap: CGradient,
    f_dir: PathBuf,
    f_name: String,
    plot_size: (u32, u32),
    view_direction_3d: Vector3<f64>,
    legend_mode: LegendMode,
}

impl Default for PlotParameters {
    fn default() -> Self {
        let (f_dir, f_name) = Self::create_unused_filename_dir();
        Self {
            backend: PltBackEnd::Bitmap,
            x_label: "x".into(),
            x_label_pos: LabelPos::Bottom,
            y_label: "y".into(),
            y_label_pos: LabelPos::Left,
            cbar_label: "z value".into(),
            cbar_label_pos: LabelPos::Right,
            x_lim: None,
            y_lim: None,
            z_lim: None,
            axis_scaling: AxisScaling::Equal,
            plot_sizing: PlotSizing::Fixed,
            bounds_margin: BoundsMargin::Expand,
            cmap: CGradient::default(),
            f_dir,
            f_name,
            plot_size: (800, 800),
            view_direction_3d: Vector3::new(-1.0, -1.0, -1.0),
            legend_mode: LegendMode::Show,
        }
    }
}

impl PlotParameters {
    /// Creates a default directory and an unused default filename in the current working directory.
    fn create_unused_filename_dir() -> (PathBuf, String) {
        let cur_dir = current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut i = 0;
        loop {
            let fname = format!("opossum_default_plot_{i}.png");
            if !cur_dir.join(&fname).exists() {
                return (cur_dir, fname);
            }
            i += 1;
        }
    }

    /// Creates a new [`PlotParameters`] struct and applies the passed [`PlotArgs`].
    ///
    /// # Errors
    /// Returns an error if any provided [`PlotArgs`] fails validation.
    pub fn new(plt_args: &[PlotArgs]) -> ReporterResult<Self> {
        let mut plt_params = Self::default();
        for plt_arg in plt_args {
            plt_params.set(plt_arg)?;
        }
        Ok(plt_params)
    }

    /// Returns the x-axis label.
    #[must_use]
    pub fn get_x_label(&self) -> &str {
        &self.x_label
    }

    /// Returns the y-axis label.
    #[must_use]
    pub fn get_y_label(&self) -> &str {
        &self.y_label
    }

    /// Returns the 3D view direction vector.
    #[must_use]
    pub const fn get_3d_view(&self) -> Vector3<f64> {
        self.view_direction_3d
    }

    /// Returns the position of the y-axis label.
    #[must_use]
    pub const fn get_y_label_pos(&self) -> LabelPos {
        self.y_label_pos
    }

    /// Returns the position of the x-axis label.
    #[must_use]
    pub const fn get_x_label_pos(&self) -> LabelPos {
        self.x_label_pos
    }

    /// Returns the configured [`PltBackEnd`].
    #[must_use]
    pub const fn get_backend(&self) -> &PltBackEnd {
        &self.backend
    }

    /// Returns the colorbar gradient [`CGradient`].
    #[must_use]
    pub const fn get_cmap(&self) -> CGradient {
        self.cmap
    }

    /// Returns the colorbar label.
    #[must_use]
    pub fn get_cbar_label(&self) -> &str {
        &self.cbar_label
    }

    /// Returns the position of the colorbar label.
    #[must_use]
    pub const fn get_cbar_label_pos(&self) -> LabelPos {
        self.cbar_label_pos
    }

    /// Returns the output file name.
    #[must_use]
    pub fn get_fname(&self) -> &str {
        &self.f_name
    }

    /// Returns the full output file path (`f_dir.join(f_name)`).
    #[must_use]
    pub fn get_fpath(&self) -> PathBuf {
        self.f_dir.join(&self.f_name)
    }

    /// Returns the output directory.
    #[must_use]
    pub fn get_fdir(&self) -> &Path {
        &self.f_dir
    }

    /// Returns the x-axis limits.
    #[must_use]
    pub const fn get_xlim(&self) -> Option<AxLims> {
        self.x_lim
    }

    /// Returns the y-axis limits.
    #[must_use]
    pub const fn get_ylim(&self) -> Option<AxLims> {
        self.y_lim
    }

    /// Returns the z-axis limits.
    #[must_use]
    pub const fn get_zlim(&self) -> Option<AxLims> {
        self.z_lim
    }

    /// Returns the axis scaling mode.
    #[must_use]
    pub const fn get_axis_scaling(&self) -> AxisScaling {
        self.axis_scaling
    }

    /// Returns the automatic plot sizing mode.
    #[must_use]
    pub const fn get_plot_sizing(&self) -> PlotSizing {
        self.plot_sizing
    }

    /// Returns the bounds margin mode.
    #[must_use]
    pub const fn get_bounds_margin(&self) -> BoundsMargin {
        self.bounds_margin
    }

    /// Returns the plot dimensions `(width, height)` in pixels.
    #[must_use]
    pub const fn get_plotsize(&self) -> (u32, u32) {
        self.plot_size
    }

    /// Returns the legend visibility mode.
    #[must_use]
    pub const fn get_legend_mode(&self) -> LegendMode {
        self.legend_mode
    }

    fn check_ax_lim_validity(ax_lim_opt: Option<&AxLims>) -> bool {
        ax_lim_opt.is_none_or(|args| AxLims::check_validity(*args))
    }

    fn check_plot_arg_validity(plt_arg: &PlotArgs) -> bool {
        match plt_arg {
            PlotArgs::XLabelPos(xlabel_pos) => {
                matches!(xlabel_pos, LabelPos::Bottom | LabelPos::Top)
            }
            PlotArgs::YLabelPos(label_pos) | PlotArgs::CBarLabelPos(label_pos) => {
                matches!(label_pos, LabelPos::Left | LabelPos::Right)
            }
            PlotArgs::XLim(lim_opt) | PlotArgs::YLim(lim_opt) | PlotArgs::ZLim(lim_opt) => {
                Self::check_ax_lim_validity(lim_opt.as_ref())
            }
            PlotArgs::PlotSize(plotsize) => plotsize.0 > 0 && plotsize.1 > 0,
            PlotArgs::FDir(fdir) => fdir.exists(),
            PlotArgs::FName(fname) => {
                Self::check_file_ext_validity(fname, &["jpg", "png", "bmp", "svg"])
            }
            _ => true,
        }
    }

    fn check_file_ext_validity(fname: &str, valid_exts: &[&str]) -> bool {
        Path::new(fname)
            .extension()
            .is_some_and(|ext| valid_exts.iter().any(|v| ext.eq_ignore_ascii_case(v)))
    }

    /// Validates and sets a [`PlotArgs`] value on this [`PlotParameters`] instance.
    ///
    /// # Errors
    /// Returns an error if the argument value fails validation.
    pub fn set(&mut self, plt_arg: &PlotArgs) -> ReporterResult<&mut Self> {
        if !Self::check_plot_arg_validity(plt_arg) {
            return Err(ReporterError::Plot(format!(
                "Parameter of plot argument \"{plt_arg:?}\" is invalid and could not be set!"
            )));
        }
        match plt_arg {
            PlotArgs::XLabel(v) => v.clone_into(&mut self.x_label),
            PlotArgs::YLabel(v) => v.clone_into(&mut self.y_label),
            PlotArgs::XLabelPos(v) => self.x_label_pos = *v,
            PlotArgs::YLabelPos(v) => self.y_label_pos = *v,
            PlotArgs::CMap(v) => self.cmap = *v,
            PlotArgs::XLim(v) => self.x_lim = *v,
            PlotArgs::YLim(v) => self.y_lim = *v,
            PlotArgs::ZLim(v) => self.z_lim = *v,
            PlotArgs::AxisEqual(v) => self.axis_scaling = *v,
            PlotArgs::PlotAutoSize(v) => self.plot_sizing = *v,
            PlotArgs::ExpandBounds(v) => self.bounds_margin = *v,
            PlotArgs::PlotSize(v) => self.plot_size = *v,
            PlotArgs::CBarLabelPos(v) => self.cbar_label_pos = *v,
            PlotArgs::CBarLabel(v) => v.clone_into(&mut self.cbar_label),
            PlotArgs::FDir(v) => v.clone_into(&mut self.f_dir),
            PlotArgs::FName(v) => v.clone_into(&mut self.f_name),
            PlotArgs::Backend(v) => self.backend = v.clone(),
            PlotArgs::ViewDirection3D(v) => self.view_direction_3d = *v,
            PlotArgs::Legend(v) => self.legend_mode = *v,
        }
        Ok(self)
    }

    /// Checks compatibility between the chosen [`PltBackEnd`] and the configured file extension.
    ///
    /// # Errors
    /// Returns an error if the file extension does not match the selected backend.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn check_backend_file_ext_compatibility(&self) -> ReporterResult<()> {
        match self.backend {
            PltBackEnd::Bitmap => {
                if Self::check_file_ext_validity(&self.f_name, &["png", "bmp", "jpg"]) {
                    Ok(())
                } else {
                    Err(ReporterError::Plot(
                        "Incompatible file extension for DrawingBackend: BitmapBackend! Choose \".jpg\", \".bmp\" or \".png\" for this type of backend!".into(),
                    ))
                }
            }
            PltBackEnd::SVG => {
                if Self::check_file_ext_validity(&self.f_name, &["svg"]) {
                    Ok(())
                } else {
                    Err(ReporterError::Plot(
                        "Incompatible file extension for DrawingBackend: SVGBackend! Choose \".svg\" for this type of backend!".into(),
                    ))
                }
            }
            PltBackEnd::Buf | PltBackEnd::Plotly => Ok(()),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn join_axlims() {
        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(-1., 2.).unwrap();
        axlim1.join(axlim2);
        assert_relative_eq!(axlim1.min, -1.);
        assert_relative_eq!(axlim1.max, 2.);

        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(0., 2.).unwrap();
        axlim1.join(axlim2);
        assert_relative_eq!(axlim1.min, 0.);
        assert_relative_eq!(axlim1.max, 2.);

        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(-10., 1.).unwrap();
        axlim1.join(axlim2);
        assert_relative_eq!(axlim1.min, -10.);
        assert_relative_eq!(axlim1.max, 1.);
    }

    #[test]
    fn join_opt_axlims() {
        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(-1., 2.);
        axlim1.join_opt(axlim2);
        assert_relative_eq!(axlim1.min, -1.);
        assert_relative_eq!(axlim1.max, 2.);

        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(0., 2.);
        axlim1.join_opt(axlim2);
        assert_relative_eq!(axlim1.min, 0.);
        assert_relative_eq!(axlim1.max, 2.);

        let mut axlim1 = AxLims::new(0., 1.).unwrap();
        let axlim2 = AxLims::new(-10., 1.);
        axlim1.join_opt(axlim2);
        assert_relative_eq!(axlim1.min, -10.);
        assert_relative_eq!(axlim1.max, 1.);
    }

    #[test]
    fn plot_bounds_getters_and_join() {
        assert_eq!(PlotBounds::new(None, None, None).get_x_bounds(), None);
        assert_eq!(PlotBounds::new(None, None, None).get_y_bounds(), None);
        assert_eq!(PlotBounds::new(None, None, None).get_z_bounds(), None);
        assert_eq!(PlotBounds::new(None, None, None).get_x_range(), None);
        assert_eq!(PlotBounds::new(None, None, None).get_y_range(), None);
        assert_eq!(PlotBounds::new(None, None, None).get_z_range(), None);

        let mut plt_bounds1 = PlotBounds::new(
            Some(AxLims::new(0., 1.).unwrap()),
            Some(AxLims::new(0., 1.).unwrap()),
            Some(AxLims::new(0., 1.).unwrap()),
        );
        assert_relative_eq!(plt_bounds1.get_x_range().unwrap(), 1.);
        assert_relative_eq!(plt_bounds1.get_y_range().unwrap(), 1.);
        assert_relative_eq!(plt_bounds1.get_z_range().unwrap(), 1.);

        let plt_bounds_default = PlotBounds::default();
        plt_bounds1.join(&plt_bounds_default);
        assert_relative_eq!(plt_bounds1.x.unwrap().min, 0.);
        assert_relative_eq!(plt_bounds1.x.unwrap().max, 1.);

        let plt_bounds2 = PlotBounds::new(
            Some(AxLims::new(-1., 2.).unwrap()),
            Some(AxLims::new(0.5, 2.).unwrap()),
            Some(AxLims::new(-1., 2.).unwrap()),
        );
        plt_bounds1.join(&plt_bounds2);
        assert_relative_eq!(plt_bounds1.x.unwrap().min, -1.);
        assert_relative_eq!(plt_bounds1.x.unwrap().max, 2.);
        assert_relative_eq!(plt_bounds1.y.unwrap().min, 0.);
        assert_relative_eq!(plt_bounds1.y.unwrap().max, 2.);
        assert_relative_eq!(plt_bounds1.z.unwrap().min, -1.);
        assert_relative_eq!(plt_bounds1.z.unwrap().max, 2.);
    }

    #[test]
    fn default_and_new_plot_params() -> ReporterResult<()> {
        let plt_params = PlotParameters::default();
        assert_eq!(plt_params.get_backend(), &PltBackEnd::Bitmap);
        assert_eq!(plt_params.get_x_label(), "x");
        assert_eq!(plt_params.get_x_label_pos(), LabelPos::Bottom);
        assert_eq!(plt_params.get_y_label(), "y");
        assert_eq!(plt_params.get_y_label_pos(), LabelPos::Left);
        assert_eq!(plt_params.get_cbar_label(), "z value");
        assert_eq!(plt_params.get_cbar_label_pos(), LabelPos::Right);
        assert_eq!(plt_params.get_xlim(), None);
        assert_eq!(plt_params.get_ylim(), None);
        assert_eq!(plt_params.get_zlim(), None);
        assert_eq!(plt_params.get_axis_scaling(), AxisScaling::Equal);
        assert_eq!(plt_params.get_plot_sizing(), PlotSizing::Fixed);
        assert_eq!(plt_params.get_bounds_margin(), BoundsMargin::Expand);
        assert_eq!(plt_params.get_legend_mode(), LegendMode::Show);
        assert_eq!(
            format!("{:?}", plt_params.get_cmap().get_gradient()),
            "Gradient(Turbo)"
        );
        assert_eq!(plt_params.get_fdir(), current_dir().unwrap());
        assert_eq!(plt_params.get_fname(), "opossum_default_plot_0.png");
        assert_eq!(plt_params.get_plotsize(), (800, 800));

        let plt_args = vec![
            PlotArgs::XLabel("new x test".into()),
            PlotArgs::XLabelPos(LabelPos::Top),
            PlotArgs::AxisEqual(AxisScaling::Independent),
            PlotArgs::PlotAutoSize(PlotSizing::Auto),
            PlotArgs::ExpandBounds(BoundsMargin::Exact),
            PlotArgs::Legend(LegendMode::Hide),
        ];
        let custom = PlotParameters::new(&plt_args)?;
        assert_eq!(custom.get_x_label(), "new x test");
        assert_eq!(custom.get_x_label_pos(), LabelPos::Top);
        assert_eq!(custom.get_axis_scaling(), AxisScaling::Independent);
        assert_eq!(custom.get_plot_sizing(), PlotSizing::Auto);
        assert_eq!(custom.get_bounds_margin(), BoundsMargin::Exact);
        assert_eq!(custom.get_legend_mode(), LegendMode::Hide);
        Ok(())
    }

    #[test]
    fn plot_params_validation_and_setters() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        assert!(
            plt_params
                .set(&PlotArgs::FName("test.invalidfileext".to_owned()))
                .is_err()
        );
        plt_params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;
        assert_eq!(plt_params.get_backend(), &PltBackEnd::Buf);
        plt_params.set(&PlotArgs::YLabel("y test".into()))?;
        assert_eq!(plt_params.get_y_label(), "y test");
        plt_params.set(&PlotArgs::YLabelPos(LabelPos::Right))?;
        assert_eq!(plt_params.get_y_label_pos(), LabelPos::Right);
        plt_params.set(&PlotArgs::CBarLabel("cbar test".into()))?;
        assert_eq!(plt_params.get_cbar_label(), "cbar test");
        plt_params.set(&PlotArgs::CBarLabelPos(LabelPos::Left))?;
        assert_eq!(plt_params.get_cbar_label_pos(), LabelPos::Left);
        plt_params.set(&PlotArgs::CMap(CGradient {
            gradient: colorous::TURBO,
        }))?;
        assert_eq!(
            format!("{:?}", plt_params.get_cmap().get_gradient()),
            "Gradient(Turbo)"
        );

        plt_params.set(&PlotArgs::XLim(Some(AxLims { min: 0., max: 1. })))?;
        assert_eq!(plt_params.get_xlim(), Some(AxLims { min: 0., max: 1. }));
        plt_params.set(&PlotArgs::XLim(None))?;
        assert_eq!(plt_params.get_xlim(), None);

        let cur = current_dir().unwrap();
        plt_params.set(&PlotArgs::FDir(cur.clone()))?;
        assert_eq!(plt_params.get_fdir(), cur);
        plt_params.set(&PlotArgs::FName("test_name.png".to_owned()))?;
        assert_eq!(plt_params.get_fname(), "test_name.png");
        assert_eq!(plt_params.get_fpath(), cur.join("test_name.png"));

        assert!(!PlotParameters::check_ax_lim_validity(Some(&AxLims {
            min: f64::INFINITY,
            max: 1.
        })));
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::XLabelPos(LabelPos::Left)
        ));
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::YLabelPos(LabelPos::Top)
        ));
        assert!(!PlotParameters::check_plot_arg_validity(
            &PlotArgs::PlotSize((0, 1))
        ));
        assert!(PlotParameters::check_plot_arg_validity(
            &PlotArgs::PlotSize((1, 1))
        ));
        assert!(PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "valid.test.sVg".to_owned()
        )));
        assert!(!PlotParameters::check_plot_arg_validity(&PlotArgs::FName(
            "invalid.pdf".to_owned()
        )));
        Ok(())
    }

    #[test]
    fn check_backend_fpath_compatibility_test() -> ReporterResult<()> {
        let mut plt_params = PlotParameters::default();
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());
        plt_params.set(&PlotArgs::FName("test.bmp".to_owned()))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());
        plt_params.set(&PlotArgs::FName("test.jpg".to_owned()))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());
        plt_params.set(&PlotArgs::FName("test.svg".to_owned()))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_err());
        plt_params.set(&PlotArgs::Backend(PltBackEnd::SVG))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());
        plt_params.set(&PlotArgs::FName("test.bmp".to_owned()))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_err());
        plt_params.set(&PlotArgs::Backend(PltBackEnd::Buf))?;
        assert!(plt_params.check_backend_file_ext_compatibility().is_ok());
        Ok(())
    }

    #[test]
    fn colorbar_and_label_helpers() {
        let mut colorbar = ColorBar::default();
        assert_eq!(format!("{:?}", colorbar.cmap), "Gradient(Turbo)");
        assert_eq!(colorbar.label.label, "");
        assert_eq!(colorbar.label.label_pos, LabelPos::Right);
        colorbar.set_label("labeltest");
        colorbar.set_pos(LabelPos::Top);
        assert_eq!(colorbar.label.label, "labeltest");
        assert_eq!(colorbar.label.label_pos, LabelPos::Top);

        let custom_cbar = ColorBar::new(colorous::TURBO, "fancy label", LabelPos::Left);
        assert_eq!(custom_cbar.label.label, "fancy label");
        assert_eq!(custom_cbar.label.label_pos, LabelPos::Left);
    }
}
