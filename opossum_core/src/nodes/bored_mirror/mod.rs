#![warn(missing_docs)]
//! A mirror with a bore through it, such as a scraper mirror.
use super::splitter::Splitter;
use crate::{
    analyzers::{
        GhostFocusConfig, RayTraceConfig,
        energy::{AnalysisEnergy, EnergyConfig},
        ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    apertures::{Bore, CircleShape, OpticShape, Outline},
    coatings::CoatingConstantR,
    core_optics::{NodeAttr, OpticNode, OpticNodeExt, SurfacePorts},
    degree,
    error::{OpmResult, OpossumError},
    geometry::{Extruded, Geometry, body::OPTIC_SHAPE},
    light::{LightRayBundles, LightRays, LightSpectra, Rays},
    material::{MATERIAL, Material},
    millimeter,
    nodes::NodeRegistration,
    percent,
    properties::{Proptype, validator::Validator},
    refractive_index::RefrIndexConst,
    utils::geom_transformation::Isometry,
};
use nalgebra::Vector3;
use opm_macros_lib::OpmNode;
use uom::si::f64::Length;

inventory::submit! {
    NodeRegistration::new::<BoredMirror>("bored mirror", "mirror with a bore through it")
}

#[derive(OpmNode, Debug, Clone)]
#[opm_node("lightsteelblue")]
/// A mirror with a bore through it, such as a scraper mirror: a glass plate whose front face is
/// mirrored, with one bore through the plate.
///
/// The mirror reflects the light on its front face, while light in the bore passes the plate
/// untouched. It thus splits a beam in two, like a [`BeamSplitter`](crate::nodes::BeamSplitter):
/// what `mirror` sends through the bore leaves `behind`, what the mirror reflects leaves
/// `in_front`, together with what `through_bore` sends through the bore from behind. Light that
/// enters the glass, through the coating or at the rear face, is not traced through it yet: it is
/// lost. Like a beam splitter, the mirror is turned by its alignment (e.g. by 45°) to send the
/// reflected light sideways.
///
/// The optical axis is placed by the edge of the mirror alone: the mirror reflects it as if there
/// were no bore, and behind the plate it runs on through the center of the bore, parallel to the
/// arriving axis. Light at `through_bore` only passes the bore, so a mirror placed through it gets
/// the axis from behind along the bore, through its center on the rear face. An energy analysis
/// knows no geometry, so it cannot split the light at the bore and refuses the mirror.
///
/// Curvature convention of the front face:
/// - negative curvature will be a concave (focusing) mirror
/// - positive curvature will be a convex (defocusing) mirror
///
/// ## Optical Ports
///   - Inputs
///     - `mirror`, at the mirrored front face
///     - `through_bore`, at the rear face, for light that passes the bore from behind
///   - Outputs
///     - `behind`, behind the plate
///     - `in_front`, in front of the plate
///
/// ## Properties
///   - `name`
///   - `inverted`
///   - `curvature`: the radius of curvature of the mirrored front face
///   - `center thickness`: the thickness of the plate
///   - `material`: the glass of the plate
///   - `optic shape`: the edge of the mirror and the bore through it
///   - `front surface`: the coating of the mirror, fully reflecting by default, and its LIDT
///   - `rear surface`: the coating and the LIDT of the rear face
pub struct BoredMirror {
    node_attr: NodeAttr,
}

/// The optic shape a bored mirror starts out with: a circle of 12.5 mm radius, the default of
/// every component, with a bore of 2.5 mm radius through its center.
fn default_bored_shape() -> OpmResult<OpticShape> {
    Ok(Outline::new(
        CircleShape::new(millimeter!(12.5))?,
        Some(Bore::new(
            CircleShape::new(millimeter!(2.5))?,
            millimeter!(0.0, 0.0),
            degree!(0.0),
        )),
    )?
    .into())
}

impl Default for BoredMirror {
    /// Create a flat mirror on a glass plate of 6 mm, 25 mm across, with a bore of 5 mm through
    /// its center.
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("bored mirror");
        node_attr
            .create_property_with_validator(
                "radius of curvature",
                "radius of curvature of the mirrored front face",
                Validator::AndValidator {
                    validators: vec![Validator::NumericIsNotNaN, Validator::NumericIsNotZero],
                },
                Proptype::RadiusOfCurvature(millimeter!(f64::INFINITY)),
            )
            .unwrap();
        node_attr
            .create_property_with_validator(
                "center thickness",
                "thickness of the plate in the center",
                Validator::AndValidator {
                    validators: vec![Validator::NumericIsFinite, Validator::NumericIsPositive],
                },
                millimeter!(6.0).into(),
            )
            .unwrap();
        node_attr
            .create_property(
                MATERIAL,
                "material of the plate",
                Material::new_draft(
                    "mirror substrate",
                    None,
                    None,
                    RefrIndexConst::new(1.5).unwrap().into(),
                )
                .into(),
            )
            .unwrap();
        node_attr
            .create_property_with_validator(
                OPTIC_SHAPE,
                "transversal extent of the component",
                Validator::OpticShape {
                    may_be_open: false,
                    bored: true,
                },
                default_bored_shape().unwrap().into(),
            )
            .unwrap();
        let mut mirror = Self { node_attr };
        mirror.create_default_surface_properties().unwrap();
        mirror
            .set_coating(
                Extruded::FRONT,
                &CoatingConstantR::new(percent!(100.0)).unwrap().into(),
            )
            .unwrap();
        mirror
    }
}
impl BoredMirror {
    /// Creates a new flat [`BoredMirror`] (see [`BoredMirror::default`]) with the given name.
    #[must_use]
    pub fn new(name: &str) -> Self {
        let mut mirror = Self::default();
        mirror.node_attr.set_name(name);
        mirror
    }
    /// Modifies the curvature of the mirrored front face of a [`BoredMirror`].
    ///
    /// A radius of curvature of +/- infinity corresponds to a flat face. This function can be used
    /// with the "builder pattern".
    ///
    /// # Errors
    ///
    /// This function will return an error if the given radius of curvature is zero or NaN, or if
    /// the face is curved too tightly to reach the edge of the mirror.
    pub fn with_curvature(mut self, curvature: Length) -> OpmResult<Self> {
        self.node_attr.set_property(
            "radius of curvature",
            Proptype::RadiusOfCurvature(curvature),
        )?;
        self.update_surfaces()?;
        Ok(self)
    }
}
impl OpticNode for BoredMirror {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        let (Ok(Proptype::RadiusOfCurvature(curvature)), Ok(Proptype::Length(center_thickness))) = (
            self.node_attr.get_property("radius of curvature"),
            self.node_attr.get_property("center thickness"),
        ) else {
            return Err(OpossumError::Analysis(
                "cannot read the curvature and the center thickness of the bored mirror".into(),
            ));
        };
        let cross_section = self.cross_section()?.ok_or_else(|| {
            OpossumError::Analysis(format!(
                "the {OPTIC_SHAPE} of node '{}' is open, so its plate is unbounded",
                self.node_attr.name()
            ))
        })?;
        Ok(Some(Geometry::singlet(
            *curvature,
            millimeter!(f64::INFINITY),
            *center_thickness,
            cross_section,
            self.material()?,
        )?))
    }
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts {
            inputs: &[
                ("mirror", Extruded::FRONT),
                ("through_bore", Extruded::REAR),
            ],
            outputs: &[("behind", Extruded::REAR), ("in_front", Extruded::FRONT)],
            splitting: &[],
        }
    }
}
impl Splitter for BoredMirror {}
impl AnalysisRayTrace for BoredMirror {
    fn analyze(
        &mut self,
        incoming_data: LightRays,
        config: &RayTraceConfig,
    ) -> OpmResult<LightRays> {
        self.split_rays(incoming_data, config)
    }
    fn calc_node_positions(
        &mut self,
        incoming_data: LightRays,
        config: &RayTraceConfig,
    ) -> OpmResult<LightRays> {
        self.split_axis(incoming_data, config)
    }
    /// Return the frame, relative to the mirror's position, the optical axis enters the given
    /// input port from (see [`AnalysisRayTrace::axis_entrance_frame`]).
    ///
    /// At the front face the axis enters as at every node (see
    /// [`OpticNodeExt::axis_entrance_frame_through`]). At the rear face light only passes the
    /// bore, so the axis enters from behind along the axis of the bore, through its center on the
    /// rear face, towards its center on the front face. The alignment of the node turns and
    /// shifts that frame with the mirror.
    ///
    /// # Errors
    ///
    /// This function returns an error if the port is not one of the mirror's, or if the mirror
    /// has no bore for the axis to enter through.
    fn axis_entrance_frame(&self, port_name: &str) -> OpmResult<Isometry> {
        let face = self.face_of_port(port_name)?;
        if face != Extruded::REAR {
            return self.axis_entrance_frame_through(face);
        }
        let no_bore = || {
            OpossumError::Analysis(format!(
                "bored mirror '{}' has no bore for the optical axis to enter through",
                self.node_attr.name()
            ))
        };
        let geometry = self.create_geometry()?.ok_or_else(no_bore)?;
        let rim = geometry.kind().bored_rim(face).ok_or_else(no_bore)?;
        let center_on = |at| -> OpmResult<_> {
            rim.bore_center_on(geometry.face(at).ok_or_else(no_bore)?)?
                .ok_or_else(no_bore)
        };
        let (entry, exit) = (center_on(Extruded::REAR)?, center_on(Extruded::FRONT)?);
        let through = (exit - entry).map(|length| length.value);
        let alignment = (*self.node_attr.alignment()).unwrap_or_else(Isometry::identity);
        let anchor = self.anchor_frame()?;
        Ok(alignment
            .append(&Isometry::new_from_transform(anchor.get_inv_transform()))
            .append(&Isometry::new_from_view(entry, through, Vector3::y())))
    }
}
impl AnalysisGhostFocus for BoredMirror {
    fn analyze(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        _bounce_lvl: usize,
    ) -> OpmResult<LightRayBundles> {
        self.split_ghost_bundles(incoming_data, config)
    }
}
impl AnalysisEnergy for BoredMirror {
    /// An energy analysis knows no geometry, so it cannot tell the light in the bore from the
    /// light on the mirror: light reaching a bored mirror is refused.
    fn analyze(
        &mut self,
        incoming_data: LightSpectra,
        _config: &EnergyConfig,
    ) -> OpmResult<LightSpectra> {
        if incoming_data.is_empty() {
            return Ok(LightSpectra::default());
        }
        Err(OpossumError::Analysis(format!(
            "an energy analysis knows no geometry, so it cannot split the light at the bore of \
             bored mirror '{}': use a ray trace instead",
            self.node_attr.name()
        )))
    }
}

#[cfg(test)]
mod tests;
