//! Unified, serializable document-level mutation delta (`DocumentDelta`) and execution
//! dispatcher on [`OpmDocument`].
//!
//! Every user-initiated mutation to an [`OpmDocument`] can be represented as a forward-oriented
//! [`DocumentDelta`]. [`OpmDocument::apply_delta`] executes a delta in either
//! [`DeltaDirection::Undo`] or [`DeltaDirection::Redo`] and returns the updated delta for the
//! opposite stack.

use std::collections::{BTreeSet, HashMap};

use nalgebra::Point2;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    analyzers::AnalyzerType,
    core_optics::{NodeAttr, OpticRef, node_attr::NodePositioning},
    error::{OpmResult, OpossumError},
    gain::PumpScenario,
    material::Material,
    nodes::{GraphDelta, NodeGroup},
    opm_document::{
        OpmDocument,
        optimization::ParameterAddress,
        relocation::{map_port, reconnect_all, relocate_nodes_in_document, remove_relocated_nodes},
    },
    prelude::{PortType, Proptype},
    types::api_types::{
        AnalyzerItemDto, ConnectInfo, MoveNodesRequest, PositioningRequest, PumpScenarioItemDto,
        UpdateNodeRequest,
    },
};

/// Direction in which a [`DocumentDelta`] is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum DeltaDirection {
    /// Revert the forward mutation represented by the delta.
    Undo,
    /// Re-apply the forward mutation represented by the delta.
    Redo,
}

/// A port-map-only export (no live connection at this level) rerouted through a group during a
/// group conversion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReroutedMapping {
    /// Parent group's external port name (constant across undo/redo).
    pub external_name: String,
    /// Whether this mapping is an input or output port.
    pub port_type: PortType,
    /// The member node's original UUID.
    pub member_id: Uuid,
    /// The member node's internal port name.
    pub member_port: String,
    /// The group's own external port name for the same port.
    pub group_internal_name: String,
}

/// Captured state for converting flat members into a [`NodeGroup`] (`InsertGroup`) or dissolving
/// a [`NodeGroup`] back into flat members (`ExtractGroup`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupConversion {
    /// The group both `group` and its flat `member_ids` attach to or detach from.
    pub parent_group_id: Uuid,
    /// The group node itself.
    pub group: OpticRef,
    /// The group's direct members, as flat node UUIDs in `parent_group_id`.
    pub member_ids: Vec<Uuid>,
    /// Connections to `group`'s own exposed ports.
    pub external_connections: Vec<ConnectInfo>,
    /// Connections to a member's own port.
    pub restore_connections: Vec<ConnectInfo>,
    /// Port-map-only exports rerouted through the group instead of a live edge.
    pub rerouted_mappings: Vec<ReroutedMapping>,
    /// Extra groups beyond `parent_group_id` whose port map a reroute touched.
    pub affected_groups: Vec<Uuid>,
}

