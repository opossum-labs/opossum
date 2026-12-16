use crate::{
    components::node_editor::{
        hooks::use_synced_signal,
        inputs::input_components::LabeledQuantityInput,
        node_config_editor::NodeChangeEvent,
        optical_node_editor::properties_editor::on_save_proptype_handler,
    },
    utils::ToSentenceCase,
};
use approx::relative_ne;
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use heck::ToLowerCamelCase;
use uom::si::f64::Length;
use uuid::Uuid;

#[component]
pub fn LengthEditor(
    node_id: ReadSignal<Uuid>,
    length: Length,
    property_key: String,
    on_change: EventHandler<NodeChangeEvent>,
    readonly: bool,
) -> Element {
    let length_sig = use_synced_signal(length);
    let on_save = on_save_proptype_handler(length_sig, property_key.clone(), on_change, node_id);
    rsx! {
        LabeledQuantityInput::<Length> {
            id: format!("lengthProperty{property_key}").to_lower_camel_case(),
            label: property_key.to_sentence_case(),
            value: length_sig,
            default_unit: "mm",
            display_mode: UnitDisplayMode::AutoSiPrefix,
            readonly,
            onchange: move |new_length: Length| {
                if relative_ne!(length_sig.read().value, new_length.value, epsilon = 0.0) {
                    on_save.call(new_length);
                }
            },
        }
    }
}