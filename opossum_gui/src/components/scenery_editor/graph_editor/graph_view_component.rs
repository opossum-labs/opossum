use crate::components::scenery_editor::{
    DragStatus, EditorStateStoreExt, GraphsWorkspaceState, GraphsWorkspaceStateStoreExt, NodeType,
    SelectionBoxComponent,
    edges::edges_component::{EdgeCreationComponent, EdgesComponent},
    graph_editor::{
        BreadCrumbs,
        hooks::{use_drag, use_drag_end, use_on_mouse_down, use_zoom},
    },
    graph_workspace::{
        GraphState, GraphStateStoreExt, GraphStoreStoreExt, GraphsWorkspaceAction,
        GraphsWorkspaceStateStoreImplExt,
    },
    node::Node,
};
use dioxus::{html::geometry::euclid::default::Point2D, prelude::*};
use std::{collections::HashSet, path::PathBuf, rc::Rc};
use uuid::Uuid;
use web_time::Instant;

#[component]
fn GraphCanvasTransformLayer(graph_state: ReadStore<GraphState>, children: Element) -> Element {
    let editor_state = graph_state.editor_state();
    let shift = *editor_state.shift().read();
    let zoom = *editor_state.zoom().read();

    rsx! {
        div {
            draggable: false,
            style: format!(
                "transform-origin: 0 0; transform: translate({}px, {}px) scale({});",
                shift.x,
                shift.y,
                zoom,
            ),
            {children}
        }
    }
}

#[component]
fn NodeList(
    graph_state: ReadStore<GraphState>,
    ctrl_pressed: ReadSignal<bool>,
    nodes_in_selection: Memo<HashSet<Uuid>>,
) -> Element {
    let workspace = use_context::<ReadStore<GraphsWorkspaceState>>();
    let graph_store = graph_state.graph_store();
    let graph_id = graph_state.graph_info().read().id;

    let selected_node_ids = graph_store().selected_node_ids();
    let drop_group_id = (*workspace.drop_in_group().read()).map(|(id, _)| id);

    rsx! {
        for (id , node) in graph_store.nodes().iter() {
            {
                let node_id = id;
                let is_active = selected_node_ids.contains(&node_id);
                let is_drop_group = drop_group_id == Some(node_id);
                // Extract concrete NodeElement value to enable props-based memoization in Dioxus
                let node_element = node.read().clone();

                rsx! {
                    Node {
                        key: "{node_id}",
                        node: node_element,
                        graph_id,
                        is_active,
                        is_drop_group,
                        ctrl_pressed,
                        nodes_in_selection,
                    }
                }
            }
        }
    }
}

