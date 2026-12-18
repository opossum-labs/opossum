mod fibonacci_ellipse_editor;
mod fibonacci_rectangle_editor;
mod grid_editor;
mod hexagonal_editor;
mod hexapolar_editor;
mod random_editor;
mod sobol_editor;

use crate::components::node_editor::{
    accordion::AccordionItem,
    hooks::use_synced_signal,
    inputs::{input_components::LabeledSelect, select_options_from_enum_iterator},
};
use dioxus::prelude::*;
use fibonacci_ellipse_editor::FibonacciEllipseEditor;
use fibonacci_rectangle_editor::FibonacciRectangleEditor;
use grid_editor::GridEditor;
use hexagonal_editor::HexagonalTilingEditor;
use hexapolar_editor::HexapolarEditor;
use opossum_core::{
    distributions::position::PosDistType, prelude::RayDataSource,
    utils::default_from_name::DefaultFromName,
};
use random_editor::RandomEditor;
use sobol_editor::SobolEditor;

#[component]
pub fn RayPositionDistributionSelector(
    pos_dist_type_sig: Signal<PosDistType>,
    on_pos_dist_save: EventHandler<PosDistType>,
    readonly: bool,
) -> Element {
    rsx! {
        LabeledSelect {
            id: "selectRaysPosDistribution",
            label: "Rays Position Distribution",
            options: select_options_from_enum_iterator(&*pos_dist_type_sig.read(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                let val = e.value();
                if let Some(pdt) = PosDistType::default_from_name(val.as_str()) {
                    on_pos_dist_save.call(pdt);
                }
            },
        }
    }
}

#[component]
pub fn NodePosDistInputs(
    pos_dist_type_sig: ReadSignal<PosDistType>,
    on_pos_dist_save: EventHandler<PosDistType>,
    readonly: bool,
) -> Element {
    match &*pos_dist_type_sig.read() {
        PosDistType::Random(r) => rsx! {
            RandomEditor {
                random: *r,
                on_save: on_pos_dist_save,
                readonly,
            }
        },
        PosDistType::Sobol(s) => rsx! {
            SobolEditor {
                sobol: *s,
                on_save: on_pos_dist_save,
                readonly,
            }
        },
        PosDistType::Grid(g) => rsx! {
            GridEditor {
                grid: *g,
                on_save: on_pos_dist_save,
                readonly,
            }
        },
        PosDistType::HexagonalTiling(h) => rsx! {
            HexagonalTilingEditor {
                hexagonal: *h,
                on_save: on_pos_dist_save,
                readonly,
            }
        },
        PosDistType::Hexapolar(h) => rsx! {
            HexapolarEditor {
                hexapolar: *h,
                on_save: on_pos_dist_save,
                readonly,
            }
        },
        PosDistType::FibonacciRectangle(f) => rsx! {
            FibonacciRectangleEditor {
                rect: *f,
                on_save: on_pos_dist_save,
                readonly,
            }
        },
        PosDistType::FibonacciEllipse(f) => rsx! {
            FibonacciEllipseEditor {
                ellipse: *f,
                on_save: on_pos_dist_save,
                readonly,
            }
        },
    }
}

#[component]
pub fn PositionDistributionEditor(
    pos_dist_type: PosDistType,
    ray_data_builder_sig: ReadSignal<RayDataSource>,
    on_save: EventHandler<RayDataSource>,
    readonly: bool,
) -> Element {
    let mut pos_dist_type_sig = use_synced_signal(pos_dist_type);
    let on_pos_dist_save = EventHandler::new(move |new_pos_dist_type: PosDistType| {
        pos_dist_type_sig.set(new_pos_dist_type);
        let mut ray_data_builder = ray_data_builder_sig.read().clone();
        ray_data_builder.set_pos_dist(*pos_dist_type_sig.read());
        on_save.call(ray_data_builder);
    });
    let accordion_item_content = rsx! {
        RayPositionDistributionSelector { pos_dist_type_sig, on_pos_dist_save, readonly }
        NodePosDistInputs { pos_dist_type_sig, on_pos_dist_save, readonly }
    };
    rsx! {
        AccordionItem {
            elements: vec![accordion_item_content],
            header: "Position Distribution",
            header_id: "sourcePositionDistHeading",
            parent_id: "accordionSourceDists",
            content_id: "sourcePositionDistCollapse",
            level: 2,
        }
    }
}
