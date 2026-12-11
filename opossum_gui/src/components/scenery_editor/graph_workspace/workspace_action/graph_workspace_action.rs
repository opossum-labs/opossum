use crate::components::scenery_editor::{DragStatus, edges::edges_component::EdgeCreation};
use dioxus::{
    html::geometry::euclid::default::{Point2D, Rect},
    signals::Signal,
};
use opossum_core::{
    gain::{GainModel, PumpSource},
    material::Material,
    prelude::{AnalyzerType, PortType},
    types::api_types::{ConnectInfo, DocumentChange, JumpTarget, NewRefNode},
};
use std::{collections::HashSet, path::PathBuf};
use uuid::Uuid;

/// Represents all possible user or system actions within the graphs workspace.
/// These actions drive state updates such as selection, navigation, editing,
/// layout changes, and persistence.
pub enum GraphsWorkspaceAction {
    /// Clears all currently selected nodes in the given graph.
    ClearSelectedNodes {
        /// The ID of the graph.
        graph_id: Uuid,
    },
    /// Clears the selection in whichever tab is currently active. Used by the 3D view, which -
    /// unlike the graph canvas - does not know which tab that is; the processor resolves it.
    ClearSelectedNodesInActiveTab,
    /// Atomically resets backend leftovers and initializes the new root scenery tab.
    /// This prevents intermediate store clears and reduces startup re-renders.
    ResetAndInitializeRootScenery {
        /// The initial name of the root scenery.
        name: String,
    },
    /// Navigates to a port that is mapped to a node within a group.
    JumpToMappedPort {
        /// The ID of the mapped node.
        mapped_node_id: Uuid,
        /// The parent group (group ID and port name).
        parent: (Uuid, String),
    },
    /// Sets the currently active tab.
    SetActiveTab(Uuid),

    /// Removes multiple tabs by their IDs.
    RemoveTabs(Vec<Uuid>),

    /// Removes a node from the current selection.
    RemoveFromNodeSelection {
        /// The ID of the graph.
        graph_id: Uuid,
        /// The ID of the node to remove.
        node_id: Uuid,
    },
    /// Resynchronizes frontend state with backend state.
    Refresh {
        /// If `true`, keeps undo/redo available (e.g. after an optimization run).
        preserve_undo: bool,
    },
    /// Adds a node to the current selection.
    AddToNodeSelection {
        /// The ID of the graph.
        graph_id: Uuid,
        /// The ID of the node to add.
        node_id: Uuid,
        /// Indicates whether the node is an optical node.
        is_optical: bool,
    },

    /// Sets the group that nodes can be dropped into during drag-and-drop.
    ///
    /// Contains the group ID and its z-index to determine layering.
    SetDropInGroup(Option<(Uuid, usize)>),

    /// Sets or clears the selection box used for area selection.
    SetSelectionBox(Option<Rect<f64>>),

    /// Updates the current drag status.
    SetDragStatus(DragStatus),

    /// Marks a node as active (focused/selected).
    SetNodeActive {
        /// The ID of the graph.
        graph_id: Uuid,
        /// The ID of the node.
        node_id: Uuid,
        /// Indicates whether the node is an optical node.
        is_optical_node: bool,
        /// Z-index of the node
        z_index: usize,
    },

    /// Handles a node click event, including modifier keys.
    NodeClick {
        /// The ID of the graph.
        graph_id: Uuid,
        /// The ID of the node.
        node_id: Uuid,
        /// Indicates whether the node is an optical node.
        is_optical_node: bool,
        /// Z-index of the node
        z_index: usize,
        /// Whether the Ctrl key was pressed during the click.
        ctrl_pressed: bool,
    },

    /// Sets the zoom level of the graph.
    SetZoom {
        /// The ID of the graph.
        graph_id: Uuid,
        /// The new zoom level.
        zoom: f64,
    },
    /// Sets the pan/shift of the graph viewport.
    SetShift {
        /// The ID of the graph.
        graph_id: Uuid,
        /// The new shift value.
        shift: Point2D<f64>,
    },

