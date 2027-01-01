#![warn(missing_docs)]
//! Lens with spherical or flat surfaces

use crate::{
    analyzers::{
        GhostFocusConfig, RayTraceConfig, energy::AnalysisEnergy, ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    core_optics::{NodeAttr, OpticNode, OpticNodeExt, SurfacePorts},
    error::{OpmResult, OpossumError},
    geometry::{
        Geometry,
        body::{OPTIC_SHAPE, default_optic_shape},
    },
    light::{LightRayBundles, LightRays, Rays},
    material::{MATERIAL, Material},
    millimeter,
    nodes::{EdgeThickness, NodeRegistration},
    properties::{Proptype, validator::Validator},
};
use num_traits::Zero;
use opm_macros_lib::OpmNode;
use uom::si::{f64::Length, length::millimeter};

inventory::submit! {
    NodeRegistration::new::<Lens>("lens", "spherical lens")
}

#[derive(OpmNode, Debug, Clone)]
#[opm_node("aqua")]
/// A real lens with spherical (or flat) surfaces.
///
/// # Curvature convention:
/// - negative curvature on the input will be a concave (defocusing) surface
/// - positive curvature on the input will be a convex (focusing) surface
/// - negative curvature on the output will be a convex (focusing) surface
/// - positive curvature on the output will be a concave (defocusing) surface
/// ## Optical Ports
///   - Inputs
///     - `front`
///   - Outputs
///     - `rear`
///
/// ## Properties
///   - `name`
///   - `inverted`
///   - `front curvature`
///   - `rear curvature`
///   - `center thickness`
///   - `material`
///   - `optic shape`
pub struct Lens {
    node_attr: NodeAttr,
}

impl Default for Lens {
    /// Create a lens with a center thickness of 10.0 mm. front & back radii of curvature of 500.0 mm and a refractive index of n-bk7.
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("lens");
        node_attr
            .create_property_with_validator(
                "front radius of curvature",
                "radius of curvature of front surface",
                Validator::AndValidator {
                    validators: vec![Validator::NumericIsNotZero, Validator::NumericIsNotNaN],
                },
                Proptype::RadiusOfCurvature(millimeter!(500.0)),
            )
            .unwrap();
        node_attr
            .create_property_with_validator(
                "rear radius of curvature",
                "radius of curvature of rear surface",
                Validator::AndValidator {
                    validators: vec![Validator::NumericIsNotZero, Validator::NumericIsNotNaN],
                },
                Proptype::RadiusOfCurvature(millimeter!(-500.0)),
            )
            .unwrap();
        node_attr
            .create_property_with_validator(
                "center thickness",
                "thickness of the lens in the center",
                Validator::AndValidator {
                    validators: vec![Validator::NumericIsFinite, Validator::NumericIsPositive],
                },
                millimeter!(10.0).into(),
            )
            .unwrap();
        node_attr
            .create_property(MATERIAL, "material of the lens", Material::n_bk7().into())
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
        let mut lens = Self { node_attr };
        lens.create_default_surface_properties().unwrap();
        lens.update_surfaces().unwrap();
        lens
    }
}
impl Lens {
    /// Creates a new [`Lens`].
    ///
    /// This function creates a lens with spherical front and back surfaces, a given center
    /// thickness and material, bounded by the default optic shape ([`default_optic_shape`]). The
    /// radii of curvature must not be zero. A radius of curvature of +/- infinity corresponds to a
    /// flat surface. Another optic shape is set afterwards via the [`OPTIC_SHAPE`] property.
    ///
    /// # Arguments
    ///
    /// * `name` - the name of the lens.
    /// * `front_curvature` - radius of curvature of the front face; infinite for a flat face.
    /// * `rear_curvature` - radius of curvature of the rear face; infinite for a flat face.
    /// * `center_thickness` - distance between the two vertices.
    /// * `material` - the material of the lens.
    ///
    /// # Errors
    ///
    /// This function returns an error if the given parameters are not correct, including a face
    /// curved too tightly to reach the edge of the default optic shape. A lens curved that tightly
    /// is built from [`Lens::default`]: set its optic shape first, then its curvatures.
    pub fn new(
        name: &str,
        front_curvature: Length,
        rear_curvature: Length,
        center_thickness: Length,
        material: impl Into<Material>,
    ) -> OpmResult<Self> {
        let mut lens = Self::default();
        lens.node_attr.set_name(name);
        lens.node_attr.set_property(
            "front radius of curvature",
            Proptype::RadiusOfCurvature(front_curvature),
        )?;
        lens.node_attr.set_property(
            "rear radius of curvature",
            Proptype::RadiusOfCurvature(rear_curvature),
        )?;
        lens.node_attr
            .set_property("center thickness", center_thickness.into())?;
        lens.node_attr
            .set_property(MATERIAL, material.into().into())?;
        lens.update_surfaces()?;
        Ok(lens)
    }
    /// Computes the axial sagitta of a spherical surface at height `y`.
    ///
    /// Returns a positive `Length` if the surface curves into the lens body (reducing edge thickness),
    /// and a negative `Length` if it curves outwards (increasing edge thickness).
    fn calc_surface_sag(roc: Length, y: Length, is_front: bool) -> OpmResult<Length> {
        // Flat surfaces have infinite curvature radius
        if !roc.is_finite() {
            return Ok(Length::zero());
        }

        let r = roc.abs();
        if y > r {
            return Err(OpossumError::Other(format!(
                "Aperture reach ({:.3} mm) exceeds radius of curvature ({:.3} mm)",
                y.get::<millimeter>(),
                r.get::<millimeter>()
            )));
        }

        // Exact geometric sagitta using uom: Length * Length -> Area, Area.sqrt() -> Length
        let sag_magnitude = r - (r * r - y * y).sqrt();

        // A surface is convex (curves into the lens body, reducing edge thickness) when the
        // front face curves with positive RoC or the rear face curves with negative RoC.
        let is_convex = roc.is_sign_positive() == is_front;
        let sag = if is_convex {
            sag_magnitude
        } else {
            -sag_magnitude
        };
        Ok(sag)
    }
}

