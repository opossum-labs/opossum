use log::info;
use uom::si::radiant_exposure::joule_per_square_centimeter;
use uuid::Uuid;

use super::{GhostFocusConfig, GhostFocusHistory};
use crate::{
    analyzers::{
        Analyzer, RayTraceConfig, propagation_strategy::MissedSurfaceStrategy,
        raytrace::AnalysisRayTrace,
    },
    core_optics::{
        NodeAttrExt, OpticNodeExt, node_attr::HasNodeAttr, optic_node_ext::single_io_port_names,
    },
    error::{OpmResult, OpossumError},
    light::{LightRayBundles, LightRays, Rays},
    nodes::NodeGroup,
    prelude::{OpticNode, Properties, Proptype},
    properties::proptype::{count_str, format_value_with_prefix},
    reporting::{analysis_report::AnalysisReport, node_report::NodeReport},
};

/// Analyzer for ghost focus simulation
#[derive(Default, Debug)]
pub struct GhostFocusAnalyzer {
    config: GhostFocusConfig,
}
impl GhostFocusAnalyzer {
    /// Creates a new [`GhostFocusAnalyzer`].
    #[must_use]
    pub const fn new(config: GhostFocusConfig) -> Self {
        Self { config }
    }
    /// Returns a reference to the config of this [`GhostFocusAnalyzer`].
    #[must_use]
    pub const fn config(&self) -> &GhostFocusConfig {
        &self.config
    }

