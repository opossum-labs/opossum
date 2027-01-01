use crate::{
    analyzers::{
        GhostFocusConfig, RayTraceConfig,
        energy::{AnalysisEnergy, EnergyConfig},
        ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    coatings::CoatingConstantR,
    core_optics::{NodeAttr, NodeAttrExt, OpticNode, OpticNodeExt, SurfacePorts},
    degree,
    error::{OpmResult, OpossumError},
    geometry::{
        Geometry, Parabola, SurfaceGeometry, SurfaceShape,
        body::{OPTIC_SHAPE, default_optic_shape},
    },
    light::{LightRayBundles, LightRays, LightSpectra, Rays},
    meter,
    nodes::NodeRegistration,
    percent,
    properties::{Proptype, validator::Validator},
    radian,
    utils::geom_transformation::Isometry,
};
use nalgebra::{Isometry3, Point3, Vector2, Vector3, vector};
use opm_macros_lib::OpmNode;
use uom::si::f64::{Angle, Length};

inventory::submit! {
    NodeRegistration::new::<ParabolicMirror>("parabolic mirror", "parabolic mirror")
}

#[derive(OpmNode, Debug, Clone)]
#[opm_node("chocolate2")]
/// An infinitely thin mirror with a spherical (or flat) surface.
///
/// # Focal length convention:
/// - positive focal length will be a common focusing parabola
/// - negative focal length will be a defocusing parabola
/// ## Optical Ports
///   - Inputs
///     - `input`
///   - Outputs
///     - `reflected`
///
/// ## Properties
///   - `name`
///   - `inverted`
///   - `curvature`
///   - `optic shape`: the extent of the mirror, measured perpendicular to the axis of the
///     parent parabola around the point the chief ray hits; a ray beyond it misses the mirror
pub struct ParabolicMirror {
    node_attr: NodeAttr,
}
impl Default for ParabolicMirror {
    /// Create a parabolic mirror with a focal length of 1 meter.
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("parabolic mirror");
        node_attr
            .create_property_with_validator(
                "focal length",
                "focal length",
                Validator::AndValidator {
                    validators: vec![Validator::NumericIsFinite, Validator::NumericIsNotZero],
                },
                // and_validator(vec![numeric_is_not_zero(), numeric_is_finite()]),
                meter!(1.0).into(),
            )
            .unwrap();
        node_attr
            .create_property_with_validator(
                "off-axis angle",
                "off axis angle",
                Validator::AndValidator {
                    validators: vec![
                        Validator::AngleInRange {
                            min: degree!(-180.),
                            max: degree!(180.),
                            inclusive: false,
                        },
                        Validator::NumericIsFinite,
                    ],
                },
                degree!(0.0).into(),
            )
            .unwrap();
        node_attr
            .create_property(
                "collimating",
                "collimation flag. True if the parabola should collimate, false otherwise",
                false.into(),
            )
            .unwrap();

        node_attr
            .create_property(
                "off-axis direction",
                "off axis direction in the local coordinate system",
                Vector2::new(1., 0.).into(),
            )
            .unwrap();
        node_attr
            .create_property_with_validator(
                OPTIC_SHAPE,
                "transversal extent of the component",
                Validator::OpticShape {
                    may_be_open: false,
                    bored: false,
                },
                default_optic_shape().into(),
            )
            .unwrap();

        let mut parabola = Self { node_attr };
        parabola.create_default_surface_properties().unwrap();
        parabola
            .set_coating(
                SurfaceGeometry::FACE,
                &CoatingConstantR::new(percent!(100.0)).unwrap().into(),
            )
            .unwrap();
        parabola
    }
}
impl ParabolicMirror {
    /// Creates a new on-axis [`ParabolicMirror`] node.
    ///
    /// This function creates an infinitely thin, on-axis (0°) parabolic mirror with a given focal length.
    /// # Attributes
    /// - `name`: name of the node
    /// - `focal_length`: focal length of the parabolic mirror
    /// - `collimating`: flag that defines if the parabola should collimate a beam (true) or should focus the beam (false)
    ///
    /// # Errors
    ///
    /// This function returns an error if the given focal length is zero or not finite.
    pub fn new(name: &str, focal_length: Length, collimating: bool) -> OpmResult<Self> {
        let mut parabola = Self::default();
        parabola.node_attr.set_name(name);
        parabola
            .node_attr
            .set_property("focal length", focal_length.into())?;
        parabola
            .node_attr
            .set_property("collimating", collimating.into())?;
        parabola.update_surfaces()?;
        Ok(parabola)
    }

