//! Execution and orchestration of optical analyses for [`OpmDocument`].

use super::{AnalyzerInfo, OpmDocument, PositioningRun};
use crate::{
    analyzers::{AnalyzerKind, AnalyzerRegistration, AnalyzerType, RayTraceConfig},
    core_optics::{NodeAttrExt, OpticNode},
    error::{OpmResult, OpossumError},
    gain::Extraction,
    nodes::{BoredMirror, PulseMonitor},
    reporting::analysis_report::AnalysisReport,
};
use itertools::Itertools;
use log::info;
use num_traits::Zero;
use uom::si::f64::{Energy, Length};
use uuid::Uuid;

/// Internal description of a single planned analysis run.
#[derive(Debug, Clone)]
struct AnalysisRun {
    analyzer_id: Uuid,
    analyzer_nr: usize,
    analyzer_type: AnalyzerType,
    scenario_name: Option<String>,
    analyzer_name: Option<String>,
}

impl OpmDocument {
    /// Executes the optical simulation without generating reports or resetting node data.
    ///
    /// This is optimized for numerical inner loops (e.g. solvers, optimizers) where
    /// intermediate reports are unnecessary and detector nodes must retain their light data
    /// for direct metric querying.
    ///
    /// # Errors
    ///
    /// This function returns errors similar to the "regular" `analyze` function.
    pub fn analyze_headless(&mut self) -> OpmResult<()> {
        if self.analyzers.is_empty() {
            return Ok(());
        }
        self.scenery.validate_references()?;
        self.metric_store.clear();
        self.vector_metric_store.clear();
        let runs = self.analysis_runs()?;
        self.reposition_for_ray_tracing(&runs)?;
        for AnalysisRun {
            analyzer_id,
            analyzer_type,
            ..
        } in runs
        {
            let analyzer_kind: AnalyzerKind = analyzer_type.kind();
            let analyzer_box = inventory::iter::<AnalyzerRegistration>
                .into_iter()
                .find_map(|reg| (reg.builder)(&analyzer_type))
                .ok_or_else(|| {
                    OpossumError::Other(format!(
                        "No analyzer implementation found for type: {analyzer_type:?}"
                    ))
                })?;
            // 1. Remove previous ray paths from graph
            self.scenery.clear_edges();
            // 2. Execute raw physics/raytracing directly on scenery
            analyzer_box.analyze(&mut self.scenery)?;
            // 3. Collect scalar and vector observables of all detector nodes for this run
            let nodes = self.scenery.collect_all_nodes_recursive();
            for node in nodes {
                let node_id = node.uuid();
                for desc in node.observable_metrics(analyzer_kind) {
                    if let Some(val) = node.read_observable(&desc.name) {
                        self.metric_store
                            .insert((analyzer_id, node_id, desc.name.clone()), val);
                    }
                    if let Some(vec_val) = node.read_observable_vector(&desc.name)
                        && vec_val.len() > 1
                    {
                        self.vector_metric_store
                            .insert((analyzer_id, node_id, desc.name.clone()), vec_val);
                    }
                }
            }
        }
        Ok(())
    }
    /// Performs an analysis run of this [`OpmDocument`].
    ///
    /// Executes the defined analyzers in the order they were registered, all on the same
    /// placement of the model.
    /// An analyzer referring to [`PumpScenario`](crate::gain::PumpScenario)s runs once per scenario;
    /// an analyzer with no scenario specified runs once on the passive model.
    ///
    /// A model with a reference that cannot reach its target is refused before it is placed (see
    /// [`NodeGroup::validate_references`](crate::nodes::NodeGroup::validate_references)).
    ///
    /// # Errors
    ///
    /// Returns an error if a reference cannot reach its target, if an analyzer refers to a
    /// non-existent pump scenario, if the model cannot be placed for an analysis that traces rays,
    /// or if an individual analyzer execution fails.
    pub fn analyze(&mut self) -> OpmResult<Vec<AnalysisReport>> {
        if self.analyzers.is_empty() {
            info!("No analyzer defined in document. Stopping here.");
            return Ok(vec![]);
        }
        self.scenery.validate_references()?;

        let runs = self.analysis_runs()?;
        self.reposition_for_ray_tracing(&runs)?;
        let mut reports = Vec::new();

        for AnalysisRun {
            analyzer_id: _,
            analyzer_nr,
            analyzer_type,
            scenario_name,
            analyzer_name,
        } in runs
        {
            let analyzer_box = inventory::iter::<AnalyzerRegistration>
                .into_iter()
                .find_map(|reg| (reg.builder)(&analyzer_type))
                .ok_or_else(|| {
                    OpossumError::Other(format!(
                        "No analyzer implementation found for type: {analyzer_type:?}"
                    ))
                })?;

            analyzer_box.analyze(&mut self.scenery)?;
            info!("Generating report #{analyzer_nr}");
            let mut report = analyzer_box.report(&self.scenery)?;

            if let Some(name) = &scenario_name {
                report.set_analysis_type(&format!("{} - {name}", report.analysis_type()));
            }
            if let Some(name) = analyzer_name {
                report.set_analyzer_name(Some(name));
            }
            reports.push(report);

            self.scenery.clear_edges();
            self.scenery.reset_data();
        }

        Ok(reports)
    }

    /// Runs the positioning run on a copy of this model's scenery.
    ///
    /// A model states what is connected to what and how far apart, not where anything is: a node
    /// only learns its own placement from a positioning run, which traces the optical axis from a
    /// source through the setup. Anything that has to draw a setup — rather than analyze it — needs
    /// that run to have happened.
    ///
    /// It happens on a copy, and that is the point of this method. A placement is written into the
    /// node itself and saved with the document, and a later run leaves an already placed node
    /// alone; running one on the live document would therefore freeze whatever the drawing happened
    /// to be asked for into the model itself. The copy is a plain [`Clone`] of the scenery, which
    /// copies every node; the rest of the document places nothing and is not copied. It is
    /// positioned exactly as an analysis positions the model.
    ///
    /// The placement is the setup's own, the same whichever analyzer examines it: see
    /// [`positioning_config`](Self::positioning_config). Without a source port there is nothing
    /// to start the optical axis from.
    ///
    /// # Returns
    ///
    /// The run: the copy with its nodes placed, the optical axis, and the connections whose
    /// distance placed a node. A run that stopped part way - or could not start, as a node could
    /// not rebuild its surfaces - is returned as well; its copy and axis then give the error it
    /// stopped with.
    ///
    /// # Errors
    ///
    /// This function returns an error if the model has no source port or if the source ports
    /// cannot be found.
    pub fn run_positioning(&self) -> OpmResult<PositioningRun> {
        if self.scenery.find_source_ports()?.is_empty() {
            return Err(OpossumError::OpmDocument(
                "placing a model needs a source port to start the optical axis from, and this \
                 model has no source port"
                    .into(),
            ));
        }
        let mut config = self.positioning_config();
        // Only copies collect ray ends, so the scenery the copy came from holds none.
        config.set_collect_ray_ends(true);
        let mut scenery = self.scenery.clone();
        let outcome = scenery.reposition(&config);
        Ok(PositioningRun::new(scenery, outcome))
    }

    /// Positions the model before `runs` analyze it, if any of them traces rays: the system is
    /// fixed, so it is placed once, after [`positioning_config`](Self::positioning_config), and
    /// every analysis examines that same placement. An energy analysis needs no placement and runs
    /// on a model that cannot be placed all the same.
    ///
    /// It is needed because a ray trace places nothing itself but traces through the nodes where
    /// they stand, and an edit may have moved them since the model was last placed.
    ///
    /// # Arguments
    ///
    /// - `runs`: the analysis runs about to be performed; they only decide whether the model is
    ///   placed, not where
    ///
    /// # Errors
    ///
    /// This function returns an error if the model cannot be placed.
    fn reposition_for_ray_tracing(&mut self, runs: &[AnalysisRun]) -> OpmResult<()> {
        if runs.iter().any(|run| run.analyzer_type.has_ray_sources()) {
            let config = self.positioning_config();
            info!("Calculate node positions of the model.");
            self.scenery.reposition(&config)?;
        }
        Ok(())
    }

