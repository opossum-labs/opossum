use crate::{
    components::node_editor::{
        hooks::use_synced_signal,
        inputs::input_components::LabeledOptionalQuantityInput,
        node_config_editor::NodeChangeEvent,
        optical_node_editor::properties_editor::on_save_proptype_handler,
    },
    utils::ToSentenceCase,
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use heck::ToLowerCamelCase;
use uom::si::f64::Length;
use uuid::Uuid;

#[component]
pub fn LengthOptionEditor(
    node_id: ReadSignal<Uuid>,
    length_opt: Option<Length>,
    property_key: String,
    on_change: EventHandler<NodeChangeEvent>,
    readonly: bool,
) -> Element {
    let length_opt_sig = use_synced_signal(length_opt);
    let on_save =
        on_save_proptype_handler(length_opt_sig, property_key.clone(), on_change, node_id);
    rsx! {
        LabeledOptionalQuantityInput::<Length> {
            id: format!("lengthOptionProperty{property_key}").to_lower_camel_case(),
            label: property_key.to_sentence_case(),
            value: length_opt_sig,
            default_unit: "nm",
            display_mode: UnitDisplayMode::KeepUnit,
            readonly,
            onchange: move |new_length_opt: Option<Length>| {
                on_save.call(new_length_opt);
            },
        }
    }
}