/// Unified, serializable forward mutation record for an [`OpmDocument`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DocumentDelta {
    /// A topological graph mutation represented by [`GraphDelta`].
    Graph(Box<GraphDelta>),
    /// Standard node attribute update (`old` -> `new`).
    PatchNode {
        /// Target node UUID.
        uuid: Uuid,
        /// Owning group UUID.
        parent_group_id: Uuid,
        /// Previous values for the patched fields.
        old: Box<UpdateNodeRequest>,
        /// New values for the patched fields.
        new: Box<UpdateNodeRequest>,
    },
    /// Custom property update on a node (`old` -> `new`).
    PatchProperty {
        /// Target node UUID.
        uuid: Uuid,
        /// Owning group UUID.
        parent_group_id: Uuid,
        /// Property key.
        prop_name: String,
        /// Previous property value.
        old: Box<Proptype>,
        /// New property value.
        new: Box<Proptype>,
    },
    /// An analyzer was added to the document.
    AnalyzerAdded(Box<AnalyzerItemDto>),
    /// An analyzer was removed from the document.
    AnalyzerRemoved(Box<AnalyzerItemDto>),
    /// An analyzer's configuration was updated (`old` -> `new`).
    PatchAnalyzer {
        /// Analyzer UUID.
        id: Uuid,
        /// Previous analyzer configuration.
        old: Box<AnalyzerType>,
        /// New analyzer configuration.
        new: Box<AnalyzerType>,
    },
    /// An analyzer was repositioned on the canvas (`old_pos` -> `new_pos`).
    RepositionAnalyzer {
        /// Analyzer UUID.
        id: Uuid,
        /// Previous canvas position.
        old_pos: (f64, f64),
        /// New canvas position.
        new_pos: (f64, f64),
    },
    /// An analyzer was renamed (`old` -> `new`).
    PatchAnalyzerName {
        /// Analyzer UUID.
        id: Uuid,
        /// Previous name.
        old: String,
        /// New name.
        new: String,
    },
    /// A pump scenario was added to the document.
    PumpScenarioAdded(PumpScenarioItemDto),
    /// A pump scenario was removed from the document.
    PumpScenarioRemoved(PumpScenarioItemDto),
    /// A pump scenario was updated (`old` -> `new`).
    PatchPumpScenario {
        /// Pump scenario UUID.
        id: Uuid,
        /// Previous pump scenario state.
        old: PumpScenario,
        /// New pump scenario state.
        new: PumpScenario,
    },
    /// An analyzer's pump-scenario selection was updated (`old` -> `new`).
    PatchAnalyzerPumpScenarios {
        /// Analyzer UUID.
        id: Uuid,
        /// Previous selected scenario UUIDs.
        old: Vec<Uuid>,
        /// New selected scenario UUIDs.
        new: Vec<Uuid>,
    },
    /// The document-wide amplifier-candidate set was replaced (`old` -> `new`).
    PatchAmplifierNodes {
        /// Previous candidate UUIDs.
        old: BTreeSet<Uuid>,
        /// New candidate UUIDs.
        new: BTreeSet<Uuid>,
    },
    /// The ambient alignment medium was replaced (`old` -> `new`).
    PatchAmbientMaterial {
        /// Previous ambient material.
        old: Box<Material>,
        /// New ambient material.
        new: Box<Material>,
    },
    /// Nodes were moved between two groups (`request.source_group_id` -> `request.target_group_id`).
    MoveNodes {
        /// Forward move request.
        request: MoveNodesRequest,
        /// Extra groups beyond source/target whose port map a reroute touched.
        affected_groups: Vec<Uuid>,
        /// Stable outer tab UUID to focus on undo/redo.
        focus_group_id: Uuid,
    },
    /// Flat members were grouped into a [`NodeGroup`].
    InsertGroup(Box<GroupConversion>),
    /// A [`NodeGroup`] was dissolved back into flat members.
    ExtractGroup(Box<GroupConversion>),
    /// An optimization run updated tunable model parameters (`addr -> (old, new)`).
    ApplyOptimization {
        /// Mapping from parameter address to `(old_value, new_value)`.
        parameter_diff: HashMap<ParameterAddress, (f64, f64)>,
    },
    /// Ordered sequence of sub-deltas applied chronologically on redo and reversed on undo.
    Batch(Vec<Self>),
}

impl DocumentDelta {
    /// Return the nodes whose amplification this delta may change when applied forward.
    ///
    /// A property of a node changes its medium (material, thickness, outline), and a patched pump
    /// scenario changes the operating point of every node whose configuration differs between the
    /// old and the new scenario. A batch touches what its parts touch. Other deltas leave what an
    /// amplifier builds its inversion from unchanged.
    fn amplifiers_touched(&self) -> BTreeSet<Uuid> {
        match self {
            Self::PatchProperty { uuid, .. } => BTreeSet::from([*uuid]),
            Self::PatchPumpScenario { old, new, .. } => new
                .amplifiers()
                .chain(old.amplifiers())
                .filter(|(id, _)| old.config(*id) != new.config(*id))
                .map(|(id, _)| id)
                .collect(),
            Self::Batch(deltas) => deltas.iter().flat_map(Self::amplifiers_touched).collect(),
            _ => BTreeSet::new(),
        }
    }
    /// Collapses a list of deltas into a single [`DocumentDelta`], returning `None` if empty.
    #[must_use]
    pub fn from_vec(mut deltas: Vec<Self>) -> Option<Self> {
        match deltas.len() {
            0 => None,
            1 => deltas.pop(),
            _ => Some(Self::Batch(deltas)),
        }
    }

