#![warn(missing_docs)]
//! Infinitely thin mirror with spherical or flat surface
use crate::{
    analyzers::{
        GhostFocusConfig, RayTraceConfig,
        energy::{AnalysisEnergy, EnergyConfig},
        ghostfocus::AnalysisGhostFocus,
        propagation_strategy::{MissedSurfaceStrategy, PropagationStrategy},
        raytrace::AnalysisRayTrace,
    },
    coatings::{Coating, CoatingConstantR},
    core_optics::{
        NodeAttr, OpticNode, OpticNodeExt, PortType, SurfacePorts, hit_map::rays_hit_map::HitPoint,
        node_attr::HasNodeAttr, surface_effect::SurfaceEffect,
    },
    error::{OpmResult, OpossumError},
    geometry::{
        Geometry, SurfaceGeometry, SurfaceHit,
        body::{OPTIC_SHAPE, default_square_optic_shape},
    },
    light::{LightData, LightRays, LightResult, Ray, Rays, rays::ReflectedPart},
    nodes::NodeRegistration,
    num_per_mm, percent,
    properties::{Proptype, validator::Validator},
    radian,
    refractive_index::{RefractiveIndexType, refr_index_vaccuum},
    utils::to_f64,
};
use nalgebra::Vector3;
use opm_macros_lib::OpmNode;
use std::f64::consts::PI;
use uom::si::{
    angle::{degree, radian},
    f64::{Angle, Length},
    length::nanometer,
    linear_number_density::per_millimeter,
};

/// a type definition for a linear number density: `1/length_unit`.
/// used, for example, for the periodic grating structure
pub type LinearDensity = uom::si::f64::LinearNumberDensity;

inventory::submit! {
    NodeRegistration::new::<ReflectiveGrating>("reflective grating", "reflective optical grating")
}

#[derive(OpmNode, Debug, Clone)]
#[opm_node("cornsilk")]
/// An infinitely thin reflective grating.
///
///
/// ## Optical Ports
///   - Inputs
///     - `input`
///   - Outputs
///     - `diffracted`
///
/// ## Properties
///   - `name`
///   - `inverted`
///   - `line density`
///   - `diffraction order`
///   - `optic shape`: the extent of the grating; a ray beyond it misses the grating
///   - `surface`: its coating reflects the share of the energy that goes into the diffraction
///     order; fully reflecting by default
pub struct ReflectiveGrating {
    node_attr: NodeAttr,
}

impl Default for ReflectiveGrating {
    /// Create a reflective grating with a specified line density.
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("reflective grating");
        node_attr
            .create_property_with_validator(
                "line density",
                "line density in 1/mm of this grating",
                Validator::AndValidator {
                    validators: vec![
                        Validator::NumericIsFinite,
                        Validator::NumericIsNotZero,
                        Validator::NumericIsPositive,
                    ],
                },
                Proptype::LinearDensity(num_per_mm!(1740.)),
            )
            .unwrap();
        node_attr
            .create_property(
                "diffraction order",
                "order of diffraction that should be used to propagate the rays",
                (-1).into(),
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
                default_square_optic_shape().into(),
            )
            .unwrap();
        let mut g = Self { node_attr };
        g.create_default_surface_properties().unwrap();
        g.set_coating(
            SurfaceGeometry::FACE,
            &CoatingConstantR::new(percent!(100.0)).unwrap().into(),
        )
        .unwrap();
        g.update_surfaces().unwrap();
        g
    }
}
impl ReflectiveGrating {
    /// Creates a new [`ReflectiveGrating`].
    ///
    /// This function creates a reflective grating with a specified line-density on a flat surface.
    /// The grating vector (direction along the periodicty) is allways applied in x direction in the origin.
    /// # Errors
    /// This function errors if the properties `line_density` or `diffraction_order` can not be set or if the line density is negative or non finite
    pub fn new(name: &str, line_density: LinearDensity, diffraction_order: i32) -> OpmResult<Self> {
        let mut grating = Self::default();
        grating.node_attr.set_name(name);
        grating
            .node_attr
            .set_property("line density", Proptype::LinearDensity(line_density))?;
        grating
            .node_attr
            .set_property("diffraction order", diffraction_order.into())?;
        Ok(grating)
    }