#[component]
pub fn GraphViewEditor(
    model_modified_sig: ReadSignal<bool>,
    model_modified_handler: EventHandler<bool>,
    model_file_path: ReadSignal<Option<PathBuf>>,
    model_file_path_handler: EventHandler<Option<PathBuf>>,
    current_mouse_pos: Signal<Point2D<f64>>,
    graph_state: ReadStore<GraphState>,
    ctrl_pressed: ReadSignal<bool>,
    shift_pressed: ReadSignal<bool>,
) -> Element {
    let workspace = use_context::<ReadStore<GraphsWorkspaceState>>();
    let graph_id = graph_state.graph_info().read().id;
    let last_auxiliary_click = use_signal(|| Option::<Instant>::None);
    let workspace_processor = use_coroutine_handle::<GraphsWorkspaceAction>();
    let editor_state = graph_state.editor_state();
    let graph_store = graph_state.graph_store();
    use_context_provider(|| graph_state);
    let onwheel_handler = use_zoom();
    let onmousemove_handler = use_drag(current_mouse_pos);
    let mut onmousedown_handler = use_on_mouse_down(
        current_mouse_pos,
        last_auxiliary_click,
        ctrl_pressed,
        graph_id,
    );
    let mut canvas = use_signal(|| None::<Rc<MountedData>>);

    let nodes_in_selection = use_memo(move || {
        let selection_box = *workspace.selection_box().read();
        let nodes = graph_store.nodes().peek().clone();

        selection_box.map_or_else(HashSet::<Uuid>::new, |select_box| {
            nodes
                .iter()
                .filter_map(|(id, node)| {
                    let rect = node.get_bounding_box();
                    if select_box.intersects(&rect) {
                        Some(*id)
                    } else {
                        None
                    }
                })
                .collect::<HashSet<Uuid>>()
        })
    });

    let shift = use_memo(move || *editor_state.shift().read());
    let zoom = use_memo(move || *editor_state.zoom().read());

    let mouse_pos_in_editor = use_memo(move || {
        let editor_origin = workspace.editor_area_of(graph_id).origin;
        Point2D::new(
            (current_mouse_pos.read().x - editor_origin.x - shift.peek().x) / *zoom.peek(),
            (current_mouse_pos.read().y - editor_origin.y - shift.peek().y) / *zoom.peek(),
        )
    });

    use_effect(move || {
        if *workspace.active_tab().read() != graph_id {
            return;
        }
        // Check drag status first to avoid subscribing to mouse moves during pan or idle
        if *workspace.drag_status().read() != DragStatus::Nodes {
            return;
        }
        let mouse = mouse_pos_in_editor.read();

        let selected_nodes = graph_store.node_selection().read().all_nodes.read().clone();
        let mut best_match = None;
        for (_, node) in graph_store.nodes().iter() {
            let node_read = node.read();
            if selected_nodes.contains_key(&node_read.id()) {
                continue;
            }
            if let NodeType::Optical(t) = node_read.node_type() {
                if t != "group" {
                    continue;
                }
                if node_read.get_bounding_box().contains(*mouse) {
                    let z = node_read.z_index();
                    match best_match {
                        Some((_, best_z)) if z <= best_z => {}
                        _ => best_match = Some((node_read.id(), z)),
                    }
                }
            }
        }
        workspace_processor.send(GraphsWorkspaceAction::SetDropInGroup(best_match));
    });

    use_effect(move || {
        workspace_processor.send(GraphsWorkspaceAction::CenterGraph {
            graph_id,
            save_changes: false,
            // Programmatic mount-time centering (new project / file load / first tab open) is not
            // a user gesture - it must not create an undo step or enable the Undo button on a
            // fresh document.
            record_undo: false,
        });
    });

    let bread_crumbs = graph_state.graph_info().read().hierarchy.clone();

    rsx! {
        div {
            class: "graph-view-container",
            // A drag belongs to the view it started in and ends where that view ends. With two graphs
            // side by side, carrying on past this edge would put the pointer over the other graph,
            // whose own `onmousemove` would then drag *its* selection.
            onmouseleave: use_drag_end(workspace, None),

            BreadCrumbs {
                bread_crumbs,
                bread_crumb_click_event: EventHandler::new(move |(group_id, group_name)| {
                    workspace_processor
                        .send(GraphsWorkspaceAction::OpenGroupTab {
                            group_id,
                            group_name,
                        });
                }),
            }
            div {
                class: "graph-editor",
                id: format!("editor_{}", graph_id.as_simple()),
                draggable: false,
                // Every view keeps its own on-screen rectangle up to date. This fires on any size
                // change, and also when a hidden tab is brought forward, since that resizes it from
                // nothing.
                onresize: move |_| {
                    workspace_processor.send(GraphsWorkspaceAction::GetEditorArea(graph_id));
                },

                // Focusable and refocused on every press, so Ctrl+C/X/V reach the editor's key
                // listener: the press handler's `prevent_default` keeps the browser from focusing.
                tabindex: -1,
                onmounted: move |evt| canvas.set(Some(evt.data())),
                onwheel: onwheel_handler,
                onmousedown: move |evt| {
                    if let Some(element) = canvas() {
                        spawn(async move {
                            let _ = element.set_focus(true).await;
                        });
                    }
                    onmousedown_handler(evt);
                },
                onmouseup: use_drag_end(workspace, Some(nodes_in_selection())),
                onmousemove: onmousemove_handler,
                GraphCanvasTransformLayer { graph_state,
                    NodeList {
                        graph_state,
                        ctrl_pressed,
                        nodes_in_selection,
                    }
                    svg {
                        width: "100%",
                        height: "100%",
                        overflow: "visible",
                        pointer_events: "none",
                        tabindex: 0,
                        EdgesComponent {}
                        EdgeCreationComponent {}
                        SelectionBoxComponent {}
                    }
                }
            }
        }
    }
}
