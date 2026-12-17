#![allow(clippy::future_not_send)]
#![allow(clippy::large_types_passed_by_value)]
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};

use dioxus::{
    html::geometry::euclid::default::{Point2D, Rect, Size2D},
    prelude::*,
};
use futures_util::StreamExt;
use opossum_core::{
    gain::{GainModel, PumpSource},
    opm_document::delta::DeltaDirection,
    prelude::{AnalyzerType, PortType},
    types::api_types::{
        AnalyzerItemDto, ConnectInfo, CutNodesResponse, DeleteNodeResponse, DocumentChange,
        JumpTarget, MutationResult, NewAnalyzerInfo, NewNode, NewRefNode, NodeInfo,
        NodePortsResponse, PasteNodesResponse, PortMappingsResponse, PositionUpdate, RelocatedNode,
        UpdateConnectionRequest,
    },
};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    NODE_DETAILS_REFRESH, OPOSSUM_UI_LOGS, PENDING_PANEL_OPEN, PENDING_SOURCE_CARD_OPEN,
    api::{self, delete_document, eval_action_run},
    components::{
        positioning::forget_positioning,
        scenery_editor::{
            DragStatus, NodeType, SidebarView,
            constants::{MIN_NODE_DISTANCE_RADIUS, NODE_PLACEMENT_MAX_ITERATIONS, NODE_WIDTH},
            graph_workspace::{
                EditorStateStoreExt, GraphStateStoreExt, GraphStoreStoreExt, GraphsWorkspaceState,
                GraphsWorkspaceStateStoreExt, GraphsWorkspaceStateStoreImplExt,
                WorkSpaceSignalHandlers,
                workspace_action::GraphsWorkspaceAction,
                workspace_state::{GraphInfo, optimize_layout},
            },
            node::DEFAULT_NODE_HEIGHT,
        },
    },
    undo_history::{GuiAction, HistoryEntry, Viewport},
};
#[allow(clippy::too_many_lines)]
#[allow(clippy::large_stack_frames)]
pub fn use_workspace_processor(
    workspace: ReadStore<GraphsWorkspaceState>,
    root_graph_id: Memo<Uuid>,
    workspace_handlers: WorkSpaceSignalHandlers,
    set_file_path_handler: EventHandler<Option<PathBuf>>,
) -> Coroutine<GraphsWorkspaceAction> {
    use_coroutine(move |mut rx: UnboundedReceiver<GraphsWorkspaceAction>| {
        async move {
            // Viewport of the active tab captured when a graph-pan drag started, so the completed pan can
            // be recorded as one undo step on release. `None` unless a graph pan is in progress.
            let mut pan_before: Option<Viewport> = None;
            // This loop runs forever in the background, waiting for actions.
            while let Some(action) = rx.next().await {
                // A document-mutating action pushes an undo entry on the backend (=> can_undo becomes
                // true, can_redo false). Capture that classification before `action` is consumed and
                // reflect it after processing, so the Edit menu's Undo/Redo enabled-state stays correct.
                let was_document_edit = is_document_edit_action(&action);
                // Captured here for the same reason as above: `action` is about to be consumed.
                let changed_the_scene = changes_the_scene(&action);
                match action {
                    GraphsWorkspaceAction::LoadFromFile(path) => {
                        // 1. Abort any running optimization/simulation session first
                        // let _ = api::post_abort_optimization().await;
                        // A freshly loaded document's scenario ids have nothing to do with whatever
                        // was active before - the old selection would silently point at nothing, or
                        // worse, at an unrelated scenario the new document happens to reuse the id
                        // of. Cleared *before* loading, so the nodes about to be constructed (which
                        // seed their own marker from this cache) never see the old document's data.
                        *crate::ACTIVE_PUMP_SCENARIO.write() = None;
                        crate::ACTIVE_SCENARIO_GAIN_MODELS.write().clear();
                        // Unlike the two above, the candidate set is real document data rather than
                        // a GUI-only choice - cleared here only to avoid showing stale candidates
                        // during the load, then re-fetched for real inside `process_load_from_file`
                        // once the new document exists, before any node is constructed from it.
                        crate::AMPLIFIER_CANDIDATES.write().clear();
                        process_load_from_file(
                            workspace,
                            path,
                            root_graph_id,
                            workspace_handlers,
                            set_file_path_handler,
                        )
                        .await;
                        // The just-loaded document may well have scenarios of its own even though
                        // the GUI-only active selection was just cleared above - activate the first
                        // one rather than leaving the canvas showing no scenario's status at all.
                        ensure_a_scenario_is_active(workspace_handlers).await;
                        // Clear frontend undo/redo history on every load.
                        crate::UNDO_HISTORY.write().clear();
                        *crate::AMP_LIST_REFRESH.write() += 1;
                        *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
                        // A different document altogether - whatever the 3D view shows is gone,
                        // and the positioning of the old one stops applying until the new one's
                        // is fetched.
                        *crate::SCENE_REVISION.write() += 1;
                        forget_positioning();
                    }
                    GraphsWorkspaceAction::SaveToFile(path) => {
                        process_save_root_scenery_to_file(
                            path,
                            set_file_path_handler,
                            workspace_handlers,
                            root_graph_id(),
                            workspace,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::DeleteRootScenery => {
                        // 1. Abort any running optimization/simulation session first
                        // let _ = api::post_abort_optimization().await;
                        *crate::ACTIVE_PUMP_SCENARIO.write() = None;
                        crate::ACTIVE_SCENARIO_GAIN_MODELS.write().clear();
                        // A reset document is genuinely empty (`OpmDocument::default()`), so clearing
                        // is exact here, unlike the load path which has to re-fetch afterward.
                        crate::AMPLIFIER_CANDIDATES.write().clear();
                        process_delete_root_scenery(
                            workspace,
                            workspace_handlers,
                            set_file_path_handler,
                        )
                        .await;
                        // Clear frontend undo/redo history on every reset.
                        crate::UNDO_HISTORY.write().clear();
                        *crate::AMP_LIST_REFRESH.write() += 1;
                        *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
                        // A different document altogether - whatever the 3D view shows is gone,
                        // and the positioning of the old one stops applying until the new one's
                        // is fetched.
                        *crate::SCENE_REVISION.write() += 1;
                        forget_positioning();
                    }
                    GraphsWorkspaceAction::ResetAndInitializeRootScenery { name } => {
                        // 1. Abort any running optimization/simulation session first
                        // let _ = api::post_abort_optimization().await;
                        process_reset_and_initialize_root_scenery(
                            workspace,
                            workspace_handlers,
                            set_file_path_handler,
                            name,
                        )
                        .await;
                        // Clear undo/redo history on initial startup/reset
                        crate::UNDO_HISTORY.write().clear();
                        // The positioning of the new document has not been fetched yet.
                        forget_positioning();
                    }
                    GraphsWorkspaceAction::Refresh { preserve_undo } => {
                        process_refresh(
                            workspace,
                            root_graph_id,
                            workspace_handlers,
                            preserve_undo,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::AddRootSceneryTab { name } => {
                        process_add_root_scenery_tab(workspace, workspace_handlers, name).await;
                    }
                    GraphsWorkspaceAction::AddOpticNode {
                        node_type,
                        graph_id,
                    } => {
                        process_add_optic_node(&node_type, workspace, workspace_handlers, graph_id)
                            .await;
                    }
                    GraphsWorkspaceAction::AddOpticReference {
                        new_ref_node,
                        graph_id,
                    } => {
                        process_add_reference_node(new_ref_node, workspace_handlers, graph_id)
                            .await;
                    }
                    GraphsWorkspaceAction::AddAnalyzer {
                        analyzer_type,
                        graph_id,
                    } => {
                        process_add_analyzer(
                            *analyzer_type,
                            workspace,
                            workspace_handlers,
                            graph_id,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::OptimizeLayout { graph_id } => {
                        process_optimize_layout(workspace, workspace_handlers, graph_id, true)
                            .await;
                    }
                    GraphsWorkspaceAction::CenterGraph {
                        graph_id,
                        save_changes,
                        record_undo,
                    } => {
                        let before = current_viewport(workspace, graph_id);
                        workspace_handlers.view.center_graph(graph_id, save_changes);
                        if record_undo
                            && let (Some(before), Some(after)) =
                                (before, current_viewport(workspace, graph_id))
                        {
                            push_viewport_change(&before, after, false);
                        }
                    }
                    GraphsWorkspaceAction::ZoomToFit {
                        graph_id,
                        save_changes,
                        merge_into_previous_undo,
                    } => {
                        let before = current_viewport(workspace, graph_id);
                        workspace_handlers.view.zoom_to_fit(graph_id, save_changes);
                        if let (Some(before), Some(after)) =
                            (before, current_viewport(workspace, graph_id))
                        {
                            push_viewport_change(&before, after, merge_into_previous_undo);
                        }
                    }
                    // GraphsWorkspaceAction::UpdateEdges {
                    //     connections,
                    //     graph_id,
                    // } => workspace_handlers.edges.update_edges(connections, graph_id),
                    GraphsWorkspaceAction::ApplyDocumentChanges { changes, jump } => {
                        Box::pin(apply_document_changes(
                            changes,
                            jump,
                            root_graph_id,
                            workspace,
                            workspace_handlers,
                        ))
                        .await;
                    }
                    GraphsWorkspaceAction::SetNodeName {
                        name,
                        graph_id,
                        node_id,
                        needs_saving,
                    } => workspace_handlers.nodes.set_node_name(
                        name,
                        node_id,
                        graph_id,
                        needs_saving,
                    ),
                    GraphsWorkspaceAction::UpdateEdge {
                        connection,
                        graph_id,
                    } => {
                        process_update_edge(connection, workspace_handlers, graph_id).await;
                    }
                    GraphsWorkspaceAction::DeleteEdge {
                        connection,
                        graph_id,
                    } => {
                        process_delete_edge(connection, workspace_handlers, graph_id).await;
                    }
                    GraphsWorkspaceAction::CopyNodes { nodes } => {
                        process_copy_nodes(nodes).await;
                        workspace_handlers.workspace.set_nodes_cut(false);
                    }
                    GraphsWorkspaceAction::CutNodes { nodes } => {
                        process_copy_nodes(nodes).await;
                        workspace_handlers.workspace.set_nodes_cut(true);
                    }
                    GraphsWorkspaceAction::PasteNode { pos, graph_id } => {
                        // A cut+paste is a UUID-preserving *move* (nodes keep their uuid, references stay
                        // valid); a plain paste duplicates. They now take entirely different backend paths
                        // and response shapes, so branch here rather than via a flag.
                        if *workspace.nodes_cut().read() {
                            process_cut_nodes(
                                pos,
                                workspace_handlers,
                                graph_id,
                                root_graph_id,
                                workspace,
                            )
                            .await;
                        } else {
                            process_paste_nodes(
                                pos,
                                workspace_handlers,
                                graph_id,
                                root_graph_id,
                                workspace,
                            )
                            .await;
                        }
                    }
                    GraphsWorkspaceAction::SyncNodePositions { moves } => {
                        let updates = moves
                            .iter()
                            .map(|(uuid, is_optical, pos)| PositionUpdate {
                                uuid: *uuid,
                                is_optical: *is_optical,
                                gui_position: (pos.x, pos.y),
                            })
                            .collect();
                        eval_action_run(
                            api::patch_positions(updates).await,
                            Some(move |delta| {
                                crate::UNDO_HISTORY.write().push_document_delta(delta);
                                workspace_handlers.workspace.set_needs_saving(true);
                            }),
                        );
                    }
                    GraphsWorkspaceAction::AddEdge { new_edge, graph_id } => {
                        process_add_edge(new_edge, workspace_handlers, graph_id).await;
                    }
                    GraphsWorkspaceAction::DeleteNodes { node_ids, graph_id } => {
                        process_delete_nodes(node_ids, workspace_handlers, graph_id).await;
                    }
                    GraphsWorkspaceAction::OpenGroupTab {
                        group_id,
                        group_name,
                    } => {
                        // A tab's data can exist in `tabs()` without being visible yet (silently
                        // seeded by `ensure_group_tab` for a group that was never opened) - judge
                        // "already open" by tab bar visibility, not data existence, or a
                        // silently-seeded group would never actually open.
                        let group_tab_already_open =
                            workspace.tab_order().read().contains(&group_id);
                        if group_tab_already_open {
                            workspace_handlers.workspace.set_active_tab(group_id);
                        } else {
                            process_open_group_tab(
                                group_id,
                                group_name,
                                workspace_handlers,
                                root_graph_id.into(),
                                workspace, // <-- Hier übergeben wir workspace
                            )
                            .await;
                        }
                        focus_graph_canvas(group_id).await;
                    }
                    GraphsWorkspaceAction::ConvertToGroup { nodes, graph_id } => {
                        process_convert_nodes_to_group(
                            nodes,
                            graph_id,
                            workspace_handlers,
                            workspace,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::DropNodesIntoGroup {
                        nodes,
                        from_graph_id,
                        to_graph_id,
                    } => {
                        process_drop_nodes_into_group(
                            nodes,
                            from_graph_id,
                            to_graph_id,
                            workspace_handlers,
                            root_graph_id,
                            workspace, // <-- Hier übergeben wir workspace
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::MapNodePort {
                        port_type,
                        group_port_name,
                        mapped_node_port_name,
                        mapped_node_id,
                        group_id,
                    } => {
                        process_add_port_map(
                            port_type,
                            group_port_name,
                            mapped_node_port_name,
                            mapped_node_id,
                            group_id,
                            workspace_handlers,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::RemovePortMap {
                        group_id,
                        group_port_name,
                        port_type,
                    } => {
                        process_remove_port_map(
                            group_id,
                            group_port_name,
                            port_type,
                            workspace_handlers,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::SetDragStatus(drag_status) => {
                        // A graph pan is a viewport gesture: remember the camera when it starts, and on
                        // release record the whole pan as one undo step. Node drags / selection use other
                        // DragStatus values and are left alone (their position edit is a separate step).
                        match drag_status {
                            DragStatus::Graph => {
                                pan_before =
                                    current_viewport(workspace, *workspace.active_tab().read());
                            }
                            DragStatus::None => {
                                if let Some(before) = pan_before.take()
                                    && let Some(after) =
                                        current_viewport(workspace, before.graph_id)
                                {
                                    push_viewport_change(&before, after, false);
                                }
                            }
                            _ => {}
                        }
                        workspace_handlers.workspace.set_drag_status(drag_status);
                    }
                    GraphsWorkspaceAction::SetDropInGroup(droppable_group) => workspace_handlers
                        .workspace
                        .set_drop_in_group(droppable_group),
                    GraphsWorkspaceAction::SetSelectionBox(selection_box) => workspace_handlers
                        .workspace
                        .set_selection_box(selection_box),
                    GraphsWorkspaceAction::ClearSelectedNodes { graph_id } => {
                        workspace_handlers.workspace.clear_selected_nodes(graph_id);
                    }
                    GraphsWorkspaceAction::ClearSelectedNodesInActiveTab => {
                        let graph_id = *workspace.active_tab().read();
                        workspace_handlers.workspace.clear_selected_nodes(graph_id);
                    }
                    GraphsWorkspaceAction::SetEdgeInCreation {
                        graph_id,
                        edge_in_creation,
                    } => workspace_handlers
                        .edges
                        .set_edge_in_creation(edge_in_creation, graph_id),
                    GraphsWorkspaceAction::ApplyDrag {
                        graph_id,
                        relative_shift,
                        current_zoom,
                        mouse_to_graph_shift,
                    } => workspace_handlers.workspace.apply_drag(
                        graph_id,
                        relative_shift,
                        current_zoom,
                        mouse_to_graph_shift,
                    ),
                    GraphsWorkspaceAction::NodeClick {
                        graph_id,
                        node_id,
                        is_optical_node,
                        z_index,
                        ctrl_pressed,
                    } => workspace_handlers.nodes.node_click(
                        graph_id,
                        node_id,
                        is_optical_node,
                        z_index,
                        ctrl_pressed,
                    ),
                    GraphsWorkspaceAction::SetNodeActive {
                        graph_id,
                        node_id,
                        is_optical_node,
                        z_index,
                    } => workspace_handlers.nodes.set_node_active(
                        graph_id,
                        node_id,
                        is_optical_node,
                        z_index,
                    ),
                    GraphsWorkspaceAction::RemoveFromNodeSelection { graph_id, node_id } => {
                        workspace_handlers
                            .nodes
                            .remove_from_node_selection(graph_id, node_id);
                    }
                    GraphsWorkspaceAction::AddToNodeSelection {
                        graph_id,
                        node_id,
                        is_optical,
                    } => workspace_handlers
                        .nodes
                        .add_to_node_selection(graph_id, node_id, is_optical),
                    GraphsWorkspaceAction::SetZoom { graph_id, zoom } => {
                        workspace_handlers.view.set_zoom(graph_id, zoom);
                    }
                    GraphsWorkspaceAction::SetShift { graph_id, shift } => {
                        workspace_handlers.view.set_shift(graph_id, shift);
                    }
                    GraphsWorkspaceAction::RemoveTabs(uuids) => {
                        workspace_handlers.workspace.remove_tabs(uuids);
                    }
                    GraphsWorkspaceAction::SetActiveTab(uuid) => {
                        workspace_handlers.workspace.set_active_tab(uuid);
                    }
                    GraphsWorkspaceAction::JumpToMappedPort {
                        mapped_node_id,
                        parent,
                    } => {
                        process_jump_to_mapped_port(
                            root_graph_id.into(),
                            workspace, // <-- workspace war hier schon drin
                            workspace_handlers,
                            mapped_node_id,
                            parent.0,
                            parent.1,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::SetActivePumpScenario(scenario_id) => {
                        *crate::ACTIVE_PUMP_SCENARIO.write() = scenario_id;
                        refresh_active_scenario_gain_models(workspace_handlers).await;
                    }
                    GraphsWorkspaceAction::EnsureActivePumpScenario => {
                        ensure_a_scenario_is_active(workspace_handlers).await;
                    }
                    GraphsWorkspaceAction::SetScenarioGainModel {
                        scenario_id,
                        node_id,
                        graph_id,
                        model,
                    } => {
                        process_set_scenario_gain_model(
                            scenario_id,
                            node_id,
                            graph_id,
                            model,
                            workspace_handlers,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::SetScenarioPumpSource {
                        scenario_id,
                        node_id,
                        pump,
                    } => {
                        process_set_scenario_pump_source(
                            scenario_id,
                            node_id,
                            pump,
                            workspace_handlers,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::SetAmplifierCandidate {
                        node_id,
                        graph_id,
                        is_amplifier,
                    } => {
                        process_set_amplifier_candidate(
                            node_id,
                            graph_id,
                            is_amplifier,
                            workspace_handlers,
                        )
                        .await;
                    }
                    GraphsWorkspaceAction::SetAmbientMaterial(material) => {
                        eval_action_run(
                            api::patch_ambient_material(material).await,
                            Some(move |delta| {
                                crate::UNDO_HISTORY.write().push_document_delta(delta);
                                workspace_handlers.workspace.set_needs_saving(true);
                            }),
                        );
                    }
                    GraphsWorkspaceAction::RevealNode {
                        node_id,
                        graph_id,
                        bring_to_front,
                    } => {
                        // `ensure_tab_active` is about to change `active_tab` exactly when this
                        // check is true (it is the same condition it uses internally) - arm the
                        // flag only then, so `GraphEditor`'s effect always finds a matching
                        // `active_tab` change to consume it against and it can never leak into an
                        // unrelated later tab switch.
                        if !bring_to_front && *workspace.active_tab().read() != graph_id {
                            *crate::KEEP_SCENE_IN_FRONT.write() = true;
                        }
                        ensure_tab_active(graph_id, workspace_handlers, root_graph_id, workspace)
                            .await;
                        workspace_handlers
                            .nodes
                            .set_node_active(graph_id, node_id, true, 0);
                        if !bring_to_front {
                            // A 3D-view pick has to actually show the properties it reveals -
                            // selecting the node alone leaves the sidebar on whatever it already
                            // showed. `ensure_tab_active`'s tab switch does the equivalent for the
                            // canvas already; this is that step for the sidebar.
                            *crate::SIDEBAR_VIEW.write() = SidebarView::NodeProperties;
                            *crate::SIDEBAR_COLLAPSED.write() = false;
                        }
                    }
                    GraphsWorkspaceAction::GetEditorArea(graph_id) => {
                        process_get_editor_area(workspace_handlers, graph_id).await;
                    }
                    GraphsWorkspaceAction::Undo => {
                        let entry = crate::UNDO_HISTORY.write().pop_undo();
                        if let Some(entry) = entry {
                            match Box::pin(apply_history_entry(
                                entry,
                                DeltaDirection::Undo,
                                root_graph_id,
                                workspace,
                                workspace_handlers,
                            ))
                            .await
                            {
                                Ok(updated) => {
                                    crate::UNDO_HISTORY.write().push_redo(updated);
                                }
                                Err((failed, err)) => {
                                    crate::UNDO_HISTORY.write().restore_undo_on_failure(failed);
                                    OPOSSUM_UI_LOGS.write().add_log(&err);
                                }
                            }
                        }
                    }
                    GraphsWorkspaceAction::Redo => {
                        let entry = crate::UNDO_HISTORY.write().pop_redo();
                        if let Some(entry) = entry {
                            match Box::pin(apply_history_entry(
                                entry,
                                DeltaDirection::Redo,
                                root_graph_id,
                                workspace,
                                workspace_handlers,
                            ))
                            .await
                            {
                                Ok(updated) => {
                                    crate::UNDO_HISTORY.write().push_undo_from_redo(updated);
                                }
                                Err((failed, err)) => {
                                    crate::UNDO_HISTORY.write().restore_redo_on_failure(failed);
                                    OPOSSUM_UI_LOGS.write().add_log(&err);
                                }
                            }
                        }
                    }
                }
                if was_document_edit {
                    // Any of these can add, remove or relocate an amplifier, so the always-visible
                    // amplifier overview has to re-read its list - see `AMP_LIST_REFRESH`.
                    *crate::AMP_LIST_REFRESH.write() += 1;
                    // Same reasoning for the pump scenario editor: deleting a node the active
                    // scenario named, for instance, changes what an already-expanded card shows.
                    *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
                }
                if changed_the_scene {
                    *crate::SCENE_REVISION.write() += 1;
                }
            }
        }
    })
}

/// Reads `graph_id`'s current viewport (pan/zoom) from its `EditorState`, if that tab exists.
fn current_viewport(
    workspace: ReadStore<GraphsWorkspaceState>,
    graph_id: Uuid,
) -> Option<Viewport> {
    let editor_state = workspace.tabs().get(graph_id).map(|g| g.editor_state())?;
    let zoom = *editor_state.zoom().peek();
    let shift = *editor_state.shift().peek();
    Some(Viewport {
        graph_id,
        zoom,
        shift: (shift.x, shift.y),
    })
}

/// Records a discrete camera gesture (pan, center, zoom-to-fit) as an undo step.
/// Sent with `coalesce=false`, so it never merges with an adjacent *zoom* - each such gesture stays a
/// separate undo step. A no-op move (`before == after`, e.g. centering an already-centered graph) is
/// dropped entirely.
///
/// `merge_into_previous` folds this move into the immediately preceding edit's undo entry instead of
/// pushing its own - used for the zoom-to-fit Auto Layout runs right after re-positioning the nodes,
/// so a single undo reverts both.
fn push_viewport_change(before: &Viewport, after: Viewport, merge_into_previous: bool) {
    crate::UNDO_HISTORY
        .write()
        .push_viewport_change(before, after, false, merge_into_previous);
}

/// Whether processing this action mutates the document. Viewport gestures are recorded via
/// [`push_viewport_change`]; `ApplyDocumentChanges`/`SetNodeName` are GUI mirrors whose real edit
/// is pushed by the node editor - so both are excluded here.
/// Whether processing this action can change what a 3D view of the model shows.
///
/// Every document edit except the two that only rearrange the *diagram*. Where a node sits on the
/// canvas has nothing to do with where its component sits in space, so re-deriving the scene for a
/// node drag or an auto-layout would make the two most frequent edits the most expensive ones -
/// each one costs the backend a full re-meshing of the model.
///
/// Stated as the exceptions rather than as a second list, so a new document-mutating action is
/// counted here by default: being refreshed needlessly is a waste, being missed is a stale picture.
const fn changes_the_scene(action: &GraphsWorkspaceAction) -> bool {
    is_document_edit_action(action)
        && !matches!(
            action,
            GraphsWorkspaceAction::SyncNodePositions { .. }
                | GraphsWorkspaceAction::OptimizeLayout { .. }
        )
}

const fn is_document_edit_action(action: &GraphsWorkspaceAction) -> bool {
    matches!(
        action,
        GraphsWorkspaceAction::AddOpticNode { .. }
            | GraphsWorkspaceAction::AddOpticReference { .. }
            | GraphsWorkspaceAction::AddAnalyzer { .. }
            | GraphsWorkspaceAction::OptimizeLayout { .. }
            | GraphsWorkspaceAction::DeleteEdge { .. }
            | GraphsWorkspaceAction::PasteNode { .. }
            | GraphsWorkspaceAction::AddEdge { .. }
            | GraphsWorkspaceAction::DeleteNodes { .. }
            | GraphsWorkspaceAction::ConvertToGroup { .. }
            | GraphsWorkspaceAction::DropNodesIntoGroup { .. }
            | GraphsWorkspaceAction::MapNodePort { .. }
            | GraphsWorkspaceAction::RemovePortMap { .. }
            | GraphsWorkspaceAction::SyncNodePositions { .. }
            | GraphsWorkspaceAction::SetScenarioGainModel { .. }
            | GraphsWorkspaceAction::SetScenarioPumpSource { .. }
            | GraphsWorkspaceAction::SetAmplifierCandidate { .. }
            | GraphsWorkspaceAction::SetAmbientMaterial(_)
    )
}

/// Sets the gain model a node runs with within one pump scenario - what the context menu's
/// amplifier toggle sends. Mirrors the canvas marker only if `scenario_id` is the active scenario:
/// a scenario a user isn't currently looking at has no canvas effect.
///
/// # Arguments
///
/// * `scenario_id` - the scenario being edited.
/// * `node_id` - the node whose gain model in that scenario is being set.
/// * `graph_id` - the graph the node lives in, needed to update its canvas marker.
/// * `model` - the model to set. `GainModel::None` takes the node out of the scenario again.
/// * `ws_handler` - workspace signal handlers, used to mark the document as unsaved and mirror the
///   canvas marker.
async fn process_set_scenario_gain_model(
    scenario_id: Uuid,
    node_id: Uuid,
    graph_id: Uuid,
    model: GainModel,
    ws_handler: WorkSpaceSignalHandlers,
) {
    eval_action_run(
        api::put_pump_scenario_gain_model(scenario_id, node_id, model).await,
        Some(move |delta| {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            ws_handler.workspace.set_needs_saving(true);
            *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
            if crate::ACTIVE_PUMP_SCENARIO() == Some(scenario_id) {
                if model.is_active() {
                    crate::ACTIVE_SCENARIO_GAIN_MODELS
                        .write()
                        .insert(node_id, model);
                } else {
                    crate::ACTIVE_SCENARIO_GAIN_MODELS.write().remove(&node_id);
                }
                // The value just written is known here, so the canvas marker needs no refetch -
                // unlike an undo/redo of a scenario edit, which cannot know what changed.
                ws_handler
                    .nodes
                    .set_amp_model(node_id, model.active_name(), graph_id);
            }
        }),
    );
}

/// Sets how a node's medium is pumped within one pump scenario.
///
/// The counterpart of [`process_set_scenario_gain_model`], and deliberately shorter: the canvas
/// marker states whether a node *amplifies*, which the extraction model alone answers, so pumping
/// has nothing to mirror there.
///
/// # Arguments
///
/// * `scenario_id` - the scenario being edited.
/// * `node_id` - the node whose pump source in that scenario is being set.
/// * `pump` - how its medium is pumped.
/// * `ws_handler` - workspace signal handlers, used to mark the document as unsaved.
async fn process_set_scenario_pump_source(
    scenario_id: Uuid,
    node_id: Uuid,
    pump: PumpSource,
    ws_handler: WorkSpaceSignalHandlers,
) {
    eval_action_run(
        api::put_pump_scenario_pump_source(scenario_id, node_id, pump).await,
        Some(move |delta| {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            ws_handler.workspace.set_needs_saving(true);
            *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
        }),
    );
}

/// Marks or unmarks a node as an amplifier candidate - what the context menu's "As amplifier"/"As
/// passive optic" entry now sends. Independent of any pump scenario, unlike
/// [`process_set_scenario_gain_model`].
///
/// # Arguments
///
/// * `node_id` - the node being marked or unmarked.
/// * `graph_id` - the graph the node lives in, needed to update its canvas marker.
/// * `is_amplifier` - whether the node is an amplifier candidate from now on.
/// * `ws_handler` - workspace signal handlers, used to mark the document as unsaved and mirror the
///   canvas marker.
async fn process_set_amplifier_candidate(
    node_id: Uuid,
    graph_id: Uuid,
    is_amplifier: bool,
    ws_handler: WorkSpaceSignalHandlers,
) {
    if is_amplifier {
        // Marking a candidate is otherwise a dead end with no scenario to configure it in - the
        // scenario editor has nothing to expand and no row to show. A fresh document starts with no
        // scenario at all, so this is the common case for the very first amplifier, not an edge case.
        ensure_a_pump_scenario_exists(ws_handler).await;
    }
    eval_action_run(
        api::put_node_is_amplifier(node_id, is_amplifier).await,
        Some(move |delta| {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            ws_handler.workspace.set_needs_saving(true);
            if is_amplifier {
                crate::AMPLIFIER_CANDIDATES.write().insert(node_id);
            } else {
                crate::AMPLIFIER_CANDIDATES.write().remove(&node_id);
            }
            // The value just written is known here, so the canvas marker needs no refetch - unlike
            // an undo/redo of a candidacy change, which cannot know what changed
            // (`refresh_amplifier_candidates` handles that case instead).
            ws_handler
                .nodes
                .set_amplifier_candidate(node_id, is_amplifier, graph_id);
            // Unmarking a candidate configured in some scenario silently drops it from that
            // scenario's row list on the backend - the editor has to re-fetch to notice, the same
            // reasoning `process_set_scenario_gain_model` doesn't need since it never changes the
            // candidate set itself.
            *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
        }),
    );
}

/// Creates an empty pump scenario, named "Default", if the document doesn't have one yet.
///
/// Called before marking a node as an amplifier candidate: without this, doing so on a document
/// with no scenario at all is a dead end - the scenario editor has nothing to expand and nowhere to
/// offer the new candidate's row, so the gain model could never be set through the GUI. A separate
/// undo step from the candidacy patch itself (two independent backend calls), which is an acceptable
/// two-step undo for a one-time setup action.
///
/// Silently does nothing if fetching the current scenario list fails or it already has an entry -
/// the failure case leaves the document exactly as `put_node_is_amplifier` would find it without this
/// call, so it does not additionally block marking the candidate.
async fn ensure_a_pump_scenario_exists(ws_handler: WorkSpaceSignalHandlers) {
    let Ok(scenarios) = api::get_pump_scenarios().await else {
        return;
    };
    if scenarios.is_empty() {
        eval_action_run(
            api::post_pump_scenario("Default").await,
            Some(move |res: MutationResult<Uuid>| {
                crate::UNDO_HISTORY.write().push_document_delta(res.delta);
                *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
            }),
        );
    }
    // Newly created here, or already there beforehand - either way make sure a scenario ends up
    // active (see `EnsureActivePumpScenario`'s doc comment). Marking a node as a candidate is what
    // motivated creating the scenario in the first place, so leaving it unselected would still show
    // "None" on the canvas until the user happens to click it - a no-op if some scenario was already
    // correctly active.
    ensure_a_scenario_is_active(ws_handler).await;
}

/// Corrects the active pump scenario if it is unset or no longer resolves to one the document has,
/// by activating the first scenario the document actually has - or clearing the selection if it has
/// none at all, which is the only case "no active scenario" is a legitimate state in.
///
/// "No active scenario" while scenarios exist would otherwise make the canvas show `None` for a node
/// that may well be configured as `Const` in every one of them, reading as "this node doesn't
/// amplify" even though it does - see [`GraphsWorkspaceAction::EnsureActivePumpScenario`]'s doc
/// comment. Sent after anything that can add or remove a scenario.
///
/// # Arguments
///
/// * `ws_handler` - workspace signal handlers used to bulk-sync every open tab's markers, via
///   [`refresh_active_scenario_gain_models`].
async fn ensure_a_scenario_is_active(ws_handler: WorkSpaceSignalHandlers) {
    let Ok(scenarios) = api::get_pump_scenarios().await else {
        return;
    };
    let is_valid = crate::ACTIVE_PUMP_SCENARIO()
        .is_some_and(|active_id| scenarios.iter().any(|scenario| scenario.id == active_id));
    if is_valid {
        return;
    }
    *crate::ACTIVE_PUMP_SCENARIO.write() = scenarios.first().map(|scenario| scenario.id);
    refresh_active_scenario_gain_models(ws_handler).await;
}

/// Re-fetches the active pump scenario's gain models and bulk-syncs every open tab's canvas
/// markers to match - or clears both if no scenario is active.
///
/// Used whenever the active scenario itself changes, or an undo/redo touches its contents: unlike
/// [`process_set_scenario_gain_model`] there is no single node whose new value is already known, so
/// every currently rendered node has to be told apart from what actually changed.
///
/// # Arguments
///
/// * `ws_handler` - workspace signal handlers used to bulk-sync every open tab's markers.
async fn refresh_active_scenario_gain_models(ws_handler: WorkSpaceSignalHandlers) {
    let Some(scenario_id) = crate::ACTIVE_PUMP_SCENARIO() else {
        crate::ACTIVE_SCENARIO_GAIN_MODELS.write().clear();
        ws_handler.nodes.sync_amp_markers(HashMap::new());
        return;
    };
    eval_action_run(
        api::get_pump_scenario(scenario_id).await,
        Some(move |scenario: opossum_core::gain::PumpScenario| {
            // The canvas marker only ever asks whether a node amplifies, so the pump half of each
            // configuration is dropped here rather than cached alongside it.
            let gain_models: HashMap<Uuid, GainModel> = scenario
                .amplifiers()
                .map(|(node_id, config)| (node_id, config.gain_model()))
                .collect();
            crate::ACTIVE_SCENARIO_GAIN_MODELS
                .write()
                .clone_from(&gain_models);
            ws_handler.nodes.sync_amp_markers(gain_models);
        }),
    );
}

/// Re-fetches the document-wide amplifier-candidate set and bulk-syncs every open tab's canvas
/// flags to match.
///
/// Used whenever the candidate set itself changed - a candidacy toggle, or an undo/redo touching
/// `DocumentChange::AmplifierNodesChanged`: unlike the direct toggle handler there is no single node
/// whose new state is already known, so every currently rendered node has to be told apart from
/// what actually changed. Mirrors [`refresh_active_scenario_gain_models`].
///
/// # Arguments
///
/// * `ws_handler` - workspace signal handlers used to bulk-sync every open tab's flags.
async fn refresh_amplifier_candidates(ws_handler: WorkSpaceSignalHandlers) {
    eval_action_run(
        api::get_amplifier_candidates().await,
        Some(move |candidates: Vec<Uuid>| {
            let candidates: HashSet<Uuid> = candidates.into_iter().collect();
            crate::AMPLIFIER_CANDIDATES.write().clone_from(&candidates);
            ws_handler.nodes.sync_amplifier_candidates(candidates);
        }),
    );
}

/// Executes a single popped [`HistoryEntry`] in `direction` (`Undo` or `Redo`), returning the
/// updated entry to place on the opposite stack, or `(failed_entry, error)` so callers can restore it.
async fn apply_history_entry(
    entry: HistoryEntry,
    direction: DeltaDirection,
    root_graph_id: Memo<Uuid>,
    workspace: ReadStore<GraphsWorkspaceState>,
    ws_handler: WorkSpaceSignalHandlers,
) -> Result<HistoryEntry, (HistoryEntry, String)> {
    match entry {
        HistoryEntry::Gui(GuiAction::SetViewport {
            from,
            to,
            coalescing,
        }) => {
            let target = match direction {
                DeltaDirection::Undo => &from,
                DeltaDirection::Redo => &to,
            };
            if workspace.tabs().contains_key(&target.graph_id) {
                ensure_tab_active(target.graph_id, ws_handler, root_graph_id, workspace).await;
                ws_handler.view.set_zoom(target.graph_id, target.zoom);
                ws_handler.view.set_shift(
                    target.graph_id,
                    Point2D::new(target.shift.0, target.shift.1),
                );
            }
            Ok(HistoryEntry::Gui(GuiAction::SetViewport {
                from,
                to,
                coalescing,
            }))
        }
        HistoryEntry::Document(delta) => {
            match api::apply_document_delta(delta.clone(), direction).await {
                Ok(r) => {
                    ws_handler.workspace.set_needs_saving(true);
                    *crate::SCENE_REVISION.write() += 1;
                    Box::pin(apply_document_changes(
                        r.changes,
                        r.jump,
                        root_graph_id,
                        workspace,
                        ws_handler,
                    ))
                    .await;
                    Ok(HistoryEntry::Document(r.updated_delta))
                }
                Err(err) => Err((HistoryEntry::Document(delta), err)),
            }
        }
        HistoryEntry::Composite(entries) => {
            let mut result_entries = Vec::with_capacity(entries.len());
            let mut iter: Box<dyn Iterator<Item = HistoryEntry>> = match direction {
                DeltaDirection::Redo => Box::new(entries.into_iter()),
                DeltaDirection::Undo => Box::new(entries.into_iter().rev()),
            };
            while let Some(sub) = iter.next() {
                match Box::pin(apply_history_entry(
                    sub,
                    direction,
                    root_graph_id,
                    workspace,
                    ws_handler,
                ))
                .await
                {
                    Ok(updated) => result_entries.push(updated),
                    Err((failed, err)) => {
                        let mut restored = result_entries;
                        restored.push(failed);
                        restored.extend(iter);
                        if matches!(direction, DeltaDirection::Undo) {
                            restored.reverse();
                        }
                        return Err((HistoryEntry::Composite(restored), err));
                    }
                }
            }
            if matches!(direction, DeltaDirection::Undo) {
                result_entries.reverse();
            }
            Ok(HistoryEntry::Composite(result_entries))
        }
    }
}

/// Applies the `DocumentChange`s returned by an undo/redo, by replaying each one through the exact
/// same `WorkSpaceSignalHandlers` calls the corresponding *normal* action already uses - so undo/redo
/// updates the canvas precisely, without reloading the whole workspace.
///
/// `NodeDetailsChanged`/`AnalyzerChanged`/`NodePatched` (custom properties, isometry, alignment, port
/// config, analyzer settings) aren't mirrored in `GraphStore` at all - only the properties panel shows
/// them. Rather than growing this function to know every such field, those three arms instead bump
/// `NODE_DETAILS_REFRESH`, a signal the properties panel's own `use_resource` reads unconditionally so it
/// refetches even when the selected node's identity hasn't changed (see that signal's doc comment).
#[allow(clippy::too_many_lines)]
async fn apply_document_changes(
    changes: Vec<DocumentChange>,
    jump: Option<JumpTarget>,
    root_graph_id: Memo<Uuid>,
    workspace: ReadStore<GraphsWorkspaceState>,
    ws_handler: WorkSpaceSignalHandlers,
) {
    for change in changes {
        match change {
            DocumentChange::NodeAdded { graph_id, node } => {
                ws_handler.nodes.add_optical_node(*node, graph_id);
            }
            DocumentChange::NodeRemoved { graph_id, uuid } => {
                ws_handler.nodes.remove_nodes(vec![uuid], graph_id);
            }
            DocumentChange::NodePatched {
                graph_id,
                uuid,
                name,
                inverted,
                gui_position,
                ..
            } => {
                if let Some(name) = name {
                    // Mirror the fan-out a normal rename does: propagate to every node referencing it.
                    if let Ok(node_refs_grouped) = api::get_node_references(uuid).await {
                        let ref_name = format!("ref ({name})");
                        for (group_id, ref_ids) in &node_refs_grouped {
                            for ref_id in ref_ids {
                                let new_name = if uuid == *ref_id {
                                    name.clone()
                                } else {
                                    ref_name.clone()
                                };
                                ws_handler
                                    .nodes
                                    .set_node_name(new_name, *ref_id, *group_id, true);
                            }
                        }
                    } else {
                        ws_handler.nodes.set_node_name(name, uuid, graph_id, true);
                    }
                }
                if let Some(inverted) = inverted {
                    ws_handler.nodes.invert_node(uuid, inverted, graph_id);
                }
                if let Some(Some(pos)) = gui_position {
                    let mut positions = HashMap::new();
                    positions.insert(uuid, Point2D::new(pos.0, pos.1));
                    ws_handler.nodes.update_node_positions(positions, graph_id);
                }
                // Fields not mirrored into GraphStore (isometry, alignment, ...) are only shown in the
                // properties panel, which re-fetches on its own via this counter - see its use_resource.
                *NODE_DETAILS_REFRESH.write() += 1;
            }
            DocumentChange::NodeDetailsChanged { .. } | DocumentChange::AnalyzerChanged { .. } => {
                *NODE_DETAILS_REFRESH.write() += 1;
            }
            DocumentChange::PumpScenarioAdded { .. } => {
                // Undoing a delete-all or redoing a create can bring the document from zero
                // scenarios to one - activate it rather than leaving the selection at `None`.
                ensure_a_scenario_is_active(ws_handler).await;
                *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
                *NODE_DETAILS_REFRESH.write() += 1;
            }
            DocumentChange::PumpScenarioRemoved { .. } => {
                // The active scenario itself might just have been un-deleted-from-under (undo) or
                // deleted (redo) - either way, its contents can no longer be trusted without a
                // refetch, and if it was the *removed* one, another scenario (if any remain) takes
                // over as active rather than leaving the selection at `None`.
                ensure_a_scenario_is_active(ws_handler).await;
                *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
                *NODE_DETAILS_REFRESH.write() += 1;
            }
            DocumentChange::PumpScenarioChanged { id } => {
                // The change carries no values (same reasoning as `NodeDetailsChanged` used to), so
                // if this is the scenario the canvas is currently showing, the only way to know
                // what it now amplifies is to re-fetch it.
                if crate::ACTIVE_PUMP_SCENARIO() == Some(id) {
                    refresh_active_scenario_gain_models(ws_handler).await;
                }
                *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
                *NODE_DETAILS_REFRESH.write() += 1;
            }
            DocumentChange::AnalyzerMoved { id, gui_position } => {
                // Analyzers live at the root scenery; move the analyzer's canvas node back on
                // undo/redo (a details refresh alone wouldn't touch its position).
                let mut positions = HashMap::new();
                positions.insert(id, Point2D::new(gui_position.0, gui_position.1));
                ws_handler
                    .nodes
                    .update_node_positions(positions, *root_graph_id.read());
            }
            DocumentChange::AnalyzerRenamed { id, name } => {
                // Update the canvas label on undo/redo of a rename (a details refresh alone
                // doesn't touch the NodeElement name stored in the graph store).
                ws_handler
                    .nodes
                    .set_node_name(name, id, *root_graph_id.read(), false);
                *NODE_DETAILS_REFRESH.write() += 1;
            }
            DocumentChange::EdgeAdded {
                graph_id,
                connect_info,
            } => {
                ws_handler.edges.add_edge(connect_info, graph_id);
            }
            DocumentChange::EdgeRemoved {
                graph_id,
                connect_info,
            } => {
                ws_handler.edges.delete_edge(connect_info, graph_id);
            }
            DocumentChange::EdgeUpdated {
                graph_id,
                connect_info,
            } => {
                ws_handler.edges.update_edge(connect_info, graph_id);
            }
            DocumentChange::AnalyzerAdded { analyzer } => {
                ws_handler.nodes.add_analyzer_node(
                    NewAnalyzerInfo::from(analyzer.info.clone()),
                    analyzer.id,
                    *root_graph_id.read(),
                );
                // Restore the custom name when undoing a deletion if one was set
                if let Some(name) = analyzer.info.name() {
                    ws_handler.nodes.set_node_name(
                        name.to_string(),
                        analyzer.id,
                        *root_graph_id.read(),
                        false,
                    );
                }
            }
            DocumentChange::AnalyzerRemoved { id } => {
                ws_handler
                    .nodes
                    .remove_nodes(vec![id], *root_graph_id.read());
            }
            DocumentChange::GraphClosed { graph_id } => {
                // The group was dissolved (e.g. undo of convert-to-group); close its tab if open so
                // the view doesn't keep showing a group that no longer exists. `remove_tabs` also
                // switches away to the root tab if this was the active one.
                ws_handler.workspace.remove_tabs(vec![graph_id]);
            }
            DocumentChange::GraphNeedsRefresh { graph_id, .. } => {
                // A structural/port-map cascade is reported this way: re-fetch the whole tab. Where the
                // view lands is decided by the `jump` target below, not here.
                if workspace.tabs().contains_key(&graph_id) {
                    ws_handler.nodes.clear_graph_store(graph_id);
                    process_fill_graph_of_group(
                        root_graph_id.into(),
                        graph_id,
                        ws_handler,
                        false,
                        workspace,
                    )
                    .await;
                }
            }
            DocumentChange::AmplifierNodesChanged => {
                refresh_amplifier_candidates(ws_handler).await;
                // A candidacy change can add or remove a row from every scenario's editor, the same
                // reasoning `PumpScenarioAdded` above follows.
                *crate::PUMP_SCENARIO_LIST_REFRESH.write() += 1;
            }
            // Nothing to replay here: the undo/redo raised `SCENE_REVISION`, on which the Setup
            // view and the 3D view fetch the medium and the placement again.
            DocumentChange::AmbientMaterialChanged => {}
        }
    }

    // Focus the change the backend named (see `Command::jump_target`): switch to its tab, select the node
    // if the change was about one, and ask the node editor to open its panel if it belongs to one.
    // Authoritative and direction-consistent - no client-side reconstruction from the change list.
    if let Some(JumpTarget {
        graph_id,
        node,
        panel,
        source_port,
    }) = jump
    {
        ensure_tab_active(graph_id, ws_handler, root_graph_id, workspace).await;
        if let Some(node) = node {
            // The jump exists to show the user what was just undone/redone, so the sidebar has to be
            // showing the node editor - a collapsed sidebar, or one left on the amplifier overview,
            // would swallow the change entirely.
            *crate::SIDEBAR_VIEW.write() = SidebarView::NodeProperties;
            *crate::SIDEBAR_COLLAPSED.write() = false;
            // The tab is loaded now, so read the node's kind for the selection bookkeeping (analyzers are
            // not optical); default to optical if it isn't in the store yet.
            let is_optical =
                workspace
                    .tabs()
                    .get(graph_id)
                    .and_then(|g| {
                        g.graph_store().nodes().read().get(&node).map(
                            crate::components::scenery_editor::node::NodeElement::is_optical_node,
                        )
                    })
                    .unwrap_or(true);
            ws_handler
                .nodes
                .set_node_active(graph_id, node, is_optical, 0);
            // Held until the node's editor loads and opens the panel, then cleared by it - see
            // `OpticalNodeEditor`.
            if let Some(panel) = panel {
                *PENDING_PANEL_OPEN.write() = Some((node, panel));
            }
            // An analyzer source-mapping change has no `NodeEditorPanel` - address the specific source-port
            // card instead. Held until the matching card in the analyzer editor expands+scrolls to itself
            // and clears it - see the analyzer source editors.
            if let Some(source_port) = source_port {
                *PENDING_SOURCE_CARD_OPEN.write() = Some((node, source_port));
            }
        }
    }
}

/// Makes `graph_id` the active tab if it isn't already, opening it first (via
/// `process_open_group_tab`, fetching its display name) if it isn't open yet - the shared "make sure
/// the user is looking at this tab" primitive, mirroring `process_jump_to_mapped_port`'s tab-switch
/// logic, reused by both the node-editor auto-select feature and structural-change jumps above.
async fn ensure_tab_active(
    graph_id: Uuid,
    ws_handler: WorkSpaceSignalHandlers,
    root_graph_id: Memo<Uuid>,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    if *workspace.active_tab().read() == graph_id {
        return;
    }
    // Judge "already open" by tab-bar visibility, not data existence: a group can be silently
    // seeded into `tabs()` by `ensure_group_tab` (e.g. when two nodes are grouped) without ever
    // being added to `tab_order`, and `set_active_tab` alone would then point `active_tab` at a tab
    // the tab bar never renders - so the group would never visibly open. Route that case through
    // `process_open_group_tab`, which adds it to `tab_order` and fills it. Mirrors `OpenGroupTab`.
    if workspace.tab_order().read().contains(&graph_id) {
        ws_handler.workspace.set_active_tab(graph_id);
    } else if let Ok(group_info) = api::get_node_info(graph_id).await {
        process_open_group_tab(
            graph_id,
            group_info.name,
            ws_handler,
            root_graph_id.into(),
            workspace,
        )
        .await;
    }
}

/// Measures where the canvas of `graph_id` sits in the window and stores it for that graph.
///
/// # Arguments
///
/// * `ws_handler` - the handlers the measurement is stored through.
/// * `graph_id` - the graph whose canvas (the element `editor_<id>`) is measured.
///
/// A graph whose tab is hidden measures as an empty rectangle; that result is dropped rather than
/// stored, so the graph keeps the rectangle it had while it was last on screen. Its view measures
/// itself again as soon as it is shown, because showing it resizes it.
async fn process_get_editor_area(ws_handler: WorkSpaceSignalHandlers, graph_id: Uuid) {
    let element_id = format!("editor_{}", graph_id.as_simple());
    let js = format!(
        r"
        let el = document.getElementById('{element_id}');
        if (!el) {{
            dioxus.send(null);
        }} else {{
            let r = el.getBoundingClientRect();
            dioxus.send({{
                x: r.x,
                y: r.y,
                width: r.width,
                height: r.height
            }});
        }}
        "
    );
    let mut eval = dioxus::document::eval(&js);
    if let Ok(rect) = eval.recv::<Value>().await
        && let (Some(x), Some(y), Some(width), Some(height)) = (
            rect["x"].as_f64(),
            rect["y"].as_f64(),
            rect["width"].as_f64(),
            rect["height"].as_f64(),
        )
    {
        let editor_area = Rect::new(Point2D::new(x, y), Size2D::new(width, height));
        if !editor_area.is_empty() {
            ws_handler
                .workspace
                .set_graph_editor_area(graph_id, editor_area);
        }
    }
}

/// Gives the keyboard focus to the canvas of `graph_id` (the element `editor_<id>`) as soon as it is
/// on screen, trying for up to 30 frames.
///
/// Opening a group hides the tab that held the focus; without this, Ctrl+C/X/V in the opened group
/// would do nothing until the user clicks into it.
///
/// # Arguments
///
/// * `graph_id` - the graph whose canvas is to be focused.
async fn focus_graph_canvas(graph_id: Uuid) {
    let element_id = format!("editor_{}", graph_id.as_simple());
    let js = format!(
        r"
        let tries = 0;
        (function focusCanvas() {{
            let el = document.getElementById('{element_id}');
            if (el && el.offsetParent !== null) {{
                el.focus({{ preventScroll: true }});
            }} else if (++tries < 30) {{
                requestAnimationFrame(focusCanvas);
            }}
        }})();
        "
    );
    let _ = dioxus::document::eval(&js).await;
}

async fn process_jump_to_mapped_port(
    root_scenery_id: ReadSignal<Uuid>,
    workspace: ReadStore<GraphsWorkspaceState>,
    ws_handler: WorkSpaceSignalHandlers,
    mapped_node_id: Uuid,
    parent_id: Uuid,
    parent_name: String,
) {
    let group_tab_already_open = workspace.tabs().contains_key(&parent_id);
    if group_tab_already_open {
        ws_handler.workspace.set_active_tab(parent_id);
    } else {
        process_open_group_tab(
            parent_id,
            parent_name,
            ws_handler,
            root_scenery_id,
            workspace,
        )
        .await;
    }

    ws_handler
        .nodes
        .set_node_active(parent_id, mapped_node_id, true, 0);
}

async fn process_add_edge(
    connect_info: ConnectInfo,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
) {
    eval_action_run(
        api::post_add_connection(connect_info, graph_id).await,
        Some(move |res: MutationResult<ConnectInfo>| {
            crate::UNDO_HISTORY.write().push_document_delta(res.delta);
            ws_handler.edges.add_edge(res.data, graph_id);
        }),
    );
}

/// Deletes a whole multi-node selection - optical nodes and analyzers alike - in one request via the
/// batch endpoint (`api::delete_nodes`), so a single undo restores the entire selection at once. The
/// backend classifies each id itself, deleting optical nodes from the scenery graph and analyzers from
/// the document, and folds every removal into one undo step.
async fn process_delete_nodes(
    node_ids: Vec<Uuid>,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
) {
    eval_action_run(
        api::delete_nodes(node_ids).await,
        Some(move |res: MutationResult<DeleteNodeResponse>| {
            crate::UNDO_HISTORY.write().push_document_delta(res.delta);
            let response = res.data;
            // Analyzers are drawn as pseudo-nodes and live in the same canvas node store as optical
            // nodes, so both reported lists funnel into one `remove_nodes` call.
            let mut removed = response.deleted_nodes;
            removed.extend(response.deleted_analyzers);
            ws_handler.nodes.remove_nodes(removed, graph_id);
            prune_removed_port_mappings(ws_handler, response.removed_port_mappings);
            for (group_id, edge) in response.disconnected_connections {
                ws_handler.edges.delete_edge(edge, group_id);
            }
        }),
    );
}

/// Prunes each entry a backend response reported as a removed port mapping (shape
/// `(group_id, node_id, external_port_name, port_type)`) from both the workspace's port-map list and the
/// group node's displayed port handles. Shared by the delete, cut, and remove-port-map handlers, whose
/// response DTOs deliberately carry the same tuple shape for exactly this reuse.
fn prune_removed_port_mappings(
    ws_handler: WorkSpaceSignalHandlers,
    removed_port_mappings: Vec<(Uuid, Uuid, String, PortType)>,
) {
    let mut changed_groups = HashSet::new();
    for (group_id, _node_id, external_port_name, port_type) in removed_port_mappings {
        ws_handler
            .workspace
            .remove_port_map_entry(group_id, external_port_name.clone());
        ws_handler
            .nodes
            .remove_group_port(external_port_name, group_id, port_type);
        changed_groups.insert(group_id);
    }
    // This function is also called from a sync `eval_action_run` callback (`process_delete_nodes`),
    // so it can't simply `.await` the reference fan-out itself - spawn it instead, same as the two
    // other fire-and-forget refreshes below in this file.
    for group_id in changed_groups {
        spawn(async move {
            refresh_reference_ports(ws_handler, group_id).await;
        });
    }
}

/// Populates a group's external port-map entries in the workspace from a backend `PortMappingsResponse`
/// (input and output mappings are added the same way). Shared by `refresh_group_ports` and
/// `process_fill_graph_of_group`.
fn apply_port_mappings(
    ws_handler: WorkSpaceSignalHandlers,
    group_id: Uuid,
    response: &PortMappingsResponse,
) {
    for (group_port_name, (mapped_node_id, mapped_node_port_name)) in
        response.inputs.iter().chain(response.outputs.iter())
    {
        ws_handler.workspace.add_port_map(
            group_id,
            group_port_name.clone(),
            mapped_node_port_name.clone(),
            *mapped_node_id,
        );
    }
}

/// Refreshes a single group's external port-map list and its displayed port-name handles from the
/// backend's current state. Used both for a group that was just pasted into (its content is new to the
/// GUI) and for a group that nodes were just cut *out of* (its port maps/handles may have shrunk and need
/// to be reconciled with the now-authoritative backend state).
async fn refresh_group_ports(ws_handler: WorkSpaceSignalHandlers, group_id: Uuid) {
    eval_action_run(
        api::get_port_maps_of_group(group_id).await,
        Some(move |response: PortMappingsResponse| {
            apply_port_mappings(ws_handler, group_id, &response);
        }),
    );
    eval_action_run(
        api::get_ports_of_group(group_id).await,
        Some(move |ports_config: NodePortsResponse| {
            let input_ports = ports_config.inputs.into_iter().collect();
            let output_ports = ports_config.outputs.into_iter().collect();
            ws_handler
                .nodes
                .update_group_ports(input_ports, output_ports, group_id);
        }),
    );
    refresh_reference_ports(ws_handler, group_id).await;
}

/// A `NodeReference` elsewhere in the workspace mirrors its target's ports live on the backend (through
/// its own inversion, if any), but the GUI only snapshots them once, at reference-creation or tab-open
/// time. Re-fetch and patch every open tab's cached reference to `group_id` the same way a group's own
/// box is patched above - reusing the same discovery (`GET /{uuid}/references`) the rename fan-out
/// already relies on (`node_config_editor.rs`). Fetches each reference's ports through its *own* uuid
/// (not `group_id`'s) so a reference's own inversion state is respected.
async fn refresh_reference_ports(ws_handler: WorkSpaceSignalHandlers, group_id: Uuid) {
    let Ok(node_refs_grouped) = api::get_node_references(group_id).await else {
        return;
    };
    for ref_id in node_refs_grouped
        .into_values()
        .flatten()
        .filter(|id| *id != group_id)
    {
        eval_action_run(
            api::get_ports_of_group(ref_id).await,
            Some(move |ports_config: NodePortsResponse| {
                let input_ports = ports_config.inputs.into_iter().collect();
                let output_ports = ports_config.outputs.into_iter().collect();
                ws_handler
                    .nodes
                    .update_group_ports(input_ports, output_ports, ref_id);
            }),
        );
    }
}

async fn process_paste_nodes(
    pos: Point2D<f64>,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
    root_scenery_id: Memo<Uuid>,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    match api::post_paste_nodes(graph_id, pos).await {
        Ok(MutationResult {
            data:
                PasteNodesResponse {
                    pasted_nodes,
                    pasted_analyzers,
                    pasted_connections,
                },
            delta,
        }) => {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            let mut pasted_groups = Vec::<Uuid>::new();
            for (graph_id, n) in &pasted_nodes {
                for node in n {
                    ws_handler.nodes.add_optical_node(node.clone(), *graph_id);
                    if node.node_type() == "group" {
                        pasted_groups.push(node.uuid());
                    }
                }
            }
            for a in &pasted_analyzers {
                let analyzer_id = a.id; // <-- ID aus dem DTO
                ws_handler.nodes.add_analyzer_node(
                    NewAnalyzerInfo::from(a.info.clone()), // <-- info aus dem DTO extrahieren
                    analyzer_id,
                    graph_id,
                );
            }

            let pasted_a_group = !pasted_groups.is_empty();
            for group_id in pasted_groups {
                refresh_group_ports(ws_handler, group_id).await;
            }
            if pasted_a_group {
                // A pasted group's own box, shown in `graph_id` (the tab the paste landed in),
                // needs its ports/mapped marker to appear too. `refresh_group_ports` above patches
                // the box's existing `NodeElement` in place via a cross-tab scan, but that patch
                // isn't triggering a redraw (same known gap already sidestepped for drag-into-group
                // - see `process_drop_nodes_into_group`). Re-fetch `graph_id`'s own children as
                // full `NodeInfo` instead - the same proven-correct mechanism a manual tab
                // close+reopen already goes through. No autolayout/re-centering: this is a
                // background data refresh of a tab the user is already looking at, not a fresh
                // open.
                process_fill_graph_of_group(
                    root_scenery_id.into(),
                    graph_id,
                    ws_handler,
                    false,
                    workspace,
                )
                .await;
            }

            for (graph_id, edges) in &pasted_connections {
                for edge in edges {
                    ws_handler.edges.add_edge(edge.clone(), *graph_id);
                }
            }

            // A copy of an amplifier is itself an amplifier candidate, possibly already configured
            // in the active scenario (see `propagate_amplifier_state` on the backend). Neither the
            // document-wide candidate cache nor the active scenario's gain-model cache knows that yet
            // - both are re-fetched here and bulk-synced onto every open tab's canvas, the same way
            // any other action that can change either does.
            refresh_amplifier_candidates(ws_handler).await;
            refresh_active_scenario_gain_models(ws_handler).await;
        }
        Err(e) => {
            OPOSSUM_UI_LOGS
                .write()
                .add_log(&format!("Error while pasting node/s: {e}"));
        }
    }
}

/// Applies a UUID-preserving cut+paste (a *move*, not a duplicate - see [`api::post_cut_nodes`]).
///
/// Unlike [`process_paste_nodes`], nothing new is created and nothing is deleted: cut nodes keep their
/// uuids. Nodes that stayed in the target group are repositioned in place (the common "cut and paste in the
/// same scenery" case); nodes cut out of another group are relocated - removed from their source tab and
/// re-shown in the target tab via a background refill, exactly as a drag-drop move does
/// (`process_drop_nodes_into_group`). References to any cut node keep resolving with no GUI action needed,
/// since no uuid changed.
async fn process_cut_nodes(
    pos: Point2D<f64>,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
    root_scenery_id: Memo<Uuid>,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    match api::post_cut_nodes(graph_id, pos).await {
        Ok(MutationResult {
            data:
                CutNodesResponse {
                    relocated_nodes,
                    repositioned,
                    new_connections,
                    removed_connections,
                    port_map_groups_changed,
                    removed_port_mappings,
                },
            delta,
        }) => {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            let root_id = *root_scenery_id.read();

            // Nodes/analyzers that stayed put: update their positions in place (optical nodes live in the
            // target tab, analyzers at the root), so the common same-tab paste needs no full tab refill.
            let mut optical_positions = HashMap::new();
            let mut analyzer_positions = HashMap::new();
            for update in &repositioned {
                let point = Point2D::new(update.gui_position.0, update.gui_position.1);
                if update.is_optical {
                    optical_positions.insert(update.uuid, point);
                } else {
                    analyzer_positions.insert(update.uuid, point);
                }
            }
            if !optical_positions.is_empty() {
                ws_handler
                    .nodes
                    .update_node_positions(optical_positions, graph_id);
            }
            if !analyzer_positions.is_empty() {
                ws_handler
                    .nodes
                    .update_node_positions(analyzer_positions, root_id);
            }

            // Cut side effects (severed links to nodes left out of the cut, plus any port-map entry
            // removed with no replacement) - reflect exactly what the backend reports. Can be non-empty
            // even without a relocation: a same-group cut still severs links to uncut siblings.
            for (group_id, edge) in new_connections {
                ws_handler.edges.add_edge(edge, group_id);
            }
            for (group_id, edge) in removed_connections {
                ws_handler.edges.delete_edge(edge, group_id);
            }
            prune_removed_port_mappings(ws_handler, removed_port_mappings);

            // Relocations: drop each moved node from its source tab; the target and source tabs are then
            // refilled from the now-authoritative backend state so the moved nodes reappear in the target
            // at their shifted positions (and any relocated group box shows its correct ports).
            let source_groups: HashSet<Uuid> = relocated_nodes
                .iter()
                .map(|r: &RelocatedNode| r.from_group_id)
                .collect();
            for relocated in &relocated_nodes {
                ws_handler
                    .nodes
                    .remove_nodes(vec![relocated.node.uuid()], relocated.from_group_id);
            }

            // A same-group cut can sever one of its own nodes' exposed port-map chains without any node
            // relocating, so this refresh is gated on `port_map_groups_changed` alone, independent of
            // whether a relocation happened below.
            if !port_map_groups_changed.is_empty() {
                for group_id in port_map_groups_changed
                    .iter()
                    .copied()
                    .chain(std::iter::once(graph_id))
                {
                    ensure_group_tab_exists(group_id, ws_handler, workspace).await;
                }
                for group_id in port_map_groups_changed {
                    refresh_group_ports(ws_handler, group_id).await;
                }
            }

            if !relocated_nodes.is_empty() {
                // Refill the target tab (adds the relocated nodes) and each source tab it left, if open.
                process_fill_graph_of_group(
                    root_scenery_id.into(),
                    graph_id,
                    ws_handler,
                    false,
                    workspace,
                )
                .await;
                for group_id in source_groups {
                    if workspace.tabs().contains_key(&group_id) {
                        process_fill_graph_of_group(
                            root_scenery_id.into(),
                            group_id,
                            ws_handler,
                            false,
                            workspace,
                        )
                        .await;
                    }
                }
            }
        }
        Err(e) => {
            OPOSSUM_UI_LOGS
                .write()
                .add_log(&format!("Error while cutting node/s: {e}"));
        }
    }
}

async fn process_copy_nodes(nodes: HashSet<Uuid>) {
    eval_action_run(api::post_copy_nodes(nodes).await, None::<fn(String)>);
}
async fn process_delete_edge(
    connect_info: ConnectInfo,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
) {
    eval_action_run(
        api::delete_connection(connect_info.clone(), graph_id).await,
        Some(move |delta| {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            ws_handler.edges.delete_edge(connect_info, graph_id);
        }),
    );
}
async fn process_update_edge(
    connect_info: ConnectInfo,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
) {
    let update_connection_request = UpdateConnectionRequest {
        src_uuid: connect_info.src_uuid(),
        src_port: connect_info.src_port().to_string(),
        distance: connect_info.distance(),
    };
    match api::update_distance(update_connection_request, graph_id).await {
        Ok(delta) => {
            ws_handler.edges.update_edge(connect_info, graph_id);
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            *crate::SCENE_REVISION.write() += 1;
        }
        Err(err_str) => {
            OPOSSUM_UI_LOGS.write().add_log(&err_str);
            // Bump the parent-owned reset counter instead of mutating a child-owned Signal.
            ws_handler.edges.reset_edge_input(connect_info, graph_id);
        }
    }
}
async fn process_optimize_layout(
    workspace: ReadStore<GraphsWorkspaceState>,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
    record_undo: bool,
) {
    // --- READ PHASE: Fetch nodes, edges, mapped ports and the size of the view ---
    let (nodes, edges, mapped_ports, view) = {
        let graph = workspace.tabs().get(graph_id);
        let Some(graph) = graph else {
            OPOSSUM_UI_LOGS.write().add_log(&format!(
                "No graph with id '{}' found",
                graph_id.as_simple()
            ));
            return;
        };

        let store = graph.graph_store();
        let raw_edges = store.edges().read().clone();

        // Extract inner ConnectInfo instances from EdgeElements for layout calculation
        let connect_infos: Vec<ConnectInfo> = raw_edges.iter().map(|e| e.info().clone()).collect();

        (
            store.nodes().read().clone(),
            connect_infos,
            store.mapped_ports().read().clone(),
            workspace.get_view_port_size(graph_id),
        )
    };

    // --- CALCULATION PHASE: Determine new positions (Pure) ---
    let new_positions = optimize_layout(&nodes, &edges, &mapped_ports, view);

    // --- ASYNC PHASE: sync with backend, batched into a single undo step ---
    let updates: Vec<PositionUpdate> = new_positions
        .iter()
        .map(|(node_id, pos)| {
            let is_optical = nodes
                .get(node_id)
                .is_none_or(|node| matches!(node.node_type(), NodeType::Optical(_)));
            PositionUpdate {
                uuid: *node_id,
                is_optical,
                gui_position: (pos.x, pos.y),
            }
        })
        .collect();

    // --- WRITE PHASE: update UI state if the sync succeeded ---
    eval_action_run(
        api::patch_positions(updates).await,
        Some(move |delta| {
            if record_undo {
                crate::UNDO_HISTORY.write().push_document_delta(delta);
            }
            ws_handler
                .nodes
                .update_node_positions(new_positions, graph_id);
        }),
    );
}

async fn process_add_analyzer(
    analyzer_type: AnalyzerType,
    workspace: ReadStore<GraphsWorkspaceState>,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
) {
    // ----- READ PHASE -----
    let new_analyzer_info = {
        let graph = workspace.tabs().get(graph_id);

        let Some(graph) = graph else {
            OPOSSUM_UI_LOGS.write().add_log(&format!(
                "No graph with id '{}' found",
                graph_id.as_simple()
            ));
            return;
        };

        let editor_state = graph.editor_state();
        let graph_store = graph.graph_store();

        let zoom = *editor_state.zoom().peek();
        let shift = *editor_state.shift().peek();
        let center = workspace.get_view_port_center(graph_id);

        let proposed_pos = ((center.x - shift.x) / zoom, (center.y - shift.y) / zoom);

        let existing_positions: Vec<_> = graph_store
            .nodes()
            .read()
            .values()
            .map(|n| (n.pos().x, n.pos().y))
            .collect();

        let final_pos = find_suitable_element_position(proposed_pos, &existing_positions);

        // Retrieve user-defined default wavelength from application configuration
        let default_wvl = crate::APP_CONFIG.read().default_wavelength();

        // Pass the default wavelength into the creation request payload
        NewAnalyzerInfo::new(analyzer_type, final_pos, Some(default_wvl))
    };

    eval_action_run(
        api::post_add_analyzer(new_analyzer_info.clone()).await,
        Some(move |res: MutationResult<Uuid>| {
            crate::UNDO_HISTORY.write().push_document_delta(res.delta);
            ws_handler
                .nodes
                .add_analyzer_node(new_analyzer_info, res.data, graph_id);
        }),
    );
}

async fn process_add_reference_node(
    new_ref_node: NewRefNode,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
) {
    let result = api::post_add_ref_node(new_ref_node, graph_id).await;
    eval_action_run(
        result,
        Some(move |res: MutationResult<NodeInfo>| {
            crate::UNDO_HISTORY.write().push_document_delta(res.delta);
            ws_handler.nodes.add_reference_node(res.data, graph_id);
        }),
    );
}

async fn process_add_optic_node(
    new_node_type_string: &str,
    workspace: ReadStore<GraphsWorkspaceState>,
    ws_handler: WorkSpaceSignalHandlers,
    graph_id: Uuid,
) {
    // ----- READ PHASE -----
    let new_node_info = {
        let editor_state_opt = workspace.tabs().get(graph_id).map(|g| g.editor_state());
        let graph_store_opt = workspace.tabs().get(graph_id).map(|g| g.graph_store());

        let (Some(graph_store), Some(editor_state)) = (graph_store_opt, editor_state_opt) else {
            OPOSSUM_UI_LOGS.write().add_log(&format!(
                "No graph with id '{}' found",
                graph_id.as_simple()
            ));
            return;
        };

        let zoom = *editor_state.zoom().peek();

        let shift = *editor_state.shift().peek();
        let center = workspace.get_view_port_center(graph_id);
        let proposed_pos = (
            (center.x - shift.x - NODE_WIDTH / 2.) / zoom,
            (center.y - shift.y - DEFAULT_NODE_HEIGHT / 2.0) / zoom,
        );

        let existing_positions: Vec<_> = graph_store
            .nodes()
            .read()
            .values()
            .map(|n| (n.pos().x, n.pos().y))
            .collect();

        let final_pos = find_suitable_element_position(proposed_pos, &existing_positions);

        NewNode::new(new_node_type_string.to_lowercase(), final_pos)
    };

    // ----- ASYNC PHASE -----
    let result = api::post_add_node(new_node_info, graph_id).await;

    // ----- WRITE PHASE -----
    eval_action_run(
        result,
        Some(move |res: MutationResult<NodeInfo>| {
            crate::UNDO_HISTORY.write().push_document_delta(res.delta);
            ws_handler.nodes.add_optical_node(res.data, graph_id);
        }),
    );
}

fn find_suitable_element_position(
    proposed_position: (f64, f64),
    existing_element_positions: &[(f64, f64)],
) -> (f64, f64) {
    let mut final_position = proposed_position;
    let min_dist_squared = MIN_NODE_DISTANCE_RADIUS.powi(2);
    for _ in 0..NODE_PLACEMENT_MAX_ITERATIONS {
        let has_collision = existing_element_positions.iter().any(|&(pos_x, pos_y)| {
            let dist_x = final_position.0 - pos_x;
            let dist_y = final_position.1 - pos_y;
            let dist_sq = dist_x.mul_add(dist_x, dist_y * dist_y);
            dist_sq < min_dist_squared
        });
        if has_collision {
            final_position.0 += MIN_NODE_DISTANCE_RADIUS;
            final_position.1 += MIN_NODE_DISTANCE_RADIUS;
        } else {
            return final_position;
        }
    }
    final_position // fallback: return last position after reaching max iterations
}

async fn process_remove_port_map(
    group_id: Uuid,
    group_port_name: String,
    port_type: PortType,
    ws_handler: WorkSpaceSignalHandlers,
) {
    match api::remove_port_map(group_port_name, group_id, port_type).await {
        Ok(MutationResult {
            data: response,
            delta,
        }) => {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            if response.port_removed {
                // Removing a mapping can cascade outward through however many groups it's
                // chained through (see `remove_port_map_cascade` on the backend) - apply exactly
                // what's reported for each level: prune the internal "mapped" bookkeeping and
                // shrink that group's own displayed port handle, same pattern already used for a
                // deleted node's port mapping (`process_delete_node`).
                prune_removed_port_mappings(ws_handler, response.removed_port_mappings);
                for (owning_group_id, edge) in response.disconnected_connections {
                    ws_handler.edges.delete_edge(edge, owning_group_id);
                }
            } else {
                OPOSSUM_UI_LOGS
                    .write()
                    .add_log("Could not remove port mapping!");
            }
        }
        Err(err_str) => {
            OPOSSUM_UI_LOGS.write().add_log(&err_str);
        }
    }
}

async fn process_add_port_map(
    port_type: PortType,
    group_port_name: String,
    mapped_node_port_name: String,
    mapped_node_id: Uuid,
    group_id: Uuid,
    ws_handler: WorkSpaceSignalHandlers,
) {
    match api::add_port_map(
        port_type,
        group_port_name.clone(),
        mapped_node_port_name.clone(),
        mapped_node_id,
        group_id,
    )
    .await
    {
        Ok(MutationResult {
            data: response,
            delta,
        }) => {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            ws_handler.workspace.add_port_map(
                group_id,
                group_port_name,
                mapped_node_port_name,
                mapped_node_id,
            );
            ws_handler
                .nodes
                .update_group_ports(response.inputs, response.outputs, group_id);
            refresh_reference_ports(ws_handler, group_id).await;
        }
        Err(err_str) => {
            OPOSSUM_UI_LOGS.write().add_log(&err_str);
        }
    }
}

/// Silently seed a tab for `group_id` if it doesn't exist yet (e.g. a subgroup that was just
/// created but never opened), so subsequent writes into its own graph store - nodes, edges, port
/// maps - actually land instead of silently no-op'ing against a tab that was never created. Does
/// not touch `tab_order`/`active_tab`, so it never pops open a tab the user didn't ask for.
async fn ensure_group_tab_exists(
    group_id: Uuid,
    ws_handler: WorkSpaceSignalHandlers,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    if workspace.tabs().contains_key(&group_id) {
        return;
    }
    if let Ok(hierarchy) = api::get_group_hierarchy(group_id).await {
        let name = hierarchy.last().map_or_default(|(_, name)| name.clone());
        ws_handler.workspace.ensure_group_tab(GraphInfo {
            name,
            id: group_id,
            hierarchy,
        });
    }
}

async fn process_drop_nodes_into_group(
    nodes: Vec<Uuid>,
    from_group_id: Uuid,
    drop_group_id: Uuid,
    ws_handler: WorkSpaceSignalHandlers,
    root_scenery_id: Memo<Uuid>,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    match api::drop_nodes_into_group(nodes.clone(), from_group_id, drop_group_id).await {
        Ok(MutationResult {
            data: response,
            delta,
        }) => {
            crate::UNDO_HISTORY.write().push_document_delta(delta);
            ws_handler.nodes.remove_nodes(nodes, from_group_id);
            if let Some(note) = response.note {
                OPOSSUM_UI_LOGS.write().add_log(&note);
            }
            // A moved node's connection to a sibling left behind, or to an external node via a
            // pre-existing port mapping, is preserved rather than dropped - rerouted through a new
            // mapping on the destination group (or reconnected directly if the other endpoint already
            // lives there). Reflect exactly what the backend reports: new edges, torn-down old ones, and
            // any port-map entry removed with no replacement under the same name (a purely additive
            // refresh below wouldn't otherwise notice a key that's simply gone).
            for (group_id, edge) in response.new_connections {
                ws_handler.edges.add_edge(edge, group_id);
            }
            for (group_id, edge) in response.removed_connections {
                ws_handler.edges.delete_edge(edge, group_id);
            }
            for (group_id, _node_id, external_port_name, _port_type) in
                response.removed_port_mappings
            {
                ws_handler
                    .workspace
                    .remove_port_map_entry(group_id, external_port_name);
            }
            // The destination group (and any other group whose port map changed) may never have
            // been opened before - make sure its tab exists before writing into it below.
            for group_id in response
                .port_map_groups_changed
                .iter()
                .copied()
                .chain(std::iter::once(drop_group_id))
            {
                ensure_group_tab_exists(group_id, ws_handler, workspace).await;
            }
            for group_id in response.port_map_groups_changed {
                refresh_group_ports(ws_handler, group_id).await;
            }

            process_fill_graph_of_group(
                root_scenery_id.into(),
                drop_group_id,
                ws_handler,
                false,
                workspace,
            )
            .await;

            // The subgroup's box, as shown in `from_group_id`'s own (already-open) tab, needs its
            // new port(s) and "mapped" marker to appear too. `refresh_group_ports` above patches
            // the box's existing `NodeElement` in place via a cross-tab scan, but that patch isn't
            // triggering a redraw. Re-fetch `from_group_id`'s own children as full `NodeInfo`
            // instead - the same proven-correct mechanism a manual tab close+reopen already goes
            // through - to rebuild the subgroup's `NodeElement` (ports included) from scratch. No
            // autolayout/re-centering: this is a background data refresh of a tab the user is
            // already actively looking at, not a fresh open.
            process_fill_graph_of_group(
                root_scenery_id.into(),
                from_group_id,
                ws_handler,
                false,
                workspace,
            )
            .await;

            // If the moved node had its own external mapping, `from_group_id`'s own port map got
            // repointed too (same external name, new internal target) - so `from_group_id`'s own
            // box, as shown one level further out in *its* parent's tab, needs the same redraw
            // sidestep as above. `GraphInfo::get_parent` has its own off-by-one for a group that's
            // a *direct* child of the root (returns `None` instead of `Some(root)`) - mirror the
            // same root-id fallback `hooks.rs`'s context menu already uses for that case, and skip
            // entirely when `from_group_id` is the root itself (calling `get_parent` on a
            // single-entry hierarchy underflows).
            let root_id = *root_scenery_id.read();
            if from_group_id != root_id {
                let from_group_parent_id = workspace
                    .tabs()
                    .get(from_group_id)
                    .and_then(|g| g.graph_info().read().get_parent())
                    .map_or(root_id, |(id, _)| id);
                process_fill_graph_of_group(
                    root_scenery_id.into(),
                    from_group_parent_id,
                    ws_handler,
                    false,
                    workspace,
                )
                .await;
            }
        }
        Err(err_str) => {
            OPOSSUM_UI_LOGS.write().add_log(&err_str);
        }
    }

    ws_handler.nodes.remove_droppable_group();
}

async fn process_convert_nodes_to_group(
    nodes: Vec<Uuid>,
    current_group_id: Uuid,
    ws_handler: WorkSpaceSignalHandlers,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    if !nodes.is_empty() {
        // guard, if the nodes vector is empty (e.g. all nodes filtered out before)
        match api::convert_nodes_to_group(nodes.clone(), current_group_id).await {
            Ok(MutationResult {
                data: response,
                delta,
            }) => {
                crate::UNDO_HISTORY.write().push_document_delta(delta);
                let new_group_id = response.new_group.uuid();

                // remove nodes that have been converted to a group from graph
                ws_handler.nodes.remove_nodes(nodes, current_group_id);

                // Add the new group node - built server-side from a `NodeInfo` already fully
                // resolved (ports included, reflecting any pre-existing mapping a converted node
                // had that got rerouted through it), so its box shows correctly immediately.
                // Unlike patching an *existing* node's ports in place cross-tab (the known
                // `update_group_ports_handler` redraw gap - see `process_drop_nodes_into_group`),
                // inserting a brand-new node doesn't hit that issue: the node list's key set
                // changes, which does reliably trigger a redraw.
                ws_handler
                    .nodes
                    .add_optical_node(response.new_group, current_group_id);

                // Reflect exactly what the backend reports: a boundary sibling reconnected
                // through the new group, any edge torn down as a side effect, and any port-map
                // entry removed with no replacement under the same name.
                for (group_id, edge) in response.new_connections {
                    ws_handler.edges.add_edge(edge, group_id);
                }
                for (group_id, edge) in response.removed_connections {
                    ws_handler.edges.delete_edge(edge, group_id);
                }
                for (group_id, _node_id, external_port_name, _port_type) in
                    response.removed_port_mappings
                {
                    ws_handler
                        .workspace
                        .remove_port_map_entry(group_id, external_port_name);
                }

                // The new group's own tab may never be opened - seed it (same as
                // `process_drop_nodes_into_group` does for its drop target) so its internal
                // port-map bookkeeping is correct regardless, and so `current_group_id`'s own
                // port-map cache picks up the new group as the rerouted target for a converted
                // node's pre-existing mapping, if any.
                for group_id in response
                    .port_map_groups_changed
                    .iter()
                    .copied()
                    .chain(std::iter::once(new_group_id))
                {
                    ensure_group_tab_exists(group_id, ws_handler, workspace).await;
                }
                for group_id in response.port_map_groups_changed {
                    refresh_group_ports(ws_handler, group_id).await;
                }
            }
            Err(err_str) => {
                OPOSSUM_UI_LOGS.write().add_log(&err_str);
            }
        }
    }
}

async fn process_open_group_tab(
    group_id: Uuid,
    group_name: String,
    ws_handler: WorkSpaceSignalHandlers,
    root_scenery_id: ReadSignal<Uuid>,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    eval_action_run(
        api::get_group_hierarchy(group_id).await,
        Some(move |group_hierarchy: Vec<(Uuid, String)>| {
            let graph_info = GraphInfo {
                name: group_name,
                id: group_id,
                hierarchy: group_hierarchy,
            };
            ws_handler.workspace.add_new_group_tab(graph_info);
        }),
    );

    process_fill_graph_of_group(root_scenery_id, group_id, ws_handler, false, workspace).await;
}

async fn process_fill_graph_of_group(
    root_scenery_id: ReadSignal<Uuid>,
    group_id: Uuid,
    ws_handler: WorkSpaceSignalHandlers,
    should_center: bool,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    let nodes_result = api::get_nodes(group_id).await;
    let is_root = *root_scenery_id.read() == group_id;

    // Track missing positions and count coordinates at (0.0, 0.0)
    let mut zero_pos_count: usize = 0;
    let mut missing_pos = false;

    if let Ok(ref nodes) = nodes_result {
        for n in nodes {
            match n.gui_position() {
                None => {
                    missing_pos = true;
                    break;
                }
                Some((x, y)) => {
                    if x.abs() < f64::EPSILON && y.abs() < f64::EPSILON {
                        zero_pos_count += 1;
                        if zero_pos_count >= 2 {
                            break;
                        }
                    }
                }
            }
        }
    }

    let mut actual_needs_layout = missing_pos || zero_pos_count >= 2;

    eval_action_run(
        nodes_result,
        Some(move |nodes: Vec<NodeInfo>| ws_handler.nodes.add_group_nodes(group_id, nodes)),
    );

    eval_action_run(
        api::get_port_maps_of_group(group_id).await,
        Some(move |response: PortMappingsResponse| {
            apply_port_mappings(ws_handler, group_id, &response);
        }),
    );

    eval_action_run(
        api::get_connections(group_id).await,
        Some(move |connect_infos: Vec<ConnectInfo>| {
            ws_handler.edges.add_group_edges(group_id, connect_infos);
            // Trigger layout calculation asynchronously for sub-groups
            if actual_needs_layout && !is_root {
                dioxus::prelude::spawn(async move {
                    process_optimize_layout(workspace, ws_handler, group_id, false).await;
                    if should_center {
                        ws_handler.view.zoom_to_fit(group_id, false);
                    }
                    // Initial autolayout should not leave an undo entry
                    crate::UNDO_HISTORY.write().clear();
                });
            }
        }),
    );

    if is_root {
        eval_action_run(
            api::get_analyzers().await,
            Some(move |analyzers: Vec<AnalyzerItemDto>| {
                // If optical nodes alone did not trigger autolayout, also evaluate analyzers
                if !actual_needs_layout {
                    for a in &analyzers {
                        match a.info.gui_position() {
                            None => {
                                actual_needs_layout = true;
                                break;
                            }
                            Some(pos) => {
                                if pos.x.abs() < f64::EPSILON && pos.y.abs() < f64::EPSILON {
                                    zero_pos_count += 1;
                                    if zero_pos_count >= 2 {
                                        actual_needs_layout = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }

                ws_handler.nodes.add_group_analyzers(group_id, analyzers);

                // Trigger layout calculation asynchronously for root scenery
                if actual_needs_layout {
                    dioxus::prelude::spawn(async move {
                        process_optimize_layout(workspace, ws_handler, group_id, false).await;
                        if should_center {
                            ws_handler.view.zoom_to_fit(group_id, false);
                        }
                        // Initial autolayout should not leave an undo entry
                        crate::UNDO_HISTORY.write().clear();
                    });
                }
            }),
        );
    }

    if should_center && !actual_needs_layout {
        ws_handler.view.center_graph(group_id, false);
    }
}

async fn process_load_from_file(
    workspace: ReadStore<GraphsWorkspaceState>,
    path: PathBuf,
    scenery_id_sig: Memo<Uuid>,
    ws_handler: WorkSpaceSignalHandlers,
    set_file_path_handler: EventHandler<Option<PathBuf>>,
) {
    process_delete_root_scenery(workspace, ws_handler, set_file_path_handler).await;
    let opm_string = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            OPOSSUM_UI_LOGS.write().add_log(&e.to_string());
            return;
        }
    };

    // Determine document metadata depending on whether the import succeeded completely
    // or loaded partially with non-critical node errors.
    let doc_name = match api::put_document(opm_string).await {
        Ok(response) => response.name,
        Err(err_str) => {
            // Log the parsing/validation error encountered during file load
            OPOSSUM_UI_LOGS.write().add_log(&err_str);

            match api::get_document_root_uuid().await {
                Ok(root_id) if !root_id.is_nil() => {
                    let fallback_name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Root Scenery")
                        .to_string();

                    if let Ok(hierarchy) = api::get_group_hierarchy(root_id).await {
                        hierarchy
                            .last()
                            .map(|(_, n)| n.clone())
                            .filter(|n| !n.is_empty())
                            .unwrap_or(fallback_name)
                    } else {
                        fallback_name
                    }
                }
                _ => return,
            }
        }
    };

    // Initialize root scenery tab and update the document path
    process_add_root_scenery_tab(workspace, ws_handler, doc_name).await;
    set_file_path_handler.call(Some(path));

    eval_action_run(
        api::get_amplifier_candidates().await,
        Some(|candidates: Vec<Uuid>| {
            *crate::AMPLIFIER_CANDIDATES.write() = candidates.into_iter().collect();
        }),
    );

    let scenery_id = *scenery_id_sig.read();
    if scenery_id.is_nil() {
        return;
    }

    process_fill_graph_of_group(
        scenery_id_sig.into(),
        scenery_id,
        ws_handler,
        true,
        workspace,
    )
    .await;
}

async fn process_delete_root_scenery(
    workspace: ReadStore<GraphsWorkspaceState>,
    workspace_handlers: WorkSpaceSignalHandlers,
    set_file_path_handler: EventHandler<Option<PathBuf>>,
) {
    // Save the editor area before wiping state: the canvas's physical pixel region does not
    // change between documents, so restoring it immediately lets node placement use the
    // correct center while the new DOM element is still being constructed.
    let saved_editor_area = *workspace.editor_area().read();
    eval_action_run(
        delete_document().await,
        Some(move |_| {
            workspace_handlers.workspace.clear_workspace();
            workspace_handlers
                .workspace
                .set_editor_area(saved_editor_area);
            set_file_path_handler.call(None);
        }),
    );
}

async fn process_save_root_scenery_to_file(
    path: PathBuf,
    set_file_path_handler: EventHandler<Option<PathBuf>>,
    ws_handler: WorkSpaceSignalHandlers,
    root_id: Uuid,
    workspace: ReadStore<GraphsWorkspaceState>,
) {
    if let Some(f_stem) = path.file_stem()
        && let Some(fname) = f_stem.to_str()
    {
        // Check if the root scenery needs to be renamed to match the target file name
        let current_root_name = workspace
            .tabs()
            .get(root_id)
            .map(|g| g.graph_info().read().name.clone());
        if current_root_name.as_deref() != Some(fname) {
            process_rename_root_scenery(ws_handler, fname.to_string(), root_id, false).await;
        }

        // Fetch document content from backend API and delegate saving to platform abstraction
        eval_action_run(
            api::get_document().await,
            // Explicitly annotate 'opm_string: String' to prevent Rust type inference from defaulting to 'str'
            Some(move |opm_string: String| {
                spawn(async move {
                    // Call cross-platform helper (writes to disk on Desktop, triggers download/file-picker on Web)
                    match crate::components::menu_bar::project_helper::save_opm_data(
                        &path,
                        &opm_string,
                    )
                    .await
                    {
                        Ok(()) => {
                            // Update file path signal and reset unsaved changes flag
                            set_file_path_handler.call(Some(path));
                            ws_handler.workspace.set_needs_saving(false);
                        }
                        Err(err_str) => {
                            // Log any I/O or save operation failure to the UI log
                            OPOSSUM_UI_LOGS.write().add_log(&err_str);
                        }
                    }
                });
            }),
        );
    }
}

async fn process_add_root_scenery_tab(
    workspace: ReadStore<GraphsWorkspaceState>,
    ws_handler: WorkSpaceSignalHandlers,
    name: String,
) {
    match api::get_document_root_uuid().await {
        Ok(id) => {
            // Save the current editor area before wiping the workspace — the physical canvas
            // region (pixels) does not change when a new document is loaded, so restoring it
            // immediately avoids the race where the DOM element for the new tab does not exist
            // yet when process_get_editor_area runs. The onresize handler will refresh it if
            // the window is later resized. (Same pattern as process_refresh.)
            let saved_editor_area = *workspace.editor_area().read();
            ws_handler.workspace.clear_workspace();
            ws_handler.workspace.set_editor_area(saved_editor_area);
            ws_handler.workspace.set_root_scenery_id(id);
            ws_handler.workspace.add_new_group_tab(GraphInfo {
                name: name.clone(),
                id,
                hierarchy: vec![(id, name.clone())],
            });
        }
        Err(err_str) => {
            OPOSSUM_UI_LOGS.write().add_log(&err_str);
        }
    }
}
async fn process_refresh(
    workspace: ReadStore<GraphsWorkspaceState>,
    root_scenery_id: Memo<Uuid>,
    ws_handler: WorkSpaceSignalHandlers,
    preserve_undo: bool,
) {
    match api::get_document_root_uuid().await {
        Ok(id) => {
            let tab_exists = workspace.tabs().read().contains_key(&id);
            if tab_exists {
                // 1. Update scenery display name and hierarchy in case it changed on the backend
                if let Ok(hierarchy) = api::get_group_hierarchy(id).await {
                    let name = hierarchy
                        .last()
                        .map_or_else(|| "Root Scenery".to_string(), |(_, n)| n.clone());
                    ws_handler.nodes.set_node_name(name, id, id, false);
                }
                // 2. Clear and refill all currently open tabs (root + any open group tabs)
                // while keeping EditorState (pan & zoom) intact.
                let open_tab_ids: Vec<Uuid> = workspace.tabs().read().keys().copied().collect();
                for tab_id in open_tab_ids {
                    ws_handler.nodes.clear_graph_store(tab_id);
                    process_fill_graph_of_group(
                        root_scenery_id.into(),
                        tab_id,
                        ws_handler,
                        false,
                        workspace,
                    )
                    .await;
                }
            } else {
                // Fallback: If the root scenery tab does not exist yet, initialize it cleanly
                let saved_editor_area = *workspace.editor_area().read();
                ws_handler.workspace.clear_workspace();
                ws_handler.workspace.set_root_scenery_id(id);
                ws_handler.workspace.set_editor_area(saved_editor_area);
                if let Ok(hierarchy) = api::get_group_hierarchy(id).await {
                    let name = hierarchy
                        .last()
                        .map_or_else(|| "Root Scenery".to_string(), |(_, n)| n.clone());
                    ws_handler.workspace.add_new_group_tab(GraphInfo {
                        name,
                        id,
                        hierarchy,
                    });
                }
                process_get_editor_area(ws_handler, id).await;
                process_fill_graph_of_group(
                    root_scenery_id.into(),
                    id,
                    ws_handler,
                    false,
                    workspace,
                )
                .await;
            }
            // 3. Sync document-wide caches (candidates and gain models) with backend state
            refresh_amplifier_candidates(ws_handler).await;
            refresh_active_scenario_gain_models(ws_handler).await;
            ws_handler.workspace.set_needs_saving(true);
            *crate::NODE_DETAILS_REFRESH.write() += 1;
            *crate::SCENE_REVISION.write() += 1;
            if !preserve_undo {
                crate::UNDO_HISTORY.write().clear();
            }
        }
        Err(err_str) => {
            OPOSSUM_UI_LOGS
                .write()
                .add_log(&format!("Failed to refresh from backend: {err_str}"));
        }
    }
}
async fn process_rename_root_scenery(
    ws_handler: WorkSpaceSignalHandlers,
    name: String,
    root_id: Uuid,
    needs_saving: bool,
) {
    eval_action_run(
        api::update_node_name(root_id, &name).await,
        Some(move |delta| {
            if needs_saving {
                crate::UNDO_HISTORY.write().push_document_delta(delta);
            }
            ws_handler
                .nodes
                .set_node_name(name.clone(), root_id, root_id, needs_saving);
        }),
    );
}
/// Atomically resets backend state and initializes the root scenery tab.
/// All asynchronous backend calls are resolved BEFORE any UI store mutation occurs,
/// guaranteeing that `GraphEditor` re-renders exactly once.
async fn process_reset_and_initialize_root_scenery(
    _workspace: ReadStore<GraphsWorkspaceState>,
    ws_handler: WorkSpaceSignalHandlers,
    set_file_path_handler: EventHandler<Option<PathBuf>>,
    name: String,
) {
    // Phase 1: Asynchronous backend preparation
    if let Err(err_str) = delete_document().await {
        OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Failed to clean up backend state: {err_str}"));
    }

    let root_id = match api::get_document_root_uuid().await {
        Ok(id) => id,
        Err(err_str) => {
            OPOSSUM_UI_LOGS
                .write()
                .add_log(&format!("Failed to get root scenery UUID: {err_str}"));
            return;
        }
    };

    // Rename the root scenery on the backend before touching UI state
    if let Err(err_str) = api::update_node_name(root_id, &name).await {
        OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Failed to set root scenery name: {err_str}"));
    }

    // Phase 2: Synchronous atomic UI state updates (no await points in between)
    set_file_path_handler.call(None);
    ws_handler.workspace.clear_workspace();
    ws_handler.workspace.set_root_scenery_id(root_id);
    ws_handler.workspace.add_new_group_tab(GraphInfo {
        name: name.clone(),
        id: root_id,
        hierarchy: vec![(root_id, name)],
    });
    ws_handler.workspace.set_needs_saving(false);

    // Note: get_editor_area is intentionally omitted here.
    // The DOM element does not exist yet; the container's `onresize` event
    // will trigger it automatically as soon as the tab is rendered.
}
