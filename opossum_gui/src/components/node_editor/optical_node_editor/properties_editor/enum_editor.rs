use crate::components::node_editor::{
    hooks::use_synced_signal,
    inputs::{input_components::LabeledSelect, select_options_from_enum_iterator},
    node_config_editor::NodeChangeEvent,
    optical_node_editor::properties_editor::on_save_proptype_handler,
};
use crate::utils::ToSentenceCase;
use dioxus::prelude::*;
use heck::ToLowerCamelCase;
use opossum_core::{prelude::Proptype, utils::default_from_name::DefaultFromName};
use uuid::Uuid;

/// Selects the variant of an enum property that has no parameters to edit, by the names its
/// variants are displayed with.
#[component]
pub fn EnumEditor<T: DefaultFromName + Into<Proptype> + 'static>(
    node_id: ReadSignal<Uuid>,
    value: T,
    property_key: String,
    on_change: EventHandler<NodeChangeEvent>,
    readonly: bool,
) -> Element {
    let value_sig = use_synced_signal(value);
    let on_save = on_save_proptype_handler(value_sig, property_key.clone(), on_change, node_id);

    rsx! {
        LabeledSelect {
            id: format!("enumProperty{property_key}").to_lower_camel_case(),
            label: property_key.to_sentence_case(),
            options: select_options_from_enum_iterator(&*value_sig.read(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(picked) = T::default_from_name(e.value().as_str()) {
                    on_save.call(picked);
                }
            },
        }
    }
}
