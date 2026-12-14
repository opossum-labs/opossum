//! GUI-facing change description (`DocumentChange`) and auto-focus target (`JumpTarget`)
//! projection for [`DocumentDelta`].

use std::collections::HashSet;

use opossum_core::{
    analyzers::AnalyzerType,
    core_optics::{OpticRef, node_attr::HasNodeAttr},
    nodes::{
        GraphDelta,
        node_group::optic_graph::delta::{GraphDeletionDelta, RemovedPortMapping},
    },
    opm_document::{
        OpmDocument,
        delta::{DeltaDirection, DocumentDelta, GroupConversion},
        optimization::ParameterAddress,
    },
    types::api_types::{
        ConnectInfo, DocumentChange, JumpTarget, NodeEditorPanel, NodeInfo, UpdateNodeRequest,
    },
};
use uuid::Uuid;

fn node_info(node: &OpticRef) -> NodeInfo {
    NodeInfo::from_analyzable(&**node, None)
}

/// Determines which node-editor sidebar panel (if any) `new`'s populated field(s) belong to.
#[must_use]
pub const fn panel_for_update(new: &UpdateNodeRequest) -> Option<NodeEditorPanel> {
    if new.alignment.is_some() {
        Some(NodeEditorPanel::Alignment)
    } else if new.positioning.is_some() || new.anchor_inverted.is_some() {
        Some(NodeEditorPanel::Positioning)
    } else if new.name.is_some() {
        Some(NodeEditorPanel::General)
    } else {
        None
    }
}