    /// Applies a drag movement to the graph or nodes.
    ApplyDrag {
        /// The ID of the graph.
        graph_id: Uuid,
        /// Relative movement delta.
        relative_shift: Point2D<f64>,
        /// Current zoom level.
        current_zoom: f64,
        /// Offset between mouse and graph coordinates.
        mouse_to_graph_shift: Point2D<f64>,
    },

    /// Sets or clears the edge currently being created.
    SetEdgeInCreation {
        /// The ID of the graph.
        graph_id: Uuid,
        /// The edge which is currently drawn
        edge_in_creation: Option<EdgeCreation>,
    },

    /// Measures where the canvas of the graph with this id sits in the window.
    GetEditorArea(Uuid),

    /// Loads a graph workspace from a file.
    LoadFromFile(PathBuf),

    /// Saves the current graph workspace to a file.
    SaveToFile(PathBuf),

    /// Converts a set of nodes into a group.
    ConvertToGroup {
        /// Nodes to group.
        nodes: Vec<Uuid>,
        /// The ID of the graph.
        graph_id: Uuid,
    },

    /// Adds a new root scenery tab.
    AddRootSceneryTab {
        /// Name of the scenery
        name: String,
    },
    /// Maps a group-level port to a specific node port.
    MapNodePort {
        /// The type of the port (e.g. input or output).
        port_type: PortType,
        /// The name of the port on the group.
        group_port_name: String,
        /// The name of the port on the mapped node.
        mapped_node_port_name: String,
        /// The ID of the node whose port is being mapped.
        mapped_node_id: Uuid,
        /// The ID of the group containing the port mapping.
        group_id: Uuid,
    },

    /// Removes an existing mapping between a group port and a node port.
    RemovePortMap {
        /// The ID of the group containing the mapping.
        group_id: Uuid,
        /// The name of the group port whose mapping should be removed.
        group_port_name: String,
        /// The type of the port (e.g. input or output).
        port_type: PortType,
    },

    /// Deletes the root scenery and all associated data.
    DeleteRootScenery,

    /// Opens a tab displaying the contents of a group.
    OpenGroupTab {
        /// The ID of the group to open.
        group_id: Uuid,
        /// The display name of the group.
        group_name: String,
    },

    /// Adds a new optical node to the specified graph.
    AddOpticNode {
        /// The type identifier of the node to create.
        node_type: String,
        /// The ID of the graph where the node will be added.
        graph_id: Uuid,
    },

    /// Adds a new reference node to the specified graph.
    AddOpticReference {
        /// The reference node definition to insert.
        new_ref_node: NewRefNode,
        /// The ID of the graph where the node will be added.
        graph_id: Uuid,
    },

    /// Adds a new analyzer node to the specified graph.
    AddAnalyzer {
        /// The type of analyzer to create.
        analyzer_type: Box<AnalyzerType>,
        /// The ID of the graph where the analyzer will be added.
        graph_id: Uuid,
    },

    /// Optimizes the layout of nodes within the graph.
    OptimizeLayout {
        /// The ID of the graph to optimize.
        graph_id: Uuid,
    },
    /// Centers the graph within the viewport.
    ///
    /// If `save_changes` is true, the updated position is persisted.
    CenterGraph {
        /// The ID of the graph to center.
        graph_id: Uuid,
        /// Whether the new position should be saved.
        save_changes: bool,
        /// Whether the camera move should become an undo step. True for user-triggered centering
        /// (Layout menu, double-middle-click); false for programmatic centering (the graph view's
        /// mount effect on new project / file load), which must not make Undo available on a
        /// fresh document.
        record_undo: bool,
    },

