use opm_macros_lib::OpmNode;
use uom::si::f64::Ratio;

use crate::{
    analyzers::{
        energy::{AnalysisEnergy, EnergyConfig},
        ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    coatings::{Coating, CoatingType, SplittingConfig, SplittingConfigBuilder},
    core_optics::{
        NodeAttr, OpticNodeExt, SurfacePorts,
        hit_map::rays_hit_map::HitPoint,
        node_attr::HasNodeAttr,
        surface_effect::{Refraction, SurfaceEffect},
    },
    error::{OpmResult, OpossumError},
    geometry::{
        Geometry, SurfaceGeometry, SurfaceHit,
        body::{OPTIC_SHAPE, default_optic_shape},
    },
    light::{LightData, LightRays, LightResult, Ray, Rays, rays::ReflectedPart},
    nodes::NodeRegistration,
    percent,
    prelude::{GhostFocusConfig, OpticNode, PortType, RayTraceConfig},
    properties::validator::Validator,
};

inventory::submit! {
    NodeRegistration::new::<IdealFilter>("ideal filter", "ideal filter")
}

/// Absorptive surface effect for [`IdealFilter`]: attenuates each ray by the surface coating's
/// transmission (`1 - R`) without changing direction, and zeroes out the reflected ray's energy
/// so no reflected or ghost rays are generated.
struct AbsorptiveFilter;

impl SurfaceEffect for AbsorptiveFilter {
    fn act_at(
        &self,
        ray: &mut Ray,
        hit: &SurfaceHit,
        coating: &dyn Coating,
    ) -> OpmResult<(Option<Ray>, Option<HitPoint>)> {
        let (mut reflected, hit_point) = Refraction(None).act_at(ray, hit, coating)?;
        if let Some(ref mut refl) = reflected {
            refl.scale_energy(0.0)?;
        }
        Ok((reflected, hit_point))
    }
    fn acts_in_bores(&self) -> bool {
        false
    }
}

#[derive(OpmNode, Debug, Clone)]
#[opm_node("darkgray")]
/// An ideal absorptive filter with a given transmission or spectral filter curve.
///
/// The filter transmission is stored in the `surface` coating as a [`CoatingType::Separator`],
/// defaulting to 100% transmission. Unlike a [`BeamSplitter`](crate::nodes::BeamSplitter), the
/// filter is strictly absorptive: only the transmitted part continues and no reflected or ghost
/// rays are produced.
///
/// ## Optical Ports
///   - Inputs
///     - `input_1`
///   - Outputs
///     - `output_1`
///
/// ## Properties
///   - `name`
///   - `inverted`
///   - `surface`: the separator coating (transmission) and LIDT of the filter surface
///   - `optic shape`: the extent of the filter; a ray beyond it misses the filter, is not
///     filtered and follows the analyzer's missed surface strategy
pub struct IdealFilter {
    node_attr: NodeAttr,
}

impl Default for IdealFilter {
    /// Create an ideal filter node with a transmission of 100%.
    fn default() -> Self {
        let mut node_attr = NodeAttr::new("ideal filter");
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
        let mut idf = Self { node_attr };
        idf.create_default_surface_properties().unwrap();
        idf.set_coating(
            SurfaceGeometry::FACE,
            &SplittingConfigBuilder::FixedRatio(percent!(100.0)).into(),
        )
        .unwrap();
        idf
    }
}
impl IdealFilter {
    /// Creates a new [`IdealFilter`] whose surface transmits according to the given
    /// [`SplittingConfigBuilder`] (stored as a [`CoatingType::Separator`]).
    ///
    /// # Errors
    ///
    /// This function returns an error if the configuration does not transmit within `[0.0, 1.0]`.
    pub fn new(name: &str, config: &SplittingConfigBuilder) -> OpmResult<Self> {
        let mut filter = Self::default();
        filter.node_attr.set_name(name);
        filter.set_coating(SurfaceGeometry::FACE, &config.clone().into())?;
        Ok(filter)
    }
    /// Returns the built [`SplittingConfig`] of the separator coating of this [`IdealFilter`].
    ///
    /// # Errors
    /// Returns an error if building the configuration fails or if the surface does not carry a
    /// separator coating.
    pub fn filter_config(&self) -> OpmResult<SplittingConfig> {
        let surface = self.face_name(SurfaceGeometry::FACE)?;
        match self.surface_config(&surface)?.coating() {
            CoatingType::Separator(config) => config.build(),
            coating => Err(OpossumError::Analysis(format!(
                "an ideal filter takes only a separator coating, but the {surface} of \
                 ideal filter '{}' has the coating '{coating}'",
                self.node_attr.name()
            ))),
        }
    }
    /// Sets a constant transmission value for this [`IdealFilter`].
    ///
    /// This sets the surface coating to [`SplittingConfigBuilder::FixedRatio`].
    ///
    /// # Errors
    ///
    /// Returns an error if the transmission factor is outside `[0.0, 1.0]` or non-finite.
    pub fn set_transmission(&mut self, transmission: Ratio) -> OpmResult<()> {
        self.set_coating(
            SurfaceGeometry::FACE,
            &SplittingConfigBuilder::FixedRatio(transmission).into(),
        )
    }
    /// Sets the transmission of this [`IdealFilter`] expressed as optical density.
    ///
    /// This sets the surface coating to [`SplittingConfigBuilder::FixedRatio`].
    ///
    /// # Errors
    ///
    /// Returns an error if an optical density `< 0.0` or `NaN` is given.
    pub fn set_optical_density(&mut self, density: f64) -> OpmResult<()> {
        if density.is_nan() || density < 0.0 {
            return Err(OpossumError::Other(
                "optical density must be non-negative".into(),
            ));
        }
        self.set_transmission(f64::powf(10.0, -density).into())
    }
    /// Returns the transmission factor of this [`IdealFilter`] expressed as optical density for a
    /// constant transmission filter.
    ///
    /// Returns `None` if the filter uses a spectral curve.
    #[must_use]
    pub fn optical_density(&self) -> Option<f64> {
        self.filter_config()
            .map_or(None, |config| match config {
                SplittingConfig::Ratio(t) => Some(-f64::log10(t.value)),
                SplittingConfig::Spectrum(_) => None,
            })
    }
}
impl OpticNode for IdealFilter {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::plane(self.cross_section()?)))
    }
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts {
            inputs: &[("input_1", SurfaceGeometry::FACE)],
            outputs: &[("output_1", SurfaceGeometry::FACE)],
            splitting: &[SurfaceGeometry::FACE],
        }
    }
}
impl AnalysisGhostFocus for IdealFilter {
    fn analyze(
        &mut self,
        mut incoming_data: LightRays,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        _bounce_lvl: usize,
    ) -> OpmResult<LightRays> {
        let in_port = &self.ports().names(&PortType::Input)[0];
        let out_port = &self.ports().names(&PortType::Output)[0];
        let Some(mut rays_bundle) = incoming_data.remove(in_port) else {
            return Err(OpossumError::Analysis("filtering of rays failed".into()));
        };
        self.pass_through_surface_generic(
            "input_1",
            &AbsorptiveFilter,
            &mut rays_bundle,
            config,
            ReflectedPart::Ghost,
        )?;
        Ok(LightRays::from([(out_port.clone(), rays_bundle)]))
    }
}
impl AnalysisEnergy for IdealFilter {
    fn analyze(
        &mut self,
        incoming_data: LightResult,
        _config: &EnergyConfig,
    ) -> OpmResult<LightResult> {
        let filter_config = self.filter_config()?;
        let in_port = &self.ports().names(&PortType::Input)[0];
        let out_port = &self.ports().names(&PortType::Output)[0];
        let Some(input) = incoming_data.get(in_port) else {
            return Ok(LightResult::default());
        };
        if let LightData::Energy(s) = input {
            let mut new_spectrum = s.clone();
            match filter_config {
                SplittingConfig::Ratio(r) => new_spectrum.scale_vertical(&r.value)?,
                SplittingConfig::Spectrum(spec) => {
                    let _ = new_spectrum.split_by_spectrum(&spec);
                }
            }
            let light_data = LightData::Energy(new_spectrum);
            Ok(LightResult::from([(out_port.into(), light_data)]))
        } else {
            Err(OpossumError::Analysis("expected energy light data".into()))
        }
    }
}
impl AnalysisRayTrace for IdealFilter {
    fn analyze(
        &mut self,
        incoming_data: LightResult,
        config: &RayTraceConfig,
    ) -> OpmResult<LightResult> {
        let in_port = &self.ports().names(&PortType::Input)[0];
        let out_port = &self.ports().names(&PortType::Output)[0];
        let Some(input) = incoming_data.get(in_port) else {
            return Ok(LightResult::default());
        };
        let LightData::Geometric(r) = input else {
            return Err(OpossumError::Analysis(
                "expected geometric light data".into(),
            ));
        };
        let mut rays = r.clone();
        let face = self.face_of_port(in_port)?;
        let Some(geometry) = self.node_attr_mut().runtime_geometry_mut() else {
            return Err(OpossumError::Analysis("no surface found. Aborting".into()));
        };
        let (_, lost) = geometry.interact_with_rays(
            face,
            &mut rays,
            &AbsorptiveFilter,
            ReflectedPart::Ghost,
            *config.missed_surface_strategy(),
        )?;
        self.drop_weak_rays(in_port, &mut rays, lost, config)?;
        let light_data = LightData::Geometric(rays);
        Ok(LightResult::from([(out_port.into(), light_data)]))
    }
}
#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        coatings::CoatingConstantR,
        core_optics::{NodeAttrExt, node_attr::NodePositioning},
        distributions::position::Hexapolar,
        joule,
        light::spectrum_helper::create_he_ne_spec,
        millimeter, nanometer,
        nodes::{
            ideal_filter::SpectralFilterBuilder,
            test_helper::helper::{
                assert_valid_energies, placed_at_origin, rays_along_z_from, test_analyze_empty,
                test_analyze_wrong_data_type, test_inverted, test_optic_shape_absent_in_file,
                test_rays_beyond_optic_shape_are_lost,
            },
        },
        percent,
        prelude::Isometry,
        utils::test_helper::helper::check_logs,
    };
    use approx::assert_abs_diff_eq;
    use uom::si::energy::joule;

    #[test]
    fn default() -> OpmResult<()> {
        let node = IdealFilter::default();
        assert_eq!(node.filter_config()?, SplittingConfig::Ratio(percent!(100.0)));
        assert!(
            node.node_attr()
                .get_property("filter type builder")
                .is_err()
        );
        assert_eq!(node.name(), "ideal filter");
        assert_eq!(node.node_type(), "ideal filter");
        assert!(!node.inverted());
        assert_eq!(node.node_color(), "darkgray");
        Ok(())
    }
    #[test]
    fn new() -> OpmResult<()> {
        let node = IdealFilter::new(
            "test",
            &SplittingConfigBuilder::FixedRatio(percent!(80.0)),
        )?;
        assert_eq!(node.name(), "test");
        assert_eq!(node.filter_config()?, SplittingConfig::Ratio(percent!(80.0)));
        assert!(
            IdealFilter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(-0.1))).is_err()
        );
        assert!(
            IdealFilter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(100.1))).is_err()
        );
        Ok(())
    }
    #[test]
    fn an_ideal_filter_takes_only_a_separator_coating() -> OpmResult<()> {
        let mut filter = IdealFilter::default();
        let surface = filter.face_name(SurfaceGeometry::FACE)?;
        for coating in [
            CoatingType::IdealAR,
            CoatingConstantR::new(percent!(30.0))?.into(),
            CoatingType::Fresnel,
        ] {
            assert!(
                filter.set_coating(SurfaceGeometry::FACE, &coating).is_err(),
                "{coating}"
            );
        }
        assert_eq!(
            filter.surface_config(&surface)?.coating(),
            &CoatingType::Separator(SplittingConfigBuilder::FixedRatio(percent!(100.0)))
        );
        Ok(())
    }
    #[test]
    fn set_transmission() -> OpmResult<()> {
        let mut node = IdealFilter::default();
        assert!(node.set_transmission(percent!(-1.0)).is_err());
        assert!(node.set_transmission(percent!(100.1)).is_err());
        assert!(node.set_transmission(percent!(50.0)).is_ok());
        assert_eq!(node.filter_config()?, SplittingConfig::Ratio(percent!(50.0)));
        assert!(node.set_transmission(percent!(0.0)).is_ok());
        Ok(())
    }
    #[test]
    fn optical_density() -> OpmResult<()> {
        let mut node = IdealFilter::default();
        assert_eq!(node.optical_density(), Some(0.0));
        node.set_transmission(percent!(10.0))?;
        assert_eq!(node.optical_density(), Some(1.0));
        node.set_transmission(percent!(1.0))?;
        assert_eq!(node.optical_density(), Some(2.0));
        let cfg = SplittingConfigBuilder::Spectrum(SpectralFilterBuilder::default());
        let node = IdealFilter::new("test", &cfg)?;
        assert_eq!(node.optical_density(), None);
        Ok(())
    }
    #[test]
    fn set_optical_density() -> OpmResult<()> {
        let mut node = IdealFilter::default();
        assert!(node.set_optical_density(-1.0).is_err());
        assert!(node.set_optical_density(1.0).is_ok());
        assert_eq!(node.filter_config()?, SplittingConfig::Ratio(percent!(10.0)));
        assert!(node.set_optical_density(f64::NAN).is_err());
        assert!(node.set_optical_density(f64::INFINITY).is_ok());
        assert_eq!(node.filter_config()?, SplittingConfig::Ratio(percent!(0.0)));
        Ok(())
    }
    #[test]
    fn inverted() -> OpmResult<()> {
        test_inverted::<IdealFilter>()
    }
    #[test]
    fn ports() {
        let node = IdealFilter::default();
        assert_eq!(node.ports().names(&PortType::Input), vec!["input_1"]);
        assert_eq!(node.ports().names(&PortType::Output), vec!["output_1"]);
    }
    #[test]
    fn ports_inverted() -> OpmResult<()> {
        let mut node = IdealFilter::default();
        node.set_inverted(true)?;
        assert_eq!(node.ports().names(&PortType::Input), vec!["output_1"]);
        assert_eq!(node.ports().names(&PortType::Output), vec!["input_1"]);
        Ok(())
    }
    #[test]
    fn analyze_empty() -> OpmResult<()> {
        test_analyze_empty::<IdealFilter>()
    }
    #[test]
    fn analyze_wrong() -> OpmResult<()> {
        let mut node = IdealFilter::default();
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("output_1".into(), input_light.clone());
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }
    #[test]
    fn analyze_geometric_wrong_data_type() -> OpmResult<()> {
        test_analyze_wrong_data_type::<IdealFilter>("input_1")
    }
    #[test]
    fn analyze_energy_ok() -> OpmResult<()> {
        let mut node = IdealFilter::new(
            "test",
            &SplittingConfigBuilder::FixedRatio(percent!(50.0)),
        )?;
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("input_1".into(), input_light.clone());
        assert!(
            AnalysisRayTrace::analyze(&mut node, input.clone(), &RayTraceConfig::default())
                .is_err()
        );
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.contains_key("output_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("output_1");
        assert!(output.is_some());
        let output = output.unwrap();
        let expected_output_light = LightData::Energy(create_he_ne_spec(0.5)?);
        assert_eq!(*output, expected_output_light);
        Ok(())
    }
    #[test]
    fn analyzer_geometric_fixed() -> OpmResult<()> {
        let mut node = IdealFilter::new(
            "test",
            &SplittingConfigBuilder::FixedRatio(percent!(30.0)),
        )?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut input = LightResult::default();
        let input_light = LightData::Geometric(Rays::new_uniform_collimated(
            nanometer!(1054.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(5.0), 1)?,
        )?);
        input.insert("input_1".into(), input_light.clone());
        assert!(
            AnalysisEnergy::analyze(&mut node, input.clone(), &EnergyConfig::default()).is_err()
        );
        let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
        assert!(output.contains_key("output_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("output_1");
        assert!(output.is_some());
        if let LightData::Geometric(output) = output.unwrap() {
            assert_abs_diff_eq!(output.total_energy().get::<joule>(), 0.3);
        } else {
            panic!("wrong data LightData format")
        }
        Ok(())
    }
    /// A ghost focus analysis attenuates the light passing a filter just as a ray trace does,
    /// without generating any reflected ghost rays (ideal absorptive filter).
    #[test]
    fn a_filter_attenuates_ghost_focus_rays_without_reflections() -> OpmResult<()> {
        let mut node = IdealFilter::new(
            "test",
            &SplittingConfigBuilder::FixedRatio(percent!(30.0)),
        )?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let rays = Rays::new_uniform_collimated(
            nanometer!(1054.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(5.0), 1)?,
        )?;
        let output = AnalysisGhostFocus::analyze(
            &mut node,
            LightRays::from([("input_1".into(), vec![rays])]),
            &GhostFocusConfig::default(),
            &mut Vec::new(),
            0,
        )?;
        let Some(passed) = output.get("output_1").and_then(|bundles| bundles.first()) else {
            panic!("expected a ray bundle at the output port");
        };
        assert_abs_diff_eq!(passed.total_energy().get::<joule>(), 0.3);

        // Verify `interact_with_rays` produces zero reflected rays (no ghost bounce).
        let mut probe_rays = Rays::new_uniform_collimated(
            nanometer!(1054.0),
            joule!(1.0),
            &Hexapolar::new(millimeter!(5.0), 1)?,
        )?;
        let face = node.face_of_port("input_1")?;
        let (reflected, _) = node
            .node_attr_mut()
            .runtime_geometry_mut()
            .unwrap()
            .interact_with_rays(
                face,
                &mut probe_rays,
                &AbsorptiveFilter,
                ReflectedPart::Ghost,
                crate::analyzers::propagation_strategy::MissedSurfaceStrategy::Stop,
            )?;
        assert_abs_diff_eq!(
            reflected.total_energy().get::<joule>(),
            0.0,
            epsilon = 1e-12
        );
        assert_abs_diff_eq!(probe_rays.total_energy().get::<joule>(), 0.3);
        Ok(())
    }
    #[test]
    fn optic_shape_absent_in_file() -> OpmResult<()> {
        test_optic_shape_absent_in_file::<IdealFilter>()
    }
    #[test]
    fn rays_beyond_optic_shape_are_lost() -> OpmResult<()> {
        test_rays_beyond_optic_shape_are_lost::<IdealFilter>()
    }
    /// A filter that transmits nothing leaves a ray below the minimum energy per ray of a ray
    /// trace, and warns about the light it drops, naming itself.
    #[test]
    fn a_blocking_filter_warns_about_the_light_it_drops() -> OpmResult<()> {
        let mut node = placed_at_origin::<IdealFilter>()?;
        node.set_transmission(percent!(0.0))?;
        testing_logger::setup();
        AnalysisRayTrace::analyze(
            &mut node,
            LightResult::from([("input_1".into(), LightData::Geometric(rays_at(&[0.0])?))]),
            &RayTraceConfig::default(),
        )?;
        check_logs(
            log::Level::Warn,
            vec![&format!(
                "1 of 1 rays fell below the minimum energy per ray and were dropped at port 'input_1' of '{}' ({})",
                node.name(),
                node.node_type()
            )],
        );
        Ok(())
    }
    /// A filter of 30 % at the origin.
    fn placed_filter() -> OpmResult<IdealFilter> {
        let mut node = placed_at_origin::<IdealFilter>()?;
        node.set_transmission(percent!(30.0))?;
        Ok(node)
    }
    /// Rays along z towards a filter at the origin, one at each of the given heights in mm.
    fn rays_at(heights: &[f64]) -> OpmResult<Rays> {
        let starts: Vec<_> = heights
            .iter()
            .map(|y| millimeter!(0.0, *y, -10.0))
            .collect();
        rays_along_z_from(&starts, nanometer!(1000.0))
    }
    /// A ray running past a filter in a ghost focus analysis is not filtered; one passing it is.
    #[test]
    fn a_filter_does_not_filter_a_ray_beyond_its_rim() -> OpmResult<()> {
        let output = AnalysisGhostFocus::analyze(
            &mut placed_filter()?,
            LightRays::from([("input_1".into(), vec![rays_at(&[12.4, 12.6])?])]),
            &GhostFocusConfig::default(),
            &mut Vec::new(),
            0,
        )?;
        let Some(passed) = output.get("output_1").and_then(|bundles| bundles.first()) else {
            panic!("expected a ray bundle at the output port");
        };
        assert_valid_energies(
            passed,
            &[0.3, 1.0],
            "the ray beyond the rim keeps its energy",
        );
        Ok(())
    }
    #[test]
    fn analyze_inverse() -> OpmResult<()> {
        let mut node = IdealFilter::new(
            "test",
            &SplittingConfigBuilder::FixedRatio(percent!(50.0)),
        )?;
        node.set_inverted(true)?;
        let mut input = LightResult::default();
        let input_light = LightData::Energy(create_he_ne_spec(1.0)?);
        input.insert("output_1".into(), input_light.clone());
        let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
        assert!(output.contains_key("input_1"));
        assert_eq!(output.len(), 1);
        let output = output.get("input_1");
        let expected_output_light = LightData::Energy(create_he_ne_spec(0.5)?);
        assert_eq!(output, Some(&expected_output_light));
        Ok(())
    }
}