/// Projects `delta` (when applied in `direction`) into the GUI-facing [`DocumentChange`] list.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn describe_delta(
    delta: &DocumentDelta,
    direction: DeltaDirection,
    document: &OpmDocument,
) -> Vec<DocumentChange> {
    let is_undo = direction == DeltaDirection::Undo;
    match delta {
        DocumentDelta::Graph(graph_delta) => {
            dedup_against_full_refreshes(describe_graph_delta(graph_delta, is_undo, document))
        }
        DocumentDelta::PatchNode {
            uuid,
            parent_group_id,
            old,
            new,
        } => {
            let target = if is_undo { old } else { new };
            vec![DocumentChange::NodePatched {
                graph_id: *parent_group_id,
                uuid: *uuid,
                name: target.name.clone(),
                inverted: None,
                gui_position: target.gui_position,
            }]
        }
        DocumentDelta::PatchProperty {
            uuid,
            parent_group_id,
            ..
        } => vec![DocumentChange::NodeDetailsChanged {
            uuid: *uuid,
            graph_id: *parent_group_id,
        }],
        DocumentDelta::AnalyzerAdded(dto) => {
            if is_undo {
                vec![DocumentChange::AnalyzerRemoved { id: dto.id }]
            } else {
                vec![DocumentChange::AnalyzerAdded {
                    analyzer: dto.clone(),
                }]
            }
        }
        DocumentDelta::AnalyzerRemoved(dto) => {
            if is_undo {
                vec![DocumentChange::AnalyzerAdded {
                    analyzer: dto.clone(),
                }]
            } else {
                vec![DocumentChange::AnalyzerRemoved { id: dto.id }]
            }
        }
        DocumentDelta::PatchAnalyzer { id, .. }
        | DocumentDelta::PatchAnalyzerPumpScenarios { id, .. } => {
            vec![DocumentChange::AnalyzerChanged { id: *id }]
        }
        DocumentDelta::RepositionAnalyzer {
            id,
            old_pos,
            new_pos,
        } => {
            let gui_position = if is_undo { *old_pos } else { *new_pos };
            vec![DocumentChange::AnalyzerMoved {
                id: *id,
                gui_position,
            }]
        }
        DocumentDelta::PatchAnalyzerName { id, old, new } => {
            let name = if is_undo { old } else { new };
            vec![DocumentChange::AnalyzerRenamed {
                id: *id,
                name: name.clone(),
            }]
        }
        DocumentDelta::PumpScenarioAdded(dto) => {
            if is_undo {
                vec![DocumentChange::PumpScenarioRemoved { id: dto.id }]
            } else {
                vec![DocumentChange::PumpScenarioAdded {
                    scenario: dto.clone(),
                }]
            }
        }
        DocumentDelta::PumpScenarioRemoved(dto) => {
            if is_undo {
                vec![DocumentChange::PumpScenarioAdded {
                    scenario: dto.clone(),
                }]
            } else {
                vec![DocumentChange::PumpScenarioRemoved { id: dto.id }]
            }
        }
        DocumentDelta::PatchPumpScenario { id, .. } => {
            vec![DocumentChange::PumpScenarioChanged { id: *id }]
        }
        DocumentDelta::PatchAmplifierNodes { .. } => vec![DocumentChange::AmplifierNodesChanged],
        DocumentDelta::PatchAmbientMaterial { .. } => vec![DocumentChange::AmbientMaterialChanged],
        DocumentDelta::MoveNodes {
            request,
            affected_groups,
            ..
        } => refresh_changes(
            [request.source_group_id, request.target_group_id]
                .into_iter()
                .chain(affected_groups.iter().copied())
                .flat_map(|group_id| graphs_showing_ports_of(document, group_id)),
        ),
        DocumentDelta::InsertGroup(conv) => {
            let GroupConversion {
                parent_group_id,
                affected_groups,
                group,
                ..
            } = conv.as_ref();
            let dissolved = is_undo.then(|| group.uuid());
            describe_group_structure_change(parent_group_id, affected_groups, dissolved)
        }
        DocumentDelta::ExtractGroup(conv) => {
            let GroupConversion {
                parent_group_id,
                affected_groups,
                group,
                ..
            } = conv.as_ref();
            let dissolved = (!is_undo).then(|| group.uuid());
            describe_group_structure_change(parent_group_id, affected_groups, dissolved)
        }
        DocumentDelta::ApplyOptimization { parameter_diff } => {
            let mut graph_ids = HashSet::new();
            for addr in parameter_diff.keys() {
                match addr {
                    ParameterAddress::NodeProperty { node_id, .. }
                    | ParameterAddress::SurfaceCurvature { node_id, .. }
                    | ParameterAddress::NodeAlignment { node_id, .. } => {
                        if let Ok((_, parent_id)) = document.scenery().node_recursive(*node_id) {
                            graph_ids.insert(parent_id);
                        }
                    }
                    ParameterAddress::ConnectionDistance { src_id, .. } => {
                        if let Ok((_, parent_id)) = document.scenery().node_recursive(*src_id) {
                            graph_ids.insert(parent_id);
                        }
                    }
                }
            }
            if graph_ids.is_empty() {
                graph_ids.insert(document.scenery().node_attr().uuid());
            }
            refresh_changes(graph_ids)
        }
        DocumentDelta::Batch(sub_deltas) => {
            let mut changes = Vec::new();
            if is_undo {
                for sub in sub_deltas.iter().rev() {
                    changes.extend(describe_delta(sub, direction, document));
                }
            } else {
                for sub in sub_deltas {
                    changes.extend(describe_delta(sub, direction, document));
                }
            }
            dedup_against_full_refreshes(changes)
        }
    }
}