    /// Return the Littrow angle of this grating for a given wavelength.
    ///
    /// Tilted by this angle about the y axis, the grating sends its diffraction order straight back
    /// along the incoming beam.
    ///
    /// # Arguments
    ///
    /// - `wavelength`: the wavelength the angle is wanted for
    ///
    /// # Returns
    ///
    /// The Littrow angle.
    ///
    /// # Errors
    ///
    /// This function errors if
    /// - the diffraction order cannot be read from the properties
    /// - the line density cannot be read from the properties
    /// - no Littrow angle exists, because the diffraction order is evanescent at this wavelength
    pub fn littrow_angle(&self, wavelength: Length) -> OpmResult<Angle> {
        let Ok(Proptype::I32(diffraction_order)) = self.node_attr.get_property("diffraction order")
        else {
            return Err(OpossumError::Analysis(
                "cannot read diffraction order".into(),
            ));
        };
        let Ok(Proptype::LinearDensity(line_density)) = self.node_attr.get_property("line density")
        else {
            return Err(OpossumError::Analysis("cannot read line density".into()));
        };
        let x = to_f64(*diffraction_order) * wavelength.value * line_density.value / 2.;

        if x.abs() > 1.0 {
            return Err(OpossumError::Analysis(format!(
                "Wavelength {} nm is too large for grating constant {} lines/mm and order {} (evanescent waves)",
                wavelength.get::<nanometer>(),
                line_density.get::<per_millimeter>(),
                diffraction_order
            )));
        }
        Ok(Angle::new::<radian>(x.asin()))
    }
    /// Set the angle of a grating such that the incoming ray has an angle of `angle` to littrow
    /// # Errors
    /// This function errors if
    /// - the diffraction order cannot be read from the properties
    /// - the line density cannot be read from the properties
    /// - no Littrow angle exists at this wavelength (see [`Self::littrow_angle`])
    pub fn with_rot_from_littrow(self, wavelength: Length, angle: Angle) -> OpmResult<Self> {
        let littrow = self.littrow_angle(wavelength)?;
        self.with_tilt(radian!(0., (littrow + angle).get::<radian>(), 0.0))
    }
    /// Set the angle of a grating such that the outgoing ray has an angle of `angle` to littrow
    /// # Errors
    /// This function errors if
    /// - the diffraction order cannot be read from the properties
    /// - the line density cannot be read from the properties
    /// - no Littrow angle exists at this wavelength (see [`Self::littrow_angle`])
    pub fn to_rot_from_littrow(self, wavelength: Length, angle: Angle) -> OpmResult<Self> {
        let Ok(Proptype::I32(diffraction_order)) = self.node_attr.get_property("diffraction order")
        else {
            return Err(OpossumError::Analysis(
                "cannot read diffraction order".into(),
            ));
        };
        let Ok(Proptype::LinearDensity(line_density)) = self.node_attr.get_property("line density")
        else {
            return Err(OpossumError::Analysis("cannot read line density".into()));
        };
        let littrow = self.littrow_angle(wavelength)?.get::<radian>();
        let angle_in_rad = angle.get::<radian>();
        let rot_angle = (to_f64(*diffraction_order) * wavelength.value)
            .mul_add(line_density.value, -(littrow + angle_in_rad).sin())
            .asin();
        self.with_tilt(radian!(0.0, rot_angle, 0.0))
    }
    /// Explain why the optical axis ends at this grating during a positioning run.
    ///
    /// The axis ray only disappears at a grating when the diffraction order does not propagate at
    /// the grating's tilt (it is evanescent) - a positioning ray always hits the surface, since the
    /// grating was just placed on it. The usual cause is a grating that was never tilted, so the
    /// message names the Littrow angle to tilt it by, where one exists.
    ///
    /// # Arguments
    ///
    /// - `diffraction_order`: the order the grating diffracts into
    /// - `line_density`: the grating's line density
    /// - `wavelength`: the wavelength of the lost axis ray
    ///
    /// # Returns
    ///
    /// A message for the user saying what happened and how to fix it.
    fn lost_axis_message(
        &self,
        diffraction_order: i32,
        line_density: LinearDensity,
        wavelength: Length,
    ) -> String {
        let what = format!(
            "diffraction order {diffraction_order} of '{}' ({:.1} lines/mm)",
            self.node_attr.name(),
            line_density.get::<per_millimeter>()
        );
        let nm = wavelength.get::<nanometer>();
        let fix = self.littrow_angle(wavelength).map_or_else(
            |_| {
                format!(
                    "No tilt makes this order propagate at {nm:.1} nm: the wavelength is too long \
                     for this line density and order."
                )
            },
            |littrow| {
                format!(
                    "Tilt it by its Littrow angle of {:.2}° about the y axis to diffract {nm:.1} nm \
                     back along the incoming beam.",
                    littrow.get::<degree>()
                )
            },
        );
        format!(
            "{what} does not propagate at {nm:.1} nm with the grating's current tilt (evanescent), \
             so the optical axis ends at this grating. {fix}"
        )
    }
}
impl AnalysisGhostFocus for ReflectiveGrating {
    fn analyze(
        &mut self,
        incoming_data: LightRays,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        _bounce_lvl: usize,
    ) -> OpmResult<LightRays> {
        let in_port = &self.ports().names(&PortType::Input)[0];
        let out_port = &self.ports().names(&PortType::Output)[0];

        let mut rays_bundle = incoming_data
            .get(in_port)
            .map_or_else(Vec::<Rays>::new, std::clone::Clone::clone);
        let mut ray_trace_config = RayTraceConfig::default();
        ray_trace_config.set_missed_surface_strategy(MissedSurfaceStrategy::Ignore);
        for rays in &mut rays_bundle {
            let mut input = LightResult::default();
            input.insert(in_port.clone(), LightData::Geometric(rays.clone()));
            let out = AnalysisRayTrace::analyze(self, input, &ray_trace_config)?;

            if let Some(LightData::Geometric(r)) = out.get(out_port) {
                *rays = r.clone();
            }
        }
        let Some(surf) = self.get_optic_surface_mut(in_port) else {
            return Err(OpossumError::Analysis(format!(
                "Cannot find surface: \"{in_port}\" of node: \"{}\"",
                self.node_attr().name()
            )));
        };
        for rays in &mut rays_bundle {
            surf.evaluate_fluence_of_ray_bundle(rays, config.fluence_estimator())?;
        }
        let mut out_light_rays = LightRays::default();
        out_light_rays.insert(out_port.clone(), rays_bundle.clone());
        Ok(out_light_rays)
    }
}
impl AnalysisEnergy for ReflectiveGrating {
    /// A grating sends into its diffraction order what its coating reflects.
    fn analyze(
        &mut self,
        incoming_data: LightResult,
        config: &EnergyConfig,
    ) -> OpmResult<LightResult> {
        self.reflect_incoming_energy(incoming_data, config)
    }
}
impl AnalysisRayTrace for ReflectiveGrating {
    fn analyze(
        &mut self,
        incoming_data: LightResult,
        config: &RayTraceConfig,
    ) -> OpmResult<LightResult> {
        let in_port = &self.ports().names(&PortType::Input)[0];
        let out_port = &self.ports().names(&PortType::Output)[0];
        let Some(data) = incoming_data.get(in_port) else {
            return Ok(LightResult::default());
        };
        if let LightData::Geometric(mut rays) = data.clone() {
            let Proptype::I32(diffraction_order) =
                self.node_attr.get_property("diffraction order")?.clone()
            else {
                return Err(OpossumError::Analysis(
                    "cannot read diffraction order".into(),
                ));
            };
            let Proptype::LinearDensity(line_density) =
                self.node_attr.get_property("line density")?.clone()
            else {
                return Err(OpossumError::Analysis("cannot read line density".into()));
            };

            // In a positioning run this bundle is the optical axis. If the grating swallows it, the
            // positioning has to stop here, and only the grating can say why. The wavelength is
            // taken from the ray itself: the axis ray's energy does not weight a central wavelength.
            let axis_wavelength = if config.is_positioning_run() {
                rays.iter().find(|ray| ray.valid()).map(Ray::wavelength)
            } else {
                None
            };
            let iso = self.effective_surface_iso(in_port)?;
            let diffraction = Diffraction {
                index: refr_index_vaccuum(),
                grating_vector: 2.
                    * PI
                    * line_density.value
                    * iso.transform_vector_f64(&Vector3::x()),
                order: diffraction_order,
            };
            let face = self.face_of_port(in_port)?;
            let Some(geometry) = self.node_attr_mut().runtime_geometry_mut() else {
                return Err(OpossumError::Analysis("no surface found. Aborting".into()));
            };
            let (mut diffracted_rays, lost) = geometry.interact_with_rays(
                face,
                &mut rays,
                &diffraction,
                ReflectedPart::Main,
                *config.missed_surface_strategy(),
            )?;
            self.drop_weak_rays(in_port, &mut diffracted_rays, lost, config)?;
            if let Some(wavelength) = axis_wavelength
                && diffracted_rays.nr_of_rays(true) == 0
            {
                return Err(OpossumError::Analysis(self.lost_axis_message(
                    diffraction_order,
                    line_density,
                    wavelength,
                )));
            }
            Ok(LightResult::from([(
                out_port.into(),
                LightData::Geometric(diffracted_rays),
            )]))
        } else {
            Err(OpossumError::Analysis(
                "expected ray data at input port".into(),
            ))
        }
    }
}

