#![warn(missing_docs)]
//! Cylindric lens with spherical or flat surfaces.

use crate::{
    analyzers::{
        GhostFocusConfig, RayTraceConfig, energy::AnalysisEnergy, ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    apertures::{OpticShape, RectangleShape},
    core_optics::{NodeAttr, OpticNode, OpticNodeExt, SurfacePorts},
    error::{OpmResult, OpossumError},
    geometry::{Geometry, body::OPTIC_SHAPE},
    light::{LightRayBundles, LightRays, Rays},
    material::{MATERIAL, Material},
    millimeter,
    nodes::NodeRegistration,
    properties::{Proptype, validator::Validator},
};
use log::warn;
use opm_macros_lib::OpmNode;
use uom::si::f64::Length;

inventory::submit! {
    NodeRegistration::new::<CylindricLens>("cylindric lens", "cylindric lens")
}

#[derive(OpmNode, Debug, Clone)]
#[opm_node("aqua")]
/// A real cylindric lens with spherical (or flat) surfaces. By default, the curvature is aligned along the (local) y axis.
///
/// # Curvature convention:
/// - negative radius of curvature on the input will be a concave (defocusing) surface
/// - positive radius of curvature on the input will be a convex (focusing) surface
/// - negative radius of curvature on the output will be a convex (focusing) surface
/// - positive radius of curvature on the output will be a concave (defocusing) surface
/// ## Optical Ports
///   - Inputs
///     - `input_1`
///   - Outputs
///     - `output_1`
///
/// ## Properties
///   - `name`
///   - `inverted`
///   - `front curvature`
///   - `rear curvature`
///   - `center thickness`
///   - `material`
///   - `optic shape`
pub struct CylindricLens {
    node_attr: NodeAttr,
}

impl Default for CylindricLens {
    /// Create a cylindric biconvex lens with a center thickness of 10.0 mm. front & back radii of curvature of 500.0 mm and a refractive index of 1.5.
    /// Its optic shape is a rectangle of 20 mm × 30 mm.
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("cylindric lens");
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
                    validators: vec![Validator::NumericIsPositive, Validator::NumericIsFinite],
                },
                // and_validator(vec![numeric_is_positive(), numeric_is_finite()]),
                millimeter!(10.0).into(),
            )
            .unwrap();
        node_attr
            .create_property(MATERIAL, "material of the lens", Material::n_bk7().into())
            .unwrap();
        // 20 mm across the curvature (x), 30 mm along the cylinder axis (y)
        let rectangle = RectangleShape::new(millimeter!(20.0), millimeter!(30.0)).unwrap();
        node_attr
            .create_property_with_validator(
                OPTIC_SHAPE,
                "transversal extent of the component",
                Validator::OpticShape {
                    may_be_open: false,
                    bored: false,
                },
                OpticShape::from(rectangle).into(),
            )
            .unwrap();
        let mut cyl_lens = Self { node_attr };
        cyl_lens.create_default_surface_properties().unwrap();
        cyl_lens.update_surfaces().unwrap();
        cyl_lens
    }
}
impl CylindricLens {
    /// Creates a new [`CylindricLens`].
    ///
    /// This function creates a cylindric lens with spherical front and back surfaces, a given center thickness and refractive index.
    /// By default, the curvature aligned along the y axis.
    ///
    /// The radii of curvature must not be zero. The given refractive index must not be < 1.0. A radius of curvature of +/- infinity
    /// corresponds to a flat surface.
    ///
    /// # Errors
    ///
    /// This function returns an error if the given parameters are not correct.
    pub fn new(
        name: &str,
        front_curvature: Length,
        rear_curvature: Length,
        center_thickness: Length,
        material: impl Into<Material>,
    ) -> OpmResult<Self> {
        let mut cyl_lens = Self::default();
        cyl_lens.node_attr.set_name(name);
        cyl_lens.node_attr.set_property(
            "front radius of curvature",
            Proptype::RadiusOfCurvature(front_curvature),
        )?;
        cyl_lens.node_attr.set_property(
            "rear radius of curvature",
            Proptype::RadiusOfCurvature(rear_curvature),
        )?;
        cyl_lens
            .node_attr
            .set_property("center thickness", center_thickness.into())?;
        cyl_lens
            .node_attr
            .set_property(MATERIAL, material.into().into())?;
        cyl_lens.update_surfaces()?;
        Ok(cyl_lens)
    }
}