/// Computes where the GUI should focus after applying `delta` in `direction`.
#[must_use]
pub fn jump_target_for_delta(
    delta: &DocumentDelta,
    direction: DeltaDirection,
    root_id: Uuid,
) -> Option<JumpTarget> {
    let is_undo = direction == DeltaDirection::Undo;
    match delta {
        DocumentDelta::Graph(graph_delta) => {
            jump_target_for_graph_delta(graph_delta, is_undo, root_id)
        }
        DocumentDelta::PatchNode {
            uuid,
            parent_group_id,
            old,
            new,
        } => {
            let target = if is_undo { old } else { new };
            Some(JumpTarget {
                graph_id: *parent_group_id,
                node: Some(*uuid),
                panel: panel_for_update(target).or_else(|| panel_for_update(new)),
                source_port: None,
            })
        }
        DocumentDelta::PatchProperty {
            uuid,
            parent_group_id,
            ..
        } => Some(JumpTarget {
            graph_id: *parent_group_id,
            node: Some(*uuid),
            panel: Some(NodeEditorPanel::Properties),
            source_port: None,
        }),
        DocumentDelta::AnalyzerAdded(dto) | DocumentDelta::AnalyzerRemoved(dto) => {
            Some(JumpTarget::new_from_graph_and_node_id(root_id, dto.id))
        }
        DocumentDelta::PatchAnalyzer { id, old, new } => Some(JumpTarget {
            graph_id: root_id,
            node: Some(*id),
            panel: None,
            source_port: changed_source_port(old, new),
        }),
        DocumentDelta::RepositionAnalyzer { id, .. }
        | DocumentDelta::PatchAnalyzerName { id, .. } => {
            Some(JumpTarget::new_from_graph_and_node_id(root_id, *id))
        }
        DocumentDelta::MoveNodes { focus_group_id, .. } => {
            Some(JumpTarget::new_from_graph_id(*focus_group_id))
        }
        DocumentDelta::InsertGroup(conv) | DocumentDelta::ExtractGroup(conv) => {
            Some(JumpTarget::new_from_graph_id(conv.parent_group_id))
        }
        DocumentDelta::PumpScenarioAdded(_)
        | DocumentDelta::PumpScenarioRemoved(_)
        | DocumentDelta::PatchPumpScenario { .. }
        | DocumentDelta::PatchAnalyzerPumpScenarios { .. }
        | DocumentDelta::PatchAmplifierNodes { .. }
        | DocumentDelta::PatchAmbientMaterial { .. }
        | DocumentDelta::ApplyOptimization { .. } => None,
        DocumentDelta::Batch(sub_deltas) => sub_deltas
            .iter()
            .filter_map(|sub| jump_target_for_delta(sub, direction, root_id))
            .max_by_key(|target| {
                let has_detail = target.panel.is_some() || target.source_port.is_some();
                let priority = 2 * u8::from(has_detail) + u8::from(target.node.is_some());
                (priority, std::cmp::Reverse((target.graph_id, target.node)))
            }),
    }
}

fn describe_group_structure_change(
    parent_group_id: &Uuid,
    affected_groups: &[Uuid],
    dissolved_group: Option<Uuid>,
) -> Vec<DocumentChange> {
    let ids = std::iter::once(*parent_group_id)
        .chain(affected_groups.iter().copied())
        .filter(|graph_id| dissolved_group != Some(*graph_id));
    let mut changes = refresh_changes(ids);
    if let Some(graph_id) = dissolved_group {
        changes.push(DocumentChange::GraphClosed { graph_id });
    }
    changes
}

