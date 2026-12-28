#![warn(missing_docs)]
//! The basic structure of an OPOSSUM model.
//!
//! It contains the [`OpmDocument`] structure, which holds a (toplevel) [`NodeGroup`] representing the actual optical model
//! as well as a list of analyzers with their particular configuration and a global scene configuration (e.g. ambient medium etc.).
//!
//! This module also orchestrates model analysis and handles reading and writing of `.opm` files.
mod analysis;
mod analyzer_info;
pub mod delta;
mod inversion;
mod io;
pub mod optimization;
mod positioning_run;
pub mod relocation;
#[cfg(test)]
mod tests;
use crate::{
    analyzers::{
        AnalyzerType,
        raytrace::{default_ambient_material, is_default_vacuum},
    },
    error::{OpmResult, OpossumError},
    gain::{GainModel, PumpScenario},
    material::Material,
    nodes::NodeGroup,
    properties::proptype::AssetRef,
};
pub use analyzer_info::AnalyzerInfo;
use indexmap::IndexMap;
pub use optimization::OptimizationConfig;
pub use positioning_run::PositioningRun;
use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;
/// Current version of the `.opm` file format schema.
///
/// Version 2 adds `placing_pass_inverted` to a node. Version 3 adds the `time` of a ray, the
/// narrowband pulse spectrum, and the continuous spectrum, which holds the Gaussian as its shape
/// beside a spectral phase. Files of versions 1 and 2 are read as version 3.
pub const CURRENT_OPM_FILE_VERSION: u32 = 3;
/// Key identifying a cached scalar detector metric: `(analyzer_id, node_id, metric_name)`.
pub type MetricStoreKey = (Uuid, Uuid, String);
/// Map for storing analyzer-specific scalar detector metrics.
pub type MetricStore = HashMap<MetricStoreKey, f64>;
/// Map for storing analyzer-specific vector detector metrics (e.g., per-ray OPDs).
pub type VectorMetricStore = HashMap<MetricStoreKey, Vec<f64>>;