    /// Adjusts zoom and position so the entire graph fits within the viewport.
    ///
    /// If `save_changes` is true, the updated state is persisted.
    ZoomToFit {
        /// The ID of the graph to adjust.
        graph_id: Uuid,
        /// Whether the new zoom/position should be saved.
        save_changes: bool,
        /// Whether this fit should be folded into the immediately preceding edit's undo step
        /// instead of becoming its own. True for the fitting that Auto Layout runs right after
        /// re-positioning the nodes, so a single undo reverts both the layout and the fit; false
        /// for a user-triggered zoom-to-fit, which is its own undo step.
        merge_into_previous_undo: bool,
    },

    /// Replaces all edges in the graph with a new set of connections.
    // UpdateEdges {
    //     /// The complete list of connections to apply.
    //     connections: Vec<ConnectInfo>,
    //     /// The ID of the graph being updated.
    //     graph_id: Uuid,
    // },

    /// Updates a single edge in the graph.
    UpdateEdge {
        /// The connection data representing the updated edge.
        connection: ConnectInfo,
        /// The ID of the graph containing the edge.
        graph_id: Uuid,
        reset_trigger: Signal<usize>,
    },

    /// Deletes a specific edge from the graph.
    DeleteEdge {
        /// The connection identifying the edge to delete.
        connection: ConnectInfo,
        /// The ID of the graph containing the edge.
        graph_id: Uuid,
    },

    /// Adds a new edge to the graph.
    AddEdge {
        /// The connection describing the new edge.
        new_edge: ConnectInfo,
        /// The ID of the graph where the edge will be added.
        graph_id: Uuid,
    },

    /// Mirrors changes the backend reports for an edit made elsewhere, such as inverting a node,
    /// onto the canvas, the same way an undo or redo does, and focuses where `jump` says: applying
    /// the changes may reload a whole tab, which drops its selection.
    ApplyDocumentChanges {
        /// The changes to mirror.
        changes: Vec<DocumentChange>,
        /// Where to focus afterwards, if anywhere.
        jump: Option<JumpTarget>,
    },

    /// Sets the display name of a node.
    SetNodeName {
        /// The new name of the node.
        name: String,
        /// The ID of the graph containing the node.
        graph_id: Uuid,
        /// The ID of the node to rename.
        node_id: Uuid,
        /// Whether this change should trigger persistence.
        needs_saving: bool,
    },

    /// Copies a set of nodes to the clipboard.
    CopyNodes {
        /// The IDs of the nodes to copy.
        nodes: HashSet<Uuid>,
    },

    /// Cuts (copies and removes) a set of nodes.
    CutNodes {
        /// The IDs of the nodes to cut.
        nodes: HashSet<Uuid>,
    },

    /// Pastes nodes into a graph at a given position.
    PasteNode {
        /// The target position in graph coordinates.
        pos: Point2D<f64>,
        /// The ID of the graph where nodes will be pasted.
        graph_id: Uuid,
    },

    /// Synchronizes one or more nodes' positions with an external update (e.g. the end of a drag, or
    /// an auto-layout pass). Batched into a single request/undo-step, even for a multi-node drag.
    SyncNodePositions {
        /// The moved nodes: id, whether it's an optical node (vs. an analyzer), and its new position.
        moves: Vec<(Uuid, bool, Point2D<f64>)>,
    },

    /// Deletes a whole selection - optical nodes and analyzers alike - together as a single undo step
    /// (see the backend's `delete_nodes`, which classifies each id and folds every removal into one
    /// undo entry). A single-node delete is just a one-element selection.
    DeleteNodes {
        /// The IDs of the selected nodes to delete.
        node_ids: Vec<Uuid>,
        /// The ID of the graph containing the nodes.
        graph_id: Uuid,
    },

    /// Moves nodes from one graph into another graph or group.
    DropNodesIntoGroup {
        /// The IDs of the nodes to move.
        nodes: Vec<Uuid>,
        /// The ID of the source graph.
        from_graph_id: Uuid,
        /// The ID of the destination graph or group.
        to_graph_id: Uuid,
    },

