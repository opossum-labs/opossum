// src/main.rs
#![allow(clippy::volatile_composites)]

mod api;
mod app_config;
mod backend_status;
mod components;
mod platform;
mod utils;

use api::http_client::HTTPClient;
use app_config::AppConfig;
use components::{
    app::App,
    context_menu::cx_menu::CxMenu,
    logger::Logs,
    scene_view::{SceneViewControls, SceneViewRequest},
    scenery_editor::SidebarView,
};
use dioxus::{
    prelude::*,
    signals::{GlobalSignal, Signal},
};
use opossum_core::types::api_types::{NodeEditorPanel, NodeMark, NodePlacement};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

const MAIN_CSS: Asset = asset!("/assets/main.css");
const DX_COMPONENT_CSS: Asset = asset!("/assets/dx-components-theme.css");
const MDB_CSS: Asset = asset!("/assets/mdb.min.css");
const MDB_JS: Asset = asset!("/assets/mdb.umd.min.js");
const MDB_SUB_CSS: Asset = asset!("/assets/mdb_submenu.css");
const MDB_ACC_CSS: Asset = asset!("/assets/mdb_accordion.css");

static OPOSSUM_UI_LOGS: GlobalSignal<Logs> = Signal::global(Logs::new);
static HTTP_API_CLIENT: GlobalSignal<HTTPClient> = Signal::global(HTTPClient::new);
static CONTEXT_MENU: GlobalSignal<Option<CxMenu>> = Signal::global(|| None::<CxMenu>);
/// Bumped whenever a `DocumentChange` (from undo/redo) touches node/analyzer details that aren't
/// mirrored into `GraphStore` - the properties panel reads this as an extra, always-changing dependency
/// so it refetches even when the selected node's identity hasn't changed (which Dioxus's equality-dedup'd
/// memos would otherwise treat as "nothing to do").
static NODE_DETAILS_REFRESH: GlobalSignal<usize> = Signal::global(|| 0);
/// Bumped whenever the document changed in a way that can alter the *set* of amplifying nodes -
/// every document-mutating workspace action plus loading/clearing a document.
///
/// The amplifier overview panel is permanently visible once selected, so unlike the node-editor
/// panels it is never remounted by a selection change and would otherwise show a stale list after a
/// delete, paste, group or undo. [`NODE_DETAILS_REFRESH`] alone does not cover those: it is only
/// raised for property-level edits.
static AMP_LIST_REFRESH: GlobalSignal<usize> = Signal::global(|| 0);
/// Bumped whenever the document's set of pump scenarios, or the contents of any one of them,
/// changed - creating/renaming/deleting a scenario, setting a node's gain model in one, or an
/// undo/redo touching any of that. Same role as [`AMP_LIST_REFRESH`], for the scenario editor panel.
static PUMP_SCENARIO_LIST_REFRESH: GlobalSignal<usize> = Signal::global(|| 0);
/// The pump scenario the canvas amplifier status line currently reflects.
///
/// This is a GUI-only choice, not part of the document: it is not saved to the `.opm` file. A node
/// can belong to several scenarios at once (the analyzer that runs them decides which), but the
/// canvas can only ever show one status per node - this is the scenario it shows. `None` is only a
/// legitimate value while the document has no scenario at all - whenever at least one exists,
/// exactly one is always active, enforced by
/// [`GraphsWorkspaceAction::EnsureActivePumpScenario`](crate::components::scenery_editor::GraphsWorkspaceAction::EnsureActivePumpScenario)
/// (sent after loading a document and after every scenario create/delete). Without that invariant a
/// node configured as `Const` in every scenario could show "None" on the canvas simply because
/// nothing happened to be selected - which reads as "this node doesn't amplify" even though it does.
static ACTIVE_PUMP_SCENARIO: GlobalSignal<Option<Uuid>> = Signal::global(|| None);
/// A local cache of the active pump scenario's gain models (empty if none is active), refreshed
/// whenever [`ACTIVE_PUMP_SCENARIO`] changes or an undo/redo touches that scenario's contents.
///
/// Two things read this: bulk-syncing every currently rendered node's canvas marker in one pass
/// (`GraphStore::sync_amp_markers`, reached through every open tab) whenever the cache itself is
/// refreshed, and seeding a *freshly created* node's marker (a node just added, or a group tab
/// opened for the first time) without a fetch of its own - the node's own id is simply looked up
/// here synchronously. Neither purpose needs a live subscription to this signal from very many
/// places, which is why it stays a plain cache rather than something every node component reads
/// directly every render.
static ACTIVE_SCENARIO_GAIN_MODELS: GlobalSignal<
    std::collections::HashMap<Uuid, opossum_core::gain::GainModel>,
