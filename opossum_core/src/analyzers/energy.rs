//! Performing a (simple) energy flow analysis
#![warn(missing_docs)]
use std::collections::HashMap;

use super::{Analyzer, AnalyzerRegistration, AnalyzerType};
use crate::{
    analyzers::propagation_strategy::{MissedSurfaceStrategy, PropagationStrategy},
    coatings::Coating,
    core_optics::{
        NodeAttrExt, OpticNode, OpticNodeExt, node_attr::HasNodeAttr,
        optic_node_ext::single_io_port_names,
    },
    error::{OpmResult, OpossumError},
    gain::{ActiveScenario, PumpConfig, PumpScenario},
    light::{LightData, LightResult, Spectrum},
    nodes::NodeGroup,
    prelude::EnergyDataBuilder,
    refractive_index::RefrIndexConst,
    reporting::analysis_report::AnalysisReport,
};
use log::info;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

inventory::submit! {
    AnalyzerRegistration::new(
        || AnalyzerType::Energy(EnergyConfig::default()),
        |at| if let AnalyzerType::Energy(config) = at { Some(Box::new(EnergyAnalyzer::new(config.clone()))) } else { None }
    )
}

/// Configuration for the energy flow analysis.
#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq, JsonSchema)]
pub struct EnergyConfig {
    source_map: HashMap<Uuid, EnergyDataBuilder>,
    /// The operating point of the run currently being performed - see [`ActiveScenario`]. Not part
    /// of the configuration a user edits and not written to file.
    #[serde(skip)]
    active_pump_scenario: ActiveScenario,
}
impl EnergyConfig {
    /// Set the [`PumpScenario`] this analysis run is being performed in.
    ///
    /// # Arguments
    ///
    /// * `pump_scenario` - the operating point, or `None` for a passive run.
    pub fn set_active_pump_scenario(&mut self, pump_scenario: Option<PumpScenario>) {
        self.active_pump_scenario.set(pump_scenario);
    }
    /// Maps an energy data builder to the `SourcePort` node with the given UUID
    ///
    /// If a builder was already mapped this function returns `true`. A new mapping
    /// reutrns `false`
    pub fn map_source(&mut self, node_id: Uuid, energy_data_builder: EnergyDataBuilder) -> bool {
        self.source_map
            .insert(node_id, energy_data_builder)
            .is_some()
    }
    /// Returns the energy data builder mapped to the given source UUID, if any.
    #[must_use]
    pub fn get_source(&self, uuid: &Uuid) -> Option<&EnergyDataBuilder> {
        self.source_map.get(uuid)
    }
    /// Removes and returns the energy data builder mapped to the given source UUID, if any.
    #[must_use]
    pub fn remove_source(&mut self, uuid: &Uuid) -> Option<EnergyDataBuilder> {
        self.source_map.remove(uuid)
    }
    /// Removes all source mappings whose UUIDs no longer exist in the given model.
    pub fn prune_source_map(&mut self, model: &NodeGroup) {
        self.source_map.retain(|uuid, _builder| model.exists(*uuid));
    }
    /// The first source UUID whose mapping differs from `other`'s (added, removed, or changed value), if
    /// any. Used to focus the exact source-port card an undo/redo of a source-mapping change touched.
    #[must_use]
    pub fn first_differing_source(&self, other: &Self) -> Option<Uuid> {
        self.source_map
            .keys()
            .chain(other.source_map.keys())
            .copied()
            .find(|uuid| self.source_map.get(uuid) != other.source_map.get(uuid))
    }
}

impl PropagationStrategy for EnergyConfig {
    fn missed_surface_strategy(&self) -> MissedSurfaceStrategy {
        MissedSurfaceStrategy::Stop
    }
    fn ambient_refractive_index(&self) -> crate::refractive_index::RefractiveIndexType {
        crate::refractive_index::RefractiveIndexType::Const(RefrIndexConst::new(1.0).unwrap())
    }
    fn pump_config(&self, node_id: Uuid) -> PumpConfig {
        self.active_pump_scenario.config(node_id)
    }
    /// An energy analysis traces no rays.
    fn needs_ray_tubes(&self) -> bool {
        false
    }
    /// An energy analysis sends out no rays.
    fn spreads_energy_over_cells(&self) -> bool {
        false
    }
    /// An energy analysis knows neither the fluence in a medium nor the path through it.
    fn depletes_inversion(&self) -> bool {
        false
    }
}
/// Analyzer for simulating a simple energy flow
#[derive(Debug, Default)]
pub struct EnergyAnalyzer {
    config: EnergyConfig,
}

