use crate::components::node_editor::{
    hooks::use_synced_signal,
    inputs::{input_components::LabeledSelect, select_options_from_enum_iterator},
    node_config_editor::NodeChangeEvent,
    optical_node_editor::properties_editor::on_save_proptype_handler,
};
use crate::utils::ToSentenceCase;
use dioxus::prelude::*;
use heck::ToLowerCamelCase;
use opossum_core::{nodes::ProfileDisplay, utils::default_from_name::DefaultFromName};
use uuid::Uuid;

/// Selects how the temporal profile of a pulse monitor is shown and its width measured.
#[component]
pub fn ProfileDisplayEditor(
    node_id: ReadSignal<Uuid>,
    profile_display: ProfileDisplay,
    property_key: String,
    on_change: EventHandler<NodeChangeEvent>,
    readonly: bool,
) -> Element {
    let profile_display_sig = use_synced_signal(profile_display);
    let on_save = on_save_proptype_handler(
        profile_display_sig,
        property_key.clone(),
        on_change,
        node_id,
    );

    rsx! {
        LabeledSelect {
            id: format!("profileDisplayProperty{property_key}").to_lower_camel_case(),
            label: property_key.to_sentence_case(),
            options: select_options_from_enum_iterator(&*profile_display_sig.read(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(display) = ProfileDisplay::default_from_name(e.value().as_str()) {
                    on_save.call(display);
                }
            },
        }
    }
}