> = Signal::global(std::collections::HashMap::new);
/// The document-wide amplifier-candidate set (`OpmDocument::amplifier_nodes`) - which nodes are
/// hardware-marked as amplifiers, independent of any pump scenario.
///
/// Unlike [`ACTIVE_SCENARIO_GAIN_MODELS`] this is not a GUI-only choice: it is real document data,
/// so loading a document refetches it (it does not simply reset to empty) and it is refreshed on
/// `DocumentChange::AmplifierNodesChanged` (a candidacy toggle, or an undo/redo touching one).
/// Read the same two ways `ACTIVE_SCENARIO_GAIN_MODELS` is: bulk-syncing every currently rendered
/// node's canvas flag in one pass (`GraphStore::sync_amplifier_candidates`) whenever the cache is
/// refreshed, and seeding a freshly created node's flag synchronously right after construction.
static AMPLIFIER_CANDIDATES: GlobalSignal<HashSet<Uuid>> = Signal::global(HashSet::new);
/// Which view the sidebar shows, whether it is collapsed to its icon bar, and how wide it is when
/// expanded.
///
/// Global rather than local to the graph editor because four distant places drive the same piece of
/// UI: the icon bar (click), the resize drag (which lives on the outermost container so it survives
/// the pointer leaving the sidebar), and the workspace processor, which has to bring the node
/// properties back into view when an undo/redo jumps to a node - otherwise that change would be
/// applied silently while another view is showing.
static SIDEBAR_VIEW: GlobalSignal<SidebarView> = Signal::global(|| SidebarView::NodeProperties);
static SIDEBAR_COLLAPSED: GlobalSignal<bool> = Signal::global(|| false);
static SIDEBAR_WIDTH: GlobalSignal<f64> = Signal::global(|| 280.0);
/// Bumped whenever the document changed in a way that can alter what the 3D view shows - a
/// component added, removed, moved, reshaped, or given a different material.
///
/// Model edits reach the GUI through two separate paths and this has to cover both: the structural
/// ones go through the workspace processor, while changing a property of a node - a lens radius, or
/// the distance to the next component - is sent straight from the node editor and never becomes a
/// workspace action at all. The second path is the one that matters most here, because adjusting
/// distances is exactly what a 3D view is opened for.
///
/// Deliberately *not* raised for edits that only move nodes around the diagram: where a node sits on
/// the canvas says nothing about where its component sits in space, and re-meshing the model for a
/// drag would make the most frequent edit the most expensive one.
static SCENE_REVISION: GlobalSignal<usize> = Signal::global(|| 0);
/// Whether the 3D view of the model is open as a tab beside the graphs.
///
/// Global for the same reason as [`SIDEBAR_VIEW`]: the menu bar opens it and the tab's own close
/// button shuts it, and those two sit on opposite sides of the component tree. It is deliberately
/// *not* part of the graph workspace state — that state is a map of graphs, and the 3D view is not
/// a graph. Which pane it sits in and which tab is in front stay local to the graph editor (its
/// `TabLayout`).
static SCENE_VIEW_OPEN: GlobalSignal<bool> = Signal::global(|| false);
/// What the 3D view shows: the optical table, the orientation gizmo, the optical axis, the rays, and
/// how the light among those is drawn.
///
/// Global for the same reason as [`SCENE_VIEW_OPEN`], and set from the same place: the 3D View menu
/// in the menu bar writes it, the view reads it and applies whatever changed to its viewer options
/// and its object list. Keeping it out of the view component is also what lets the settings outlive a
/// closed view - the view itself is unmounted with its tab, so anything it held locally would be back
/// at its default the next time it is opened.
static SCENE_VIEW_CONTROLS: GlobalSignal<SceneViewControls> =
    Signal::global(SceneViewControls::default);
/// The analyzer whose light the user chose for the 3D view to draw, or `None` for the one drawn by
/// default. Where the setup stands does not depend on it.
///
/// Global so that the choice outlives a closed view, like [`SCENE_VIEW_CONTROLS`], but a signal of
/// its own: the view fetches the model again when it changes, and toggling the table must not.
static SCENE_VIEW_ANALYZER: GlobalSignal<Option<Uuid>> = Signal::global(|| None);
/// A one-off request to the 3D view - refresh the model, frame the components, put the camera back -
/// set by the 3D View menu and consumed (cleared) by the view's effect that carries it out.
///
/// Unlike [`SCENE_VIEW_CONTROLS`] these are not states that can be mirrored: each one needs something
/// only the view itself holds, its model resource or its viewer handle, so a caller outside can do no
/// more than ask. `None` whenever nothing has been asked for, which is nearly always.
static SCENE_VIEW_REQUEST: GlobalSignal<Option<SceneViewRequest>> = Signal::global(|| None);
/// The connections whose distance placed a node when the model was last positioned, as pairs of
/// source node and source port, or `None` while the model cannot be positioned - it has no source
/// port yet - or its positioning has not been fetched.
///
/// Whether the distance of a connection into a reference places anything depends on the whole
/// model, so only a positioning run can tell. The backend runs one per change of the model, and
/// [`use_positioning`](crate::components::positioning::use_positioning) fetches what it found:
/// while there is no answer, every connection into a reference offers its distance.
static CONNECTIONS_PLACING_BY_DISTANCE: GlobalSignal<Option<HashSet<(Uuid, String)>>> =
    Signal::global(|| None);