impl EnergyAnalyzer {
    /// Create a new energy analyzer with the given configuration.
    #[must_use]
    pub const fn new(config: EnergyConfig) -> Self {
        Self { config }
    }
}

impl Analyzer for EnergyAnalyzer {
    fn analyze(&self, scenery: &mut NodeGroup) -> OpmResult<()> {
        let scenery_name = if scenery.node_attr().name().is_empty() {
            String::new()
        } else {
            format!(" '{}'", scenery.node_attr().name())
        };
        scenery.prepare_volume(&self.config)?;
        info!("Performing energy flow analysis of scenery{scenery_name}.");
        AnalysisEnergy::analyze(scenery, LightResult::default(), &self.config)?;
        Ok(())
    }
    fn report(&self, scenery: &NodeGroup) -> OpmResult<AnalysisReport> {
        let mut report = scenery.toplevel_report(super::AnalyzerKind::Energy)?;
        report.set_analysis_type("Energy Analysis");
        Ok(report)
    }
}
/// Trait for implementing the energy flow analysis.
pub trait AnalysisEnergy: OpticNode {
    /// Analyze the energy flow of an [`OpticNode`].
    ///
    /// A node whose geometry encloses a volume is passed as a ray trace passes it (see
    /// [`AnalysisEnergy::pass_spectrum_through_volume`]): its surfaces lose what their coatings
    /// reflect, and its gain model may amplify the spectrum in the operating point being analyzed,
    /// so no node type has to know about either to take part in it. Any other node passes the
    /// light on unchanged.
    ///
    /// # TODO — host-material absorption for the energy flow
    ///
    /// Unlike a ray trace, this does **not** yet apply the absorption of the material the medium is
    /// filled with: an energy flow analysis has no beam and therefore no path length, which
    /// Lambert-Beer absorption needs. A nominal length still has to be defined for it, for instance
    /// the chord of a ray sent along the optic's local +z through its anchor point.
    ///
    /// # Errors
    /// This function will return an error if the concrete implementation of the [`OpticNode`] fails,
    /// or if the light cannot pass the volume of a volume node.
    fn analyze(
        &mut self,
        mut incoming_data: LightResult,
        config: &EnergyConfig,
    ) -> OpmResult<LightResult> {
        let in_ports = self.ports().names(&crate::core_optics::PortType::Input);
        let out_ports = self.ports().names(&crate::core_optics::PortType::Output);

        // If the node doesn't have at least one input and output, we can't pass energy through
        // which would be a programming error in the implementation of the node. We use debug asserts here to catch this.
        debug_assert!(
            !in_ports.is_empty(),
            "OpticNode '{}' ({}) has no input ports defined! The defined energy flow analysis requires at least one input port.",
            self.name(),
            self.node_type()
        );
        debug_assert!(
            !out_ports.is_empty(),
            "OpticNode '{}' ({}) has no output ports defined! The defined energy flow analysis requires at least one output port.",
            self.name(),
            self.node_type()
        );

        let in_port = &in_ports[0];
        let out_port = &out_ports[0];

        let Some(mut data) = incoming_data.remove(in_port) else {
            return Ok(LightResult::default());
        };
        if let LightData::Energy(spectrum) = &mut data
            && self.encloses_volume()?
        {
            self.pass_spectrum_through_volume(in_port, out_port, spectrum, config)?;
        }
        self.set_light_data(Some(data.clone()));
        Ok(LightResult::from([(out_port.clone(), data)]))
    }
    /// Pass a spectrum through the volume of this node as a ray trace passes its rays (see
    /// [`OpticNodeExt::pass_through_volume_generic`]): the entry surface lets through what its
    /// coating transmits into the material, the medium amplifies it with the gain model of the
    /// operating point being analyzed (see
    /// [`Extraction::amplify_spectrum`](crate::gain::Extraction::amplify_spectrum)), and the exit
    /// surface lets through what its coating transmits into the ambient medium. Each surface acts
    /// at normal incidence (see [`Spectrum::split_by_coating`]); what it reflects is lost, since an
    /// energy analysis follows no ghosts.
    ///
    /// It lets a lens, a wedge or an amplifier lose and gain light in an energy analysis.
    ///
    /// # Arguments
    ///
    /// * `entry_port` - the port the light enters through.
    /// * `exit_port` - the port the light leaves through.
    /// * `spectrum` - the spectrum, changed in place.
    /// * `config` - the energy analysis.
    ///
    /// # Errors
    ///
    /// This function returns an error if the medium of the node was not prepared or holds no single
    /// material, if a surface cannot be found, if its coating cannot be built or states no
    /// reflectivity at a wavelength of the spectrum, or if the gain model refuses an energy
    /// analysis.
    fn pass_spectrum_through_volume(
        &self,
        entry_port: &str,
        exit_port: &str,
        spectrum: &mut Spectrum,
        config: &EnergyConfig,
    ) -> OpmResult<()> {
        let body = self
            .node_attr()
            .runtime_geometry()
            .and_then(|geometry| geometry.kind().as_body())
            .ok_or_else(|| {
                OpossumError::Analysis(format!(
                    "node '{}': medium was not prepared before the energy analysis",
                    self.name()
                ))
            })?;
        let coating_at = |port: &str| -> OpmResult<Box<dyn Coating>> {
            let surface = self.get_optic_surface(port).ok_or_else(|| {
                OpossumError::Analysis(format!(
                    "Cannot find surface: \"{port}\" of node: \"{}\"",
                    self.name()
                ))
            })?;
            Box::<dyn Coating>::try_from(surface.coating())
        };
        let ambient = config.ambient_refractive_index();
        let inside = self.refractive_index_inside()?;
        spectrum.split_by_coating(coating_at(entry_port)?.as_ref(), &ambient, &inside)?;
        // `gain_model` is bound so the model it hands out outlives the extraction borrowed from it.
        let gain_model = config.pump_config(self.node_attr().uuid()).gain_model();
        if let Some(extraction) = gain_model.as_extraction()
            && !config.is_positioning_run()
        {
            extraction
                .amplify_spectrum(body, spectrum)
                .map_err(|e| OpossumError::Analysis(format!("node '{}': {e}", self.name())))?;
        }
        spectrum.split_by_coating(coating_at(exit_port)?.as_ref(), &inside, &ambient)?;
        Ok(())
    }
    /// Send the light arriving at the input port on through the output port as the share the
    /// coating of the input port's surface reflects, with the ambient medium on both sides (see
    /// [`Spectrum::split_by_coating`](crate::light::Spectrum::split_by_coating)). Light that is no
    /// spectrum passes unchanged, as in [`AnalysisEnergy::analyze`].
    ///
    /// It is the energy analysis of a mirror, which sends on what its surface reflects, just as
    /// its ray trace lets the coating split the rays.
    ///
    /// # Arguments
    ///
    /// * `incoming_data` - the light arriving at the node.
    /// * `config` - the energy analysis, which states the ambient medium.
    ///
    /// # Returns
    ///
    /// The reflected light at the output port, or nothing if no light arrives at the input port.
    ///
    /// # Errors
    ///
    /// This function returns an error if the node does not have exactly one input and one output
    /// port, if its coating cannot be built or if it states no reflectivity at a wavelength of the
    /// spectrum.
    fn reflect_incoming_energy(
        &self,
        mut incoming_data: LightResult,
        config: &EnergyConfig,
    ) -> OpmResult<LightResult> {
        let (in_port, out_port) = single_io_port_names(self)?;
        let Some(mut data) = incoming_data.remove(&in_port) else {
            return Ok(LightResult::default());
        };
        if let LightData::Energy(spectrum) = &mut data {
            let surface = self.face_name(self.face_of_port(&in_port)?)?;
            let coating = Box::<dyn Coating>::try_from(self.surface_config(&surface)?.coating())?;
            let ambient = config.ambient_refractive_index();
            *spectrum = spectrum.split_by_coating(coating.as_ref(), &ambient, &ambient)?;
        }
        Ok(LightResult::from([(out_port, data)]))
    }
}

