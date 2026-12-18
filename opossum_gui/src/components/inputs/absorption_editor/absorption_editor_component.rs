use super::{
    catalog_transmittance_editor::CatalogTransmittanceEditor,
    constant_attenuation_model_editor::ConstantAttenuationModelEditor,
    extinction_model_editor::ExtinctionModelEditor,
    lambert_beer_const_model_editor::LambertBeerConstModelEditor,
    lambert_beer_spec_model_editor::LambertBeerSpecModelEditor,
};
use crate::components::node_editor::inputs::{
    input_components::{FormContext, LabeledSelect},
    select_options_from_enum_iterator,
};
use dioxus::prelude::*;
use opossum_core::{
    absorption::absorption_model::AbsorptionModel, utils::default_from_name::DefaultFromName,
};

/// A generic editor component for optical absorption models.
#[component]
pub fn AbsorptionEditor(
    /// Reactive start value (passed as Signal or Memo).
    value: ReadSignal<AbsorptionModel>,
    /// Event handler triggered when the model type or any parameter changes.
    on_change: EventHandler<AbsorptionModel>,
    /// Base ID used for HTML element IDs to avoid conflicts.
    #[props(default = "absorptionModel".to_string())]
    base_id: String,
    /// If true, disables all input fields and dropdowns.
    #[props(default = false)]
    readonly: bool,
) -> Element {
    debug!("🔄 Render: AbsorptionEditor");
    let flush_trigger = use_signal(|| 0usize);
    let dirty_count = use_signal(|| 0usize);
    use_context_provider(|| FormContext {
        flush_trigger,
        dirty_count,
    });
    let mut internal_state = use_signal(|| value.read().clone());
    use_effect(move || {
        let ext_val = value.read();
        if *ext_val != *internal_state.read() {
            internal_state.set(ext_val.clone());
        }
    });
    let handle_internal_change = use_callback(move |new_model: AbsorptionModel| {
        internal_state.set(new_model.clone());
        on_change.call(new_model);
    });
    let handle_select_change = use_callback(move |e: Event<FormData>| {
        let val = e.value();
        if let Some(new_model) = AbsorptionModel::default_from_name(val.as_str()) {
            handle_internal_change.call(new_model);
        }
    });
    let select_options =
        use_memo(move || select_options_from_enum_iterator(&*internal_state.read(), None));
    let current_model = internal_state.read();
    rsx! {
        div { class: "absorption-editor-container",
            LabeledSelect {
                id: format!("{}Select", base_id),
                label: "Absorption Model Definition".to_string(),
                options: select_options.read().clone(),
                readonly,
                onchange: handle_select_change,
            }
            div { class: "accordion-content-wrapper-div border-start mt-2 px-2",
                match &*current_model {
                    AbsorptionModel::None => rsx! {},
                    AbsorptionModel::ConstantAttenuation(abs_const) => rsx! {
                        ConstantAttenuationModelEditor {
                            model: *abs_const,
                            on_change: handle_internal_change,
                            readonly,
                        }
                    },
                    AbsorptionModel::LambertBeerConstant(abs_lb_const) => rsx! {
                        LambertBeerConstModelEditor {
                            model: *abs_lb_const,
                            on_change: handle_internal_change,
                            readonly,
                        }
                    },
                    AbsorptionModel::LambertBeerSpectrum(spectrum) => rsx! {
                        LambertBeerSpecModelEditor {
                            spectrum: spectrum.clone(),
                            on_change: handle_internal_change,
                            readonly,
                        }
                    },
                    AbsorptionModel::CatalogTransmittance(abs_cat_trans) => rsx! {
                        CatalogTransmittanceEditor {
                            model: abs_cat_trans.clone(),
                            on_change: handle_internal_change,
                            readonly,
                        }
                    },
                    AbsorptionModel::ExtinctionCoefficient(k) => rsx! {
                        ExtinctionModelEditor {
                            k: *k,
                            on_change: handle_internal_change,
                            readonly,
                        }
                    },
                }
            }
        }
    }
}