/// Where the last positioning of the model placed each node it placed, without the node's
/// alignment, and with the anchor that placement is stated at; fetched by
/// [`use_positioning`](crate::components::positioning::use_positioning).
///
/// A node switched to an absolute position starts from here, placement and anchor, so it stays
/// where it stands instead of jumping to the origin or turning about another vertex.
static NODE_PLACEMENTS: GlobalSignal<HashMap<Uuid, NodePlacement>> = Signal::global(HashMap::new);
/// What the last positioning of the model left wrong at a node or group - where it lost the
/// optical axis and why, what it did not place - for the canvas and the tabs to highlight; fetched
/// by [`use_positioning`](crate::components::positioning::use_positioning).
static POSITIONING_MARKS: GlobalSignal<HashMap<Uuid, NodeMark>> = Signal::global(HashMap::new);
/// Set right before a `RevealNode` action whose `bring_to_front` is `false` changes `active_tab`
/// (a 3D view pick), so `GraphEditor`'s effect that otherwise brings a graph's tab to the front
/// whenever `active_tab` changes can skip that step this one time - where the graph would cover the
/// 3D view, that is; in the other pane of a split editor it is still brought forward. Consumed
/// (cleared) by that effect.
static KEEP_SCENE_IN_FRONT: GlobalSignal<bool> = Signal::global(|| false);
/// Set from the backend's authoritative `JumpTarget` when an undo/redo focuses a node: the node it
/// selected and the panel to open once that node's editor has loaded. Consumed (cleared) by whichever
/// `OpticalNodeEditor` instance matches the uuid. `apply_document_changes` sets it
/// whether or not it had to switch nodes, so an undo of a detail on the already-selected node still opens
/// its panel.
static PENDING_PANEL_OPEN: GlobalSignal<Option<(Uuid, NodeEditorPanel)>> = Signal::global(|| None);
/// Set from the backend's authoritative `JumpTarget` when an undo/redo touches an analyzer's source
/// mapping: `(analyzer_id, source_port_uuid)`. The analyzer editor has no `NodeEditorPanel`, so this
/// addresses the specific per-source card directly. Consumed (cleared) by whichever source-port card
/// matches both ids, which expands and scrolls itself into view. Set whether or not the analyzer had to be
/// selected, so an undo while the analyzer is already shown still opens the changed card.
static PENDING_SOURCE_CARD_OPEN: GlobalSignal<Option<(Uuid, Uuid)>> = Signal::global(|| None);
/// `(can_undo, can_redo)` availability, mirrored from the backend's undo/redo stacks. Every edit path
/// (canvas coroutine, node editor, viewport gestures) writes this so the Edit menu's Undo/Redo entries
/// reflect reality; the backend is the source of truth on undo/redo. A global (rather than a
/// prop-threaded handler) so all edit paths can update it without plumbing.
static UNDO_REDO_STATUS: GlobalSignal<(bool, bool)> = Signal::global(|| (false, false));

pub static APP_CONFIG: GlobalSignal<AppConfig> = Signal::global(|| {
    AppConfig::from_file().unwrap_or_else(|_| {
        // Use default if loading fails
        let default_config = AppConfig::default();
        // Try to write new config
        if let Err(e) = default_config.to_file() {
            eprintln!("Warning: Couldn't write default config: {e}");
        }
        default_config
    })
});

fn main() {
    // Launch app using the platform-specific implementation
    platform::launch(MainApp);
}

#[component]
fn MainApp() -> Element {
    rsx! {
        // Encapsulates desktop teardown hooks without polluting UI logic
        platform::PlatformLifecycle {
            document::Stylesheet { href: DX_COMPONENT_CSS }
            document::Stylesheet { href: MAIN_CSS }
            document::Stylesheet { href: MDB_CSS }
            document::Stylesheet { href: MDB_SUB_CSS }
            document::Stylesheet { href: MDB_ACC_CSS }
            document::Script { src: MDB_JS }

            // Disable browser context menu in release mode
            if !cfg!(debug_assertions) {
                script { "document.addEventListener('contextmenu', event => event.preventDefault());" }
            }
            App {}
        }
    }
}