    /// Adds a report for every critical fluence on the surfaces of the given group, its nested
    /// groups included, to the given analysis report. Each report names its node by its path in the
    /// groups of the scenery ([`NodeGroup::node_path`]).
    ///
    /// # Arguments
    ///
    /// * `scenery` - the analyzed scenery, which holds the rays of all its nested groups.
    /// * `group` - the group: the scenery itself or one nested in it.
    /// * `analysis_report` - the report to add to.
    ///
    /// # Errors
    ///
    /// This function returns an error if a report property cannot be created.
    fn node_group_report(
        scenery: &NodeGroup,
        group: &NodeGroup,
        analysis_report: &mut AnalysisReport,
    ) -> OpmResult<()> {
        for node_ref in group.graph().nodes() {
            if let Some(g) = node_ref.as_any().downcast_ref::<NodeGroup>() {
                Self::node_group_report(scenery, g, analysis_report)?;
            } else {
                let node_path = scenery.node_path(node_ref.uuid())?;
                for (surface_name, surface) in node_ref.surfaces_with_hits() {
                    let hit_map = surface.hit_map();
                    let critical_positions = hit_map.critical_fluences();
                    let lidt = *surface.lidt();
                    if !critical_positions.is_empty() {
                        for (i, (rays_uuid, (fluence_data, hist_idx))) in
                            critical_positions.iter().enumerate()
                        {
                            let critical_ghost_hist = GhostFocusHistory::from((
                                scenery.accumulated_rays(),
                                *rays_uuid,
                                *hist_idx,
                            ));
                            let origin_str = critical_ghost_hist.rays_origin_report_str(scenery);
                            let mut hit_map_props = Properties::default();
                            hit_map_props.create(
                                "Origin",
                                "Surface bounces that enabled this fluence",
                                origin_str.into(),
                            )?;
                            hit_map_props.create(
                                &format!("Peak fluence ({})", fluence_data.estimator()),
                                "Peak fluence on this surface",
                                format!(
                                    "{}J/cm², (LIDT of surface: {}J/cm²)",
                                    format_value_with_prefix(
                                        fluence_data.peak().get::<joule_per_square_centimeter>()
                                    ),
                                    format_value_with_prefix(
                                        lidt.get::<joule_per_square_centimeter>()
                                    )
                                )
                                .into(),
                            )?;
                            hit_map_props.create(
                                "Ray propagation",
                                "ray propagation",
                                Proptype::from(critical_ghost_hist),
                            )?;
                            hit_map_props.create(
                                "Fluence",
                                "2D spatial energy distribution",
                                fluence_data.clone().into(),
                            )?;
                            let hit_map_report = NodeReport::new(
                                "surface",
                                &format!(
                                    "{} critical fluence on surface '{}' of node '{}'",
                                    count_str(i + 1),
                                    surface_name,
                                    node_path
                                ),
                                &Uuid::new_v4().as_simple().to_string(),
                                hit_map_props,
                            );
                            analysis_report.add_node_report(hit_map_report);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
impl Analyzer for GhostFocusAnalyzer {
    fn analyze(&self, scenery: &mut NodeGroup) -> OpmResult<()> {
        let scenery_name = if scenery.node_attr().name().is_empty() {
            String::new()
        } else {
            format!(" '{}'", scenery.node_attr().name())
        };
        // Every surface follows the tubes where the estimator of the analysis does, a detector
        // where its own does.
        let mut config = self.config.clone();
        config.set_ray_tubes(
            config.fluence_estimator().needs_ray_tubes() || scenery.needs_ray_tubes(),
        );
        scenery.reset_data();
        scenery.prepare_volume(&config)?;
        info!(
            "Performing ghost focus analysis of scenery{scenery_name} up to {} ray bounces.",
            config.max_bounces()
        );
        for bounce in 0..=config.max_bounces() {
            let mut ray_collection = Vec::<Rays>::new();
            if bounce % 2 == 0 {
                scenery.set_inverted(false)?;
                info!("Analyzing pass {bounce} (forward) ...");
            } else {
                scenery.set_inverted(true)?;
                info!("Analyzing pass {bounce} (backward) ...");
            }
            // What leaves the scenery at an output port of its own ends there as well.
            let leaving = AnalysisGhostFocus::analyze(
                scenery,
                LightRayBundles::default(),
                &config,
                &mut ray_collection,
                bounce,
            )?;
            ray_collection.extend(leaving.into_values().flatten());
            scenery.set_inverted(false)?;
            for rays in &ray_collection {
                scenery.add_to_accumulated_rays(rays, bounce);
            }
        }
        Ok(())
    }
    fn report(&self, scenery: &NodeGroup) -> OpmResult<AnalysisReport> {
        let mut analysis_report = AnalysisReport::default();
        analysis_report.set_scenery(scenery.clone());
        let mut props = Properties::default();
        let ghost_focus_history = GhostFocusHistory::from(scenery.accumulated_rays().clone());

        let proptype = Proptype::from(ghost_focus_history);
        props.create("propagation", "ray propagation", proptype)?;

        let mut node_report =
            NodeReport::new("ray propagation", "Global ray propagation", "global", props);
        node_report.set_show_item(true);
        analysis_report.add_node_report(node_report);

        Self::node_group_report(scenery, scenery, &mut analysis_report)?;
        analysis_report.set_analysis_type("Ghost Focus Analysis");
        Ok(analysis_report)
    }
}

/// Trait for implementing ghost focus analysis.
///
/// This trait extends the [`AnalysisRayTrace`] trait and provides a default implementation
/// of the `analyze` function that performs a ghost focus analysis of an [`OpticNode`]. The
/// `analyze` function takes into account possible reflected [`Rays`] and returns the resulting [`LightRayBundles`].
pub trait AnalysisGhostFocus: OpticNode + AnalysisRayTrace {
    /// Perform a ghost focus analysis of an [`OpticNode`].
    ///
    /// This function is similar to the corresponding [`AnalysisRayTrace`] function but also
    /// considers possible reflected [`Rays`].
    ///
    /// # Errors
    ///
    /// This function will return an error if the analysis fails for any reason, such as if
    /// the input data is invalid or if the node cannot be analyzed.
    fn analyze(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        _bounce_lvl: usize,
    ) -> OpmResult<LightRayBundles> {
        self.analyze_single_surface_ghostfocus(incoming_data, config, "input_1")
    }
    /// Trace every incoming ghost ray bundle through [`AnalysisRayTrace::analyze`] with
    /// [`MissedSurfaceStrategy::Ignore`] and evaluate fluence on the input surface.
    ///
    /// This is the ghost-focus counterpart of
    /// [`AnalysisRayTrace::reflect_incoming_rays`] for reflective single-surface nodes such as
    /// [`ThinMirror`](crate::nodes::ThinMirror),
    /// [`ParabolicMirror`](crate::nodes::ParabolicMirror), and
    /// [`ReflectiveGrating`](crate::nodes::ReflectiveGrating).
    ///
    /// # Arguments
    ///
    /// * `incoming_data` - the [`LightRayBundles`] arriving at the node.
    /// * `config` - the [`GhostFocusConfig`] providing the fluence estimator.
    ///
    /// # Errors
    ///
    /// This function returns an error if the node does not have exactly one input and one output
    /// port, if ray tracing any bundle fails, if the input surface cannot be found, or if fluence
    /// evaluation fails.
    fn reflect_incoming_ghost_bundles(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
    ) -> OpmResult<LightRayBundles> {
        let (in_port, out_port) = single_io_port_names(self)?;
        let mut rays_bundle = incoming_data
            .get(&in_port)
            .map_or_else(Vec::<Rays>::new, Clone::clone);
        let mut ray_trace_config = RayTraceConfig::default();
        ray_trace_config.set_missed_surface_strategy(MissedSurfaceStrategy::Ignore);
        for rays in &mut rays_bundle {
            let input = LightRays::from([(in_port.clone(), rays.clone())]);
            let out = AnalysisRayTrace::analyze(self, input, &ray_trace_config)?;
            if let Some(r) = out.get(&out_port) {
                *rays = r.clone();
            }
        }
        let Some(surf) = self.get_optic_surface_mut(&in_port) else {
            return Err(OpossumError::Analysis(format!(
                "Cannot find surface: \"{in_port}\" of node: \"{}\"",
                self.node_attr().name()
            )));
        };
        for rays in &mut rays_bundle {
            surf.evaluate_fluence_of_ray_bundle(rays, config.fluence_estimator())?;
        }
        Ok(LightRayBundles::from([(out_port, rays_bundle)]))
    }
}
#[cfg(test)]
mod test_ghost_focus_analyzer {
    use super::*;
    use crate::{
        analyzers::Analyzer,
        coatings::{CoatingConstantR, CoatingType},
        core_optics::{
            OpticRef, hit_map::fluence_estimator::FluenceEstimator, optic_node::Alignable,
        },
        degree,
        geometry::{Extruded, SurfaceGeometry},
        joule, millimeter,
        nodes::{
            Dummy, EnergyMeter, FluenceDetector, Lens, NodeGroup, ParaxialSurface, SourcePort,
            SpotDiagram, ThinMirror, round_collimated_ray_builder,
            test_helper::helper::{
                rays_recorded_by_meter, scenery_with_a_mirror_shrunk_behind_its_back,
            },
        },
        percent,
        utils::test_helper::helper::reposition_in_vacuum,
    };
    /// A fluence detector computes its map with its own estimator: a Voronoi detector gets the
    /// ray tubes it follows also when the analysis estimates with KDE.
    #[test]
    fn a_voronoi_detector_gets_its_tubes_whatever_the_analysis_estimates_with() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let detector = scenery.add_node(FluenceDetector::default())?;
        scenery.connect_nodes(source, "output_1", detector, "input_1", millimeter!(50.0))?;
        let mut config = GhostFocusConfig::default();
        config.set_fluence_estimator(FluenceEstimator::KDE);
        config.set_max_bounces(0);
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 5)?,
        );
        GhostFocusAnalyzer::new(config).analyze(&mut scenery)?;
        let map = scenery
            .node(detector)?
            .as_any()
            .downcast_ref::<FluenceDetector>()
            .map(FluenceDetector::calc_fluence_data);
        assert!(matches!(map, Some(Ok(Some(_)))), "{map:?}");
        Ok(())
    }
    /// An analysis estimating with KDE spans no ray tubes for a model whose fluence maps do not
    /// follow them either.
    #[test]
    fn a_kde_analysis_of_a_kde_model_spans_no_tubes() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let mut detector = FluenceDetector::default();
        detector
            .node_attr_mut()
            .set_property("fluence estimator", FluenceEstimator::KDE.into())?;
        let detector = scenery.add_node(detector)?;
        let meter = scenery.add_node(EnergyMeter::default())?;
        scenery.connect_nodes(source, "output_1", detector, "input_1", millimeter!(50.0))?;
        scenery.connect_nodes(detector, "output_1", meter, "input_1", millimeter!(50.0))?;
        let mut config = GhostFocusConfig::default();
        config.set_fluence_estimator(FluenceEstimator::KDE);
        config.set_max_bounces(0);
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 5)?,
        );
        GhostFocusAnalyzer::new(config).analyze(&mut scenery)?;
        let rays: Vec<_> = scenery
            .accumulated_rays()
            .iter()
            .flat_map(|map| map.values())
            .flat_map(Rays::iter)
            .collect();
        assert!(!rays.is_empty());
        assert!(rays.iter().all(|ray| ray.source().is_none()));
        Ok(())
    }
    /// A ghost focus analysis with the Voronoi estimator estimates the peak fluence of every
    /// bundle on every surface, the ghosts a lens sends back included.
    #[test]
    fn a_ghost_focus_analysis_estimates_every_peak_fluence() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let mut lens = Lens::default();
        for face in [Extruded::FRONT, Extruded::REAR] {
            lens.set_coating(face, &CoatingConstantR::new(percent!(20.0))?.into())?;
        }
        let lens = scenery.add_node(lens)?;
        let detector = scenery.add_node(FluenceDetector::default())?;
        scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(50.0))?;
        scenery.connect_nodes(lens, "output_1", detector, "input_1", millimeter!(50.0))?;
        let mut config = GhostFocusConfig::default();
        config.set_max_bounces(1);
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 5)?,
        );
        testing_logger::setup();
        GhostFocusAnalyzer::new(config).analyze(&mut scenery)?;
        testing_logger::validate(|logs| {
            let failed = logs
                .iter()
                .filter(|log| log.body.contains("Could not estimate maximum fluence"))
                .count();
            assert_eq!(failed, 0, "{failed} peak fluences could not be estimated");
        });
        Ok(())
    }
    /// The global ray propagation plot shows the ghosts of a lens that reflects light, and none of
    /// a lens with an ideal antireflective coating, whose reflections carry no energy.
    #[test]
    fn the_global_plot_shows_no_reflections_without_energy() -> OpmResult<()> {
        for (coating, shows_ghosts) in [
            (CoatingType::IdealAR, false),
            (CoatingConstantR::new(percent!(20.0))?.into(), true),
        ] {
            let mut scenery = NodeGroup::default();
            let source = scenery.add_node(SourcePort::default())?;
            let mut lens = Lens::default();
            for face in [Extruded::FRONT, Extruded::REAR] {
                lens.set_coating(face, &coating)?;
            }
            let lens = scenery.add_node(lens)?;
            let detector = scenery.add_node(SpotDiagram::default())?;
            scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(50.0))?;
            scenery.connect_nodes(lens, "output_1", detector, "input_1", millimeter!(50.0))?;
            let mut config = GhostFocusConfig::default();
            config.map_source(
                source,
                round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 1)?,
            );
            let analyzer = GhostFocusAnalyzer::new(config);
            analyzer.analyze(&mut scenery)?;
            let report = analyzer.report(&scenery)?;
            let Proptype::GhostFocusHistory(history) =
                report.node_reports()[0].properties().get("propagation")?
            else {
                panic!("the report starts with the global ray propagation");
            };
            let (beam, ghosts) = history.rays_pos_history.split_at(1);
            assert_ne!(beam.iter().flatten().flatten().count(), 0, "{coating:?}");
            let nr_of_ghosts = ghosts.iter().flatten().flatten().count();
            assert_eq!(nr_of_ghosts != 0, shows_ghosts, "{coating:?}");
        }
        Ok(())
    }
    /// A coated single surface sends its ghost back like the faces of a lens do: an ideal lens,
    /// a detector and a dummy reflecting 10 % pass 90 % on and send 10 % back.
    #[test]
    fn a_coated_single_surface_sends_its_ghost_back() -> OpmResult<()> {
        let coating: CoatingType = CoatingConstantR::new(percent!(10.0))?.into();
        let mut nodes = [
            OpticRef::new(Box::new(ParaxialSurface::new("lens", millimeter!(500.0))?)),
            OpticRef::new(Box::new(SpotDiagram::default())),
            OpticRef::new(Box::new(Dummy::default())),
        ];
        for node in &mut nodes {
            node.set_coating(SurfaceGeometry::FACE, &coating)?;
        }
        for node in nodes {
            let node_type = node.node_type().to_string();
            let mut scenery = NodeGroup::default();
            let source = scenery.add_node(SourcePort::default())?;
            let node = scenery.add_node_ref(node)?;
            let meter = scenery.add_node(EnergyMeter::default())?;
            scenery.connect_nodes(source, "output_1", node, "input_1", millimeter!(50.0))?;
            scenery.connect_nodes(node, "output_1", meter, "input_1", millimeter!(50.0))?;
            let mut config = GhostFocusConfig::default();
            config.map_source(
                source,
                round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 3)?,
            );
            reposition_in_vacuum(&mut scenery)?;
            GhostFocusAnalyzer::new(config).analyze(&mut scenery)?;
            let energies = scenery
                .accumulated_rays()
                .iter()
                .map(|bundles| bundles.values().map(|rays| rays.total_energy().value).sum())
                .collect::<Vec<f64>>();
            assert_eq!(energies.len(), 2, "{node_type}: {energies:?}");
            approx::assert_relative_eq!(energies[0], 0.9, epsilon = 1e-9);
            approx::assert_relative_eq!(energies[1], 0.1, epsilon = 1e-9);
        }
        Ok(())
    }
    /// A ghost focus analysis rebuilds the surfaces first, so it sees a component as its
    /// properties state it now, also when a property was changed without the node rebuilding its
    /// surfaces: a mirror shrunk to a radius of 5 mm reflects only the ray on its axis.
    #[test]
    fn a_ghost_focus_analysis_sees_a_component_as_its_properties_state_it_now() -> OpmResult<()> {
        let (mut scenery, source, meter) = scenery_with_a_mirror_shrunk_behind_its_back()?;
        let mut config = GhostFocusConfig::default();
        config.set_max_bounces(0);
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(8.0), joule!(1.0), 1)?,
        );
        reposition_in_vacuum(&mut scenery)?;
        GhostFocusAnalyzer::new(config).analyze(&mut scenery)?;
        assert_eq!(rays_recorded_by_meter(&scenery, meter)?, 1);
        Ok(())
    }
    #[test]
    fn empty_report() -> OpmResult<()> {
        let analyzer = GhostFocusAnalyzer::default();
        let scenery = NodeGroup::new("");
        analyzer.report(&scenery)?;
        Ok(())
    }
    #[test]
    #[ignore]
    fn report() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let i_src = scenery.add_node(SourcePort::default())?;
        let mut lens = Lens::default();
        lens.set_coating(
            Extruded::FRONT,
            &CoatingConstantR::new(percent!(20.0))?.into(),
        )?;
        lens.set_coating(
            Extruded::REAR,
            &CoatingConstantR::new(percent!(20.0))?.into(),
        )?;
        let i_l = scenery.add_node(lens)?;
        let mir1 = scenery.add_node(ThinMirror::new("mir 1").with_tilt(degree!(45., 0., 0.))?)?;
        scenery.connect_nodes(i_src, "output_1", i_l, "input_1", millimeter!(120.0))?;
        scenery.connect_nodes(i_l, "output_1", mir1, "input_1", millimeter!(60.0))?;

        let mut config = GhostFocusConfig::default();
        config.set_max_bounces(2);
        config.map_source(
            i_src,
            round_collimated_ray_builder(millimeter!(10.0), joule!(2.), 5)?,
        );
        let analyzer = GhostFocusAnalyzer::new(config);
        analyzer.analyze(&mut scenery)?;
        analyzer.report(&scenery)?;
        Ok(())
    }

    #[test]
    fn analyze_single_surface_node() -> OpmResult<()> {
        let mut sd = SpotDiagram::default();
        let config = GhostFocusConfig::default();
        let out_result =
            sd.analyze_single_surface_ghostfocus(LightRayBundles::default(), &config, "input_1")?;
        assert!(out_result.is_empty());
        Ok(())
    }
}
#[cfg(test)]
mod test_ghost_analysis_nested_groups_inversion {
    use crate::{
        J_per_cm2,
        analyzers::{
            Analyzer,
            ghostfocus::{GhostFocusAnalyzer, config::GhostFocusConfig},
        },
        coatings::{CoatingConstantR, SplittingConfigBuilder},
        core_optics::{NodeAttrExt, OpticNodeExt, node_attr::HasNodeAttr},
        distributions::{position::Hexapolar, spectral::LaserLines},
        error::{OpmResult, OpossumError},
        geometry::Extruded,
        joule,
        light::lightdata::ray_data_builder::RayDataBuilder,
        millimeter, nanometer,
        nodes::{
            BeamSplitter, Dummy, EnergyMeter, Lens, NodeGroup, SourcePort,
            round_collimated_ray_builder,
        },
        percent,
        prelude::{AnalyzerType, CollimatedSrc, OpmDocument, RayDataSource, RefrIndexConst},
        properties::{Proptype, proptype::format_value_with_prefix},
        radian,
        reporting::node_report::NodeReport,
        utils::test_helper::helper::reposition_in_vacuum,
    };
    use approx::assert_relative_eq;
    use uom::si::{energy::joule, radiant_exposure::joule_per_square_centimeter};
    use uuid::Uuid;

