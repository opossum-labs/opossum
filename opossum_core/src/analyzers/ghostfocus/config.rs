use crate::{
    analyzers::propagation_strategy::{MissedSurfaceStrategy, PropagationStrategy},
    core_optics::{hit_map::fluence_estimator::FluenceEstimator, optic_surface::OpticSurface},
    error::OpmResult,
    gain::{ActiveScenario, PumpConfig, PumpScenario},
    joule,
    light::{LightAmount, Rays, lightdata::ray_data_builder::RayDataBuilder},
    material::Material,
    nodes::NodeGroup,
    properties::proptype::AssetRef,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

fn default_ambient_material() -> AssetRef<Material> {
    AssetRef::Inline(Material::vacuum())
}

const fn is_default_vacuum(asset: &AssetRef<Material>) -> bool {
    match asset {
        AssetRef::Inline(mat) => mat.id().is_nil(),
        AssetRef::Id(id) => id.is_nil(),
    }
}

#[derive(PartialEq, Debug, Clone, Serialize, Deserialize, JsonSchema)]
/// Configuration for performing a ghost focus analysis
pub struct GhostFocusConfig {
    max_bounces: usize,
    fluence_estimator: FluenceEstimator,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    source_map: BTreeMap<Uuid, RayDataBuilder>,
    #[serde(
        default = "default_ambient_material",
        skip_serializing_if = "is_default_vacuum"
    )]
    ambient_material: AssetRef<Material>,
    #[serde(skip)]
    active_pump_scenario: ActiveScenario,
    /// Whether the sources span ray tubes, because a fluence map of the run follows them. Set by
    /// the analysis for its run; not saved to file.
    #[serde(skip)]
    ray_tubes: bool,
    /// The pass the analysis is in: 0 for the main beam, `n` for the ghosts of `n` reflections. Set
    /// by the analysis; not saved to file.
    #[serde(skip)]
    pass: usize,
    /// Which references lead to the node the analysis passes right now: none when it passes the
    /// node itself, the id of the reference when it passes the node through one, and one id per
    /// reference when references are nested, the outer one first. A ghost is stored under this
    /// list and sent on only when the node is passed the same way again (see
    /// [`OpticSurface::store_ghost`]). Set by the analysis; not saved to file.
    #[serde(skip)]
    references_passed: Vec<Uuid>,
}

impl GhostFocusConfig {
    /// Returns this configuration for the pass through a reference to another node.
    ///
    /// The ghosts the node reflects there wait for the next pass through the same reference,
    /// not for the next pass of the node itself.
    ///
    /// # Arguments
    ///
    /// * `reference` - the reference.
    #[must_use]
    pub fn through_reference(&self, reference: Uuid) -> Self {
        let mut config = self.clone();
        config.references_passed.push(reference);
        config
    }
    /// Returns the max bounces of this [`GhostFocusConfig`].
    #[must_use]
    pub const fn max_bounces(&self) -> usize {
        self.max_bounces
    }
    /// Sets the maximum number of ray bounces to be considered during ghost focus analysis.
    pub const fn set_max_bounces(&mut self, max_bounces: usize) {
        self.max_bounces = max_bounces;
    }
    /// Returns the fluence estimator of this [`GhostFocusConfig`].
    #[must_use]
    pub const fn fluence_estimator(&self) -> &FluenceEstimator {
        &self.fluence_estimator
    }
    /// Sets the fluence estimator to be considered during ghost focus analysis.
    pub const fn set_fluence_estimator(&mut self, fluence_estimator: FluenceEstimator) {
        self.fluence_estimator = fluence_estimator;
    }
    /// Sets whether the sources of the run span ray tubes (see
    /// [`RayMesh`](crate::light::RayMesh)).
    pub const fn set_ray_tubes(&mut self, ray_tubes: bool) {
        self.ray_tubes = ray_tubes;
    }
    /// Sets the pass the analysis is in: 0 for the main beam, `n` for the ghosts of `n` reflections.
    pub const fn set_pass(&mut self, pass: usize) {
        self.pass = pass;
    }
    /// Maps an ray data builder to the given source UUID
    ///
    /// If a builder was already mapped this function returns `true`. A new mapping
    /// reutrns `false`
    pub fn map_source(&mut self, node_id: Uuid, ray_data_builder: RayDataBuilder) -> bool {
        self.source_map.insert(node_id, ray_data_builder).is_some()
    }
    /// Returns the ray data builder mapped to the given source UUID, if any.
    #[must_use]
    pub fn get_source(&self, uuid: &Uuid) -> Option<&RayDataBuilder> {
        self.source_map.get(uuid)
    }
    /// Removes and returns the ray data builder mapped to the given source UUID, if any.
    #[must_use]
    pub fn remove_source(&mut self, uuid: &Uuid) -> Option<RayDataBuilder> {
        self.source_map.remove(uuid)
    }
    /// Set the [`PumpScenario`] this analysis run is being performed in.
    ///
    /// # Arguments
    ///
    /// * `pump_scenario` - the operating point, or `None` for a passive run.
    pub fn set_active_pump_scenario(&mut self, pump_scenario: Option<PumpScenario>) {
        self.active_pump_scenario.set(pump_scenario);
    }
    /// Returns whether the ghosts gain as if the main beam had left a medium untouched that it
    /// depletes (see [`PropagationStrategy::depletes_inversion`]). Where the medium amplifies, their
    /// gain is then an upper limit.
    #[must_use]
    pub fn overestimates_ghosts(&self) -> bool {
        self.max_bounces > 0 && self.active_pump_scenario.depletes()
    }
    /// Removes all source mappings whose UUIDs no longer exist in the given model.
    pub fn prune_source_map(&mut self, model: &NodeGroup) {
        self.source_map.retain(|uuid, _builder| model.exists(*uuid));
    }
    /// Returns a reference to the source map of this [`GhostFocusConfig`].
    #[must_use]
    pub const fn source_map(&self) -> &BTreeMap<Uuid, RayDataBuilder> {
        &self.source_map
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
    /// Returns a reference to the ambient material of this analysis.
    #[must_use]
    pub fn ambient_material(&self) -> &Material {
        self.ambient_material.unwrap_inline()
    }

    /// Sets the ambient material for this analysis.
    pub fn set_ambient_material(&mut self, material: Material) {
        self.ambient_material = AssetRef::Inline(material);
    }

    /// Returns the raw [`AssetRef`] of the ambient material, so reading or writing a file can
    /// resolve or embed it in place.
    pub(crate) const fn ambient_material_mut(&mut self) -> &mut AssetRef<Material> {
        &mut self.ambient_material
    }
}
impl Default for GhostFocusConfig {
    fn default() -> Self {
        Self {
            max_bounces: 1,
            fluence_estimator: FluenceEstimator::Voronoi,
            source_map: BTreeMap::new(),
            ambient_material: AssetRef::Inline(Material::vacuum()),
            active_pump_scenario: ActiveScenario::default(),
            ray_tubes: false,
            pass: 0,
            references_passed: Vec::new(),
        }
    }
}
impl PropagationStrategy for GhostFocusConfig {
    fn missed_surface_strategy(&self) -> MissedSurfaceStrategy {
        MissedSurfaceStrategy::Ignore
    }