fn describe_graph_delta(
    delta: &GraphDelta,
    is_undo: bool,
    document: &OpmDocument,
) -> Vec<DocumentChange> {
    match delta {
        GraphDelta::NodeAdded {
            group_id,
            node_id,
            node,
        } => {
            if is_undo {
                vec![DocumentChange::NodeRemoved {
                    graph_id: *group_id,
                    uuid: *node_id,
                }]
            } else {
                vec![DocumentChange::NodeAdded {
                    graph_id: *group_id,
                    node: Box::new(node_info(node)),
                }]
            }
        }
        GraphDelta::NodeDeleted(deletion_delta) => {
            if is_undo {
                describe_restored_deletion(deletion_delta, document)
            } else {
                describe_reapplied_deletion(deletion_delta, document)
            }
        }
        GraphDelta::NodesConnected {
            group_id,
            connection,
            displaced_port_mappings,
        } => {
            let connect_info = ConnectInfo::from_connection_info(connection, false);
            let mut changes = if is_undo {
                vec![DocumentChange::EdgeRemoved {
                    graph_id: *group_id,
                    connect_info,
                }]
            } else {
                vec![DocumentChange::EdgeAdded {
                    graph_id: *group_id,
                    connect_info,
                }]
            };

            for mapping in displaced_port_mappings {
                changes.push(DocumentChange::GraphNeedsRefresh {
                    graph_id: mapping.group_id,
                });
            }
            changes
        }
        GraphDelta::NodesDisconnected {
            group_id,
            connection,
        } => {
            let connect_info = ConnectInfo::from_connection_info(connection, false);
            if is_undo {
                vec![DocumentChange::EdgeAdded {
                    graph_id: *group_id,
                    connect_info,
                }]
            } else {
                vec![DocumentChange::EdgeRemoved {
                    graph_id: *group_id,
                    connect_info,
                }]
            }
        }
        GraphDelta::ConnectionDistanceChanged { group_id, .. } => {
            vec![DocumentChange::GraphNeedsRefresh {
                graph_id: *group_id,
            }]
        }
        GraphDelta::NodeInverted {
            group_id,
            node_id,
            inverted,
            ..
        } => vec![DocumentChange::NodePatched {
            graph_id: *group_id,
            uuid: *node_id,
            name: None,
            inverted: Some(*inverted != is_undo),
            gui_position: None,
        }],
        GraphDelta::PortMapped(mapping) | GraphDelta::PortUnmapped(mapping) => {
            refresh_changes(graphs_showing_ports_of(document, mapping.group_id))
        }
        GraphDelta::Composite(deltas) => {
            let mut changes = Vec::new();
            if is_undo {
                for sub in deltas.iter().rev() {
                    changes.extend(describe_graph_delta(sub, is_undo, document));
                }
            } else {
                for sub in deltas {
                    changes.extend(describe_graph_delta(sub, is_undo, document));
                }
            }
            changes
        }
    }
}

fn describe_restored_deletion(
    deletion_delta: &GraphDeletionDelta,
    document: &OpmDocument,
) -> Vec<DocumentChange> {
    let mut changes = Vec::new();

    for record in &deletion_delta.deleted_nodes {
        changes.push(DocumentChange::NodeAdded {
            graph_id: record.parent_group_id,
            node: Box::new(node_info(&record.node)),
        });
    }

    for conn_rec in &deletion_delta.removed_connections {
        let is_ref = deletion_delta.deleted_nodes.iter().any(|r| {
            r.node.uuid() == conn_rec.connection.target_id
                && r.node.node_attr().properties().get("reference id").is_ok()
        });
        let connect_info = ConnectInfo::from_connection_info(&conn_rec.connection, is_ref);
        changes.push(DocumentChange::EdgeAdded {
            graph_id: conn_rec.parent_group_id,
            connect_info,
        });
    }

    for mapping in &deletion_delta.removed_port_mappings {
        changes.extend(refresh_changes(graphs_showing_ports_of(
            document,
            mapping.group_id,
        )));
    }

    changes
}

fn describe_reapplied_deletion(
    deletion_delta: &GraphDeletionDelta,
    document: &OpmDocument,
) -> Vec<DocumentChange> {
    let mut changes = Vec::new();

    for record in &deletion_delta.deleted_nodes {
        changes.push(DocumentChange::NodeRemoved {
            graph_id: record.parent_group_id,
            uuid: record.node.uuid(),
        });
    }

    for conn_rec in &deletion_delta.removed_connections {
        let is_ref = deletion_delta.deleted_nodes.iter().any(|r| {
            r.node.uuid() == conn_rec.connection.target_id
                && r.node.node_attr().properties().get("reference id").is_ok()
        });
        let connect_info = ConnectInfo::from_connection_info(&conn_rec.connection, is_ref);
        changes.push(DocumentChange::EdgeRemoved {
            graph_id: conn_rec.parent_group_id,
            connect_info,
        });
    }

    for mapping in &deletion_delta.removed_port_mappings {
        changes.extend(refresh_changes(graphs_showing_ports_of(
            document,
            mapping.group_id,
        )));
    }

    changes
}

