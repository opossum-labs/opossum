use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::{
        hooks::use_synced_signal, inputs::input_components::FlushableTextInput,
        node_config_editor::NodeChangeEvent,
        optical_node_editor::properties_editor::on_save_proptype_handler,
    },
    utils::ToSentenceCase,
};
use dioxus::prelude::*;
use heck::ToLowerCamelCase;
use uuid::Uuid;

#[component]
pub fn I32Editor(
    node_id: ReadSignal<Uuid>,
    int32: i32,
    property_key: String,
    on_change: EventHandler<NodeChangeEvent>,
    readonly: bool,
) -> Element {
    let int32_sig = use_synced_signal(int32);
    let on_save = on_save_proptype_handler(int32_sig, property_key.clone(), on_change, node_id);
    rsx! {
        FlushableTextInput {
            id: format!("i32Property{property_key}").to_lower_camel_case(),
            label: property_key.to_sentence_case(),
            value: int32_sig().to_string(),
            // No `min` bound because properties such as diffraction orders can be negative.
            r#type: "number",
            step: Some("1"),
            on_save: move |new_val: String| {
                let trimmed = new_val.trim();
                if let Ok(val) = trimmed.parse::<i32>() {
                    on_save.call(val);
                } else {
                    OPOSSUM_UI_LOGS
                        .write()
                        .add_log(&format!("'{new_val}' is not a valid 32-bit integer"));
                }
            },
            container_class: "form-floating border-start".to_string(),
            input_class: "form-control bg-dark text-light form-control-sm noselect".to_string(),
            label_class: "form-label text-secondary".to_string(),
            readonly,
        }
    }
}