    fn pump_config(&self, node_id: Uuid) -> PumpConfig {
        self.active_pump_scenario.config(node_id)
    }
    /// Set for the run by the analysis (see [`GhostFocusConfig::set_ray_tubes`]).
    fn needs_ray_tubes(&self) -> bool {
        self.ray_tubes
    }
    /// A ghost focus run is always an analysis.
    fn spreads_energy_over_cells(&self) -> bool {
        true
    }
    /// Only the main beam does. The passes follow the number of reflections, not time, so what a
    /// ghost finds in a medium when it arrives is not known. It gains from the inversion the pump
    /// left, which is the most it can find where the medium amplifies.
    ///
    /// The bounces of a ray do not tell a ghost: a total reflection of the main beam counts as one.
    fn depletes_inversion(&self) -> bool {
        self.pass == 0
    }
    /// The ghosts the surface reflected in the last pass of the same way.
    fn take_ghosts(&self, surf: &mut OpticSurface) -> Vec<Rays> {
        surf.take_ghosts(&self.references_passed)
    }
    fn on_surface_interaction(
        &self,
        surf: &mut OpticSurface,
        rays: &mut Rays,
        reflected_rays: Rays,
    ) -> OpmResult<LightAmount> {
        surf.evaluate_fluence_of_ray_bundle(rays, self.fluence_estimator())?;
        // A reflection without energy, e.g. of an ideal antireflective coating, is no ghost.
        if reflected_rays.total_energy() > joule!(0.0) {
            surf.store_ghost(&self.references_passed, reflected_rays);
        }
        Ok(LightAmount::default())
    }
    fn ambient_refractive_index(&self) -> crate::refractive_index::RefractiveIndexType {
        self.ambient_material().refractive_index_type().clone()
    }
}
#[cfg(test)]
mod test {
    use super::GhostFocusConfig;
    use crate::{
        core_optics::hit_map::fluence_estimator::FluenceEstimator, error::OpmResult,
        light::lightdata::ray_data_builder::RayDataBuilder, nodes::SourcePort,
    };
    #[test]
    fn default() {
        let c = GhostFocusConfig::default();
        assert_eq!(c.max_bounces(), 1);
        assert_eq!(c.fluence_estimator(), &FluenceEstimator::Voronoi);
    }
    #[test]
    fn set_max_bounces() {
        let mut c = GhostFocusConfig::default();
        c.set_max_bounces(10);
        assert_eq!(c.max_bounces(), 10);
    }
    #[test]
    fn set_fluence_estimator() {
        let mut c = GhostFocusConfig::default();
        c.set_fluence_estimator(FluenceEstimator::KDE);
        assert_eq!(c.fluence_estimator(), &FluenceEstimator::KDE);
    }
    #[test]
    fn test_map_and_get_source() {
        use crate::light::lightdata::ray_data_source::{CollimatedSrc, PointSrc, RayDataSource};
        use uuid::Uuid;
        let mut config = GhostFocusConfig::default();
        let uuid = Uuid::new_v4();
        let builder: RayDataBuilder = RayDataSource::Collimated(CollimatedSrc::default()).into();

        assert!(!config.map_source(uuid, builder.clone()));
        assert_eq!(config.get_source(&uuid), Some(&builder));

        let builder2: RayDataBuilder = RayDataSource::PointSrc(PointSrc::default()).into();
        assert!(config.map_source(uuid, builder2.clone()));
        assert_eq!(config.get_source(&uuid), Some(&builder2));
    }