    /// Sets which pump scenario the canvas and the context menu currently reflect - a GUI-only
    /// choice (see [`crate::ACTIVE_PUMP_SCENARIO`]), not a document edit. Refetches and bulk-syncs
    /// every open tab's amplifier markers to match.
    SetActivePumpScenario(Option<Uuid>),

    /// Corrects the active pump scenario if it is unset or no longer exists, by activating the
    /// first scenario the document actually has. "No scenario active" is only a legitimate state
    /// when the document has none at all - otherwise the canvas would show `None` for a node that
    /// may well be configured as `Const` in every scenario, which reads as "this node doesn't
    /// amplify" even though it does. Sent after anything that can add or remove a scenario (create,
    /// delete, undo/redo of either, loading a document).
    EnsureActivePumpScenario,

    /// Sets the gain model a node runs with within one pump scenario - what the context menu's
    /// amplifier toggle sends. Patches the scenario (not any node property), and mirrors the canvas
    /// marker only if `scenario_id` is the active scenario.
    SetScenarioGainModel {
        /// The scenario being edited.
        scenario_id: Uuid,
        /// The node whose gain model in that scenario is being set.
        node_id: Uuid,
        /// The graph containing the node, needed to update its canvas marker.
        graph_id: Uuid,
        /// The model to set. `GainModel::None` takes the node out of the scenario again.
        model: GainModel,
    },

    /// Sets how a node's medium is pumped within one pump scenario - the other half of what
    /// [`Self::SetScenarioGainModel`] sets, edited through its own endpoint so that changing one
    /// never overwrites the other.
    ///
    /// Unlike the gain model this has no canvas effect: the marker states whether a node amplifies,
    /// which the extraction model alone answers.
    SetScenarioPumpSource {
        /// The scenario being edited.
        scenario_id: Uuid,
        /// The node whose pump source in that scenario is being set.
        node_id: Uuid,
        /// How its medium is pumped. `PumpSource::None` leaves it unpumped.
        pump: PumpSource,
    },

    /// Marks or unmarks a node as an amplifier candidate - what the context menu's "As
    /// amplifier"/"As passive optic" entry sends. A hardware fact, independent of any pump
    /// scenario: unlike [`Self::SetScenarioGainModel`] this does not touch any scenario or any
    /// node property - it patches the document-wide candidate set.
    SetAmplifierCandidate {
        /// The node being marked or unmarked.
        node_id: Uuid,
        /// The graph containing the node, needed to update its canvas marker.
        graph_id: Uuid,
        /// Whether the node is an amplifier candidate from now on.
        is_amplifier: bool,
    },

    /// Replaces the medium the setup is aligned in - what the Setup view sends. The model is placed
    /// in it, so it moves the setup wherever the medium bends the optical axis differently.
    SetAmbientMaterial(Material),

    /// Brings a node into view: makes its graph the active tab (opening it first if needed) and
    /// selects it. Used by the amplifier overview to take the user to a listed node, and by a 3D
    /// view pick, which may both sit in a group whose tab isn't even open.
    RevealNode {
        /// The ID of the node to reveal.
        node_id: Uuid,
        /// The ID of the graph containing the node.
        graph_id: Uuid,
        /// Whether to also bring the node's graph tab to the front.
        ///
        /// `true` for the amplifier overview's "reveal": the sidebar stays on the pump scenario
        /// list, so jumping the canvas to the node is the whole point. `false` for a 3D view pick:
        /// the 3D tab already shows where the component is, so bringing the graph forward would
        /// undo the very thing the click was for - the node is selected and the properties sidebar
        /// switches to it instead (see `workspace_processor`'s handling of this action).
        bring_to_front: bool,
    },

    /// Undoes the last checkpointed document edit.
    Undo,
    /// Redoes the last undone document edit.
    Redo,
}