impl EdgeThickness for Lens {
    fn min_edge_thickness(&self) -> OpmResult<Length> {
        let (
            Ok(Proptype::RadiusOfCurvature(front_roc)),
            Ok(Proptype::RadiusOfCurvature(rear_roc)),
            Ok(Proptype::Length(center_thickness)),
        ) = (
            self.node_attr.get_property("front radius of curvature"),
            self.node_attr.get_property("rear radius of curvature"),
            self.node_attr.get_property("center thickness"),
        )
        else {
            return Err(OpossumError::Analysis(
                "Cannot read radii of curvatures and center thickness from lens".into(),
            ));
        };

        let cross_section = self.cross_section()?.ok_or_else(|| {
            OpossumError::Analysis(format!(
                "Node '{}' has an open shape; cannot determine rim radius",
                self.node_attr.name()
            ))
        })?;

        // Maximum radial distance to the outer rim
        let r_ap = cross_section.transversal_reach();

        let sag_front = Self::calc_surface_sag(*front_roc, r_ap, true)?;
        let sag_rear = Self::calc_surface_sag(*rear_roc, r_ap, false)?;

        // Pure Length arithmetic: Length - Length - Length
        Ok(*center_thickness - sag_front - sag_rear)
    }
}

impl OpticNode for Lens {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        let (
            Ok(Proptype::RadiusOfCurvature(front_curvature)),
            Ok(Proptype::RadiusOfCurvature(rear_curvature)),
            Ok(Proptype::Length(center_thickness)),
        ) = (
            self.node_attr.get_property("front radius of curvature"),
            self.node_attr.get_property("rear radius of curvature"),
            self.node_attr.get_property("center thickness"),
        )
        else {
            return Err(OpossumError::Analysis(
                "cannot read the radii of curvatures and the center thickness of the lens".into(),
            ));
        };
        let cross_section = self.cross_section()?.ok_or_else(|| {
            OpossumError::Analysis(format!(
                "the {OPTIC_SHAPE} of node '{}' is open, so its medium is unbounded",
                self.node_attr.name()
            ))
        })?;
        Ok(Some(Geometry::singlet(
            *front_curvature,
            *rear_curvature,
            *center_thickness,
            cross_section,
            self.material()?,
        )?))
    }
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::THROUGH_SOLID
    }
    fn as_edge_thickness(&self) -> Option<&dyn EdgeThickness> {
        Some(self)
    }
}

impl AnalysisEnergy for Lens {}

impl AnalysisRayTrace for Lens {
    fn analyze(
        &mut self,
        incoming_data: LightRays,
        config: &RayTraceConfig,
    ) -> OpmResult<LightRays> {
        self.unified_analyze_volume_node(incoming_data, config)
    }
}

impl AnalysisGhostFocus for Lens {
    fn analyze(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        _bounce_lvl: usize,
    ) -> OpmResult<LightRayBundles> {
        self.unified_analyze_volume_node_ghost_focus(incoming_data, config)
    }
}

#[cfg(test)]
mod tests;