    /// Creates a new x off-axis [`ParabolicMirror`] node.
    ///
    /// This function creates an infinitely thin, off-axis parabolic mirror with a given focal length and reflection within the x-z plane.
    /// # Attributes
    /// - `name`: name of the node
    /// - `focal_length`: focal length of the parabolic mirror
    /// - `collimating`: flag that defines if the parabola should collimate a beam (true) or should focus the beam (false)
    /// - `oa_angle`: off-axis angle of the parabolic mirror
    ///
    /// # Errors
    ///
    /// This function returns an error if
    /// - the focal length is zero or not finite.
    /// - the off-axis angle is not finite
    pub fn new_with_off_axis_x(
        name: &str,
        focal_length: Length,
        collimating: bool,
        oa_angle: Angle,
    ) -> OpmResult<Self> {
        let mut parabola = Self::default();
        parabola.node_attr.set_name(name);
        parabola
            .node_attr
            .set_property("focal length", focal_length.into())?;
        parabola
            .node_attr
            .set_property("collimating", collimating.into())?;
        parabola
            .node_attr
            .set_property("off-axis angle", oa_angle.into())?;
        parabola
            .node_attr
            .set_property("off-axis direction", Vector2::new(1., 0.).into())?;
        parabola.update_surfaces()?;
        Ok(parabola)
    }
    /// Creates a new y off-axis [`ParabolicMirror`] node.
    ///
    /// This function creates an infinitely thin, off-axis parabolic mirror with a given focal length and reflection within the y-z plane.
    /// # Attributes
    /// - `name`: name of the node
    /// - `focal_length`: focal length of the parabolic mirror
    /// - `collimating`: flag that defines if the parabola should collimate a beam (true) or should focus the beam (false)
    /// - `oa_angle`: off-axis angle of the parabolic mirror
    ///
    /// # Errors
    ///
    /// This function returns an error if
    /// - the focal length is zero or not finite.
    /// - the off-axis angle is not finite
    pub fn new_with_off_axis_y(
        name: &str,
        focal_length: Length,
        collimating: bool,
        oa_angle: Angle,
    ) -> OpmResult<Self> {
        let mut parabola = Self::default();
        parabola.node_attr.set_name(name);
        parabola
            .node_attr
            .set_property("focal length", focal_length.into())?;
        parabola
            .node_attr
            .set_property("collimating", collimating.into())?;
        parabola
            .node_attr
            .set_property("off-axis angle", oa_angle.into())?;
        parabola
            .node_attr
            .set_property("off-axis direction", Vector2::new(0., 1.).into())?;
        parabola.update_surfaces()?;
        Ok(parabola)
    }
    /// Creates a new off-axis [`ParabolicMirror`] node.
    ///
    /// This function creates an infinitely thin, off-axis parabolic mirror with a given focal length and reflection with a defined direction
    /// # Attributes
    /// - `name`: name of the node
    /// - `focal_length`: focal length of the parabolic mirror
    /// - `collimating`: flag that defines if the parabola should collimate a beam (true) or should focus the beam (false)
    /// - `oa_angle`: off-axis angle of the parabolic mirror
    /// - `oa_dir`: projected direction of the reflected ray in the x-y plane of the parabola
    ///
    /// # Errors
    ///
    /// This function returns an error if
    /// - the focal length is zero or not finite.
    /// - the off-axis angle is not finite
    /// - the off-axis direction is not finite or if its norm is zero
    pub fn new_with_off_axis(
        name: &str,
        focal_length: Length,
        collimating: bool,
        oa_angle: Angle,
        oa_dir: Vector2<f64>,
    ) -> OpmResult<Self> {
        let mut parabola = Self::default();
        parabola.node_attr.set_name(name);
        parabola
            .node_attr
            .set_property("focal length", focal_length.into())?;
        parabola
            .node_attr
            .set_property("collimating", collimating.into())?;
        parabola
            .node_attr
            .set_property("off-axis angle", oa_angle.into())?;
        if !oa_dir.x.is_finite() || !oa_dir.y.is_finite() || oa_dir.norm() < f64::EPSILON {
            return Err(OpossumError::Other(
                "off-axis direction values must be finite and the vector norm non-zero".into(),
            ));
        }
        parabola
            .node_attr
            .set_property("off-axis direction", oa_dir.normalize().into())?;
        parabola.update_surfaces()?;
        Ok(parabola)
    }
    /// Return where the parent parabola lies relative to this node.
    ///
    /// The node sits where the chief ray hits the mirror.
    ///
    /// # Returns
    ///
    /// The frame of the parent axis through the node: a pure rotation of the node frame whose z
    /// axis is parallel to the axis of the parent parabola. And the vertex of the parent parabola,
    /// stated in that frame: a pure translation by the decenter and the sag of the hit point.
    ///
    /// # Errors
    ///
    /// This function returns an error if the parabola's properties cannot be read.
    fn calc_off_axis_frames(&self) -> OpmResult<(Isometry, Isometry)> {
        let (focal_length, oa_angle, oa_dir, collimating) = self.get_parabola_attributes()?;
        let tan_val = (oa_angle / 2.).tan().value;
        let decenter_x = oa_angle.sin() * focal_length;
        let z_shift = focal_length * (1. / tan_val.mul_add(tan_val, 1.) - oa_angle.cos().value);
        let z_rot_angle = f64::atan2(oa_dir.y, oa_dir.x);

        let vertex = Isometry::new_translation(Point3::new(decenter_x, meter!(0.), z_shift))?;
        let mut axis = Isometry::new_rotation(radian!(0., 0., z_rot_angle))?;
        if collimating {
            let normal_vector = vector![
                decenter_x.value,
                0.,
                -2. * self.calc_parent_focal_length()?.value
            ];
            let trans_normal_vector = axis.transform_vector_f64(&normal_vector);
            let rot = Isometry::new_from_transform(Isometry3::new(
                Vector3::zeros(),
                trans_normal_vector.normalize() * std::f64::consts::PI,
            ));
            axis = rot.append(&axis);
        }
        Ok((axis, vertex))
    }
    fn calc_parent_focal_length(&self) -> OpmResult<Length> {
        let Ok(Proptype::Length(focal_length)) = self.node_attr.get_property("focal length") else {
            return Err(OpossumError::Analysis("cannot read focal length".into()));
        };
        let Ok(Proptype::Angle(oa_angle)) = self.node_attr.get_property("off-axis angle") else {
            return Err(OpossumError::Analysis("cannot read off-axis angle".into()));
        };
        let tan_val = (*oa_angle / 2.).tan().value;
        Ok(*focal_length / tan_val.mul_add(tan_val, 1.))
    }
    /// Returns / modifies a [`ParabolicMirror`] with a given off-axis angle.
    ///
    /// The angle defines the off axis angle between the focal direction of the mother parabola, hit at its center, and the off-axis focal direction.
    /// The give angle denotes the full angle between an incoming and a reflected beam. Effectively this introduces a decentering
    /// of the node during positioning in 3D space such that the desired angle is met.
    ///
    /// # Errors
    ///
    /// This function will return an error if the node properties cannot be set.
    pub fn with_oap_angle(mut self, oa_angle: Angle) -> OpmResult<Self> {
        self.set_property("off-axis angle", oa_angle.into())?;
        self.update_surfaces()?;
        Ok(self)
    }
    /// Returns / modifies a [`ParabolicMirror`] with a given off-axis direction.
    ///
    /// The off-axis direction defines the projected direction of the reflected beam.
    /// E.g. if the parabola reflects the beam with an off-axis angle of 45° in x direction, the respective vector would just be (1,0).
    ///
    /// # Errors
    ///
    /// This function will return an error if the node properties cannot be set.
    pub fn with_oap_direction(mut self, oa_dir: Vector2<f64>) -> OpmResult<Self> {
        self.set_property("off-axis direction", oa_dir.normalize().into())?;
        self.update_surfaces()?;
        Ok(self)
    }
    /// Returns the parabola-specific node attributed
    ///
    /// This function returns a tuple containing:
    /// - 0: the focal length
    /// - 1: the off-axis-angle
    /// - 2: the off-axis direction
    /// - 3: the collimating flag
    ///
    /// # Errors
    /// This function errors if one of the attributes cannot be read from the properties.
    pub fn get_parabola_attributes(&self) -> OpmResult<(Length, Angle, Vector2<f64>, bool)> {
        let Ok(Proptype::Length(focal_length)) = self.node_attr.get_property("focal length") else {
            return Err(OpossumError::Analysis("cannot read focal length".into()));
        };
        let Ok(Proptype::Angle(oa_angle)) = self.node_attr.get_property("off-axis angle") else {
            return Err(OpossumError::Analysis("cannot read off-axis angle".into()));
        };
        let Ok(Proptype::Vec2(oa_dir)) = self.node_attr.get_property("off-axis direction") else {
            return Err(OpossumError::Analysis(
                "cannot read off-axis direction".into(),
            ));
        };
        let Ok(Proptype::Bool(collimating)) = self.node_attr.get_property("collimating") else {
            return Err(OpossumError::Analysis(
                "cannot read collimation flag".into(),
            ));
        };

        Ok((*focal_length, *oa_angle, *oa_dir, *collimating))
    }
}