#[cfg(test)]
mod test {
    use super::EnergyAnalyzer;
    use crate::{
        analyzers::{Analyzer, energy::EnergyConfig},
        error::OpmResult,
        joule,
        light::lightdata::energy_data_builder::{EnergyDataBuilder, EnergyLaserLines},
        nanometer,
        nodes::{EnergyMeter, NodeGroup, SourcePort},
    };
    use num_traits::Zero;
    use uom::si::f64::Length;

    fn create_scene() -> OpmResult<(NodeGroup, EnergyConfig)> {
        let mut scenery = NodeGroup::default();
        let energy_data_builder = EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
            vec![(nanometer!(633.0), joule!(1.0))],
            nanometer!(1.0),
        )?);
        let i_src = scenery.add_node(SourcePort::default())?;
        let i_em = scenery.add_node(EnergyMeter::default())?;
        scenery.connect_nodes(i_src, "output_1", i_em, "input_1", Length::zero())?;
        let mut config = EnergyConfig::default();
        config.map_source(i_src, energy_data_builder);
        Ok((scenery, config))
    }

    #[test]
    fn analyze_empty_scene() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let energy_analyzer = EnergyAnalyzer::default();
        energy_analyzer.analyze(&mut scenery)?;
        Ok(())
    }
    #[test]
    fn analyze_full_scene() -> OpmResult<()> {
        let (mut scenery, config) = create_scene()?;
        let energy_analyzer = EnergyAnalyzer::new(config);
        energy_analyzer.analyze(&mut scenery)?;
        Ok(())
    }
    #[test]
    fn analyze_report_without_analysis() -> OpmResult<()> {
        let (scenery, config) = create_scene()?;
        let energy_analyzer = EnergyAnalyzer::new(config);
        energy_analyzer.report(&scenery)?;
        Ok(())
    }

    #[test]
    fn test_map_and_get_source() -> OpmResult<()> {
        use uuid::Uuid;
        let mut config = super::EnergyConfig::default();
        let uuid = Uuid::new_v4();
        let builder = EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
            vec![(nanometer!(633.0), joule!(1.0))],
            nanometer!(1.0),
        )?);

        assert!(!config.map_source(uuid, builder.clone()));
        assert_eq!(config.get_source(&uuid), Some(&builder));

        let builder2 = EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
            vec![(nanometer!(532.0), joule!(2.0))],
            nanometer!(1.0),
        )?);
        assert!(config.map_source(uuid, builder2.clone()));
        assert_eq!(config.get_source(&uuid), Some(&builder2));
        Ok(())
    }

    #[test]
    fn test_remove_source() -> OpmResult<()> {
        use uuid::Uuid;
        let mut config = super::EnergyConfig::default();
        let uuid = Uuid::new_v4();
        let builder = EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
            vec![(nanometer!(633.0), joule!(1.0))],
            nanometer!(1.0),
        )?);
        config.map_source(uuid, builder.clone());
        assert_eq!(config.remove_source(&uuid), Some(builder));
        assert!(config.get_source(&uuid).is_none());
        assert!(config.remove_source(&uuid).is_none());
        Ok(())
    }

    #[test]
    fn test_prune_source_map() -> OpmResult<()> {
        use uuid::Uuid;
        let mut config = super::EnergyConfig::default();
        let uuid2 = Uuid::new_v4();
        let builder = EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
            vec![(nanometer!(633.0), joule!(1.0))],
            nanometer!(1.0),
        )?);

        let mut scene = NodeGroup::default();
        let node_id = scene.add_node(SourcePort::new("source"))?;

        config.map_source(node_id, builder.clone());
        config.map_source(uuid2, builder.clone());

        config.prune_source_map(&scene);

        assert!(config.get_source(&node_id).is_some());
        assert!(config.get_source(&uuid2).is_none());
        Ok(())
    }
}
