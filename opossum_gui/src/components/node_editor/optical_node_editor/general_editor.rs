use crate::components::node_editor::{
    accordion::{AccordionItem, content_id_for_panel},
    inputs::input_components::{FlushableTextInput, LabeledCheckboxInput, LabeledInput},
    node_config_editor::{NodeChangeAction, NodeChangeEvent},
};
use dioxus::prelude::*;
use opossum_core::types::api_types::NodeEditorPanel;
use uuid::Uuid;

#[component]
pub fn GeneralEditor(
    node_id: Uuid,
    name: String,
    node_type: String,
    inverted: bool,
    is_active: bool,
    on_change: EventHandler<NodeChangeEvent>,
    readonly: bool,
) -> Element {
    debug!("🔄 Render: GeneralEditor");

    // Stable callback for renaming nodes.
    // Since node_id is passed by value and constant for this component lifecycle,
    // it is safely captured by the move closure.
    let on_name_save = use_callback(move |new_name: String| {
        on_change.call(NodeChangeEvent {
            node_id,
            action: NodeChangeAction::Name(new_name),
        });
    });

    // Stable callback for toggling node inversion; captures the value-based node_id.
    let on_inverted_change = use_callback(move |new_state: bool| {
        on_change.call(NodeChangeEvent {
            node_id,
            action: NodeChangeAction::Inverted(new_state),
        });
    });

    // A group cannot be inverted; an inverted one from an older file can only be set back.
    let invertible = node_type != "group" || inverted;
    let accordion_content = if is_active {
        let mut content = vec![
            rsx! {
                NodeTypeInput {
                    node_type,
                    label: "Node Type",
                }
            },
            rsx! {
                FlushableTextInput {
                    id: format!("nodeName_{node_id}"),
                    label: "Node Name".to_string(),
                    value: name,
                    container_class: "form-floating border-start".to_string(),
                    input_class: "form-control bg-dark text-light form-control-sm noselect".to_string(),
                    label_class: "form-label text-secondary".to_string(),
                    readonly,
                    on_save: on_name_save,
                }
            },
        ];
        if invertible {
            // Keyed by the refresh counter: a rejected inversion bumps it, so the checkbox is built
            // anew with the stored value instead of keeping the click.
            let refresh = crate::NODE_DETAILS_REFRESH();
            content.push(rsx! {
                NodeInvertedInput {
                    key: "{refresh}",
                    value: inverted,
                    label: "Invert Node",
                    on_valid_change: on_inverted_change,
                }
            });
        }
        content
    } else {
        vec![]
    };

    rsx! {
        AccordionItem {
            elements: accordion_content,
            header: "General",
            header_id: "generalHeading",
            parent_id: "accordionNodeConfig",
            content_id: content_id_for_panel(NodeEditorPanel::General),
            level: 1,
        }
    }
}

#[component]
pub fn NodeInvertedInput(
    value: bool,
    label: &'static str,
    on_valid_change: EventHandler<bool>,
) -> Element {
    rsx! {
        LabeledCheckboxInput {
            id: "inputNodeInverted".to_string(),
            label: label.to_string(),
            value: format!("{}", value),
            onchange: move |e: Event<FormData>| {
                if let Ok(new_val) = e.data.parsed::<bool>() {
                    on_valid_change.call(new_val);
                }
            },
        }
    }
}

#[component]
pub fn NodeTypeInput(node_type: String, label: &'static str) -> Element {
    rsx! {
        LabeledInput {
            id: "inputNodeType".to_string(),
            label: label.to_string(),
            value: node_type,
            readonly: true,
            onchange: |_| {},
        }
    }
}