impl OpticNode for CylindricLens {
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
                "cannot read the curvatures and the center thickness of the lens".into(),
            ));
        };
        let cross_section = self.cross_section()?.ok_or_else(|| {
            OpossumError::Analysis(format!(
                "the {OPTIC_SHAPE} of node '{}' is open, so its medium is unbounded",
                self.node_attr.name()
            ))
        })?;
        Ok(Some(Geometry::cylindrical_singlet(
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
}
impl AnalysisEnergy for CylindricLens {}

impl AnalysisRayTrace for CylindricLens {
    fn analyze(
        &mut self,
        incoming_data: LightRays,
        config: &RayTraceConfig,
    ) -> OpmResult<LightRays> {
        self.unified_analyze_volume_node(incoming_data, config)
    }
}

impl AnalysisGhostFocus for CylindricLens {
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
mod test {
    use super::*;
    use crate::{
        analyzers::{
            RayTraceConfig,
            energy::{AnalysisEnergy, EnergyConfig},
            raytrace::AnalysisRayTrace,
        },
        core_optics::{NodeAttrExt, node_attr::NodePositioning},
        distributions::position::Hexapolar,
        joule,
        light::{LightRays, LightSpectra, Rays, spectrum_helper::create_he_ne_spec},
        material::RefrIndexConst,
        millimeter, nanometer,
        nodes::test_helper::helper::*,
        properties::{Proptype, proptype::AssetRef},
        utils::geom_transformation::Isometry,
    };
    use approx::assert_relative_eq;
    use nalgebra::Vector3;
    use num_traits::Zero;
    #[test]
    fn default() -> OpmResult<()> {
        let node = CylindricLens::default();
        assert_eq!(node.name(), "cylindric lens");
        assert_eq!(node.node_type(), "cylindric lens");
        assert!(!node.inverted());
        assert_eq!(node.node_color(), "aqua");
        let Ok(Proptype::RadiusOfCurvature(roc)) =
            node.node_attr.get_property("front radius of curvature")
        else {
            panic!()
        };
        assert_eq!(*roc, millimeter!(500.0));
        let Ok(Proptype::RadiusOfCurvature(roc)) =
            node.node_attr.get_property("rear radius of curvature")
        else {
            panic!()
        };
        assert_eq!(*roc, millimeter!(-500.0));
        let Ok(Proptype::Length(ct)) = node.node_attr.get_property("center thickness") else {
            panic!()
        };
        assert_eq!(*ct, millimeter!(10.0));
        let Ok(Proptype::Material(AssetRef::Inline(material))) =
            node.node_attr.get_property(MATERIAL)
        else {
            panic!()
        };
        assert_eq!(
            (*material).refractive_index(nanometer!(500.0))?,
            Material::n_bk7().refractive_index(nanometer!(500.0))?
        );
        Ok(())
    }
    #[test]
    fn new() -> OpmResult<()> {
        let roc = millimeter!(100.0);
        let ct = millimeter!(11.0);
        let ref_index = RefrIndexConst::new(1.5)?;

        // validate center thickness
        assert!(CylindricLens::new("test", roc, roc, millimeter!(-0.1), ref_index).is_err());
        assert!(CylindricLens::new("test", roc, roc, millimeter!(f64::NAN), ref_index).is_err());
        assert!(
            CylindricLens::new("test", roc, roc, millimeter!(f64::INFINITY), ref_index).is_err()
        );

        // validate rear radius of curvature
        assert!(CylindricLens::new("test", roc, Length::zero(), ct, ref_index).is_err());
        assert!(CylindricLens::new("test", roc, millimeter!(f64::NAN), ct, ref_index).is_err());
        assert!(CylindricLens::new("test", roc, millimeter!(f64::INFINITY), ct, ref_index).is_ok());
        assert!(
            CylindricLens::new("test", roc, millimeter!(f64::NEG_INFINITY), ct, ref_index).is_ok()
        );

        // validate front radius of curvature
        assert!(CylindricLens::new("test", Length::zero(), roc, ct, ref_index).is_err());
        assert!(CylindricLens::new("test", millimeter!(f64::NAN), roc, ct, ref_index).is_err());
        assert!(CylindricLens::new("test", millimeter!(f64::INFINITY), roc, ct, ref_index).is_ok());
        assert!(
            CylindricLens::new("test", millimeter!(f64::NEG_INFINITY), roc, ct, ref_index).is_ok()
        );

        let ref_index = RefrIndexConst::new(2.0)?;
        let node = CylindricLens::new("test", roc, roc, ct, ref_index)?;
        assert_eq!(node.name(), "test");
        let Ok(Proptype::RadiusOfCurvature(roc)) =
            node.node_attr.get_property("front radius of curvature")
        else {
            panic!()
        };
        assert_eq!(*roc, millimeter!(100.0));
        let Ok(Proptype::RadiusOfCurvature(roc)) =
            node.node_attr.get_property("rear radius of curvature")
        else {
            panic!()
        };
        assert_eq!(*roc, millimeter!(100.0));
        let Ok(Proptype::Length(ct)) = node.node_attr.get_property("center thickness") else {
            panic!()
        };
        assert_eq!(*ct, millimeter!(11.0));
        let Ok(Proptype::Material(AssetRef::Inline(material))) =
            node.node_attr.get_property(MATERIAL)
        else {
            panic!()
        };
        assert_eq!((*material).refractive_index(Length::zero())?, 2.0);
        Ok(())
    }
    #[test]
    fn rays_beyond_optic_shape_are_lost() -> OpmResult<()> {
        test_rays_beyond_optic_shape_are_lost::<CylindricLens>()
    }
    #[test]
    fn inverted() -> OpmResult<()> {
        test_inverted::<CylindricLens>()
    }
    #[test]
    fn analyze_empty() -> OpmResult<()> {
        test_analyze_empty::<CylindricLens>()
    }
    #[test]
    fn energy_analysis_transmits_by_coatings() -> OpmResult<()> {
        test_energy_analysis_transmits_by_coatings::<CylindricLens>()
    }
    #[test]
    fn analyze_wrong_port() -> OpmResult<()> {
        let mut node = CylindricLens::default();
        let mut input = LightSpectra::default();
        let input_light = create_he_ne_spec(1.0)?;
        input.insert("output_1".into(), input_light);
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }
    #[test]
    fn analyze_flatflat() -> OpmResult<()> {
        let mut node = CylindricLens::new(
            "test",
            millimeter!(f64::INFINITY),
            millimeter!(f64::NEG_INFINITY),
            millimeter!(10.0),
            RefrIndexConst::new(2.0)?,
        )?;
        node.set_positioning(NodePositioning::Absolute(Isometry::new_along_z(
            millimeter!(10.0),
        )?))?;
        let rays = Rays::new_uniform_collimated(
            nanometer!(1000.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(10.0), 3)?,
        )?;
        let input_ray_count = rays.nr_of_rays(true);
        assert!(input_ray_count > 0);
        let mut incoming_data = LightRays::default();
        incoming_data.insert("input_1".into(), rays);
        let output =
            AnalysisRayTrace::analyze(&mut node, incoming_data, &RayTraceConfig::default())?;
        let Some(rays) = output.get("output_1") else {
            panic!("Expected rays at output_1");
        };
        assert_eq!(rays.nr_of_rays(true), input_ray_count);
        for ray in rays {
            assert_eq!(ray.direction(), Vector3::z());
            assert_eq!(ray.path_length(), millimeter!(30.0));
        }
        Ok(())
    }
    #[test]
    fn analyze_biconvex() -> OpmResult<()> {
        // biconvex lens with index of 1.0 (="neutral" lens)
        let mut node = CylindricLens::new(
            "test",
            millimeter!(100.0),
            millimeter!(-100.0),
            millimeter!(10.0),
            RefrIndexConst::new(1.0)?,
        )?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let rays = Rays::new_uniform_collimated(
            nanometer!(1000.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(10.0), 3)?,
        )?;
        let input_ray_count = rays.nr_of_rays(true);
        assert!(input_ray_count > 0);
        let mut incoming_data = LightRays::default();
        incoming_data.insert("input_1".into(), rays);
        let output =
            AnalysisRayTrace::analyze(&mut node, incoming_data, &RayTraceConfig::default())?;
        let Some(rays) = output.get("output_1") else {
            panic!("Expected rays at output_1");
        };
        assert_eq!(rays.nr_of_rays(true), input_ray_count);
        for ray in rays {
            assert_relative_eq!(ray.direction().x, 0.0);
            assert_relative_eq!(ray.direction().y, 0.0);
            assert_relative_eq!(ray.direction().z, 1.0);
        }
        Ok(())
    }
    /// Reference values for the entry surface → volume → exit surface propagation.
    ///
    /// This pins the current behaviour down completely so that refactoring the two-surface
    /// sequence in `analysis_raytrace.rs` can be verified to be behaviour-neutral. The values are
    /// recorded, not derived — physical correctness is covered by the other tests in this module.
    #[test]
    fn volume_propagation_regression() -> OpmResult<()> {
        let mut node = CylindricLens::new(
            "regression",
            millimeter!(100.0),
            millimeter!(-100.0),
            millimeter!(10.0),
            RefrIndexConst::new(1.5)?,
        )?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        test_volume_propagation_regression(
            &mut node,
            &[
                [0.0, 0.0, 10.0, 0.0, 0.0, 1.0, 1.0, 15.0],
                [
                    4.837_210_642_342,
                    0.0,
                    9.882_938_448_974,
                    -0.049_284_003_372,
                    0.0,
                    0.998_784_805_157,
                    1.0,
                    14.763_905_268_675,
                ],
                [
                    0.332_163_594_108,
                    -3.335_672_811_784,
                    9.999_448_335_212,
                    0.048_022_965_087,
                    0.099_380_799_000,
                    0.993_889_959_510,
                    1.0,
                    15.040_492_615_548,
                ],
            ],
        )
    }
    #[test]
    fn volume_body() -> OpmResult<()> {
        test_volume_body::<CylindricLens>()
    }
    #[test]
    fn optic_shape() -> OpmResult<()> {
        test_optic_shape::<CylindricLens>(millimeter!(10.0))
    }
    #[test]
    fn optic_shape_absent_in_file() -> OpmResult<()> {
        test_optic_shape_absent_in_file::<CylindricLens>()
    }
    /// The cylindric lens is curved along x only, so its volume thins out towards the rim in that
    /// direction while it keeps its full thickness along the cylinder axis.
    #[test]
    fn volume_body_thins_out_along_one_axis_only() -> OpmResult<()> {
        let center_thickness = millimeter!(10.0);
        let mut node = CylindricLens::new(
            "one axis",
            millimeter!(100.0),
            millimeter!(-100.0),
            center_thickness,
            RefrIndexConst::new(1.5)?,
        )?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        assert_relative_eq!(
            path_length_through(&node, millimeter!(0.0, 5.0, 0.0))?.value,
            center_thickness.value,
            epsilon = 1e-12
        );
        assert!(path_length_through(&node, millimeter!(5.0, 0.0, 0.0))? < center_thickness);
        Ok(())
    }
}
