use crate::components::node_editor::{
    hooks::use_synced_signal,
    inputs::{input_components::LabeledSelect, select_options_from_enum_iterator},
    node_config_editor::NodeChangeEvent,
    optical_node_editor::properties_editor::on_save_proptype_handler,
};
use crate::utils::ToSentenceCase;
use dioxus::prelude::*;
use heck::ToLowerCamelCase;
use opossum_core::{nodes::ProfileMethod, utils::default_from_name::DefaultFromName};
use uuid::Uuid;

/// Selects how a pulse monitor builds its temporal profile from the rays.
#[component]
pub fn ProfileMethodEditor(
    node_id: ReadSignal<Uuid>,
    profile_method: ProfileMethod,
    property_key: String,
    on_change: EventHandler<NodeChangeEvent>,
    readonly: bool,
) -> Element {
    let profile_method_sig = use_synced_signal(profile_method);
    let on_save =
        on_save_proptype_handler(profile_method_sig, property_key.clone(), on_change, node_id);

    rsx! {
        LabeledSelect {
            id: format!("profileMethodProperty{property_key}").to_lower_camel_case(),
            label: property_key.to_sentence_case(),
            options: select_options_from_enum_iterator(&*profile_method_sig.read(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(method) = ProfileMethod::default_from_name(e.value().as_str()) {
                    on_save.call(method);
                }
            },
        }
    }
}