    /// Returns the configuration this model is placed with.
    ///
    /// The system is fixed and the analyzers examine it, so the placement depends on the setup
    /// alone: each source port sends the optical axis at its own alignment wavelength (see
    /// [`SourcePort`](crate::nodes::SourcePort)), through the medium the setup is aligned in (see
    /// [`set_ambient_material`](Self::set_ambient_material)). The light and the medium an analyzer
    /// defines play no part.
    ///
    /// # Returns
    ///
    /// The configuration for the positioning run.
    #[must_use]
    pub fn positioning_config(&self) -> RayTraceConfig {
        let mut config = RayTraceConfig::default();
        config.set_ambient_material_ref(self.ambient_material.clone());
        config.for_positioning()
    }

    /// Returns what is known to go wrong in the analyses of this model before they run: a pulse
    /// monitor whose light forms no pulse, and an amplifier or a bored mirror that cannot take the light
    /// of a source, where the analysis stops with an error.
    ///
    /// The analyses can be started all the same. The command line and an editor show these warnings,
    /// so that a user does not first learn of it from the report or from an analysis that stopped.
    ///
    /// # Returns
    ///
    /// One text for each case.
    #[must_use]
    pub fn warnings_before_analysis(&self) -> Vec<String> {
        [self.pulse_profile_warnings(), self.refused_light_warnings()].concat()
    }