#[must_use]
fn jump_target_for_graph_delta(
    delta: &GraphDelta,
    is_undo: bool,
    root_id: Uuid,
) -> Option<JumpTarget> {
    match delta {
        GraphDelta::NodeAdded {
            group_id, node_id, ..
        } => {
            if is_undo {
                Some(JumpTarget::new_from_graph_id(*group_id))
            } else {
                Some(JumpTarget::new_from_graph_and_node_id(*group_id, *node_id))
            }
        }
        GraphDelta::NodeDeleted(deletion_delta) => {
            let target_id = deletion_delta.target_node_id;
            let parent_group_id = deletion_delta
                .deleted_nodes
                .iter()
                .find(|record| record.node.uuid() == target_id)
                .map_or(root_id, |record| record.parent_group_id);

            if is_undo {
                Some(JumpTarget::new_from_graph_and_node_id(
                    parent_group_id,
                    target_id,
                ))
            } else {
                Some(JumpTarget::new_from_graph_id(parent_group_id))
            }
        }
        GraphDelta::NodesConnected { group_id, .. }
        | GraphDelta::NodesDisconnected { group_id, .. }
        | GraphDelta::ConnectionDistanceChanged { group_id, .. }
        | GraphDelta::PortMapped(RemovedPortMapping { group_id, .. })
        | GraphDelta::PortUnmapped(RemovedPortMapping { group_id, .. }) => {
            Some(JumpTarget::new_from_graph_id(*group_id))
        }
        GraphDelta::NodeInverted {
            group_id, node_id, ..
        } => Some(JumpTarget {
            graph_id: *group_id,
            node: Some(*node_id),
            panel: Some(NodeEditorPanel::General),
            source_port: None,
        }),
        GraphDelta::Composite(deltas) => deltas
            .iter()
            .find(|d| matches!(d, GraphDelta::NodeInverted { .. }))
            .and_then(|d| jump_target_for_graph_delta(d, is_undo, root_id))
            .or_else(|| {
                deltas.iter().rev().find_map(|d| match d {
                    GraphDelta::PortMapped(m) | GraphDelta::PortUnmapped(m) => {
                        Some(JumpTarget::new_from_graph_id(m.group_id))
                    }
                    _ => None,
                })
            })
            .or_else(|| {
                deltas
                    .first()
                    .and_then(|d| jump_target_for_graph_delta(d, is_undo, root_id))
            }),
    }
}

fn changed_source_port(old: &AnalyzerType, new: &AnalyzerType) -> Option<Uuid> {
    match (old, new) {
        (AnalyzerType::Energy(o), AnalyzerType::Energy(n)) => o.first_differing_source(n),
        (AnalyzerType::RayTrace(o), AnalyzerType::RayTrace(n)) => o.first_differing_source(n),
        (AnalyzerType::GhostFocus(o), AnalyzerType::GhostFocus(n)) => o.first_differing_source(n),
        _ => None,
    }
}

