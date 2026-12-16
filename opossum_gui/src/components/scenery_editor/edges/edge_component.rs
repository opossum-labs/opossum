use crate::components::scenery_editor::{
    GraphState, GraphsWorkspaceAction,
    constants::{EDGE_DISTANCE_FIELD_HEIGHT, EDGE_DISTANCE_FIELD_WIDTH},
    edges::{edge_element::EdgeElement, edge_path},
    graph_workspace::{GraphStateStoreExt, GraphStoreStoreExt},
};
use core::f64;
use dioxus::{html::geometry::euclid::default::Point2D, prelude::*};
use dioxus_uom_input::{QuantityInput, UnitDisplayMode};
use opossum_core::{prelude::*, types::api_types::ConnectInfo};
use uom::si::{f64::Length, length::meter};

/// Draw one connection with the field for its distance.
///
/// The field is offered only where `distance_offered` says the distance places something (see
/// `EdgesComponent`); elsewhere it is hidden and read-only.
#[component]
pub fn EdgeComponent(edge: ReadStore<EdgeElement>, distance_offered: bool) -> Element {
    let edge_store = edge;
    let edge = edge();
    let graph_state = use_context::<ReadStore<GraphState>>();
    let graph_store = graph_state.graph_store();
    let workspace_processor = use_coroutine_handle::<GraphsWorkspaceAction>();
    let graph_id = graph_state.graph_info().read().id;
    let start_position = use_memo({
        let edge = edge.clone();
        move || {
            graph_store
                .nodes()
                .get(edge.src_uuid())
                .map_or_default(|n| {
                    n.read()
                        .abs_port_position(PortType::Output, edge.src_port())
                })
        }
    });
    let end_position = use_memo({
        let edge = edge.clone();
        move || {
            graph_store
                .nodes()
                .get(edge.target_uuid())
                .map_or_default(|n| {
                    n.read()
                        .abs_port_position(PortType::Input, edge.target_port())
                })
        }
    });
    let new_path = edge_path(start_position(), end_position());
    let distance_field_position = Point2D::new(
        f64::midpoint(start_position().x, end_position().x) - EDGE_DISTANCE_FIELD_WIDTH / 2.0,
        f64::midpoint(start_position().y, end_position().y) - EDGE_DISTANCE_FIELD_HEIGHT / 2.0,
    );
    let edge_test_id = format!("edge-{}", edge.edge_index());
    let edge_input_test_id = format!("edge-input-{}", edge.edge_index());
    let edge_input_id = format!(
        "distance-{}{}",
        edge.src_uuid().as_simple(),
        edge.target_uuid().as_simple(),
    );
    let reset_trigger = use_signal(|| 0usize);
    let reset_gen = *reset_trigger.read();
    let distance_memo = use_memo(move || Length::new::<meter>(edge_store.read().distance()));
    let input_class = if distance_offered {
        "edge_distance_input".to_string()
    } else {
        "edge_distance_input ref-connection-input".to_string()
    };

    rsx! {
        path {
            "data-testid": "{edge_test_id}",
            d: new_path,
            tabindex: 0,
            pointer_events: "auto",
            onkeydown: {
                let connect_info: ConnectInfo = edge.info().clone();
                move |event: Event<KeyboardData>| {
                    if event.data().key() == Key::Delete {
                        workspace_processor
                            .send(GraphsWorkspaceAction::DeleteEdge {
                                connection: connect_info.clone(),
                                graph_id,
                            });
                    }
                    event.stop_propagation();
                }
            },
            onmousedown: |e: MouseEvent| e.stop_propagation(),
            fill: "transparent",
        }
        foreignObject {
            pointer_events: "none",
            x: distance_field_position.x,
            y: distance_field_position.y,
            width: EDGE_DISTANCE_FIELD_WIDTH,
            height: EDGE_DISTANCE_FIELD_HEIGHT,
            div {
                "data-testid": "{edge_input_test_id}",
                hidden: !distance_offered,
                pointer_events: "auto",
                class: "input-with-unit",
                style: "display: flex; align-items: center; background: #fff; border: 1px solid #ccc; border-radius: 4px; padding: 0 8px; box-sizing: border-box;",
                onmousedown: move |e: MouseEvent| {
                    e.stop_propagation();
                    workspace_processor
                        .send(GraphsWorkspaceAction::ClearSelectedNodes {
                            graph_id,
                        });
                },
                onkeydown: move |e: KeyboardEvent| {
                    e.stop_propagation();
                },
                QuantityInput::<Length> {
                    key: "{edge_input_id}-{reset_gen}",
                    id: Some(edge_input_id),
                    value: distance_memo,
                    default_unit: "mm",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    readonly: !distance_offered,
                    class: Some(input_class),
                    onchange: {
                        let connect_info: ConnectInfo = edge.info().clone();
                        move |new_length: Length| {
                            let mut updated_info = connect_info.clone();
                            updated_info.set_distance(new_length.get::<meter>());
                            workspace_processor
                                .send(GraphsWorkspaceAction::UpdateEdge {
                                    connection: updated_info,
                                    graph_id,
                                    reset_trigger,
                                });
                        }
                    },
                }
            }
        }
    }
}
