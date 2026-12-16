use crate::{
    components::node_editor::{
        hooks::use_synced_signal,
        inputs::input_components::LabeledQuantityInput,
        node_config_editor::NodeChangeEvent,
        optical_node_editor::properties_editor::on_save_proptype_handler,
    },
    utils::ToSentenceCase,
};
use dioxus::prelude::*;
use heck::ToLowerCamelCase;
use uom::si::f64::LinearNumberDensity;
use uuid::Uuid;

#[component]
pub fn LinearDensityEditor(
    node_id: ReadSignal<Uuid>,
    linear_density: LinearNumberDensity,
    property_key: String,
    on_change: EventHandler<NodeChangeEvent>,
    readonly: bool,
) -> Element {
    let linear_density_sig = use_synced_signal(linear_density);
    let on_save =
        on_save_proptype_handler(linear_density_sig, property_key.clone(), on_change, node_id);
    rsx! {
        LabeledQuantityInput::<LinearNumberDensity> {
            id: format!("linearDensityProperty{property_key}").to_lower_camel_case(),
            label: property_key.to_sentence_case(),
            value: linear_density_sig,
            default_unit: "1/mm",
            readonly,
            onchange: move |new_linear_density: LinearNumberDensity| {
                on_save.call(new_linear_density);
            },
        }
    }
}