fn dedup_against_full_refreshes(changes: Vec<DocumentChange>) -> Vec<DocumentChange> {
    let refreshed: HashSet<Uuid> = changes
        .iter()
        .filter_map(|change| match change {
            DocumentChange::GraphNeedsRefresh { graph_id, .. } => Some(*graph_id),
            _ => None,
        })
        .collect();
    let mut seen_refresh = HashSet::new();
    changes
        .into_iter()
        .filter(|change| match change {
            DocumentChange::GraphNeedsRefresh { graph_id, .. } => seen_refresh.insert(*graph_id),
            DocumentChange::NodeAdded { graph_id, .. }
            | DocumentChange::NodeRemoved { graph_id, .. }
            | DocumentChange::NodePatched { graph_id, .. }
            | DocumentChange::EdgeAdded { graph_id, .. }
            | DocumentChange::EdgeRemoved { graph_id, .. }
            | DocumentChange::EdgeUpdated { graph_id, .. } => !refreshed.contains(graph_id),
            DocumentChange::NodeDetailsChanged { .. }
            | DocumentChange::AnalyzerAdded { .. }
            | DocumentChange::AnalyzerRemoved { .. }
            | DocumentChange::AnalyzerChanged { .. }
            | DocumentChange::AnalyzerMoved { .. }
            | DocumentChange::AnalyzerRenamed { .. }
            | DocumentChange::PumpScenarioAdded { .. }
            | DocumentChange::PumpScenarioRemoved { .. }
            | DocumentChange::PumpScenarioChanged { .. }
            | DocumentChange::AmplifierNodesChanged
            | DocumentChange::AmbientMaterialChanged
            | DocumentChange::GraphClosed { .. } => true,
        })
        .collect()
}

fn graphs_showing_ports_of(
    document: &OpmDocument,
    group_id: Uuid,
) -> impl Iterator<Item = Uuid> + use<> {
    let scenery = document.scenery();
    let holders = scenery
        .graph()
        .find_all_nodes_referring_to_uuid(group_id, scenery.node_attr().uuid())
        .unwrap_or_default();
    std::iter::once(group_id).chain(holders.into_keys())
}

