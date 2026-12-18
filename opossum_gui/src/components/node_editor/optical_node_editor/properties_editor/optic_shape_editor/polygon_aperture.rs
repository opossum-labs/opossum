use crate::{
    OPOSSUM_UI_LOGS,
    components::{
        logger::LogResultExt,
        node_editor::{
            hooks::use_synced_signal,
            inputs::input_components::{LabeledQuantityInput, RowedElements},
        },
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::{QuantityDisplay, UnitDisplayMode};
use nalgebra::Point2;
use opossum_core::{
    apertures::{OutlineShape, PolygonShape},
    meter,
};
use uom::si::f64::Length;

/// Editor for adding and removing vertices of a polygonal aperture outline ([`PolygonShape`]).
#[component]
pub fn PolygonApertureInput(
    polygon_config: PolygonShape,
    on_shape_change: EventHandler<OutlineShape>,
    readonly: bool,
) -> Element {
    let (initial_x, initial_y) = polygon_config
        .points()
        .last()
        .map_or_else(|| (meter!(0.0), meter!(0.0)), |p| (p.x, p.y));

    // Local staging signals updated on commit (Enter/blur) and resynced when the last point changes.
    let mut draft_x = use_synced_signal(initial_x);
    let mut draft_y = use_synced_signal(initial_y);

    let polygon_submit = polygon_config.clone();
    let elements = vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "polygonConfigPosX".to_string(),
                label: "Pos x".to_string(),
                value: draft_x,
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    draft_x.set(val);
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "polygonConfigPosY".to_string(),
                label: "Pos y".to_string(),
                value: draft_y,
                default_unit: "mm",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                readonly,
                onchange: move |val: Length| {
                    draft_y.set(val);
                },
            }
        },
    ];

    rsx! {
        form {
            onsubmit: move |e: Event<FormData>| {
                e.prevent_default();
                if !readonly {
                    let mut updated = polygon_submit.clone();
                    match updated.add_points(&[Point2::new(*draft_x.peek(), *draft_y.peek())]) {
                        Ok(()) => on_shape_change.call(OutlineShape::Polygon(updated)),
                        Err(err) => {
                            OPOSSUM_UI_LOGS
                                .write()
                                .add_log(&format!("Error adding polygon points: {err}"));
                        }
                    }
                }
            },
            RowedElements { elements, num_per_row: 2, fixed_cols: true }
            input {
                class: " border-start btn",
                r#type: "submit",
                id: "polygonPointSubmit",
                value: "Add point",
                readonly,
                disabled: readonly,
            }
            PolygonPointList {
                polygon_config,
                on_shape_change,
                readonly,
            }
        }
    }
}

#[component]
fn PolygonPointList(
    polygon_config: PolygonShape,
    on_shape_change: EventHandler<OutlineShape>,
    readonly: bool,
) -> Element {
    rsx! {
        ul { class: "list-group border-start", id: "polygonPointList",
            for (i, point) in polygon_config.points().iter().enumerate() {
                {
                    let class = if i % 2 == 0 {
                        "list-group-item d-grid text-secondary"
                    } else {
                        "list-group-item d-grid text-secondary list-group-item-dark"
                    };
                    rsx! {
                        li { class,
                            span {
                                "x: "
                                QuantityDisplay::<Length> {
                                    value: point.x,
                                    unit: "mm",
                                    display_mode: UnitDisplayMode::AutoSiPrefix,
                                    decimals: Some(3),
                                }
                            }
                            span {
                                "y: "
                                QuantityDisplay::<Length> {
                                    value: point.y,
                                    unit: "mm",
                                    display_mode: UnitDisplayMode::AutoSiPrefix,
                                    decimals: Some(3),
                                }
                            }
                            a {
                                class: if readonly { "ms-auto text-muted" } else { "text-danger ms-auto" },
                                onclick: {
                                    let polygon_config = polygon_config.clone();
                                    move |_| {
                                        if !readonly {
                                            let mut polygon_config = polygon_config.clone();
                                            polygon_config
                                                .delete_point(i)
                                                .log_err_with_context("Deleting point failed");
                                            on_shape_change.call(OutlineShape::Polygon(polygon_config));
                                        }
                                    }
                                },
                                role: if readonly { "" } else { "button" },
                                "🗑︎"
                            }
                        }
                    }
                }
            }
        }
    }
}