/// The main structure of an OPOSSUM model.
///
/// It contains the [`NodeGroup`] representing the optical model, a list of analyzers,
/// optional pump scenarios, embedded materials, and an optional optimization configuration.
#[derive(Debug, Serialize, Deserialize, Clone, JsonSchema)]
#[schemars(title = "OPOSSUM Model Document v3", deny_unknown_fields)]
pub struct OpmDocument {
    /// File format version. MUST be `3` for this specification.
    pub(crate) opm_file_version: u32,
    #[serde(default)]
    pub(crate) scenery: NodeGroup,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub(crate) analyzers: IndexMap<Uuid, AnalyzerInfo>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub(crate) pump_scenarios: IndexMap<Uuid, PumpScenario>,
    /// Nodes marked as amplifier candidates, independent of any [`PumpScenario`].
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) amplifier_nodes: BTreeSet<Uuid>,
    /// The medium the setup is aligned in, which the positioning run sends the optical axis
    /// through (see [`OpmDocument::positioning_config`]).
    #[serde(
        default = "default_ambient_material",
        skip_serializing_if = "is_default_vacuum"
    )]
    pub(crate) ambient_material: AssetRef<Material>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub(crate) embedded_materials: IndexMap<Uuid, Material>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) optimization_config: Option<OptimizationConfig>,
    #[serde(skip)]
    metric_store: MetricStore,
    #[serde(skip)]
    vector_metric_store: VectorMetricStore,
    #[serde(skip)]
    known_inversions: inversion::KnownInversions,
}
impl Default for OpmDocument {
    fn default() -> Self {
        Self {
            opm_file_version: CURRENT_OPM_FILE_VERSION,
            scenery: NodeGroup::default(),
            analyzers: IndexMap::default(),
            pump_scenarios: IndexMap::default(),
            amplifier_nodes: BTreeSet::default(),
            ambient_material: default_ambient_material(),
            embedded_materials: IndexMap::default(),
            optimization_config: None,
            metric_store: HashMap::new(),
            vector_metric_store: HashMap::new(),
            known_inversions: inversion::KnownInversions::default(),
        }
    }
}
impl OpmDocument {
    /// Creates a new [`OpmDocument`] from the given root [`NodeGroup`].
    #[must_use]
    pub fn new(scenery: NodeGroup) -> Self {
        Self {
            scenery,
            ..Default::default()
        }
    }
    /// Returns a reference to the scenery of this [`OpmDocument`].
    #[must_use]
    pub const fn scenery(&self) -> &NodeGroup {
        &self.scenery
    }
    /// Returns a mutable reference to the scenery of this [`OpmDocument`].
    pub const fn scenery_mut(&mut self) -> &mut NodeGroup {
        &mut self.scenery
    }
    /// Returns the schema file version of this [`OpmDocument`].
    #[must_use]
    pub const fn opm_file_version(&self) -> u32 {
        self.opm_file_version
    }
    /// Returns the medium the setup is aligned in (see [`OpmDocument::positioning_config`]).
    ///
    /// # Errors
    ///
    /// This function returns an error if the medium is named by an id that was not resolved
    /// against the materials the file embeds.
    pub fn ambient_material(&self) -> OpmResult<&Material> {
        self.ambient_material.as_inline().ok_or_else(|| {
            OpossumError::OpmDocument("the ambient medium of the setup is not resolved".into())
        })
    }
    /// Sets the medium the setup is aligned in, which the optical axis is sent through when the
    /// model is placed (see [`OpmDocument::positioning_config`]).
    ///
    /// # Arguments
    ///
    /// - `material`: the ambient medium
    pub fn set_ambient_material(&mut self, material: Material) {
        self.ambient_material = AssetRef::Inline(material);
    }
    /// Returns a reference to the embedded materials map of this [`OpmDocument`].
    #[must_use]
    pub const fn embedded_materials(&self) -> &IndexMap<Uuid, Material> {
        &self.embedded_materials
    }
    /// Returns a cloned map of all analyzers registered in this [`OpmDocument`].
    #[must_use]
    pub fn analyzers(&self) -> IndexMap<Uuid, AnalyzerInfo> {
        self.analyzers.clone()
    }
    /// Returns a mutable reference to the analyzers map of this [`OpmDocument`].
    pub const fn analyzers_mut(&mut self) -> &mut IndexMap<Uuid, AnalyzerInfo> {
        &mut self.analyzers
    }
    /// Returns a mutable reference to the analyzer with the given [`Uuid`].
    ///
    /// If an analyzer with the given [`Uuid`] is not found, `None` is returned.
    #[must_use]
    pub fn analyzer_mut(&mut self, id: Uuid) -> Option<&mut AnalyzerInfo> {
        self.analyzers.get_mut(&id)
    }
    /// Returns a cloned [`AnalyzerInfo`] with the given [`Uuid`] from this [`OpmDocument`].
    ///
    /// # Errors
    ///
    /// Returns an error if no [`AnalyzerInfo`] with the given [`Uuid`] exists.
    pub fn analyzer(&self, id: Uuid) -> OpmResult<AnalyzerInfo> {
        self.analyzers.get(&id).map_or_else(
            || {
                Err(OpossumError::OpmDocument(
                    "Analyzer with given Uuid not found.".into(),
                ))
            },
            |analyzer_info| Ok(analyzer_info.clone()),
        )
    }
    /// Adds an analyzer without a GUI position to this [`OpmDocument`] and returns its new [`Uuid`].
    pub fn add_analyzer(&mut self, analyzer_type: AnalyzerType) -> Uuid {
        let id = Uuid::new_v4();
        let analyzer_info = AnalyzerInfo::new_without_position(analyzer_type);
        self.analyzers.insert(id, analyzer_info);
        id
    }
    /// Adds an analyzer with an optional GUI position to this [`OpmDocument`] and returns its new [`Uuid`].
    pub fn add_analyzer_with_position(
        &mut self,
        analyzer_type: AnalyzerType,
        gui_position: Option<(f64, f64)>,
    ) -> Uuid {
        let id = Uuid::new_v4();
        let mut analyzer_info = AnalyzerInfo::new_without_position(analyzer_type);
        if let Some((x, y)) = gui_position {
            analyzer_info.set_gui_position_tuple(Some((x, y)));
        }
        self.analyzers.insert(id, analyzer_info);
        id
    }
    /// Removes the analyzer with the given [`Uuid`] from this [`OpmDocument`].
    ///
    /// # Errors
    ///
    /// Returns an error if no analyzer with the given [`Uuid`] was found.
    pub fn remove_analyzer(&mut self, id: Uuid) -> OpmResult<()> {
        if self.analyzers.shift_remove(&id).is_some() {
            Ok(())
        } else {
            Err(OpossumError::OpmDocument(
                "Analyzer with given Uuid not found".into(),
            ))
        }
    }
    /// Re-inserts a previously removed analyzer under its original [`Uuid`].
    ///
    /// Unlike [`add_analyzer_with_position`](Self::add_analyzer_with_position), this does not mint a new ID—
    /// it restores an analyzer to the exact identity it had before (e.g., for undo/redo).
    pub fn insert_analyzer(&mut self, id: Uuid, info: AnalyzerInfo) {
        self.analyzers.insert(id, info);
    }
    /// Returns all [`PumpScenario`]s of this [`OpmDocument`].
    #[must_use]
    pub const fn pump_scenarios(&self) -> &IndexMap<Uuid, PumpScenario> {
        &self.pump_scenarios
    }
    /// Returns a reference to the [`PumpScenario`] with the given [`Uuid`], if present.
    #[must_use]
    pub fn pump_scenario(&self, id: Uuid) -> Option<&PumpScenario> {
        self.pump_scenarios.get(&id)
    }
    /// Returns a mutable reference to the [`PumpScenario`] with the given [`Uuid`], if present.
    pub fn pump_scenario_mut(&mut self, id: Uuid) -> Option<&mut PumpScenario> {
        self.pump_scenarios.get_mut(&id)
    }
    /// Adds a new, empty [`PumpScenario`] with the given name and returns its newly generated [`Uuid`].
    pub fn add_pump_scenario(&mut self, name: &str) -> Uuid {
        let id = Uuid::new_v4();
        self.pump_scenarios.insert(id, PumpScenario::new(name));
        id
    }
    /// Re-inserts a [`PumpScenario`] under a given [`Uuid`].
    pub fn insert_pump_scenario(&mut self, id: Uuid, scenario: PumpScenario) {
        self.pump_scenarios.insert(id, scenario);
    }
    /// Removes the [`PumpScenario`] with the given [`Uuid`] from this [`OpmDocument`].
    ///
    /// Every analyzer configured to run in that scenario automatically stops referencing it.
    pub fn remove_pump_scenario(&mut self, id: Uuid) -> Option<PumpScenario> {
        let removed = self.pump_scenarios.shift_remove(&id)?;
        for analyzer in self.analyzers.values_mut() {
            analyzer.remove_pump_scenario(id);
        }
        Some(removed)
    }
    /// Drops entries referencing deleted nodes from every [`PumpScenario`] in this [`OpmDocument`].
    pub fn prune_pump_scenarios(&mut self) {
        for scenario in self.pump_scenarios.values_mut() {
            scenario.prune(&self.scenery);
        }
    }
    /// Returns the set of node [`Uuid`]s marked as amplifier candidates in this [`OpmDocument`].
    #[must_use]
    pub const fn amplifier_nodes(&self) -> &BTreeSet<Uuid> {
        &self.amplifier_nodes
    }
    /// Returns whether the node with the given [`Uuid`] is marked as an amplifier candidate.
    #[must_use]
    pub fn is_amplifier_node(&self, id: Uuid) -> bool {
        self.amplifier_nodes.contains(&id)
    }
    /// Marks or unmarks the node with the given [`Uuid`] as an amplifier candidate.
    ///
    /// Unmarking a node strips its gain model entry from every [`PumpScenario`].
    pub fn set_is_amplifier_node(&mut self, id: Uuid, is_amplifier: bool) {
        if is_amplifier {
            self.amplifier_nodes.insert(id);
        } else {
            self.amplifier_nodes.remove(&id);
            for scenario in self.pump_scenarios.values_mut() {
                scenario.set_gain_model(id, GainModel::None);
            }
        }
    }
    /// Drops entries referencing deleted nodes from the amplifier candidate set.
    pub fn prune_amplifier_nodes(&mut self) {
        let scenery = &self.scenery;
        self.amplifier_nodes.retain(|id| scenery.exists(*id));
    }
    /// Replaces the entire amplifier candidate set at once (e.g., for undo/redo) without modifying scenarios.
    pub fn set_amplifier_nodes(&mut self, nodes: BTreeSet<Uuid>) {
        self.amplifier_nodes = nodes;
    }
    /// Returns the cached scalar metrics collected during the last [`analyze_headless`](Self::analyze_headless) run.
    #[must_use]
    pub const fn metric_store(&self) -> &MetricStore {
        &self.metric_store
    }
    /// Returns the cached vector metrics (e.g., per-ray OPDs) collected during the last [`analyze_headless`](Self::analyze_headless) run.
    #[must_use]
    pub const fn vector_metric_store(&self) -> &VectorMetricStore {
        &self.vector_metric_store
    }
    /// Returns the optimization configuration of this [`OpmDocument`], if set.
    #[must_use]
    pub const fn optimization_config(&self) -> Option<&OptimizationConfig> {
        self.optimization_config.as_ref()
    }
    /// Sets or clears the optimization configuration of this [`OpmDocument`].
    pub fn set_optimization_config(&mut self, config: Option<OptimizationConfig>) {
        self.optimization_config = config;
    }
}