fn refresh_changes(ids: impl IntoIterator<Item = Uuid>) -> Vec<DocumentChange> {
    let mut ids: Vec<Uuid> = ids.into_iter().collect();
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .map(|graph_id| DocumentChange::GraphNeedsRefresh { graph_id })
        .collect()
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::test_helpers::{
        add_group_holding_reference_to, add_group_with_reference, refreshed_graph_ids,
    };
    use opossum_core::types::api_types::MoveNodesRequest;

    #[test]
    fn describe_move_nodes_refreshes_source_target_and_affected_groups() {
        let source = Uuid::new_v4();
        let target = Uuid::new_v4();
        let third = Uuid::new_v4();
        let delta = DocumentDelta::MoveNodes {
            request: MoveNodesRequest {
                source_group_id: source,
                target_group_id: target,
                nodes_to_move: vec![Uuid::new_v4()],
            },
            affected_groups: vec![third],
            focus_group_id: source,
        };
        let refreshed = refreshed_graph_ids(&describe_delta(
            &delta,
            DeltaDirection::Undo,
            &OpmDocument::default(),
        ));
        assert!(refreshed.contains(&source), "source tab must be refreshed");
        assert!(refreshed.contains(&target), "target tab must be refreshed");
        assert!(
            refreshed.contains(&third),
            "a third group a reroute touched must also be refreshed on undo/redo"
        );
    }

    #[test]
    fn describe_move_nodes_refreshes_the_graphs_holding_references() {
        let mut document = OpmDocument::default();
        let [target, ..] = add_group_with_reference(&mut document);
        let holder = add_group_holding_reference_to(&mut document, target);
        let delta = DocumentDelta::MoveNodes {
            request: MoveNodesRequest {
                source_group_id: Uuid::new_v4(),
                target_group_id: target,
                nodes_to_move: vec![Uuid::new_v4()],
            },
            affected_groups: Vec::new(),
            focus_group_id: target,
        };
        let refreshed =
            refreshed_graph_ids(&describe_delta(&delta, DeltaDirection::Undo, &document));
        assert!(refreshed.contains(&holder));
    }

    #[test]
    fn describe_group_structure_change_refreshes_parent_and_affected_groups() {
        let parent = Uuid::new_v4();
        let third = Uuid::new_v4();
        let refreshed =
            refreshed_graph_ids(&describe_group_structure_change(&parent, &[third], None));
        assert!(refreshed.contains(&parent), "parent tab must be refreshed");
        assert!(
            refreshed.contains(&third),
            "a third group a reroute touched must also be refreshed on undo/redo"
        );
    }

    #[test]
    fn describe_group_structure_change_excludes_the_deleted_group() {
        let parent = Uuid::new_v4();
        let deleted_group = Uuid::new_v4();
        let refreshed = refreshed_graph_ids(&describe_group_structure_change(
            &parent,
            &[deleted_group],
            Some(deleted_group),
        ));
        assert!(refreshed.contains(&parent), "parent tab must still refresh");
        assert!(
            !refreshed.contains(&deleted_group),
            "the group that extract just deleted must not be refreshed"
        );
        let refreshed_insert = refreshed_graph_ids(&describe_group_structure_change(
            &parent,
            &[deleted_group],
            None,
        ));
        assert!(
            refreshed_insert.contains(&deleted_group),
            "inserting (re)creates the group, so its tab is refreshed"
        );
    }

    #[test]
    fn describe_group_structure_change_closes_the_dissolved_group_tab() {
        let parent = Uuid::new_v4();
        let dissolved = Uuid::new_v4();

        let extract = describe_group_structure_change(&parent, &[dissolved], Some(dissolved));
        assert!(
            extract.iter().any(
                |c| matches!(c, DocumentChange::GraphClosed { graph_id } if *graph_id == dissolved)
            ),
            "extracting must emit GraphClosed for the dissolved group, got {extract:?}"
        );

        let insert = describe_group_structure_change(&parent, &[dissolved], None);
        assert!(
            !insert
                .iter()
                .any(|c| matches!(c, DocumentChange::GraphClosed { .. })),
            "inserting must not close any tab, got {insert:?}"
        );
    }

    #[test]
    fn jump_target_names_the_panel_node_and_tab() {
        use opossum_core::{
            core_optics::SurfaceConfig,
            meter,
            nodes::{ConnectionInfo, GraphDelta},
            prelude::Proptype,
            types::api_types::{NodeEditorPanel, UpdateNodeRequest},
        };
        let root = Uuid::new_v4();
        let graph = Uuid::new_v4();
        let node = Uuid::new_v4();

        let surface = DocumentDelta::PatchProperty {
            uuid: node,
            parent_group_id: graph,
            prop_name: "surface".to_string(),
            old: Box::new(Proptype::SurfaceConfig(SurfaceConfig::default())),
            new: Box::new(Proptype::SurfaceConfig(SurfaceConfig::default())),
        };
        let surface_jump = jump_target_for_delta(&surface, DeltaDirection::Undo, root).unwrap();
        assert_eq!(surface_jump.graph_id, graph);
        assert_eq!(surface_jump.node, Some(node));
        assert_eq!(surface_jump.panel, Some(NodeEditorPanel::Properties));

        let name = DocumentDelta::PatchNode {
            uuid: node,
            parent_group_id: graph,
            old: Box::new(UpdateNodeRequest::default()),
            new: Box::new(UpdateNodeRequest {
                name: Some("x".to_string()),
                ..Default::default()
            }),
        };
        let name_jump = jump_target_for_delta(&name, DeltaDirection::Undo, root).unwrap();
        assert_eq!(name_jump.panel, Some(NodeEditorPanel::General));

        let pos = DocumentDelta::PatchNode {
            uuid: node,
            parent_group_id: graph,
            old: Box::new(UpdateNodeRequest::default()),
            new: Box::new(UpdateNodeRequest {
                gui_position: Some(Some((1.0, 2.0))),
                ..Default::default()
            }),
        };
        let pos_jump = jump_target_for_delta(&pos, DeltaDirection::Undo, root).unwrap();
        assert_eq!(pos_jump.node, Some(node));
        assert_eq!(pos_jump.panel, None);

        let edge = DocumentDelta::Graph(Box::new(GraphDelta::NodesConnected {
            group_id: graph,
            connection: ConnectionInfo {
                src_id: Uuid::new_v4(),
                src_port: "output_1".to_string(),
                target_id: Uuid::new_v4(),
                target_port: "input_1".to_string(),
                distance: meter!(0.1),
            },
            displaced_port_mappings: Vec::new(),
        }));
        let edge_jump = jump_target_for_delta(&edge, DeltaDirection::Undo, root).unwrap();
        assert_eq!(edge_jump.graph_id, graph);
        assert_eq!(edge_jump.node, None);
        assert_eq!(edge_jump.panel, None);
    }

    #[test]
    fn batch_jump_target_prefers_the_node_over_the_edge() {
        use opossum_core::{
            error::OpmResult,
            meter,
            nodes::{ConnectionInfo, GraphDelta, create_node_ref},
        };
        let root = Uuid::new_v4();
        let graph = Uuid::new_v4();
        let node_ref = create_node_ref("dummy").unwrap();
        let node_id = node_ref.uuid();
        let delta = DocumentDelta::Batch(vec![
            DocumentDelta::Graph(Box::new(GraphDelta::NodeAdded {
                group_id: graph,
                node_id,
                node: node_ref,
            })),
            DocumentDelta::Graph(Box::new(GraphDelta::NodesConnected {
                group_id: graph,
                connection: ConnectionInfo {
                    src_id: Uuid::new_v4(),
                    src_port: "output_1".to_string(),
                    target_id: Uuid::new_v4(),
                    target_port: "input_1".to_string(),
                    distance: meter!(0.1),
                },
                displaced_port_mappings: Vec::new(),
            })),
        ]);
        let jump = jump_target_for_delta(&delta, DeltaDirection::Redo, root).unwrap();
        assert_eq!(
            jump.node,
            Some(node_id),
            "the batch should focus the added node, not the edge's tab"
        );
        let _: OpmResult<()> = Ok(());
    }

    #[test]
    fn jump_target_names_the_changed_analyzer_source() {
        use opossum_core::{
            analyzers::energy::EnergyConfig,
            nodes::create_node_ref,
            prelude::{AnalyzerType, EnergyDataBuilder},
        };
        let root = Uuid::new_v4();
        let analyzer = Uuid::new_v4();
        let source = Uuid::new_v4();
        let mut with_source = EnergyConfig::default();
        with_source.map_source(source, EnergyDataBuilder::default());

        let patch = DocumentDelta::PatchAnalyzer {
            id: analyzer,
            old: Box::new(AnalyzerType::Energy(with_source)),
            new: Box::new(AnalyzerType::Energy(EnergyConfig::default())),
        };
        let jump = jump_target_for_delta(&patch, DeltaDirection::Undo, root).unwrap();
        assert_eq!(jump.graph_id, root, "analyzers live at the root scenery");
        assert_eq!(jump.node, Some(analyzer));
        assert_eq!(
            jump.source_port,
            Some(source),
            "the jump must name the source-port card whose mapping changed"
        );

        let source_node = create_node_ref("dummy").unwrap();
        let source_id = source_node.uuid();
        let batch = DocumentDelta::Batch(vec![
            DocumentDelta::Graph(Box::new(GraphDelta::NodeAdded {
                group_id: root,
                node_id: source_id,
                node: source_node,
            })),
            patch,
        ]);
        let batch_jump = jump_target_for_delta(&batch, DeltaDirection::Undo, root).unwrap();
        assert_eq!(
            batch_jump.node,
            Some(analyzer),
            "the batch should focus the analyzer, not the re-added source node"
        );
        assert_eq!(
            batch_jump.source_port,
            Some(source),
            "the batch should focus the analyzer's changed source card"
        );
    }
}