    /// Returns `true` if applying this delta involves multi-step or structural mutations that
    /// benefit from a whole-document rollback backup on failure.
    #[must_use]
    pub const fn needs_rollback(&self) -> bool {
        match self {
            Self::PatchNode { .. }
            | Self::PatchProperty { .. }
            | Self::AnalyzerAdded(_)
            | Self::AnalyzerRemoved(_)
            | Self::PatchAnalyzer { .. }
            | Self::RepositionAnalyzer { .. }
            | Self::PatchAnalyzerName { .. }
            | Self::PumpScenarioAdded(_)
            | Self::PumpScenarioRemoved(_)
            | Self::PatchPumpScenario { .. }
            | Self::PatchAnalyzerPumpScenarios { .. }
            | Self::PatchAmplifierNodes { .. }
            | Self::PatchAmbientMaterial { .. }
            | Self::ApplyOptimization { .. } => false,
            Self::Graph(_)
            | Self::MoveNodes { .. }
            | Self::InsertGroup(_)
            | Self::ExtractGroup(_)
            | Self::Batch(_) => true,
        }
    }

    /// Serializes this delta to RON (losslessly preserving `f64::INFINITY` / `NaN` values).
    ///
    /// # Errors
    ///
    /// Returns an error if RON serialization fails.
    pub fn to_ron(&self) -> Result<String, ron::Error> {
        ron::to_string(self)
    }

    /// Deserializes a delta from a RON string.
    ///
    /// # Errors
    ///
    /// Returns an error if RON deserialization fails.
    pub fn from_ron(s: &str) -> Result<Self, ron::de::SpannedError> {
        ron::from_str(s)
    }
}

/// Applies `new`'s populated fields to `node_attr`.
///
/// Switching to automatic positioning drops the anchor of an absolute position; an anchor sent
/// along is stored only where it differs from the node's own orientation.
pub fn apply_node_request(node_attr: &mut NodeAttr, new: &UpdateNodeRequest) {
    if let Some(name) = &new.name {
        node_attr.set_name(name);
    }
    if let Some(positioning_req) = &new.positioning {
        let domain_positioning = match positioning_req {
            PositioningRequest::Absolute(iso) => NodePositioning::Absolute(*iso),
            PositioningRequest::Automatic => {
                node_attr.set_placing_pass_inverted(None);
                NodePositioning::Automatic(None)
            }
        };
        node_attr.set_positioning(domain_positioning);
    }
    if let Some(anchor_inverted) = new.anchor_inverted {
        let differs = anchor_inverted != node_attr.inverted();
        node_attr.set_placing_pass_inverted(differs.then_some(anchor_inverted));
    }
    if let Some(align_opt) = new.alignment {
        node_attr.set_alignment_option(align_opt);
    }
    if let Some(gui_pos_opt) = new.gui_position {
        node_attr.set_gui_position(gui_pos_opt.map(|(x, y)| Point2::new(x, y)));
    }
}

/// Builds the [`UpdateNodeRequest`] capturing `node_attr`'s current values for the fields that
/// `new` is about to change.
#[must_use]
pub fn capture_old_node_request(
    node_attr: &NodeAttr,
    new: &UpdateNodeRequest,
) -> UpdateNodeRequest {
    UpdateNodeRequest {
        name: new.name.as_ref().map(|_| node_attr.name().to_string()),
        // Inverting is undone through its graph delta (see `patch_node`), not by this patch.
        inverted: None,
        positioning: new
            .positioning
            .as_ref()
            .map(|_| match node_attr.positioning() {
                NodePositioning::Absolute(iso) => PositioningRequest::Absolute(*iso),
                NodePositioning::Automatic(_) => PositioningRequest::Automatic,
            }),
        // Switching to automatic drops the anchor, so a change of the positioning records it too.
        anchor_inverted: (new.positioning.is_some() || new.anchor_inverted.is_some())
            .then(|| node_attr.anchor_inverted()),
        alignment: new.alignment.map(|_| *node_attr.alignment()),
        gui_position: new
            .gui_position
            .map(|_| node_attr.gui_position().map(|p| (p.x, p.y))),
    }
}