/// Diffraction into one order of a grating (see [`Ray::diffract_at`]). The order gets the share of
/// the energy the coating of the surface reflects, and the surface records the arriving light.
struct Diffraction {
    index: RefractiveIndexType,
    grating_vector: Vector3<f64>,
    order: i32,
}

impl SurfaceEffect for Diffraction {
    fn act_at(
        &self,
        ray: &mut Ray,
        hit: &SurfaceHit,
        coating: &dyn Coating,
    ) -> OpmResult<(Option<Ray>, Option<HitPoint>)> {
        let n2 = self.index.get_refractive_index(ray.wavelength())?;
        ray.diffract_at(hit, n2, coating, self.grating_vector, &self.order)
    }
    fn acts_in_bores(&self) -> bool {
        false
    }
}

impl OpticNode for ReflectiveGrating {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::plane(self.cross_section()?)))
    }
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::SINGLE_SURFACE
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::{RayTraceConfig, energy::EnergyConfig},
        core_optics::{NodeAttrExt, PortType, node_attr::NodePositioning},
        degree,
        geometry::SurfaceGeometry,
        joule,
        light::{LightAmount, LossCause, Ray, Rays, spectrum_helper::create_he_ne_spec},
        millimeter, nanometer,
        nodes::test_helper::helper::*,
        utils::{geom_transformation::Isometry, test_helper::helper::check_logs},
    };
    use approx::assert_relative_eq;
    use nalgebra::vector;
    #[test]
    fn default() {
        let node = ReflectiveGrating::default();
        assert_eq!(node.name(), "reflective grating");
        assert_eq!(node.node_type(), "reflective grating");
        assert_eq!(node.node_color(), "cornsilk");
        assert!(!node.inverted());
        if let Ok(Proptype::I32(order)) = node.properties().get("diffraction order") {
            assert_eq!(*order, -1);
        } else {
            panic!("property diffraction order was not an I32.");
        }
        if let Ok(Proptype::LinearDensity(line_density)) = node.properties().get("line density") {
            assert_eq!(*line_density, num_per_mm!(1740.));
        } else {
            panic!("property line density was not a LinearDensity.");
        }
    }
    #[test]
    fn new() {
        let node = ReflectiveGrating::new("test", num_per_mm!(200.), 1).unwrap();
        assert_eq!(node.name(), "test");
        assert_eq!(node.node_type(), "reflective grating");
        if let Ok(Proptype::I32(order)) = node.properties().get("diffraction order") {
            assert_eq!(*order, 1);
        } else {
            panic!("property diffraction order was not an I32.");
        }
        if let Ok(Proptype::LinearDensity(line_density)) = node.properties().get("line density") {
            assert_eq!(*line_density, num_per_mm!(200.));
        } else {
            panic!("property line density was not a LinearDensity.");
        }
    }
    #[test]
    fn with_rot_from_littrow_math() {
        let line_density = num_per_mm!(1000.0);
        let diffraction_order = 1;
        let wavelength = nanometer!(500.0);

        let node = ReflectiveGrating::new("test_grating", line_density, diffraction_order)
            .unwrap()
            .with_rot_from_littrow(wavelength, degree!(0.0))
            .unwrap();

        // Manual calculation: littrow = asin(m * lambda * G / 2)
        // 1 * 500e-6 mm * 1000 l/mm / 2 = 0.25
        let expected_littrow = (1.0_f64 * 500e-6 * 1000.0 / 2.0).asin();
        let actual_tilt = node
            .node_attr()
            .alignment()
            .as_ref()
            .expect("Alignment should be set by with_tilt")
            .rotation()[1]
            .get::<radian>();

        assert_relative_eq!(actual_tilt, expected_littrow, epsilon = 1e-12);
    }

    #[test]
    fn with_rot_from_littrow_with_offset() {
        let line_density = num_per_mm!(1200.0);
        let diffraction_order = -1;
        let wavelength = nanometer!(632.8);
        let offset = degree!(5.0);

        let node = ReflectiveGrating::new("test_offset", line_density, diffraction_order)
            .unwrap()
            .with_rot_from_littrow(wavelength, offset)
            .unwrap();

        // littrow = asin(-1 * 632.8e-6 * 1200.0 / 2.0)
        let littrow = (-632.8e-6_f64 * 1200.0 / 2.0).asin();
        let expected_tilt = littrow + offset.get::<radian>();
        let actual_tilt = node
            .node_attr()
            .alignment()
            .as_ref()
            .expect("Alignment should be set by with_tilt")
            .rotation()[1]
            .get::<radian>();

        assert_relative_eq!(actual_tilt, expected_tilt, epsilon = 1e-12);
    }
    #[test]
    fn with_rot_from_littrow_impossible_physics() -> OpmResult<()> {
        let line_density = num_per_mm!(5000.0);
        let wavelength = nanometer!(1000.0);
        let diffraction_order = 1;

        // x = (1 * 1e-3 mm * 5000 mm^-1) / 2 = 2.5
        // asin(2.5) is NaN!
        let node = ReflectiveGrating::new("test", line_density, diffraction_order)?;
        let result = node.with_rot_from_littrow(wavelength, degree!(0.0));

        let err_msg = result.unwrap_err();
        assert_eq!(err_msg, OpossumError::Analysis("Wavelength 1000 nm is too large for grating constant 5000 lines/mm and order 1 (evanescent waves)".into()));
        Ok(())
    }
    /// The default grating is the one a user drops into a model untilted; the angle it needs at
    /// 1000 nm is what the positioning error tells them to tilt it by.
    #[test]
    fn littrow_angle_of_the_default_grating() -> OpmResult<()> {
        let littrow = ReflectiveGrating::default().littrow_angle(nanometer!(1000.0))?;
        // asin(-1 * 1000 nm * 1740 lines/mm / 2) = asin(-0.87)
        assert_relative_eq!(littrow.get::<degree>(), -60.4586, epsilon = 1e-3);
        Ok(())
    }
    /// Above a wavelength of 2 / (order * line density) no tilt at all sends the order back.
    #[test]
    fn littrow_angle_does_not_exist_for_too_long_a_wavelength() {
        assert!(
            ReflectiveGrating::default()
                .littrow_angle(nanometer!(1200.0))
                .is_err()
        );
    }
    #[test]
    fn optic_shape_absent_in_file() -> OpmResult<()> {
        test_optic_shape_absent_in_file::<ReflectiveGrating>()
    }
    #[test]
    fn reflections_beyond_optic_shape_are_lost() -> OpmResult<()> {
        test_reflections_beyond_optic_shape_are_lost::<ReflectiveGrating>()
    }
    #[test]
    fn weak_reflections_are_warned_about() -> OpmResult<()> {
        test_weak_reflections_are_warned_about::<ReflectiveGrating>()
    }
    #[test]
    fn invalid_line_density() {
        assert!(ReflectiveGrating::new("test", num_per_mm!(200.), 1).is_ok());
        assert!(ReflectiveGrating::new("test", num_per_mm!(-200.), 1).is_err());
        assert!(ReflectiveGrating::new("test", num_per_mm!(0.), 1).is_err());
        assert!(ReflectiveGrating::new("test", num_per_mm!(f64::NEG_INFINITY), 1).is_err());
        assert!(ReflectiveGrating::new("test", num_per_mm!(f64::INFINITY), 1).is_err());
        assert!(ReflectiveGrating::new("test", num_per_mm!(f64::NAN), 1).is_err());
    }
    #[test]
    fn ports() {
        let node = ReflectiveGrating::default();
        assert_eq!(node.ports().names(&PortType::Input), vec!["input_1"]);
        assert_eq!(node.ports().names(&PortType::Output), vec!["output_1"]);
    }
    #[test]
    fn inverted() -> OpmResult<()> {
        test_inverted::<ReflectiveGrating>()
    }
    #[test]
    fn analyze_empty() -> OpmResult<()> {
        test_analyze_empty::<ReflectiveGrating>()
    }
    #[test]
    fn energy_analysis_reflects_by_coating() -> OpmResult<()> {
        test_energy_analysis_reflects_by_coating::<ReflectiveGrating>()
    }
    #[test]
    fn critical_fluence_is_incident() -> OpmResult<()> {
        test_critical_fluence_is_incident(|| {
            ReflectiveGrating::default().with_rot_from_littrow(nanometer!(1000.), degree!(0.))
        })
    }
    #[test]
    fn analyze_wrong() -> OpmResult<()> {
        let mut node = ReflectiveGrating::default();
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("output_1".into(), input_light.clone());
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }
    #[test]
    fn analyze_energy_ok() -> OpmResult<()> {
        let mut node = ReflectiveGrating::default();
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("input_1".into(), input_light.clone());
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.contains_key("output_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("output_1");
        assert!(output.is_some());
        let output = output.unwrap();
        assert_eq!(*output, input_light);
        Ok(())
    }
    #[test]
    fn analyze_geometric_wrong_data_type() -> OpmResult<()> {
        test_analyze_wrong_data_type::<ReflectiveGrating>("input_1")
    }
    #[test]
    fn analyze_geometric_no_isometery() {
        test_analyze_geometric_no_isometry::<ReflectiveGrating>("input_1");
    }
    #[test]
    fn analyze_geometric_littrow_ok() -> OpmResult<()> {
        let mut node =
            ReflectiveGrating::default().with_rot_from_littrow(nanometer!(1000.), degree!(0.))?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut input = LightResult::default();
        let rays = Rays::from(Ray::origin_along_z(nanometer!(1000.0), joule!(1.0))?);
        let input_light = LightData::Geometric(rays);
        input.insert("input_1".into(), input_light.clone());
        let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
        if let Some(LightData::Geometric(rays)) = output.get("output_1") {
            assert_eq!(rays.nr_of_rays(true), 1);
            let ray = rays.iter().next().unwrap();
            assert_eq!(ray.position(), millimeter!(0.0, 0.0, 0.0));

            let dir = vector![0.0, 0.0, -1.];
            assert_relative_eq!(ray.direction(), dir, epsilon = 1e-15);
        } else {
            panic!("could not get LightData");
        }
        Ok(())
    }

    #[test]
    fn analyze_geometric_1deg_from_littrow_ok() -> OpmResult<()> {
        let wvl = nanometer!(1000.);
        let angle_from_littrow = degree!(1.);
        let mut node =
            ReflectiveGrating::default().with_rot_from_littrow(wvl, angle_from_littrow)?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut input = LightResult::default();
        let rays = Rays::from(Ray::origin_along_z(nanometer!(1000.0), joule!(1.0))?);
        let input_light = LightData::Geometric(rays);
        input.insert("input_1".into(), input_light.clone());
        let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
        if let Some(LightData::Geometric(rays)) = output.get("output_1") {
            assert_eq!(rays.nr_of_rays(true), 1);
            let ray = rays.iter().next().unwrap();
            assert_eq!(ray.position(), millimeter!(0.0, 0.0, 0.0));
            let input_angle = (-wvl.value * 1740000. / 2.).asin() + angle_from_littrow.value;
            let diffraction_angle = (-1740000. * wvl.value - input_angle.sin()).asin();
            let z_dir = (-input_angle + diffraction_angle).cos();
            let x_dir = (-input_angle + diffraction_angle).sin();
            let dir = vector![x_dir, 0.0, -z_dir];
            assert_relative_eq!(ray.direction(), dir, epsilon = 1e-15);
        } else {
            panic!("could not get LightData");
        }
        Ok(())
    }

    /// Trace one ray of 1 J at 1000 nm from 10 mm in front of a grating along z.
    fn diffracted_by(node: &mut ReflectiveGrating) -> OpmResult<(Rays, Rays)> {
        let incoming = Rays::from(Ray::new_collimated(
            millimeter!(0.0, 0.0, -10.0),
            nanometer!(1000.0),
            joule!(1.0),
        )?);
        let output = AnalysisRayTrace::analyze(
            node,
            LightResult::from([("input_1".into(), LightData::Geometric(incoming.clone()))]),
            &RayTraceConfig::default(),
        )?;
        let Some(LightData::Geometric(diffracted)) = output.get("output_1") else {
            panic!("expected ray data at the output port");
        };
        Ok((incoming, diffracted.clone()))
    }
    /// With its default coating, the grating sends the whole energy into its diffraction order.
    /// The diffracted ray is the intended beam, not a ghost: it continues the incoming bundle,
    /// carries no extra bounce and keeps where it came from.
    #[test]
    fn the_whole_energy_goes_into_the_diffracted_beam() -> OpmResult<()> {
        let mut node =
            ReflectiveGrating::default().with_rot_from_littrow(nanometer!(1000.), degree!(0.))?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let (incoming, diffracted) = diffracted_by(&mut node)?;
        assert_eq!(diffracted.uuid(), incoming.uuid());
        assert_eq!(diffracted.nr_of_rays(true), 1);
        let ray = diffracted.iter().next().expect("one diffracted ray");
        assert_eq!(ray.energy(), joule!(1.0));
        assert_eq!(ray.number_of_bounces(), 0);
        assert_eq!(ray.position_history()[(0, 2)], millimeter!(-10.0));
        Ok(())
    }
    /// The coating of the grating decides how much of the energy goes into the diffraction order.
    #[test]
    fn the_coating_sets_the_energy_of_the_diffracted_beam() -> OpmResult<()> {
        let mut node =
            ReflectiveGrating::default().with_rot_from_littrow(nanometer!(1000.), degree!(0.))?;
        node.set_coating(
            SurfaceGeometry::FACE,
            &CoatingConstantR::new(percent!(50.0))?.into(),
        )?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let (_, diffracted) = diffracted_by(&mut node)?;
        let ray = diffracted.iter().next().expect("one diffracted ray");
        assert_eq!(ray.energy(), joule!(0.5));
        Ok(())
    }
    /// An order the grating cannot diffract into lets no light out, and the analysis warns, naming
    /// the grating: at normal incidence, 1740 lines/mm would send 1000 nm out at sin θ = 1.74.
    #[test]
    fn an_evanescent_order_lets_no_light_out() -> OpmResult<()> {
        let mut node = placed_at_origin::<ReflectiveGrating>()?;
        testing_logger::setup();
        let (_, diffracted) = diffracted_by(&mut node)?;
        check_logs(
            log::Level::Warn,
            vec![&format!(
                "1 of 1 rays (1.000 J of 1.000 J) were stopped at port 'input_1' of '{}' ({})",
                node.node_attr().name(),
                node.node_attr().node_type()
            )],
        );
        assert_eq!(diffracted.nr_of_rays(true), 0);
        Ok(())
    }
    /// A ray an evanescent order stops goes on in the outgoing bundle, invalid, with its path up
    /// to the grating, so a drawing shows where it was lost instead of losing the whole ray.
    #[test]
    fn a_ray_an_evanescent_order_stops_ends_on_the_grating() -> OpmResult<()> {
        let mut node = placed_at_origin::<ReflectiveGrating>()?;

        let (_, diffracted) = diffracted_by(&mut node)?;

        let stopped: Vec<&Ray> = diffracted.iter().collect();
        assert_eq!(stopped.len(), 1, "the stopped ray goes on");
        assert!(!stopped[0].valid());
        let path = stopped[0].position_history_with_current();
        assert_eq!(path.nrows(), 2, "from its start to the grating");
        assert_relative_eq!(stopped[0].position().z.value, 0.0, epsilon = 1e-12);
        Ok(())
    }
    /// The grating records the light arriving at it also where its order does not propagate: the
    /// light reaches its surface all the same.
    #[test]
    fn the_grating_records_the_light_an_evanescent_order_stops() -> OpmResult<()> {
        let mut node = placed_at_origin::<ReflectiveGrating>()?;
        diffracted_by(&mut node)?;
        let surface = node
            .get_optic_surface("input_1")
            .expect("the grating has a surface");
        assert!(!surface.hit_map().is_empty());
        Ok(())
    }
    /// The light of a ray an evanescent order stops is lost at the grating, stopped there, with
    /// its energy on arrival: 1740 lines/mm cannot diffract 1000 nm into the first order.
    #[test]
    fn an_evanescent_order_stops_the_light_at_the_grating() -> OpmResult<()> {
        let diffraction = Diffraction {
            index: refr_index_vaccuum(),
            grating_vector: 2. * PI * 1.74e6 * Vector3::x(),
            order: 1,
        };
        let ray = Ray::new_collimated(
            millimeter!(0.0, 0.0, -10.0),
            nanometer!(1000.0),
            joule!(1.0),
        )?;
        let mut rays = Rays::from(ray.clone());
        let (_, lost) = Geometry::plane(None).interact_with_rays(
            SurfaceGeometry::FACE,
            &mut rays,
            &diffraction,
            ReflectedPart::Main,
            MissedSurfaceStrategy::Stop,
        )?;
        assert_eq!(lost.arrived(), LightAmount::in_beam(&ray));
        assert_eq!(
            lost.lost().collect::<Vec<_>>(),
            [(LossCause::Stopped, LightAmount::in_beam(&ray))]
        );
        Ok(())
    }
}