    #[test]
    fn test_remove_source() {
        use crate::light::lightdata::ray_data_source::{CollimatedSrc, RayDataSource};
        use uuid::Uuid;
        let mut config = GhostFocusConfig::default();
        let uuid = Uuid::new_v4();
        let builder: RayDataBuilder = RayDataSource::Collimated(CollimatedSrc::default()).into();

        config.map_source(uuid, builder.clone());
        assert_eq!(config.remove_source(&uuid), Some(builder));
        assert!(config.get_source(&uuid).is_none());
        assert!(config.remove_source(&uuid).is_none());
    }

    #[test]
    fn test_prune_source_map() -> OpmResult<()> {
        use crate::{
            light::lightdata::ray_data_source::{CollimatedSrc, RayDataSource},
            nodes::NodeGroup,
        };
        use uuid::Uuid;

        let mut config = GhostFocusConfig::default();
        let uuid2 = Uuid::new_v4();
        let builder: RayDataBuilder = RayDataSource::Collimated(CollimatedSrc::default()).into();

        let mut scene = NodeGroup::default();
        let node_id = scene.add_node(SourcePort::default())?;

        config.map_source(node_id, builder.clone());
        config.map_source(uuid2, builder.clone());

        config.prune_source_map(&scene);

        assert!(config.get_source(&node_id).is_some());
        assert!(config.get_source(&uuid2).is_none());
        Ok(())
    }
    #[test]
    fn test_first_differing_source() {
        use crate::light::lightdata::ray_data_source::{CollimatedSrc, PointSrc, RayDataSource};
        use uuid::Uuid;

        let mut config1 = GhostFocusConfig::default();
        let mut config2 = GhostFocusConfig::default();

        // 1. Identical configs -> should return None
        assert_eq!(config1.first_differing_source(&config2), None);

        let id_a = Uuid::new_v4();
        let id_b = Uuid::new_v4();
        let builder_collimated: RayDataBuilder =
            RayDataSource::Collimated(CollimatedSrc::default()).into();
        let builder_point: RayDataBuilder = RayDataSource::PointSrc(PointSrc::default()).into();

        // 2. config1 has a source, config2 does not (addition in config1)
        config1.map_source(id_a, builder_collimated.clone());
        assert_eq!(config1.first_differing_source(&config2), Some(id_a));
        assert_eq!(config2.first_differing_source(&config1), Some(id_a));

        // 3. Both have identical mapping for id_a
        config2.map_source(id_a, builder_collimated.clone());
        assert_eq!(config1.first_differing_source(&config2), None);

        // 4. Same key, differing builder (modification)
        config2.map_source(id_a, builder_point);
        assert_eq!(config1.first_differing_source(&config2), Some(id_a));
        assert_eq!(config2.first_differing_source(&config1), Some(id_a));

        // 5. Restore id_a equality, add a second key id_b only to config2 (addition in config2)
        config2.map_source(id_a, builder_collimated.clone());
        config2.map_source(id_b, builder_collimated);
        assert_eq!(config1.first_differing_source(&config2), Some(id_b));
        assert_eq!(config2.first_differing_source(&config1), Some(id_b));
    }

    #[test]
    fn test_ambient_material_and_propagation_strategy() -> OpmResult<()> {
        use crate::analyzers::propagation_strategy::{MissedSurfaceStrategy, PropagationStrategy};
        use crate::material::Material;
        use crate::prelude::RefrIndexConst;

        let mut config = GhostFocusConfig::default();

        // Check default missed surface strategy (MissedSurfaceStrategy::Ignore != Default::default())
        assert_eq!(
            config.missed_surface_strategy(),
            MissedSurfaceStrategy::Ignore
        );

        // Check default ambient material
        assert_eq!(config.ambient_material(), &Material::vacuum());

        // Set custom ambient material and verify
        let custom_material: Material = RefrIndexConst::new(1.5)?.into();
        config.set_ambient_material(custom_material.clone());
        assert_eq!(config.ambient_material(), &custom_material);

        // Verify ambient_refractive_index returns custom material's refractive index
        let refr_index = config.ambient_refractive_index();
        assert_eq!(refr_index, *custom_material.refractive_index_type());

        Ok(())
    }
}