impl OpmDocument {
    /// Applies a [`DocumentDelta`] in the given [`DeltaDirection`] (`Undo` or `Redo`) and returns
    /// the updated [`DocumentDelta`] for the opposite history stack.
    ///
    /// Also refreshes all `NodeReference` port copies after applying the delta.
    ///
    /// # Errors
    ///
    /// Returns an error if any referenced node, group, analyzer, pump scenario, or parameter cannot
    /// be resolved or updated.
    pub fn apply_delta(
        &mut self,
        delta: &DocumentDelta,
        direction: DeltaDirection,
    ) -> OpmResult<DocumentDelta> {
        let updated = self.apply_delta_inner(delta, direction)?;
        if direction == DeltaDirection::Redo
            && let Err(error) = self.check_amplifiers(&delta.amplifiers_touched())
        {
            // An edit that leaves an amplifier unable to build its inversion is taken back whole.
            self.apply_delta_inner(delta, DeltaDirection::Undo)?;
            self.scenery_mut().graph_mut().refresh_reference_ports()?;
            return Err(error);
        }
        self.scenery_mut().graph_mut().refresh_reference_ports()?;
        Ok(updated)
    }

    /// Check that every pump scenario can run the given nodes: each gain model a scenario sets for
    /// one of them builds its inversion in the node's medium.
    ///
    /// This is where an edit that makes an amplifier invalid is refused while it is made, rather
    /// than first when it is analyzed: a material without spectroscopic data, or a crystal made so
    /// thin that the requested gain would need more excited ions than it holds. Nodes no scenario
    /// amplifies, and nodes no longer in the model, are skipped.
    ///
    /// # Errors
    ///
    /// This function returns the first error a gain model reports, naming the node and the model.
    fn check_amplifiers(&mut self, nodes: &BTreeSet<Uuid>) -> OpmResult<()> {
        if nodes.is_empty() {
            return Ok(());
        }
        let configs: Vec<_> = self
            .pump_scenarios
            .values()
            .flat_map(PumpScenario::amplifiers)
            .filter(|(id, config)| nodes.contains(id) && config.gain_model().is_active())
            .collect();
        for (id, config) in configs {
            if self.scenery().exists(id) {
                self.scenery_mut()
                    .with_node_mut(id, |node| node.prepare_medium(&config))??;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn apply_delta_inner(
        &mut self,
        delta: &DocumentDelta,
        direction: DeltaDirection,
    ) -> OpmResult<DocumentDelta> {
        match delta {
            DocumentDelta::Graph(graph_delta) => match direction {
                DeltaDirection::Undo => {
                    self.scenery_mut().apply_undo(graph_delta)?;
                    Ok(DocumentDelta::Graph(graph_delta.clone()))
                }
                DeltaDirection::Redo => {
                    let fresh = self.scenery_mut().apply_redo(graph_delta)?;
                    Ok(DocumentDelta::Graph(Box::new(fresh)))
                }
            },
            DocumentDelta::PatchNode { uuid, old, new, .. } => {
                let req = match direction {
                    DeltaDirection::Undo => old,
                    DeltaDirection::Redo => new,
                };
                self.scenery_mut()
                    .with_node_attr_mut(*uuid, |attr| apply_node_request(attr, req))?;
                Ok(delta.clone())
            }
            DocumentDelta::PatchProperty {
                uuid,
                prop_name,
                old,
                new,
                ..
            } => {
                let val = match direction {
                    DeltaDirection::Undo => old,
                    DeltaDirection::Redo => new,
                };
                self.scenery_mut().with_node_attr_mut(*uuid, |attr| {
                    attr.set_property(prop_name, (**val).clone())
                })??;
                Ok(delta.clone())
            }
            DocumentDelta::AnalyzerAdded(item) => {
                match direction {
                    DeltaDirection::Undo => self.remove_analyzer(item.id)?,
                    DeltaDirection::Redo => self.insert_analyzer(item.id, item.info.clone()),
                }
                Ok(delta.clone())
            }
            DocumentDelta::AnalyzerRemoved(item) => {
                match direction {
                    DeltaDirection::Undo => self.insert_analyzer(item.id, item.info.clone()),
                    DeltaDirection::Redo => self.remove_analyzer(item.id)?,
                }
                Ok(delta.clone())
            }
            DocumentDelta::PatchAnalyzer { id, old, new } => {
                let analyzer_type = match direction {
                    DeltaDirection::Undo => old,
                    DeltaDirection::Redo => new,
                };
                let info = self.analyzer_mut(*id).ok_or_else(|| {
                    OpossumError::OpmDocument("UUID not found in analyzers".into())
                })?;
                info.set_analyzer_type(analyzer_type);
                Ok(delta.clone())
            }
            DocumentDelta::RepositionAnalyzer {
                id,
                old_pos,
                new_pos,
            } => {
                let pos = match direction {
                    DeltaDirection::Undo => old_pos,
                    DeltaDirection::Redo => new_pos,
                };
                let info = self.analyzer_mut(*id).ok_or_else(|| {
                    OpossumError::OpmDocument("UUID not found in analyzers".into())
                })?;
                info.set_gui_position(Some(Point2::new(pos.0, pos.1)));
                Ok(delta.clone())
            }
            DocumentDelta::PatchAnalyzerName { id, old, new } => {
                let name = match direction {
                    DeltaDirection::Undo => old,
                    DeltaDirection::Redo => new,
                };
                let info = self.analyzer_mut(*id).ok_or_else(|| {
                    OpossumError::OpmDocument("UUID not found in analyzers".into())
                })?;
                info.set_name_str(name);
                Ok(delta.clone())
            }
            DocumentDelta::PumpScenarioAdded(item) => {
                match direction {
                    DeltaDirection::Undo => {
                        self.remove_pump_scenario(item.id).ok_or_else(|| {
                            OpossumError::OpmDocument("UUID not found in pump scenarios".into())
                        })?;
                    }
                    DeltaDirection::Redo => {
                        self.insert_pump_scenario(item.id, item.scenario.clone());
                    }
                }
                Ok(delta.clone())
            }
            DocumentDelta::PumpScenarioRemoved(item) => {
                match direction {
                    DeltaDirection::Undo => {
                        self.insert_pump_scenario(item.id, item.scenario.clone());
                    }
                    DeltaDirection::Redo => {
                        self.remove_pump_scenario(item.id).ok_or_else(|| {
                            OpossumError::OpmDocument("UUID not found in pump scenarios".into())
                        })?;
                    }
                }
                Ok(delta.clone())
            }
            DocumentDelta::PatchPumpScenario { id, old, new } => {
                let replacement = match direction {
                    DeltaDirection::Undo => old,
                    DeltaDirection::Redo => new,
                };
                let scenario = self.pump_scenario_mut(*id).ok_or_else(|| {
                    OpossumError::OpmDocument("UUID not found in pump scenarios".into())
                })?;
                *scenario = replacement.clone();
                Ok(delta.clone())
            }
            DocumentDelta::PatchAnalyzerPumpScenarios { id, old, new } => {
                let scenarios = match direction {
                    DeltaDirection::Undo => old,
                    DeltaDirection::Redo => new,
                };
                let info = self.analyzer_mut(*id).ok_or_else(|| {
                    OpossumError::OpmDocument("UUID not found in analyzers".into())
                })?;
                info.set_pump_scenarios(scenarios.clone());
                Ok(delta.clone())
            }
            DocumentDelta::PatchAmplifierNodes { old, new } => {
                let nodes = match direction {
                    DeltaDirection::Undo => old,
                    DeltaDirection::Redo => new,
                };
                self.set_amplifier_nodes(nodes.clone());
                Ok(delta.clone())
            }
            DocumentDelta::PatchAmbientMaterial { old, new } => {
                let material = match direction {
                    DeltaDirection::Undo => old,
                    DeltaDirection::Redo => new,
                };
                self.set_ambient_material((**material).clone());
                Ok(delta.clone())
            }
            DocumentDelta::MoveNodes { request, .. } => {
                let (from, to) = match direction {
                    DeltaDirection::Undo => (request.target_group_id, request.source_group_id),
                    DeltaDirection::Redo => (request.source_group_id, request.target_group_id),
                };
                relocate_nodes_in_document(self, from, to, &request.nodes_to_move)?;
                Ok(delta.clone())
            }
            DocumentDelta::InsertGroup(conv) => {
                match direction {
                    DeltaDirection::Undo => self.extract_group(conv)?,
                    DeltaDirection::Redo => self.insert_group(conv)?,
                }
                Ok(delta.clone())
            }
            DocumentDelta::ExtractGroup(conv) => {
                match direction {
                    DeltaDirection::Undo => self.insert_group(conv)?,
                    DeltaDirection::Redo => self.extract_group(conv)?,
                }
                Ok(delta.clone())
            }
            DocumentDelta::ApplyOptimization { parameter_diff } => {
                for (addr, (old_val, new_val)) in parameter_diff {
                    let val = match direction {
                        DeltaDirection::Undo => *old_val,
                        DeltaDirection::Redo => *new_val,
                    };
                    self.set_parameter_value(addr, val)?;
                }
                self.finalize_parameter_update()?;
                Ok(delta.clone())
            }
            DocumentDelta::Batch(sub_deltas) => match direction {
                DeltaDirection::Undo => {
                    let mut updated = Vec::with_capacity(sub_deltas.len());
                    for sub in sub_deltas.iter().rev() {
                        updated.push(self.apply_delta_inner(sub, DeltaDirection::Undo)?);
                    }
                    updated.reverse();
                    Ok(DocumentDelta::Batch(updated))
                }
                DeltaDirection::Redo => {
                    let mut updated = Vec::with_capacity(sub_deltas.len());
                    for sub in sub_deltas {
                        updated.push(self.apply_delta_inner(sub, DeltaDirection::Redo)?);
                    }
                    Ok(DocumentDelta::Batch(updated))
                }
            },
        }
    }

    fn insert_group(&mut self, conv: &GroupConversion) -> OpmResult<()> {
        remove_relocated_nodes(self.scenery_mut(), conv.parent_group_id, &conv.member_ids)?;
        let group_id = conv.group.uuid();
        self.scenery_mut()
            .with_group_node_mut(conv.parent_group_id, |g| g.add_node_ref(conv.group.clone()))??;
        reconnect_all(self, conv.parent_group_id, &conv.external_connections)?;
        self.reroute_mappings(conv.parent_group_id, &conv.rerouted_mappings, |m| {
            (group_id, m.group_internal_name.as_str())
        })
    }

    fn extract_group(&mut self, conv: &GroupConversion) -> OpmResult<()> {
        let group_id = conv.group.uuid();
        remove_relocated_nodes(self.scenery_mut(), conv.parent_group_id, &[group_id])?;
        for member_id in &conv.member_ids {
            let member_ref = {
                let inner_group =
                    conv.group
                        .as_any()
                        .downcast_ref::<NodeGroup>()
                        .ok_or_else(|| {
                            OpossumError::Other("captured group node is not a NodeGroup".into())
                        })?;
                inner_group.node_recursive(*member_id)?.0
            };
            self.scenery_mut()
                .with_group_node_mut(conv.parent_group_id, |g| g.add_node_ref(member_ref))??;
        }
        reconnect_all(self, conv.parent_group_id, &conv.restore_connections)?;
        self.reroute_mappings(conv.parent_group_id, &conv.rerouted_mappings, |m| {
            (m.member_id, m.member_port.as_str())
        })
    }

    fn reroute_mappings(
        &mut self,
        parent_group_id: Uuid,
        mappings: &[ReroutedMapping],
        target: impl Fn(&ReroutedMapping) -> (Uuid, &str),
    ) -> OpmResult<()> {
        for m in mappings {
            let (target_id, target_port) = target(m);
            self.scenery_mut()
                .with_group_node_mut(parent_group_id, |g| {
                    map_port(g, m.port_type, target_id, target_port, &m.external_name)
                })??;
        }
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::energy::EnergyConfig,
        core_optics::node_attr::HasNodeAttr,
        nodes::{Dummy, create_node_ref},
    };

    #[test]
    fn delta_ron_roundtrip_preserves_infinity_and_variants() -> OpmResult<()> {
        let root_id = Uuid::new_v4();
        let node = create_node_ref("dummy")?;
        let node_id = node.uuid();
        let mut parameter_diff = HashMap::new();
        parameter_diff.insert(
            ParameterAddress::NodeProperty {
                node_id,
                property_name: "roc".to_string(),
            },
            (f64::INFINITY, 0.5),
        );

        let delta = DocumentDelta::Batch(vec![
            DocumentDelta::Graph(Box::new(GraphDelta::NodeAdded {
                group_id: root_id,
                node_id,
                node,
            })),
            DocumentDelta::PatchNode {
                uuid: node_id,
                parent_group_id: root_id,
                old: Box::new(UpdateNodeRequest {
                    name: Some("old".to_string()),
                    ..Default::default()
                }),
                new: Box::new(UpdateNodeRequest {
                    name: Some("new".to_string()),
                    ..Default::default()
                }),
            },
            DocumentDelta::ApplyOptimization { parameter_diff },
        ]);

        let ron = delta
            .to_ron()
            .map_err(|e| OpossumError::Other(e.to_string()))?;
        let decoded =
            DocumentDelta::from_ron(&ron).map_err(|e| OpossumError::Other(e.to_string()))?;

        let DocumentDelta::Batch(items) = decoded else {
            panic!("expected Batch");
        };
        assert_eq!(items.len(), 3);
        let DocumentDelta::ApplyOptimization { parameter_diff } = &items[2] else {
            panic!("expected ApplyOptimization");
        };
        let (old_val, new_val) = parameter_diff.values().next().unwrap();
        assert!(old_val.is_infinite());
        assert!((*new_val - 0.5).abs() < 1e-12);
        Ok(())
    }

    #[test]
    fn apply_delta_roundtrips_graph_node_patch_and_analyzer() -> OpmResult<()> {
        let mut doc = OpmDocument::default();
        let root_id = doc.scenery().node_attr().uuid();

        let dummy = create_node_ref("dummy")?;
        let dummy_id = dummy.uuid();
        let add_delta = DocumentDelta::Graph(Box::new(
            doc.scenery_mut().add_node_ref_with_delta(dummy)?.1,
        ));
        assert!(doc.scenery().exists(dummy_id));

        let patch_delta = DocumentDelta::PatchNode {
            uuid: dummy_id,
            parent_group_id: root_id,
            old: Box::new(UpdateNodeRequest {
                name: Some("Dummy".to_string()),
                ..Default::default()
            }),
            new: Box::new(UpdateNodeRequest {
                name: Some("Renamed".to_string()),
                ..Default::default()
            }),
        };
        doc.apply_delta(&patch_delta, DeltaDirection::Redo)?;
        assert_eq!(doc.scenery().node(dummy_id)?.node_attr().name(), "Renamed");

        let analyzer_id = doc.add_analyzer(AnalyzerType::Energy(EnergyConfig::default()));
        let analyzer_dto = AnalyzerItemDto {
            id: analyzer_id,
            info: doc.analyzer(analyzer_id)?,
        };
        let analyzer_delta = DocumentDelta::AnalyzerAdded(Box::new(analyzer_dto));

        let batch = DocumentDelta::Batch(vec![add_delta, patch_delta, analyzer_delta]);

        // Undo entire batch -> everything reverted
        let after_undo = doc.apply_delta(&batch, DeltaDirection::Undo)?;
        assert!(!doc.scenery().exists(dummy_id));
        assert!(doc.analyzer(analyzer_id).is_err());

        // Redo entire batch -> everything restored with new name
        let _ = doc.apply_delta(&after_undo, DeltaDirection::Redo)?;
        assert!(doc.scenery().exists(dummy_id));
        assert_eq!(doc.scenery().node(dummy_id)?.node_attr().name(), "Renamed");
        assert!(doc.analyzer(analyzer_id).is_ok());

        // Ensure Dummy type compiles cleanly in test scope
        let _ = Dummy::default();
        Ok(())
    }

    #[test]
    fn needs_rollback_classifies_atomic_and_multistep_deltas() {
        let single_patch = DocumentDelta::PatchNode {
            uuid: Uuid::new_v4(),
            parent_group_id: Uuid::new_v4(),
            old: Box::new(UpdateNodeRequest::default()),
            new: Box::new(UpdateNodeRequest::default()),
        };
        assert!(
            !single_patch.needs_rollback(),
            "a single-field patch can't leave a partial mutation"
        );
        assert!(
            DocumentDelta::Batch(vec![]).needs_rollback(),
            "a batch chains several fallible sub-steps, so it needs rollback"
        );
    }
}