    /// A beam splitter transmitting 70 % of the light.
    fn splitter() -> OpmResult<BeamSplitter> {
        BeamSplitter::new(
            "splitter",
            &SplittingConfigBuilder::FixedRatio(percent!(70.0)),
        )
    }
    /// Runs a ghost focus analysis of the beam alone, 1 J from `source`, and returns the analyzer
    /// for its report.
    fn analyze_the_beam(scenery: &mut NodeGroup, source: Uuid) -> OpmResult<GhostFocusAnalyzer> {
        let mut config = GhostFocusConfig::default();
        config.set_max_bounces(0);
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 3)?,
        );
        reposition_in_vacuum(scenery)?;
        let analyzer = GhostFocusAnalyzer::new(config);
        analyzer.analyze(scenery)?;
        Ok(analyzer)
    }
    /// A critical fluence on the reflected arm of a beam splitter names the source as its origin:
    /// the reflection there is intended, the light came from the source.
    #[test]
    fn a_critical_fluence_behind_a_beam_splitter_names_the_source() -> OpmResult<()> {
        let mut fragile = Lens::default();
        fragile.node_attr_mut().set_name("fragile");
        fragile.set_lidt(Extruded::FRONT, J_per_cm2!(1e-9))?;
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::new("laser"))?;
        let beam_splitter = scenery.add_node(splitter()?)?;
        let fragile = scenery.add_node(fragile)?;
        let distance = millimeter!(50.0);
        scenery.connect_nodes(source, "output_1", beam_splitter, "input_1", distance)?;
        scenery.connect_nodes(
            beam_splitter,
            "out2_trans2_refl1",
            fragile,
            "input_1",
            distance,
        )?;
        let report = analyze_the_beam(&mut scenery, source)?.report(&scenery)?;
        let mut origins = Vec::new();
        for node_report in report.node_reports() {
            if node_report.name().ends_with("of node 'fragile'") {
                let Proptype::String(origin) = node_report.properties().get("Origin")? else {
                    panic!("a critical fluence report names its origin");
                };
                origins.push(origin.clone());
            }
        }
        assert_eq!(origins, ["source 'laser'"]);
        Ok(())
    }
    /// A critical fluence names its node by the groups around it: the same disk in two amplifier
    /// stages gives two titles, one per stage.
    #[test]
    fn critical_fluences_on_same_named_nodes_in_two_groups_have_distinct_titles() -> OpmResult<()> {
        let stage = |name: &str| -> OpmResult<NodeGroup> {
            let mut disk = Lens::default();
            disk.node_attr_mut().set_name("disk A");
            disk.set_lidt(Extruded::FRONT, J_per_cm2!(1e-9))?;
            let mut stage = NodeGroup::new(name);
            let disk = stage.add_node(disk)?;
            stage.map_input_port(disk, "input_1", "input_1")?;
            stage.map_output_port(disk, "output_1", "output_1")?;
            Ok(stage)
        };
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::new("laser"))?;
        let first = scenery.add_node(stage("Amp 1")?)?;
        let second = scenery.add_node(stage("Amp 2")?)?;
        let distance = millimeter!(50.0);
        scenery.connect_nodes(source, "output_1", first, "input_1", distance)?;
        scenery.connect_nodes(first, "output_1", second, "input_1", distance)?;
        let report = analyze_the_beam(&mut scenery, source)?.report(&scenery)?;
        let titles = report
            .node_reports()
            .iter()
            .filter(|node_report| node_report.node_type() == "surface")
            .map(NodeReport::name)
            .collect::<Vec<_>>();
        for stage in ["Amp 1", "Amp 2"] {
            let node = format!("of node '{stage} / disk A'");
            let named = titles.iter().filter(|title| title.ends_with(&node)).count();
            assert_eq!(named, 1, "{stage}: {titles:?}");
        }
        Ok(())
    }
    /// The energy the energy meter `meter` of `scenery` measured, in J.
    fn metered(scenery: &NodeGroup, meter: Uuid) -> OpmResult<f64> {
        let node = scenery.node(meter)?;
        let meter = node
            .as_any()
            .downcast_ref::<EnergyMeter>()
            .ok_or_else(|| OpossumError::Other("no energy meter".into()))?;
        Ok(meter
            .get_energy()
            .map_or(0.0, |energy| energy.get::<joule>()))
    }
    /// A group hands on the light of its output also when a node inside comes after the output
    /// node: here a detector on the reflected arm of a beam splitter whose transmitted arm leaves
    /// the group.
    #[test]
    fn a_group_hands_on_its_output_when_a_node_follows_the_output_node() -> OpmResult<()> {
        let mut group = NodeGroup::new("pick-off");
        let beam_splitter = group.add_node(splitter()?)?;
        let pick_off = group.add_node(EnergyMeter::default())?;
        group.connect_nodes(
            beam_splitter,
            "out2_trans2_refl1",
            pick_off,
            "input_1",
            millimeter!(50.0),
        )?;
        group.map_input_port(beam_splitter, "input_1", "input_1")?;
        group.map_output_port(beam_splitter, "out1_trans1_refl2", "output_1")?;
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let group = scenery.add_node(group)?;
        let meter = scenery.add_node(EnergyMeter::default())?;
        scenery.connect_nodes(source, "output_1", group, "input_1", millimeter!(50.0))?;
        scenery.connect_nodes(group, "output_1", meter, "input_1", millimeter!(50.0))?;
        analyze_the_beam(&mut scenery, source)?;
        assert_relative_eq!(metered(&scenery, meter)?, 0.7, epsilon = 1e-9);
        Ok(())
    }
    /// A group takes the light of each of its inputs, also at the input node that comes second:
    /// the two arms of a beam splitter enter a group of two dummies, each with an output of its
    /// own.
    #[test]
    fn a_group_takes_the_light_of_each_of_its_inputs() -> OpmResult<()> {
        let mut group = NodeGroup::new("two arms");
        let first = group.add_node(Dummy::new("first"))?;
        let second = group.add_node(Dummy::new("second"))?;
        group.map_input_port(first, "input_1", "input_1")?;
        group.map_input_port(second, "input_1", "input_2")?;
        group.map_output_port(first, "output_1", "output_1")?;
        group.map_output_port(second, "output_1", "output_2")?;
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let beam_splitter = scenery.add_node(splitter()?)?;
        let group = scenery.add_node(group)?;
        let transmitted = scenery.add_node(EnergyMeter::default())?;
        let reflected = scenery.add_node(EnergyMeter::default())?;
        let distance = millimeter!(50.0);
        scenery.connect_nodes(source, "output_1", beam_splitter, "input_1", distance)?;
        scenery.connect_nodes(
            beam_splitter,
            "out1_trans1_refl2",
            group,
            "input_1",
            distance,
        )?;
        scenery.connect_nodes(
            beam_splitter,
            "out2_trans2_refl1",
            group,
            "input_2",
            distance,
        )?;
        scenery.connect_nodes(group, "output_1", transmitted, "input_1", distance)?;
        scenery.connect_nodes(group, "output_2", reflected, "input_1", distance)?;
        analyze_the_beam(&mut scenery, source)?;
        assert_relative_eq!(metered(&scenery, transmitted)?, 0.7, epsilon = 1e-9);
        assert_relative_eq!(metered(&scenery, reflected)?, 0.3, epsilon = 1e-9);
        Ok(())
    }
    /// Light that leaves the scenery at an output port of its own ends there and is collected.
    #[test]
    fn light_leaving_the_scenery_at_an_output_port_is_collected() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::default())?;
        let dummy = scenery.add_node(Dummy::default())?;
        scenery.connect_nodes(source, "output_1", dummy, "input_1", millimeter!(50.0))?;
        scenery.map_output_port(dummy, "output_1", "output_1")?;
        analyze_the_beam(&mut scenery, source)?;
        let collected = scenery
            .accumulated_rays()
            .iter()
            .flat_map(|bundles| bundles.values())
            .map(|rays| rays.total_energy().get::<joule>())
            .sum::<f64>();
        assert_relative_eq!(collected, 1.0, epsilon = 1e-9);
        Ok(())
    }

    fn create_doc(bounces: usize) -> OpmResult<OpmDocument> {
        let mut scenery = NodeGroup::new("Ghost focus nested group test");
        scenery.set_expand_view(true)?;

        let inf = millimeter!(f64::INFINITY);

        let mut lens_01 = Lens::new(
            "Lens 0_1",
            inf,
            inf,
            millimeter!(1.),
            RefrIndexConst::new(1.4)?,
        )?;
        lens_01.set_coating(
            Extruded::FRONT,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;
        lens_01.set_coating(
            Extruded::REAR,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;

        let mut lens_02 = Lens::new(
            "Lens 0_2",
            inf,
            inf,
            millimeter!(1.),
            RefrIndexConst::new(1.4)?,
        )?;
        lens_02.set_coating(
            Extruded::FRONT,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;
        lens_02.set_coating(
            Extruded::REAR,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;

        let src = scenery.add_node(SourcePort::new("Collimated Source"))?;
        let l0_1 = scenery.add_node(lens_01)?;
        let l0_2 = scenery.add_node(lens_02)?;

        let mut lens_1 = Lens::new(
            "Lens 1",
            inf,
            inf,
            millimeter!(1.),
            RefrIndexConst::new(1.4)?,
        )?;
        lens_1.set_coating(
            Extruded::FRONT,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;
        lens_1.set_coating(
            Extruded::REAR,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;

        let mut group_1 = NodeGroup::new("Group 1");
        group_1.set_expand_view(true)?;
        let l1 = group_1.add_node(lens_1)?;

        let mut lens_2 = Lens::new(
            "Lens 2",
            inf,
            inf,
            millimeter!(1.),
            RefrIndexConst::new(1.4)?,
        )?;
        lens_2.set_coating(
            Extruded::FRONT,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;
        lens_2.set_coating(
            Extruded::REAR,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;
        let mut group_2 = NodeGroup::new("Group 2");
        group_2.set_expand_view(true)?;
        let l2 = group_2.add_node(lens_2)?;

        let mut lens_3 = Lens::new(
            "Lens 3",
            inf,
            inf,
            millimeter!(1.),
            RefrIndexConst::new(1.4)?,
        )?;
        lens_3.set_coating(
            Extruded::FRONT,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;
        lens_3.set_coating(
            Extruded::REAR,
            &CoatingConstantR::new(percent!(1.0))?.into(),
        )?;
        let mut group_3 = NodeGroup::new("Group 3");
        group_3.set_expand_view(true)?;
        let l3 = group_3.add_node(lens_3)?;
        group_3.map_input_port(l3, "input_1", "input_1")?;
        group_3.map_output_port(l3, "output_1", "output_1")?;

        let g3 = group_2.add_node(group_3)?;
        group_2.connect_nodes(l2, "output_1", g3, "input_1", millimeter!(10.))?;
        group_2.map_input_port(l2, "input_1", "input_1")?;
        group_2.map_output_port(g3, "output_1", "output_1")?;

        let g2 = group_1.add_node(group_2)?;
        group_1.connect_nodes(l1, "output_1", g2, "input_1", millimeter!(10.))?;
        group_1.map_input_port(l1, "input_1", "input_1")?;
        group_1.map_output_port(g2, "output_1", "output_1")?;

        let g1 = scenery.add_node(group_1)?;

        scenery.connect_nodes(src, "output_1", l0_1, "input_1", millimeter!(10.))?;
        scenery.connect_nodes(l0_1, "output_1", g1, "input_1", millimeter!(10.))?;
        scenery.connect_nodes(g1, "output_1", l0_2, "input_1", millimeter!(10.))?;

        //analyzers are added in the tests
        let mut doc: OpmDocument = OpmDocument::new(scenery);
        let config = get_ghost_focus_config_and_map_to_source(src, bounces)?;
        doc.add_analyzer(AnalyzerType::GhostFocus(config));
        Ok(doc)
    }

    fn get_ghost_focus_config_and_map_to_source(
        src_id: Uuid,
        bounces: usize,
    ) -> OpmResult<GhostFocusConfig> {
        // collimated source definition
        let ray_data_source = RayDataSource::Collimated(CollimatedSrc::new(
            Hexapolar::new(millimeter!(10.), 0)?.into(),
            crate::distributions::energy::General2DGaussian::new(
                joule!(5.0),
                millimeter!(0., 0.),
                millimeter!(2., 2.),
                5.,
                radian!(0.),
                false,
            )?
            .into(),
            LaserLines::new(vec![(nanometer!(1053.0), 1.0)])?.into(),
        ));
        let mut config = GhostFocusConfig::default();
        config.map_source(src_id, ray_data_source.into());
        config.set_max_bounces(bounces);
        Ok(config)
    }

    fn check_not_inverted(group: &NodeGroup) -> bool {
        for opt_ref in group.graph().nodes() {
            if let Some(g) = opt_ref.as_any().downcast_ref::<NodeGroup>()
                && !check_not_inverted(g)
            {
                return false;
            }
            if opt_ref.passes_inverted() {
                return false;
            }
        }
        true
    }

    #[test]
    fn bounce_0() -> OpmResult<()> {
        let bounce = 0;
        let mut document = create_doc(bounce)?;
        let _ = document.analyze()?;

        let scenery = document.scenery();
        assert!(check_not_inverted(scenery));
        Ok(())
    }
    #[test]
    fn bounce_1() -> OpmResult<()> {
        let bounce = 1;
        let mut document = create_doc(bounce)?;
        let _ = document.analyze()?;

        let scenery = document.scenery();
        assert!(check_not_inverted(scenery));
        Ok(())
    }
    #[test]
    fn bounce_2() -> OpmResult<()> {
        let bounce = 2;
        let mut document = create_doc(bounce)?;
        let _ = document.analyze()?;

        let scenery = document.scenery();
        assert!(check_not_inverted(scenery));
        Ok(())
    }
    #[test]
    fn bounce_3() -> OpmResult<()> {
        let bounce = 3;
        let mut document = create_doc(bounce)?;
        let _ = document.analyze()?;

        let scenery = document.scenery();
        assert!(check_not_inverted(scenery));
        Ok(())
    }
    #[test]
    fn bounce_4() -> OpmResult<()> {
        let bounce = 4;
        let mut document = create_doc(bounce)?;

        let _ = document.analyze()?;

        let scenery = document.scenery();
        assert!(check_not_inverted(scenery));
        Ok(())
    }
    #[test]
    fn analysis_with_no_reflection() -> OpmResult<()> {
        // Check wether ghost focus analysis works if no reflections are present at all.
        let mut scenery = NodeGroup::default();
        let sp = scenery.add_node(SourcePort::default())?;
        let dn = scenery.add_node(Dummy::default())?;
        scenery.connect_nodes(sp, "output_1", dn, "input_1", millimeter!(100.0))?;

        let mut doc: OpmDocument = OpmDocument::new(scenery);
        let mut config = GhostFocusConfig::default();
        config.set_max_bounces(2);
        config.map_source(sp, RayDataBuilder::default());
        doc.add_analyzer(AnalyzerType::GhostFocus(config));
        let _ = doc.analyze()?;
        Ok(())
    }
    /// A critical fluence inside nested groups names where its light came from and shows its path:
    /// the source for the beam, and the lens that reflected it as well for a ghost, each lens by
    /// the groups around it.
    #[test]
    fn a_critical_fluence_in_a_nested_group_names_its_origin_and_shows_its_path() -> OpmResult<()> {
        let fragile_lens = |name: &str| -> OpmResult<Lens> {
            let mut lens = Lens::default();
            lens.node_attr_mut().set_name(name);
            for face in [Extruded::FRONT, Extruded::REAR] {
                lens.set_coating(face, &CoatingConstantR::new(percent!(20.0))?.into())?;
            }
            lens.set_lidt(Extruded::FRONT, J_per_cm2!(1e-9))?;
            Ok(lens)
        };
        let mut inner = NodeGroup::new("inner");
        let back = inner.add_node(fragile_lens("back")?)?;
        inner.map_input_port(back, "input_1", "input_1")?;
        inner.map_output_port(back, "output_1", "output_1")?;
        let mut outer = NodeGroup::new("outer");
        let front = outer.add_node(fragile_lens("front")?)?;
        let inner = outer.add_node(inner)?;
        outer.connect_nodes(front, "output_1", inner, "input_1", millimeter!(10.0))?;
        outer.map_input_port(front, "input_1", "input_1")?;
        outer.map_output_port(inner, "output_1", "output_1")?;
        let mut scenery = NodeGroup::default();
        let source = scenery.add_node(SourcePort::new("laser"))?;
        let outer = scenery.add_node(outer)?;
        scenery.connect_nodes(source, "output_1", outer, "input_1", millimeter!(10.0))?;

        let mut config = GhostFocusConfig::default();
        config.map_source(
            source,
            round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 3)?,
        );
        let mut document = OpmDocument::new(scenery);
        document.add_analyzer(AnalyzerType::GhostFocus(config));
        let reports = document.analyze()?;

        let (beam, by_front, by_back) = (
            "source 'laser'",
            "source 'laser', bounce 1 at node 'outer / front'",
            "source 'laser', bounce 1 at node 'outer / inner / back'",
        );
        for (node, expected) in [
            ("outer / front", vec![beam, by_front, by_back]),
            ("outer / inner / back", vec![beam, by_back]),
        ] {
            let mut origins = Vec::new();
            for report in reports[0].node_reports() {
                if !report.name().ends_with(&format!("of node '{node}'")) {
                    continue;
                }
                let Proptype::String(origin) = report.properties().get("Origin")? else {
                    panic!("a critical fluence report names its origin");
                };
                let Proptype::GhostFocusHistory(history) =
                    report.properties().get("Ray propagation")?
                else {
                    panic!("a critical fluence report shows the path of its light");
                };
                // the beam and one level per bounce named in the origin
                let levels = origin.matches("bounce").count() + 1;
                assert!(history.rays_pos_history.len() >= levels, "{node}: {origin}");
                for (bounce, paths) in history.rays_pos_history.iter().take(levels).enumerate() {
                    let paths = paths.iter().flatten().count();
                    assert_ne!(paths, 0, "{node}: {origin}, bounce {bounce}");
                }
                origins.push(origin.as_str());
            }
            origins.sort_unstable();
            origins.dedup();
            assert_eq!(origins, expected, "{node}");
        }
        Ok(())
    }
    #[test]
    fn test_node_group_report_generates_reports_on_critical_fluence() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;

        // Add a lens with low LIDT to provoke a critical fluence report
        let mut lens = Lens::default();
        lens.set_coating(
            Extruded::FRONT,
            &CoatingConstantR::new(percent!(50.0))?.into(),
        )?;
        lens.set_coating(
            Extruded::REAR,
            &CoatingConstantR::new(percent!(50.0))?.into(),
        )?;
        // Set very low LIDT on surface so any hit triggers critical fluence
        lens.set_lidt(Extruded::FRONT, J_per_cm2!(1e-9))?;
        let lens_id = scenery.add_node(lens)?;
        scenery.connect_nodes(src, "output_1", lens_id, "input_1", millimeter!(50.0))?;

        let mut config = GhostFocusConfig::default();
        config.set_max_bounces(1);
        config.map_source(
            src,
            round_collimated_ray_builder(millimeter!(5.0), joule!(1.0), 3)?,
        );

        let analyzer = GhostFocusAnalyzer::new(config);
        analyzer.analyze(&mut scenery)?;
        let report = analyzer.report(&scenery)?;

        // The global report is always present (index 0).
        // If critical fluence was detected, additional node reports must be added.
        assert!(
            report.node_reports().len() > 1,
            "Expected at least one critical fluence node report to be generated"
        );
        // the peak each critical fluence report names is the peak of the map it shows
        let critical = report
            .node_reports()
            .iter()
            .filter(|node_report| node_report.node_type() == "surface")
            .collect::<Vec<_>>();
        assert_ne!(critical.len(), 0, "a critical fluence report");
        for node_report in critical {
            let props = node_report.properties();
            let Proptype::FluenceData(map) = props.get("Fluence")? else {
                panic!("a critical fluence report shows its map");
            };
            let Proptype::String(peak) =
                props.get(&format!("Peak fluence ({})", map.estimator()))?
            else {
                panic!("a critical fluence report names its peak");
            };
            let expected =
                format_value_with_prefix(map.peak().get::<joule_per_square_centimeter>());
            assert!(
                peak.starts_with(&format!("{expected}J/cm²")),
                "{peak} vs {expected}"
            );
        }
        Ok(())
    }
}