impl OpticNode for ParabolicMirror {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        let (axis, vertex) = self.calc_off_axis_frames()?;
        Ok(Some(Geometry::surface(
            axis,
            SurfaceShape::Parabola(Parabola::new(-1. * self.calc_parent_focal_length()?)?),
            vertex,
            self.cross_section()?,
        )?))
    }
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::SINGLE_SURFACE
    }
}
impl AnalysisGhostFocus for ParabolicMirror {
    fn analyze(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        _bounce_lvl: usize,
    ) -> OpmResult<LightRayBundles> {
        self.reflect_incoming_ghost_bundles(incoming_data, config)
    }
}
impl AnalysisEnergy for ParabolicMirror {
    /// A mirror sends on what its coating reflects.
    fn analyze(
        &mut self,
        incoming_data: LightSpectra,
        config: &EnergyConfig,
    ) -> OpmResult<LightSpectra> {
        self.reflect_incoming_energy(incoming_data, config)
    }
}
impl AnalysisRayTrace for ParabolicMirror {
    fn analyze(
        &mut self,
        incoming_data: LightRays,
        config: &RayTraceConfig,
    ) -> OpmResult<LightRays> {
        self.reflect_incoming_rays(incoming_data, config)
    }
}

#[cfg(test)]
mod tests;