    /// Returns a warning for every component that cannot take the light of a source reaching it, where the
    /// analysis stops with an error: an amplifier (see
    /// [`reason_against_amplifying`](Self::reason_against_amplifying)) or a bored mirror (see
    /// [`reason_against_bored_mirror`](Self::reason_against_bored_mirror)).
    ///
    /// The light is followed along the connections. Whether it gets through is not known, so the
    /// texts leave that open, and ghosts running back to a component are not looked at.
    ///
    /// # Returns
    ///
    /// One text for each analyzer, source, component and reason. The pump scenarios of an analyzer mostly
    /// differ in the pump alone and give the same reason, so they are not told apart.
    fn refused_light_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        for analyzer in self.analyzers.values() {
            let analysis = analyzer.analyzer_type();
            for source_id in self.scenery.find_source_ports().unwrap_or_default() {
                for node_id in self.scenery.graph().components_fed_by(source_id) {
                    let of_mirror = self.reason_against_bored_mirror(node_id, analysis, source_id);
                    let of_amplifier = analyzer.pump_scenarios().iter().filter_map(|id| {
                        let gain_model = self.pump_scenarios.get(id)?.gain_model(node_id);
                        let model = gain_model.as_extraction()?;
                        self.reason_against_amplifying(node_id, model, analysis, source_id)
                    });
                    let reasons = of_mirror.into_iter().chain(of_amplifier).unique();
                    let name = |id| self.scenery.node_path(id).unwrap_or_default();
                    warnings.extend(reasons.map(|reason| {
                        format!(
                            "Analysis '{}' stops with an error when the light of '{}' reaches '{}': \
                             {reason}.",
                            analyzer.display_name(),
                            name(source_id),
                            name(node_id)
                        )
                    }));
                }
            }
        }
        warnings
    }

    /// Returns why a node cannot pass on the light an energy analysis defines for a source: it is a
    /// bored mirror, which splits the light by where it arrives.
    ///
    /// # Arguments
    ///
    /// - `node_id`: the node
    /// - `analysis`: the analysis
    /// - `source_id`: the source
    ///
    /// # Returns
    ///
    /// The reason, or `None` for any other node, for any other analysis, or if the analysis defines no
    /// light for the source.
    fn reason_against_bored_mirror(
        &self,
        node_id: Uuid,
        analysis: &AnalyzerType,
        source_id: Uuid,
    ) -> Option<String> {
        let AnalyzerType::Energy(config) = analysis else {
            return None;
        };
        config.get_source(&source_id)?;
        let (node, _) = self.scenery.node_recursive(node_id).ok()?;
        node.as_any()
            .is::<BoredMirror>()
            .then(|| BoredMirror::REASON_AGAINST_ENERGY_ANALYSIS.to_owned())
    }

    /// Returns why a gain model cannot amplify the light an analysis defines for a source, as far as
    /// that is known before the analysis runs.
    ///
    /// # Arguments
    ///
    /// - `node_id`: the amplifier
    /// - `model`: its gain model
    /// - `analysis`: the analysis
    /// - `source_id`: the source
    ///
    /// # Returns
    ///
    /// The reason, or `None` if the model can amplify the light, if the analysis defines none for the
    /// source, or if the node encloses no medium.
    fn reason_against_amplifying(
        &self,
        node_id: Uuid,
        model: &dyn Extraction,
        analysis: &AnalyzerType,
        source_id: Uuid,
    ) -> Option<String> {
        let (node, _) = self.scenery.node_recursive(node_id).ok()?;
        let geometry = node.create_geometry().ok()??;
        let medium = geometry.kind().as_body()?;
        let (light, too_weak) = match analysis {
            AnalyzerType::Energy(config) => {
                config.get_source(&source_id)?;
                return model.needs_beam_path().then(|| {
                    format!(
                        "the gain model '{}' needs the path of the light through the medium, which \
                         an energy analysis does not know. Use a ray tracing analysis, or a constant \
                         gain",
                        model.name()
                    )
                });
            }
            // A ray trace drops weaker rays at the source, a ghost focus analysis follows them all.
            AnalyzerType::RayTrace(config) => {
                (config.get_source(&source_id)?, config.min_energy_per_ray())
            }
            AnalyzerType::GhostFocus(config) => (config.get_source(&source_id)?, Energy::zero()),
        };
        let wavelengths = light.source().wavelengths_brighter_than(too_weak).ok()?;
        let shortest = wavelengths.iter().copied().reduce(Length::min)?;
        let longest = wavelengths.into_iter().reduce(Length::max)?;
        [shortest, longest]
            .into_iter()
            .find_map(|wavelength| model.reason_against_wavelength(medium, wavelength))
    }

    /// Returns a warning for every pulse monitor reached by the light of a source that forms no pulse
    /// (see
    /// [`RayDataSource::reason_against_pulse`](crate::prelude::RayDataSource::reason_against_pulse)).
    ///
    /// Such a model can be analyzed all the same, so this is no error: the monitor still tells when
    /// the light arrives. Only ray tracing analyses are asked, as a pulse monitor shows nothing in
    /// any other.
    ///
    /// # Returns
    ///
    /// One sentence for each analyzer, source and monitor concerned.
    fn pulse_profile_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        for analyzer in self.analyzers.values() {
            let AnalyzerType::RayTrace(config) = analyzer.analyzer_type() else {
                continue;
            };
            for (&source_id, light) in config.source_map() {
                let Some(reason) = light.source().reason_against_pulse() else {
                    continue;
                };
                let Ok((source, _)) = self.scenery.node_recursive(source_id) else {
                    continue;
                };
                for node_id in self.scenery.graph().components_fed_by(source_id) {
                    let Ok((node, _)) = self.scenery.node_recursive(node_id) else {
                        continue;
                    };
                    if node.as_any().is::<PulseMonitor>() {
                        warnings.push(format!(
                            "Analysis '{}': '{}' has no meaningful temporal profile for the light \
                             of '{}': {reason}.",
                            analyzer.display_name(),
                            node.name(),
                            source.name()
                        ));
                    }
                }
            }
        }
        warnings
    }

    /// Returns the analyzer whose light a drawing of this model shows.
    ///
    /// Where the setup stands is its own, whichever analyzer examines it; which light is drawn
    /// through it is the named analyzer's. Without a name it is the first analysis whose light is
    /// rays, as that one has light to show, and the first of all only when none has rays.
    ///
    /// # Arguments
    ///
    /// - `analyzer_id`: the analyzer whose light to draw, or `None` to choose one as above
    ///
    /// # Returns
    ///
    /// The analyzer with its [`Uuid`], or `None` if the model has none.
    ///
    /// # Errors
    ///
    /// This function returns an error if the named analyzer does not exist.
    pub fn drawing_analyzer(
        &self,
        analyzer_id: Option<Uuid>,
    ) -> OpmResult<Option<(Uuid, &AnalyzerInfo)>> {
        let Some(id) = analyzer_id else {
            return Ok(self
                .analyzers
                .iter()
                .find(|(_, analyzer)| analyzer.analyzer_type().has_ray_sources())
                .or_else(|| self.analyzers.first())
                .map(|(id, analyzer)| (*id, analyzer)));
        };
        self.analyzers
            .get(&id)
            .map(|analyzer| Some((id, analyzer)))
            .ok_or_else(|| {
                OpossumError::OpmDocument(format!(
                    "this model has no analyzer {id} to draw it after"
                ))
            })
    }

    /// Expands the analyzers of this [`OpmDocument`] into individual executable runs.
    ///
    /// Validates all scenario references upfront so that non-existent scenarios
    /// fail immediately before any optical calculations begin.
    ///
    /// # Errors
    ///
    /// Returns an error if an analyzer refers to a scenario ID not present in the document.
    fn analysis_runs(&self) -> OpmResult<Vec<AnalysisRun>> {
        let mut runs = Vec::new();

        for (analyzer_nr, (&analyzer_id, analyzer_info)) in self.analyzers.iter().enumerate() {
            let analyzer_name = analyzer_info.name().map(ToString::to_string);

            if analyzer_info.pump_scenarios().is_empty() {
                runs.push(AnalysisRun {
                    analyzer_id,
                    analyzer_nr,
                    analyzer_type: analyzer_info.analyzer_type().clone(),
                    scenario_name: None,
                    analyzer_name,
                });
                continue;
            }

            for scenario_id in analyzer_info.pump_scenarios() {
                let scenario = self.pump_scenarios.get(scenario_id).ok_or_else(|| {
                    OpossumError::OpmDocument(format!(
                        "analysis #{analyzer_nr} refers to the pump scenario {scenario_id}, \
                         which does not exist"
                    ))
                })?;

                let mut analyzer_type = analyzer_info.analyzer_type().clone();
                analyzer_type.set_active_pump_scenario(Some(scenario.clone()));

                runs.push(AnalysisRun {
                    analyzer_id,
                    analyzer_nr,
                    analyzer_type,
                    scenario_name: Some(scenario.name().to_string()),
                    analyzer_name: analyzer_name.clone(),
                });
            }
        }

        Ok(runs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        analyzers::{AnalyzerType, GhostFocusConfig, RayTraceConfig, energy::EnergyConfig},
        core_optics::{Alignable, OpticNode, OpticRef, node_attr::NodePositioning},
        degree,
        distributions::{
            energy::UniformDist,
            position::Hexapolar,
            spectral::{LaserLines, NarrowbandPulse},
        },
        gain::{
            ConstGain, GainModel, InversionLevel, MonochromaticSmallSignalGain, PumpConfig,
            PumpSource, SpectralGain, spectral::test::flat,
        },
        joule,
        light::{
            Ray,
            lightdata::{
                energy_data_builder::{EnergyDataBuilder, EnergyLaserLines},
                ray_data_builder::RayDataBuilder,
            },
        },
        material::{MATERIAL, Material},
        millimeter, nanometer,
        nodes::{
            BoredMirror, Dummy, EnergyMeter, Lens, NodeGroup, NodeReference, ProfileMethod,
            ReflectiveGrating, SourcePort,
        },
        prelude::{CollimatedSrc, RayDataSource},
        refractive_index::RefrIndexConst,
        utils::{geom_transformation::Isometry, test_helper::helper::metered_energy},
    };
    use approx::assert_relative_eq;
    use nalgebra::Point3;
    use num_traits::Zero;
    use uom::si::f64::Length;
    use uuid::Uuid;

    /// Two sources, "seed" with three laser lines and "pump" with a narrowband pulse, each in
    /// front of its own pulse monitor. Only the monitor behind the seed is warned about, whatever its
    /// profile method; the analysis is named by its type, then by its name. An energy analysis warns
    /// about nothing, and the source of a deleted node is passed over.
    #[test]
    fn pulse_profile_warnings_name_the_monitor_behind_the_unsuited_source() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let mut add_arm = |source: &str, monitor: &str| -> OpmResult<(Uuid, Uuid)> {
            let source = scenery.add_node(SourcePort::new(source))?;
            let monitor = scenery.add_node(PulseMonitor::new(monitor)?)?;
            scenery.connect_nodes(source, "output_1", monitor, "input_1", Length::zero())?;
            Ok((source, monitor))
        };
        let (seed, seed_monitor) = add_arm("seed", "seed monitor")?;
        let (pump, _) = add_arm("pump", "pump monitor")?;
        let mut document = OpmDocument::new(scenery);
        document.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));
        assert!(document.pulse_profile_warnings().is_empty());

        let lines = LaserLines::new(vec![
            (nanometer!(1050.0), 1.0),
            (nanometer!(1054.0), 1.0),
            (nanometer!(1060.0), 1.0),
        ])?;
        let light = RayDataSource::Collimated(CollimatedSrc::new(
            Hexapolar::default().into(),
            UniformDist::default().into(),
            lines.into(),
        ));
        let mut config = RayTraceConfig::default();
        config.map_source(seed, light.clone().into());
        config.map_source(Uuid::new_v4(), light.into());
        config.map_source(
            pump,
            RayDataSource::Collimated(CollimatedSrc::new(
                Hexapolar::default().into(),
                UniformDist::default().into(),
                NarrowbandPulse::default().into(),
            ))
            .into(),
        );
        let analyzer = document.add_analyzer(AnalyzerType::RayTrace(config));
        let warnings = document.pulse_profile_warnings();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        for part in ["'RayTracing'", "'seed monitor'", "'seed'", "laser lines"] {
            assert!(warnings[0].contains(part), "{warnings:?}");
        }
        document
            .analyzers
            .get_mut(&analyzer)
            .unwrap()
            .set_name_str("my run");
        assert!(document.pulse_profile_warnings()[0].contains("'my run'"));

        document
            .scenery
            .graph_mut()
            .node_recursive_mut(seed_monitor)?
            .node_attr_mut()
            .set_property("profile method", ProfileMethod::Incoherent.into())?;
        assert_eq!(document.pulse_profile_warnings().len(), 1);
        Ok(())
    }

    /// "seed" shines through the lens "rod" in the group "stage" onto a pulse monitor, "probe"
    /// through the lens "window". Both lenses are of a material with cross sections from 600 nm to
    /// 1100 nm, and two pump scenarios of different pumps give the rod the gain model `gain`.
    ///
    /// # Returns
    ///
    /// The document without an analyzer, and the sources "seed" and "probe".
    fn a_pumped_rod(gain: GainModel) -> OpmResult<(OpmDocument, [Uuid; 2])> {
        let lens = |name: &str| -> OpmResult<Lens> {
            let radius = millimeter!(500.0);
            let index = RefrIndexConst::new(1.5)?;
            let mut lens = Lens::new(name, radius, -radius, millimeter!(10.0), index)?;
            lens.set_property(MATERIAL, flat(3e-19, 0.0, 3e19)?.into())?;
            Ok(lens)
        };
        let mut stage = NodeGroup::new("stage");
        let rod = stage.add_node(lens("rod")?)?;
        stage.map_input_port(rod, "input_1", "input_1")?;
        stage.map_output_port(rod, "output_1", "output_1")?;
        let mut scenery = NodeGroup::default();
        let seed = scenery.add_node(SourcePort::new("seed"))?;
        let stage = scenery.add_node(stage)?;
        let monitor = scenery.add_node(PulseMonitor::new("monitor")?)?;
        let probe = scenery.add_node(SourcePort::new("probe"))?;
        let window = scenery.add_node(lens("window")?)?;
        for (from, to) in [(seed, stage), (stage, monitor), (probe, window)] {
            scenery.connect_nodes(from, "output_1", to, "input_1", millimeter!(100.0))?;
        }
        let mut document = OpmDocument::new(scenery);
        for pump in [PumpSource::Const, PumpSource::Unpumped] {
            let id = document.add_pump_scenario("a scenario");
            document
                .pump_scenario_mut(id)
                .expect("the scenario was just added")
                .set_config(rod, PumpConfig::new(gain, pump));
        }
        Ok((document, [seed, probe]))
    }

    /// Lets `analysis` be the only one of the document, in all of its pump scenarios.
    ///
    /// # Returns
    ///
    /// The warnings about components that will stop the analysis, and whether it then stops with an error.
    fn warned_and_stopped(
        document: &mut OpmDocument,
        analysis: AnalyzerType,
    ) -> (Vec<String>, bool) {
        document.analyzers.clear();
        let analyzer = document.add_analyzer(analysis);
        let scenarios = document.pump_scenarios.keys().copied().collect();
        document
            .analyzer_mut(analyzer)
            .expect("the analyzer was just added")
            .set_pump_scenarios(scenarios);
        let warnings = document.refused_light_warnings();
        (warnings, document.analyze().is_err())
    }

    /// A spectral gain on a coarse grid, which is all these tests need.
    fn spectral_gain() -> OpmResult<GainModel> {
        let level = InversionLevel::AxialGain(1.5);
        Ok(SpectralGain::new(level, Some(nanometer!(800.0)), (8, 8, 8))?.into())
    }

    /// An energy analysis knows no path through a medium, so it stops at a gain model that needs one,
    /// and the warning tells so before: once, although two scenarios lead there. A constant gain needs
    /// none, and light that does not reach the amplifier, or that the analysis does not define, stops nothing.
    /// A ray trace knows the path.
    #[test]
    fn a_gain_model_that_needs_a_path_is_warned_about_in_an_energy_analysis() -> OpmResult<()> {
        let small_signal = GainModel::from(MonochromaticSmallSignalGain::default());
        let constant = GainModel::from(ConstGain::new(2.0)?);
        for (gain, lit, model) in [
            (small_signal, Some(0), Some("'Small-Signal-Gain'")),
            (spectral_gain()?, Some(0), Some("'Spectral-Gain'")),
            (constant, Some(0), None),
            (small_signal, Some(1), None),
            (small_signal, None, None),
        ] {
            let (mut document, sources) = a_pumped_rod(gain)?;
            let mut config = EnergyConfig::default();
            if let Some(source) = lit {
                config.map_source(sources[source], EnergyDataBuilder::default());
            }
            let (warnings, stopped) =
                warned_and_stopped(&mut document, AnalyzerType::Energy(config));
            let context = format!("{gain:?}, {lit:?}: {warnings:?}");
            assert_eq!(warnings.len(), usize::from(model.is_some()), "{context}");
            assert_eq!(stopped, model.is_some(), "{context}");
            if let Some(model) = model {
                for part in ["Analysis 'Energy'", "'seed'", "'stage / rod'", model] {
                    assert!(warnings[0].contains(part), "{part} in {context}");
                }
            }
        }
        let (mut document, [seed, _]) = a_pumped_rod(small_signal)?;
        let mut config = RayTraceConfig::default();
        config.map_source(seed, RayDataBuilder::default());
        let (warnings, stopped) = warned_and_stopped(&mut document, AnalyzerType::RayTrace(config));
        assert!(warnings.is_empty() && !stopped, "{warnings:?}");
        Ok(())
    }

    /// An energy analysis knows no geometry, so it stops at a bored mirror, and the warning tells so
    /// before. Light that does not reach the mirror stops nothing, and a ray trace knows where the bore
    /// is.
    #[test]
    fn a_bored_mirror_is_warned_about_in_an_energy_analysis() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let seed = scenery.add_node(SourcePort::new("seed"))?;
        let mirror = scenery.add_node(BoredMirror::new("scraper"))?;
        let probe = scenery.add_node(SourcePort::new("probe"))?;
        let screen = scenery.add_node(Dummy::new("screen"))?;
        scenery.connect_nodes(seed, "output_1", mirror, "mirror", millimeter!(100.0))?;
        scenery.connect_nodes(probe, "output_1", screen, "input_1", millimeter!(100.0))?;
        let mut document = OpmDocument::new(scenery);
        for (source, stops) in [(seed, true), (probe, false)] {
            let mut config = EnergyConfig::default();
            config.map_source(source, EnergyDataBuilder::default());
            let (warnings, stopped) =
                warned_and_stopped(&mut document, AnalyzerType::Energy(config));
            assert_eq!(stopped, stops, "{warnings:?}");
            assert_eq!(warnings.len(), usize::from(stops), "{warnings:?}");
            for part in ["Analysis 'Energy'", "'seed'", "'scraper'", "at the bore"] {
                assert!(warnings.iter().all(|w| w.contains(part)), "{warnings:?}");
            }
        }
        let mut config = RayTraceConfig::default();
        config.map_source(seed, RayDataBuilder::default());
        let (warnings, stopped) = warned_and_stopped(&mut document, AnalyzerType::RayTrace(config));
        assert!(warnings.is_empty() && !stopped, "{warnings:?}");
        Ok(())
    }

    /// A ray trace and a ghost focus analysis of the same light: 1 J of laser lines, each given by its
    /// wavelength in nm and its intensity, in seven parallel rays per line.
    fn ray_analyses(source: Uuid, lines: &[(f64, f64)]) -> OpmResult<[AnalyzerType; 2]> {
        let lines = lines
            .iter()
            .map(|(nm, intensity)| (nanometer!(*nm), *intensity));
        let light = RayDataBuilder::from(RayDataSource::Collimated(CollimatedSrc::new(
            Hexapolar::new(millimeter!(1.0), 1)?.into(),
            UniformDist::new(joule!(1.0))?.into(),
            LaserLines::new(lines.collect())?.into(),
        )));
        let mut ray_trace = RayTraceConfig::default();
        ray_trace.map_source(source, light.clone());
        let mut ghost_focus = GhostFocusConfig::default();
        ghost_focus.map_source(source, light);
        Ok([
            AnalyzerType::RayTrace(ray_trace),
            AnalyzerType::GhostFocus(ghost_focus),
        ])
    }

    /// The cross sections of the rod end at 600 nm and 1100 nm. Light at the ends passes, light
    /// beyond them stops a ray trace and a ghost focus analysis, and the warning before names the
    /// wavelength farthest out. Light that does not reach the rod stops nothing, and neither does a
    /// gain model without cross sections.
    #[test]
    fn light_without_cross_sections_is_warned_about_before_rays_are_traced() -> OpmResult<()> {
        let small_signal = GainModel::from(MonochromaticSmallSignalGain::default());
        let spectral = spectral_gain()?;
        for (gain, lit, wavelengths, farthest) in [
            (spectral, 0, vec![600.0, 1100.0], None),
            (spectral, 0, vec![1150.0, 1200.0, 800.0], Some("1200.0 nm")),
            (spectral, 0, vec![800.0, 550.0, 590.0], Some("550.0 nm")),
            (spectral, 1, vec![1200.0], None),
            (small_signal, 0, vec![1200.0], None),
        ] {
            let (mut document, sources) = a_pumped_rod(gain)?;
            let lines: Vec<(f64, f64)> = wavelengths.iter().map(|nm| (*nm, 1.0)).collect();
            for analysis in ray_analyses(sources[lit], &lines)? {
                let name = analysis.to_string();
                let (warnings, stopped) = warned_and_stopped(&mut document, analysis);
                let context = format!("{name} of {wavelengths:?}: {warnings:?}");
                assert_eq!(warnings.len(), usize::from(farthest.is_some()), "{context}");
                assert_eq!(stopped, farthest.is_some(), "{context}");
                if let Some(farthest) = farthest {
                    let range = "600.0 nm to 1100.0 nm";
                    for part in [&name, "'seed'", "'stage / rod'", range, farthest] {
                        assert!(warnings[0].contains(part), "{part} in {context}");
                    }
                }
            }
        }
        Ok(())
    }

    /// A spectrum may be sampled far into its dark tails, beyond the cross sections of the rod. A ray
    /// trace drops the rays below 1 pJ at the source, so it only stops at brighter light. A ghost
    /// focus analysis follows every ray with any energy. A wavelength without energy stops neither.
    /// Both are warned about exactly the light that stops them.
    #[test]
    fn only_light_that_gets_traced_is_warned_about() -> OpmResult<()> {
        for (intensity, stops) in [
            (1e-9, [true, true]),
            (1e-20, [false, true]),
            (0.0, [false, false]),
        ] {
            let (mut document, [seed, _]) = a_pumped_rod(spectral_gain()?)?;
            let lines = [(800.0, 1.0), (1200.0, intensity)];
            for (analysis, stops) in ray_analyses(seed, &lines)?.into_iter().zip(stops) {
                let name = analysis.to_string();
                let (warnings, stopped) = warned_and_stopped(&mut document, analysis);
                let context = format!("{name}, intensity {intensity}: {warnings:?}");
                assert_eq!(stopped, stops, "{context}");
                assert_eq!(!warnings.is_empty(), stops, "{context}");
            }
        }
        Ok(())
    }

    /// All that is known before an analysis comes in one list: the laser line of the seed forms no
    /// pulse at the monitor, and the rod has no cross sections for it.
    #[test]
    fn the_warnings_before_an_analysis_are_those_on_monitors_and_on_amplifiers() -> OpmResult<()> {
        let (mut document, [seed, _]) = a_pumped_rod(spectral_gain()?)?;
        let light = CollimatedSrc::new(
            Hexapolar::default().into(),
            UniformDist::default().into(),
            LaserLines::new(vec![(nanometer!(1200.0), 1.0)])?.into(),
        );
        let mut config = RayTraceConfig::default();
        config.map_source(seed, RayDataSource::Collimated(light).into());
        warned_and_stopped(&mut document, AnalyzerType::RayTrace(config));
        let warnings = document.warnings_before_analysis();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("'monitor'"), "{warnings:?}");
        assert!(warnings[1].contains("'stage / rod'"), "{warnings:?}");
        Ok(())
    }

    /// Helper to assemble a minimal document with one source, one meter, and an energy analyzer.
    fn document_with_one_analyzer() -> OpmResult<(OpmDocument, Uuid)> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let meter = scenery.add_node(EnergyMeter::default())?;
        scenery.connect_nodes(source, "output_1", meter, "input_1", millimeter!(10.0))?;

        let mut document = OpmDocument::new(scenery);
        let mut config = EnergyConfig::default();
        config.map_source(
            source,
            EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
                vec![(nanometer!(1053.0), joule!(1.0))],
                nanometer!(1.0),
            )?),
        );

        let analyzer_id = document.add_analyzer(AnalyzerType::Energy(config));
        Ok((document, analyzer_id))
    }

    /// Helper to extract all analysis type labels from generated reports.
    fn analysis_types_of(document: &mut OpmDocument) -> OpmResult<Vec<String>> {
        Ok(document
            .analyze()?
            .iter()
            .map(|report| report.analysis_type().to_string())
            .collect())
    }

    #[test]
    fn an_analyzer_without_scenarios_is_run_once() -> OpmResult<()> {
        let (mut document, _) = document_with_one_analyzer()?;
        assert_eq!(analysis_types_of(&mut document)?, vec!["Energy Analysis"]);
        Ok(())
    }

    #[test]
    fn an_analyzer_is_run_once_per_scenario() -> OpmResult<()> {
        let (mut document, analyzer_id) = document_with_one_analyzer()?;
        let full_power = document.add_pump_scenario("full power");
        let half_power = document.add_pump_scenario("half power");

        document
            .analyzer_mut(analyzer_id)
            .expect("analyzer just added must exist")
            .set_pump_scenarios(vec![full_power, half_power]);

        assert_eq!(
            analysis_types_of(&mut document)?,
            vec![
                "Energy Analysis - full power",
                "Energy Analysis - half power"
            ]
        );
        Ok(())
    }

    #[test]
    fn an_analyzer_pointing_at_a_missing_scenario_is_an_error() -> OpmResult<()> {
        let (mut document, analyzer_id) = document_with_one_analyzer()?;
        let missing_id = Uuid::new_v4();

        document
            .analyzer_mut(analyzer_id)
            .expect("analyzer just added must exist")
            .set_pump_scenarios(vec![missing_id]);

        let message = document.analyze().unwrap_err().to_string();
        assert!(
            message.contains(&missing_id.to_string()),
            "the error has to name the missing scenario, got: {message}"
        );
        Ok(())
    }

    #[test]
    fn two_scenarios_give_two_different_results() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let lens = scenery.add_node(Lens::default())?;
        let meter = scenery.add_node(EnergyMeter::default())?;

        scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(10.0))?;
        scenery.connect_nodes(lens, "output_1", meter, "input_1", millimeter!(10.0))?;

        let mut document = OpmDocument::new(scenery);
        let mut config = EnergyConfig::default();
        config.map_source(
            source,
            EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
                vec![(nanometer!(1053.0), joule!(1.0))],
                nanometer!(1.0),
            )?),
        );
        let analyzer_id = document.add_analyzer(AnalyzerType::Energy(config));

        let mut scenario_ids = Vec::new();
        for (name, gain) in [("full power", 4.0), ("half power", 2.0)] {
            let scenario_id = document.add_pump_scenario(name);
            document
                .pump_scenario_mut(scenario_id)
                .expect("scenario just added must exist")
                .set_gain_model(lens, GainModel::Const(ConstGain::new(gain)?));
            scenario_ids.push(scenario_id);
        }

        document
            .analyzer_mut(analyzer_id)
            .expect("analyzer just added must exist")
            .set_pump_scenarios(scenario_ids);

        let reports = document.analyze()?;
        assert_eq!(reports.len(), 2);

        let full_power = metered_energy(&reports[0])?;
        let half_power = metered_energy(&reports[1])?;
        assert_relative_eq!(full_power / half_power, 2.0, epsilon = 1e-12);
        Ok(())
    }

    #[test]
    fn removing_a_scenario_stops_the_analyzers_running_it() -> OpmResult<()> {
        let (mut document, analyzer_id) = document_with_one_analyzer()?;
        let full_power = document.add_pump_scenario("full power");
        let half_power = document.add_pump_scenario("half power");

        document
            .analyzer_mut(analyzer_id)
            .expect("analyzer just added must exist")
            .set_pump_scenarios(vec![full_power, half_power]);

        assert!(document.remove_pump_scenario(full_power).is_some());
        assert_eq!(
            document.analyzer(analyzer_id)?.pump_scenarios(),
            vec![half_power]
        );
        assert_eq!(
            analysis_types_of(&mut document)?,
            vec!["Energy Analysis - half power"]
        );
        Ok(())
    }

    #[test]
    fn analyzer_name_propagates_to_analysis_report() -> OpmResult<()> {
        let (mut document, analyzer_id) = document_with_one_analyzer()?;
        document
            .analyzer_mut(analyzer_id)
            .expect("analyzer just added must exist")
            .set_name_str("Diagnostic Trace");

        let reports = document.analyze()?;
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].analyzer_name(), Some("Diagnostic Trace"));
        Ok(())
    }

    /// The optical axis of a source followed by two lenses, the last one's output left open.
    #[test]
    fn the_optical_axis_runs_through_every_placed_component() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let first = scenery.add_node(Lens::default())?;
        let second = scenery.add_node(Lens::default())?;
        scenery.connect_nodes(source, "output_1", first, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(first, "output_1", second, "input_1", millimeter!(50.0))?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));

        let run = document.run_positioning()?;
        let axes = run.optical_axis();
        assert_eq!(axes.len(), 1, "one open output, so one end");
        assert_eq!(axes[0].nr_of_rays(true), 1, "the axis is a single ray");
        let path = axes[0]
            .iter()
            .next()
            .map(Ray::position_history_with_current)
            .ok_or_else(|| OpossumError::Other("no axis ray".into()))?;

        let placed = run.positioned_scenery()?;
        for lens in [first, second] {
            let position = placed
                .with_node_attr(lens, |attr| {
                    attr.effective_position().map(Isometry::translation)
                })?
                .ok_or_else(|| OpossumError::Other("lens was not placed".into()))?;
            let on_path = path.row_iter().any(|point| {
                (point[0] - position.x).abs() < millimeter!(1e-6)
                    && (point[1] - position.y).abs() < millimeter!(1e-6)
                    && (point[2] - position.z).abs() < millimeter!(1e-6)
            });
            assert!(on_path, "the axis passes the lens at {position:?}");
        }
        assert!(
            document
                .scenery()
                .with_node_attr(first, |attr| attr.effective_position().is_none())?,
            "the model itself stays unplaced"
        );
        Ok(())
    }

    /// An edit moves a source the way the backend does: it writes the new position into the
    /// source's attributes, and the source does not rebuild its surfaces. The model is placed, and
    /// its optical axis starts, from where the source stands now.
    #[test]
    fn a_source_moved_by_an_edit_places_the_model_from_where_it_stands_now() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let lens = scenery.add_node(Lens::default())?;
        scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(100.0))?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let moved = Isometry::new(millimeter!(0.0, 10.0, 0.0), degree!(0.0, 0.0, 0.0))?;
        document.scenery_mut().with_node_attr_mut(source, |attr| {
            attr.set_positioning(NodePositioning::Absolute(moved));
        })?;

        let run = document.run_positioning()?;
        let lens_at = run
            .positioned_scenery()?
            .with_node_attr(lens, |attr| {
                attr.effective_position().map(Isometry::translation)
            })?
            .ok_or_else(|| OpossumError::Other("lens was not placed".into()))?;
        assert_relative_eq!(lens_at.y.value, 0.010, epsilon = 1e-12);
        assert_relative_eq!(lens_at.z.value, 0.100, epsilon = 1e-12);

        let axes = run.optical_axis();
        let path = axes
            .first()
            .and_then(|axis| axis.iter().next())
            .map(Ray::position_history_with_current)
            .ok_or_else(|| OpossumError::Other("no axis ray".into()))?;
        assert_relative_eq!(path[(0, 1)].value, 0.010, epsilon = 1e-12);
        Ok(())
    }

    /// A source port aligned at `port_wavelength`, `turning` 100 mm after it and a screen 100 mm
    /// after that, analyzed by a ray trace whose light shines at `light_wavelength`, enters
    /// shifted and tilted by `shift` (in millimeters and degrees) and runs through `medium`.
    /// Returns the document and the screen.
    fn a_setup_analyzed_with(
        turning: OpticRef,
        port_wavelength: Length,
        light_wavelength: Length,
        shift: f64,
        medium: Option<Material>,
    ) -> OpmResult<(OpmDocument, Uuid)> {
        let mut scenery = NodeGroup::default();
        let source =
            scenery.add_node(SourcePort::default().with_alignment_wavelength(port_wavelength)?)?;
        let turning = scenery.add_node_ref(turning)?;
        let screen = scenery.add_node(Dummy::new("screen"))?;
        scenery.connect_nodes(source, "output_1", turning, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(turning, "output_1", screen, "input_1", millimeter!(100.0))?;
        let mut document = OpmDocument::new(scenery);
        let mut light = RayDataBuilder::from(RayDataSource::Collimated(CollimatedSrc::new(
            Hexapolar::new(millimeter!(1.0), 1)?.into(),
            UniformDist::new(joule!(1.0))?.into(),
            LaserLines::new(vec![(light_wavelength, 1.0)])?.into(),
        )));
        light.set_isometry(Some(Isometry::new(
            millimeter!(shift, 0.0, 0.0),
            degree!(0.0, shift, 0.0),
        )?));
        let mut config = RayTraceConfig::default();
        config.map_source(source, light);
        if let Some(medium) = medium {
            config.set_ambient_material(medium);
        }
        document.add_analyzer(AnalyzerType::RayTrace(config));
        Ok((document, screen))
    }

    /// A grating turned for 1053 nm: it sends the axis off by wavelength.
    fn grating() -> OpmResult<OpticRef> {
        Ok(OpticRef::new(Box::new(
            ReflectiveGrating::default()
                .with_rot_from_littrow(nanometer!(1053.0), degree!(10.0))?,
        )))
    }

    /// A lens 10 mm off the axis, within its clear aperture: it sends the axis off by the medium
    /// around it.
    fn decentered_lens() -> OpmResult<OpticRef> {
        Ok(OpticRef::new(Box::new(Lens::default().with_decenter(
            Point3::new(Length::zero(), millimeter!(10.0), Length::zero()),
        )?)))
    }

    /// A medium of constant refractive index 1.33.
    fn water() -> OpmResult<Material> {
        Ok(Material::new_draft(
            "water",
            None,
            None,
            RefrIndexConst::new(1.33)?.into(),
        ))
    }

    /// Where the screen stands, in meters, once the model is placed.
    fn screen_placed(document: &OpmDocument, screen: Uuid) -> OpmResult<[f64; 3]> {
        let at = document
            .run_positioning()?
            .positioned_scenery()?
            .with_node_attr(screen, |attr| attr.effective_position().copied())?
            .ok_or_else(|| OpossumError::Other("the screen was not placed".into()))?
            .translation();
        Ok([at.x.value, at.y.value, at.z.value])
    }

    /// The distance between two points given in meters.
    fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt()
    }

    /// The system is fixed and the analyzers examine it: analyses whose light differs in
    /// wavelength and in where it enters place the setup alike.
    #[test]
    fn analyses_with_different_light_place_the_setup_alike() -> OpmResult<()> {
        let at_1053 = nanometer!(1053.0);
        let (first, screen) = a_setup_analyzed_with(grating()?, at_1053, at_1053, 0.0, None)?;
        let (second, other_screen) =
            a_setup_analyzed_with(grating()?, at_1053, nanometer!(1000.0), 5.0, None)?;
        assert_relative_eq!(
            distance(
                screen_placed(&first, screen)?,
                screen_placed(&second, other_screen)?
            ),
            0.0,
            epsilon = 1e-12
        );
        Ok(())
    }

    /// The alignment wavelength of the source port is what decides where a grating sends the
    /// axis, and so where the setup behind it stands.
    #[test]
    fn the_alignment_wavelength_of_the_port_places_the_setup() -> OpmResult<()> {
        let light = nanometer!(1053.0);
        let (at_1053, screen) = a_setup_analyzed_with(grating()?, light, light, 0.0, None)?;
        let (at_1000, other_screen) =
            a_setup_analyzed_with(grating()?, nanometer!(1000.0), light, 0.0, None)?;
        let screen_at_1053 = screen_placed(&at_1053, screen)?;
        assert!(
            distance(screen_at_1053, screen_placed(&at_1000, other_screen)?) > 1e-3,
            "the screen stands at {screen_at_1053:?} either way"
        );
        Ok(())
    }

    /// The medium the setup is aligned in decides how a lens bends the axis, and so where the
    /// setup behind it stands.
    #[test]
    fn the_medium_of_the_setup_places_it() -> OpmResult<()> {
        let at = nanometer!(1053.0);
        let (in_vacuum, screen) = a_setup_analyzed_with(decentered_lens()?, at, at, 0.0, None)?;
        let (mut in_water, other_screen) =
            a_setup_analyzed_with(decentered_lens()?, at, at, 0.0, None)?;
        in_water.set_ambient_material(water()?);
        let screen_in_vacuum = screen_placed(&in_vacuum, screen)?;
        assert!(
            distance(screen_in_vacuum, screen_placed(&in_water, other_screen)?) > 1e-4,
            "the screen stands at {screen_in_vacuum:?} either way"
        );
        Ok(())
    }

    /// The medium an analysis traces its light through is that analysis's own: it does not move
    /// the setup.
    #[test]
    fn the_medium_of_an_analysis_does_not_place_the_setup() -> OpmResult<()> {
        let at = nanometer!(1053.0);
        let (plain, screen) = a_setup_analyzed_with(decentered_lens()?, at, at, 0.0, None)?;
        let (in_water, other_screen) =
            a_setup_analyzed_with(decentered_lens()?, at, at, 0.0, Some(water()?))?;
        assert_relative_eq!(
            distance(
                screen_placed(&plain, screen)?,
                screen_placed(&in_water, other_screen)?
            ),
            0.0,
            epsilon = 1e-12
        );
        Ok(())
    }

    /// An analysis places the model as its drawing does: in the medium the setup is aligned in,
    /// not in the one the analysis traces its light through.
    #[test]
    fn an_analysis_places_the_model_as_its_drawing_does() -> OpmResult<()> {
        let at = nanometer!(1053.0);
        let (mut document, screen) =
            a_setup_analyzed_with(decentered_lens()?, at, at, 0.0, Some(water()?))?;
        let drawn = screen_placed(&document, screen)?;

        document.analyze()?;

        let analyzed = document
            .scenery()
            .with_node_attr(screen, |attr| attr.effective_position().copied())?
            .ok_or_else(|| OpossumError::Other("the analysis did not place the screen".into()))?
            .translation();
        assert_relative_eq!(
            distance(
                drawn,
                [analyzed.x.value, analyzed.y.value, analyzed.z.value]
            ),
            0.0,
            epsilon = 1e-12
        );
        Ok(())
    }

    /// An analysis places the model anew each time it runs: the second of two analyses follows a
    /// distance changed between them.
    #[test]
    fn consecutive_analyses_follow_a_changed_distance() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let dummy = scenery.add_node(Dummy::default())?;
        scenery.connect_nodes(source, "output_1", dummy, "input_1", millimeter!(50.0))?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let dummy_at = |document: &OpmDocument| -> OpmResult<f64> {
            document
                .scenery()
                .with_node_attr(dummy, |attr| {
                    attr.effective_position()
                        .map(|iso| iso.translation().z.value)
                })?
                .ok_or_else(|| OpossumError::Other("the dummy was not placed".into()))
        };

        document.analyze()?;
        assert_relative_eq!(dummy_at(&document)?, 0.050, epsilon = 1e-9);

        document.scenery_mut().update_connection_distance(
            source,
            "output_1",
            millimeter!(120.0),
        )?;
        document.analyze()?;
        assert_relative_eq!(dummy_at(&document)?, 0.120, epsilon = 1e-9);
        Ok(())
    }

    /// The medium of the setup is written to file and read back.
    #[test]
    fn the_medium_of_the_setup_survives_the_file() -> OpmResult<()> {
        let at = nanometer!(1053.0);
        let (mut document, screen) = a_setup_analyzed_with(decentered_lens()?, at, at, 0.0, None)?;
        document.set_ambient_material(water()?);
        let read_back = OpmDocument::from_string(&document.to_opm_file_string()?)?;
        assert_relative_eq!(
            distance(
                screen_placed(&document, screen)?,
                screen_placed(&read_back, screen)?
            ),
            0.0,
            epsilon = 1e-12
        );
        Ok(())
    }

    /// A positioning run tells which connections placed a node by their distance: here the one
    /// into the lens and the one into a reference to it, which an automatic source stands in front
    /// of.
    #[test]
    fn a_positioning_run_tells_which_distances_place_a_node() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let first = scenery.add_node(SourcePort::default())?;
        let lens = scenery.add_node(Lens::default())?;
        let reference = scenery.add_node(NodeReference::from_node(&scenery.node(lens)?)?)?;
        let mut second = SourcePort::default();
        second.set_positioning(NodePositioning::Automatic(None))?;
        let second = scenery.add_node(second)?;
        scenery.connect_nodes(first, "output_1", lens, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(second, "output_1", reference, "input_1", millimeter!(50.0))?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        for source in [first, second] {
            config.map_source(source, RayDataBuilder::default());
        }
        document.add_analyzer(AnalyzerType::RayTrace(config));

        let mut placing = placing_by_distance(&document.run_positioning()?);
        placing.sort();
        let mut expected = vec![(first, lens), (second, reference)];
        expected.sort();
        assert_eq!(placing, expected);
        Ok(())
    }

    /// An analysis refuses a model with a reference that cannot reach its target before it places
    /// anything - here a second pass through a lens, put into a group beside it - with an error
    /// naming the reference. This holds for `analyze` and `analyze_headless` alike.
    #[test]
    fn an_analysis_refuses_an_unresolvable_reference_before_placing_the_model() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let lens = scenery.add_node(Lens::default())?;
        let mut second_pass = NodeGroup::new("second pass");
        let lens_again = second_pass.add_node(NodeReference::from_node(&scenery.node(lens)?)?)?;
        second_pass.map_input_port(lens_again, "input_1", "input_1")?;
        let second_pass = scenery.add_node(second_pass)?;
        scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(lens, "output_1", second_pass, "input_1", millimeter!(50.0))?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));

        let error = document.analyze().unwrap_err();
        assert!(error.to_string().contains("cannot reach"), "{error}");
        let error = document.analyze_headless().unwrap_err();
        assert!(error.to_string().contains("cannot reach"), "{error}");
        assert!(
            matches!(
                document.scenery().node(lens)?.positioning(),
                NodePositioning::Automatic(None)
            ),
            "the lens must not have been placed"
        );
        Ok(())
    }

    /// The source and target of every connection the positioning `run` lists as placing a node.
    fn placing_by_distance(run: &PositioningRun) -> Vec<(Uuid, Uuid)> {
        run.connections_placing_by_distance()
            .into_iter()
            .map(|connection| (connection.src_id, connection.target_id))
            .collect()
    }

    /// A source feeding a group whose input leads to a first dummy, connected on to a second one
    /// whose output is left open inside the group.
    ///
    /// Returns `(document, first, second)`.
    fn source_into_a_group() -> OpmResult<(OpmDocument, Uuid, Uuid)> {
        let mut group = NodeGroup::new("inner");
        let first = group.add_node(Dummy::new("first"))?;
        let second = group.add_node(Dummy::new("second"))?;
        group.connect_nodes(first, "output_1", second, "input_1", millimeter!(20.0))?;
        group.map_input_port(first, "input_1", "input_1")?;
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let group = scenery.add_node(group)?;
        scenery.connect_nodes(source, "output_1", group, "input_1", millimeter!(100.0))?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        Ok((document, first, second))
    }

    /// The connections placing a node are listed for the groups nested in the model as well.
    #[test]
    fn the_distances_placing_a_node_inside_a_group_are_listed() -> OpmResult<()> {
        let (document, first, second) = source_into_a_group()?;
        let placing = placing_by_distance(&document.run_positioning()?);
        assert!(placing.contains(&(first, second)), "{placing:?}");
        Ok(())
    }

    /// The axis ends collected by the run, nested groups included, are handed out as the optical
    /// axis and taken out of the copy, so a trace on the copy starts without them.
    #[test]
    fn the_optical_axis_is_taken_out_of_the_positioned_copy() -> OpmResult<()> {
        let (document, _, _) = source_into_a_group()?;
        let run = document.run_positioning()?;
        assert_eq!(
            run.optical_axis().len(),
            1,
            "the open output inside the group"
        );
        assert!(run.positioned_scenery()?.ray_ends().is_empty());
        Ok(())
    }

    /// A placement that stops part way still tells which distances placed a node before it
    /// stopped - here the one into a forward reference, ahead of a component passed twice in a
    /// row, which no ray can follow - and hands out the optical axis up to where it stopped.
    #[test]
    fn the_distances_placing_a_node_before_a_failure_are_still_listed() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let lens = scenery.add_node(Dummy::new("lens"))?;
        let ahead = scenery.add_node(NodeReference::from_node(&scenery.node(lens)?)?)?;
        let window = scenery.add_node(Dummy::new("window"))?;
        let again = scenery.add_node(NodeReference::from_node(&scenery.node(window)?)?)?;
        let screen = scenery.add_node(Dummy::new("screen"))?;
        scenery.connect_nodes(source, "output_1", ahead, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(ahead, "output_1", window, "input_1", millimeter!(50.0))?;
        scenery.connect_nodes(window, "output_1", again, "input_1", millimeter!(10.0))?;
        scenery.connect_nodes(again, "output_1", screen, "input_1", millimeter!(10.0))?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let run = document.run_positioning()?;
        assert!(run.positioned_scenery().is_err(), "the placement fails");
        // The axis ends at the second pass, 160 mm along, where the run stopped.
        let ends: Vec<f64> = run
            .optical_axis()
            .iter()
            .filter_map(|axis| axis.iter().next())
            .map(|ray| ray.position().z.value)
            .collect();
        assert_eq!(ends.len(), 1, "{ends:?}");
        assert_relative_eq!(ends[0], 0.16, epsilon = 1e-9);

        let placing = placing_by_distance(&run);
        assert!(placing.contains(&(source, ahead)), "{placing:?}");
        Ok(())
    }

    /// Where a run placed `node`, along the axis, in meters; `None` if it did not place it.
    fn z_placed(run: &PositioningRun, node: Uuid) -> OpmResult<Option<f64>> {
        run.placements()
            .into_iter()
            .find(|(id, _)| *id == node)
            .map(|(_, placement)| placement.map(|placed| placed.position.translation().z.value))
            .ok_or_else(|| OpossumError::Other(format!("node {node} is not listed")))
    }

    /// A run tells where it placed every node of the model, those inside a group included.
    #[test]
    fn a_positioning_run_tells_where_it_placed_every_node() -> OpmResult<()> {
        let (document, first, second) = source_into_a_group()?;
        let run = document.run_positioning()?;
        assert_eq!(
            run.placements().len(),
            4,
            "the source, the group and its two nodes"
        );
        assert_relative_eq!(z_placed(&run, first)?.unwrap_or(-1.0), 0.10, epsilon = 1e-9);
        assert_relative_eq!(
            z_placed(&run, second)?.unwrap_or(-1.0),
            0.12,
            epsilon = 1e-9
        );
        Ok(())
    }

    /// The placement told is the node's own, without its alignment: what an absolute position of
    /// the node would state. A lens shifted off the axis is placed on it all the same.
    #[test]
    fn a_placement_leaves_out_the_alignment_of_the_node() -> OpmResult<()> {
        let at = nanometer!(1053.0);
        let (document, _) = a_setup_analyzed_with(decentered_lens()?, at, at, 0.0, None)?;
        let run = document.run_positioning()?;
        let lens = run
            .placements()
            .into_iter()
            .nth(1)
            .and_then(|(_, placement)| placement)
            .ok_or_else(|| OpossumError::Other("the lens was not placed".into()))?;
        assert_relative_eq!(lens.position.translation().y.value, 0.0, epsilon = 1e-12);
        Ok(())
    }

    /// A placement tells which way the node's anchor is taken: a lens an inverted reference
    /// reached first is anchored as an inverted lens, the source by its own orientation. Switched
    /// to an absolute position, the lens keeps standing where it stands only with that anchor.
    #[test]
    fn a_placement_tells_the_anchor_the_placing_pass_gave() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let lens = scenery.add_node(Lens::default())?;
        let mut reference = NodeReference::from_node(&scenery.node(lens)?)?;
        reference.set_inverted(true)?;
        let reference = scenery.add_node(reference)?;
        scenery.connect_nodes(
            source,
            "output_1",
            reference,
            "output_1",
            millimeter!(100.0),
        )?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, RayDataBuilder::default());
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let run = document.run_positioning()?;
        let anchor = |id: Uuid| {
            run.placements()
                .into_iter()
                .find(|(placed, _)| *placed == id)
                .and_then(|(_, placement)| placement)
                .map(|placement| placement.anchor_inverted)
        };
        assert_eq!(anchor(lens), Some(true));
        assert_eq!(anchor(source), Some(false));
        Ok(())
    }

    /// A run that stops part way still tells the placements it made before it stopped, and leaves
    /// the nodes after the stop without one; so does a node no axis reaches.
    #[test]
    fn a_stopped_run_tells_the_placements_it_made() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let window = scenery.add_node(Dummy::new("window"))?;
        let again = scenery.add_node(NodeReference::from_node(&scenery.node(window)?)?)?;
        let screen = scenery.add_node(Dummy::new("screen"))?;
        let aside = scenery.add_node(Dummy::new("aside"))?;
        scenery.connect_nodes(source, "output_1", window, "input_1", millimeter!(50.0))?;
        scenery.connect_nodes(window, "output_1", again, "input_1", millimeter!(10.0))?;
        scenery.connect_nodes(again, "output_1", screen, "input_1", millimeter!(10.0))?;
        let run = OpmDocument::new(scenery).run_positioning()?;
        assert!(
            run.positioned_scenery().is_err(),
            "the window is passed twice in a row"
        );

        assert_relative_eq!(
            z_placed(&run, window)?.unwrap_or(-1.0),
            0.05,
            epsilon = 1e-9
        );
        assert_eq!(z_placed(&run, screen)?, None);
        assert_eq!(z_placed(&run, aside)?, None);
        Ok(())
    }
}
