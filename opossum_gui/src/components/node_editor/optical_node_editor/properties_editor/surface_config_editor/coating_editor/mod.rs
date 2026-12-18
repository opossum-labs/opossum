mod splitting_config_editor;

use dioxus_uom_input::UnitDisplayMode;
use splitting_config_editor::SplittingConfigEditor;
use uom::si::f64::Ratio;

use dioxus::prelude::*;
use opossum_core::{
    coatings::{CoatingConstantR, CoatingType, SplittingConfigBuilder},
    core_optics::SurfaceConfig,
    properties::validator::Validator,
    utils::default_from_name::DefaultFromName,
};
use strum::IntoEnumIterator;

use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::{
        accordion::ElementList,
        hooks::use_synced_signal,
        inputs::{
            input_components::{LabeledQuantityInput, LabeledSelect},
            select_options_from_enum_iterator,
        },
    },
};

#[component]
pub fn CoatingEditor(
    coating_type: ReadSignal<CoatingType>,
    validator: Option<Validator>,
    on_change: EventHandler<CoatingType>,
    readonly: bool,
) -> Element {
    let mut coating_type_sig = use_synced_signal(coating_type.read().clone());
    let on_coating_changed = move |ct: CoatingType| {
        coating_type_sig.set(ct.clone());
        on_change.call(ct);
    };
    let mut element_list: Vec<Result<VNode, RenderError>> = vec![rsx! {
        CoatingTypeSelector {coating_type_sig, validator, on_change: on_coating_changed, readonly }
    }];
    match &*coating_type_sig.read() {
        CoatingType::ConstantR(conf) => element_list.push(rsx! {
            LabeledQuantityInput::<Ratio> {
                id: "coatingReflectivityInput".to_string(),
                label: "Reflectivity".to_string(),
                value: conf.reflectivity(),
                default_unit: "%",
                display_mode: UnitDisplayMode::DefaultUnit,
                onchange: move |val: Ratio| {
                    if let Ok(new_conf) = CoatingConstantR::new(val) {
                        on_change.call(new_conf.into());
                    } else {
                        OPOSSUM_UI_LOGS.write().add_log("Invalid reflectivity value");
                    }
                },
                decimals: Some(3),
                readonly,
            }
        }),
        CoatingType::Separator(config) => element_list.push(rsx! {
            SplittingConfigEditor {
                splitting_config_builder: config.clone(),
                on_change: move |config: SplittingConfigBuilder| on_change.call(config.into()),
                readonly,
            }
        }),
        CoatingType::IdealAR | CoatingType::Fresnel => {}
    }
    rsx! {
        ElementList { element_list }
    }
}

/// Selects the kind of coating among those the surface's `validator` may accept.
#[component]
pub fn CoatingTypeSelector(
    coating_type_sig: ReadSignal<CoatingType>,
    validator: Option<Validator>,
    on_change: EventHandler<CoatingType>,
    readonly: bool,
) -> Element {
    let refused: Vec<CoatingType> = CoatingType::iter()
        .filter(|coating| {
            validator.as_ref().is_some_and(|validator| {
                !validator.may_accept(&SurfaceConfig::from(coating.clone()).into())
            })
        })
        .collect();
    let refused: Vec<&CoatingType> = refused.iter().collect();
    rsx! {
        LabeledSelect {
            id: "nodeFilterTypeSelector",
            label: "Coating type definition",
            options: select_options_from_enum_iterator(&*coating_type_sig.read(), Some(&refused)),
            onchange: move |e: Event<FormData>| {
                let val = e.value();
                if let Some(ftb) = CoatingType::default_from_name(val.as_str()) {
                    on_change.call(ftb);
                }
            },
            readonly,
        }
    }
}