/// Generates the canonical JSON Schema (Draft-07) for `OpmDocument` as a pretty-printed string.
///
/// It describes the current file version ([`CURRENT_OPM_FILE_VERSION`]). The schemas of older
/// versions are kept as they were published, so the code only generates the current one.
///
/// # Errors
/// Returns a `serde_json::Error` if the generated schema cannot be serialized.
pub fn generate_opm_schema_json() -> Result<String, serde_json::Error> {
    let mut settings = SchemaSettings::draft07();
    settings.inline_subschemas = false;

    let generator = settings.into_generator();
    let mut root_schema = generator.into_root_schema_for::<OpmDocument>();

    // Attach a canonical URI identifier directly to the root schema object
    let version = CURRENT_OPM_FILE_VERSION;
    root_schema.insert(
        "$id".to_owned(),
        Value::String(format!(
            "https://opossum-labs.github.io/opossum/spec/v{version}/opm_v{version}.schema.json"
        )),
    );

    // Remove dynamically generated defaults (which contain random v4 UUIDs)
    if let Some(scenery) = root_schema
        .pointer_mut("/properties/scenery")
        .and_then(Value::as_object_mut)
    {
        scenery.remove("default");
    }
    if let Some(graph) = root_schema
        .pointer_mut("/definitions/OpticNode/properties/graph")
        .and_then(Value::as_object_mut)
    {
        graph.remove("default");
    }

    serde_json::to_string_pretty(&root_schema)
}
