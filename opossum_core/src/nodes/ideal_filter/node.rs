use opm_macros_lib::OpmNode;
use uom::si::f64::Ratio;

use crate::{
    analyzers::{
        energy::{AnalysisEnergy, EnergyConfig},
        ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    core_optics::{NodeAttr, OpticNodeExt, SurfacePorts, node_attr::HasNodeAttr},
    error::{OpmResult, OpossumError},
    geometry::{
        Geometry,
        body::{OPTIC_SHAPE, default_optic_shape},
    },
    light::{LightData, LightRays, LightResult, Rays, rays::ReflectedPart},
    nodes::{FilterType, NodeRegistration, ideal_filter::filter_types::FilterConst},
    prelude::{FilterTypeBuilder, GhostFocusConfig, OpticNode, PortType, Proptype, RayTraceConfig},
    properties::validator::Validator,
};

inventory::submit! {
    NodeRegistration::new::<IdealFilter>("ideal filter", "ideal filter")
}

#[derive(OpmNode, Debug, Clone)]
#[opm_node("darkgray")]
/// An ideal filter with given transmission or optical density.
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
///   - `filter type builder`: Config data for the filter type. See [`FilterTypeBuilder`] for details.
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
                "filter type builder",
                "used filter algorithm",
                Validator::NumericInRange { min: 0., max: 100. }, // values are in percent!
                FilterTypeBuilder::default().into(),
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
        let mut idf = Self { node_attr };
        idf.create_default_surface_properties().unwrap();
        idf.update_surfaces().unwrap();
        idf
    }
}
impl IdealFilter {
    /// Creates a new [`IdealFilter`] with a given [`FilterType`].
    ///
    /// # Errors
    ///
    /// This function will return an [`OpossumError::Other`] if the filter type is
    /// [`FilterType::Constant`] and the transmission factor is outside the interval [0.0; 1.0].
    pub fn new(name: &str, filter_type_builder: &FilterTypeBuilder) -> OpmResult<Self> {
        let mut filter = Self::default();
        filter
            .node_attr
            .set_property("filter type builder", filter_type_builder.clone().into())?;
        filter.node_attr.set_name(name);
        Ok(filter)
    }
    /// Returns the filter type of this [`IdealFilter`].
    ///
    /// # Errors
    /// Errors if the wrong data type is stored in the filter-type properties
    pub fn filter_type(&self) -> OpmResult<FilterType> {
        if let Proptype::FilterTypeBuilder(filter_type_builder) =
            self.node_attr.get_property("filter type builder")?
        {
            filter_type_builder.build()
        } else {
            Err(OpossumError::Properties(
                "Property: `filter type builder` not found".into(),
            ))
        }
    }
    /// Sets a constant transmission value for this [`IdealFilter`].
    ///
    /// This implicitly sets the filter type to [`FilterType::Constant`].
    /// # Errors
    ///
    /// This function will return an error if a transmission factor > 1.0 is given (This would be an amplifiying filter :-) ).
    pub fn set_transmission(&mut self, transmission: Ratio) -> OpmResult<()> {
        let transmission_constant = FilterConst::new(transmission)?;
        self.node_attr.set_property(
            "filter type builder",
            FilterTypeBuilder::Constant(transmission_constant).into(),
        )?;
        Ok(())
    }
    /// Sets the transmission of this [`IdealFilter`] expressed as optical density.
    ///
    /// This implicitly sets the filter type to [`FilterType::Constant`].
    /// # Errors
    ///
    /// This function will return an error if an optical density < 0.0 was given.
    pub fn set_optical_density(&mut self, density: f64) -> OpmResult<()> {
        let transmission_constant = FilterConst::new((f64::powf(10.0, -density)).into())?;
        self.node_attr.set_property(
            "filter type builder",
            FilterTypeBuilder::Constant(transmission_constant).into(),
        )?;
        Ok(())
    }
    /// Returns the transmission factor of this [`IdealFilter`] expressed as optical density for the [`FilterType::Constant`].
    ///
    /// This functions `None` if the filter type is not [`FilterType::Constant`].
    #[must_use]
    pub fn optical_density(&self) -> Option<f64> {
        self.filter_type()
            .map_or(None, |filter_type| match filter_type {
                FilterType::Constant(t) => Some(-f64::log10(t.transmission().value)),
                FilterType::Spectrum(_) => None,
            })
    }
}
impl OpticNode for IdealFilter {
    fn create_geometry(&self) -> OpmResult<Option<Geometry>> {
        Ok(Some(Geometry::plane(self.cross_section()?)))
    }
    fn surface_ports(&self) -> SurfacePorts {
        SurfacePorts::SINGLE_SURFACE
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
        let filter_type = self.filter_type()?;
        let in_port = &self.ports().names(&PortType::Input)[0];
        let out_port = &self.ports().names(&PortType::Output)[0];
        let Some(mut rays_bundle) = incoming_data.remove(in_port) else {
            return Err(OpossumError::Analysis("filtering of rays failed".into()));
        };
        self.pass_through_surface_generic(
            "input_1",
            &filter_type,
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
        let filter_type = self.filter_type()?;
        let in_port = &self.ports().names(&PortType::Input)[0];
        let out_port = &self.ports().names(&PortType::Output)[0];
        let Some(input) = incoming_data.get(in_port) else {
            return Ok(LightResult::default());
        };
        if let LightData::Energy(s) = input {
            let mut new_spectrum = s.clone();
            new_spectrum.filter_with_type(&filter_type)?;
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
        let filter_type = self.filter_type()?;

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
            &filter_type,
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
        core_optics::{NodeAttrExt, node_attr::NodePositioning},
        distributions::position::Hexapolar,
        joule,
        light::{Spectrum, spectrum_helper::create_he_ne_spec},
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
        prelude::{EdgeFilter, EdgeFilterType, EnergyLaserLines, Isometry},
        utils::test_helper::helper::check_logs,
    };
    use approx::assert_abs_diff_eq;
    use uom::si::energy::joule;
    #[test]
    fn default() -> OpmResult<()> {
        let node = IdealFilter::default();
        assert_eq!(
            node.filter_type()?,
            FilterType::Constant(FilterConst::default())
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
            &FilterTypeBuilder::Constant(FilterConst::new(percent!(80.0))?),
        )?;
        assert_eq!(node.name(), "test");
        assert_eq!(
            node.filter_type()?,
            FilterType::Constant(FilterConst::new(percent!(80.0))?)
        );
        Ok(())
    }
    #[test]
    fn set_transmission() -> OpmResult<()> {
        let mut node = IdealFilter::default();
        assert!(node.set_transmission(percent!(-1.0)).is_err());
        assert!(node.set_transmission(percent!(100.1)).is_err());
        assert!(node.set_transmission(percent!(50.0)).is_ok());
        assert_eq!(
            node.filter_type()?,
            FilterType::Constant(FilterConst::new(percent!(50.0))?)
        );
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
        let ftb = FilterTypeBuilder::Spectrum(SpectralFilterBuilder::default());
        let node = IdealFilter::new("test", &ftb)?;
        assert_eq!(node.optical_density(), None);
        Ok(())
    }
    #[test]
    fn set_optical_density() -> OpmResult<()> {
        let mut node = IdealFilter::default();
        assert!(node.set_optical_density(-1.0).is_err());
        assert!(node.set_optical_density(1.0).is_ok());
        assert_eq!(
            node.filter_type()?,
            FilterType::Constant(FilterConst::new(percent!(10.0))?)
        );
        assert!(node.set_optical_density(f64::NAN).is_err());
        assert!(node.set_optical_density(f64::INFINITY).is_ok());
        assert_eq!(
            node.filter_type()?,
            FilterType::Constant(FilterConst::new(percent!(0.0))?)
        );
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
            &FilterTypeBuilder::Constant(FilterConst::new(percent!(50.0))?),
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
            &FilterTypeBuilder::Constant(FilterConst::new(percent!(30.0))?),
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
    /// An energy analysis treats light as a ray trace does: a filter attenuates what lies within the
    /// range of its spectrum and rejects what lies outside, as it does not say how much of that passes.
    /// Within the range, only rounding is left, some 1e-16 J for each of the seven rays.
    #[test]
    fn both_analyses_reject_light_outside_the_range_of_a_filter() -> OpmResult<()> {
        let edge = EdgeFilter::new(
            EdgeFilterType::ShortPass,
            nanometer!(600.0),
            percent!(10.0)..percent!(90.0),
            None,
            nanometer!(500.0)..nanometer!(700.0),
            nanometer!(1.0),
        )?;
        let mut node = IdealFilter::new("test", &FilterTypeBuilder::Spectrum(edge.into()))?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let energy_behind = |output: OpmResult<LightResult>| match output.ok()?.get("output_1")? {
            LightData::Energy(spectrum) => Some(spectrum.total_energy()),
            LightData::Geometric(rays) => Some(rays.total_energy().get::<joule>()),
            _ => None,
        };
        for (wavelength, transmission) in [
            (400.0, None),
            (550.0, Some(0.9)),
            (650.0, Some(0.1)),
            (1053.0, None),
        ] {
            let lines = vec![(nanometer!(wavelength), joule!(1.0))];
            let lines = EnergyLaserLines::new(lines, nanometer!(0.1))?;
            let spectrum = LightData::Energy(Spectrum::from_laser_lines(&lines)?);
            let rays = LightData::Geometric(Rays::new_uniform_collimated(
                nanometer!(wavelength),
                joule!(1.0),
                &Hexapolar::new(millimeter!(5.0), 1)?,
            )?);
            let [spectrum, rays] =
                [spectrum, rays].map(|light| LightResult::from([("input_1".into(), light)]));
            for energy in [
                energy_behind(AnalysisEnergy::analyze(
                    &mut node,
                    spectrum,
                    &EnergyConfig::default(),
                )),
                energy_behind(AnalysisRayTrace::analyze(
                    &mut node,
                    rays,
                    &RayTraceConfig::default(),
                )),
            ] {
                assert_eq!(energy.is_some(), transmission.is_some(), "{wavelength} nm");
                if let (Some(energy), Some(transmission)) = (energy, transmission) {
                    assert_abs_diff_eq!(energy, transmission, epsilon = 1e-14);
                }
            }
        }
        Ok(())
    }
    /// A ghost focus analysis attenuates the light passing a filter just as a ray trace does.
    #[test]
    fn a_filter_attenuates_ghost_focus_rays() -> OpmResult<()> {
        let mut node = IdealFilter::new(
            "test",
            &FilterTypeBuilder::Constant(FilterConst::new(percent!(30.0))?),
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
            &FilterTypeBuilder::Constant(FilterConst::new(percent!(50.0))?),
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
