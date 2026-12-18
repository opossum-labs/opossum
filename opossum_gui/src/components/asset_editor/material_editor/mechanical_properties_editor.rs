use crate::components::{
    node_editor::inputs::input_components::LabeledOptionalQuantityInput,
    primitives::card::{Card, CardContent, CardHeader, CardTitle},
};
use dioxus::prelude::*;
use opossum_core::material::MechanicalProperties;
use uom::si::f64::{MassDensity, Pressure};

#[derive(Debug, Clone, PartialEq)]
pub enum MechanicalPropertiesChangeAction {
    Density(Option<MassDensity>),
    YoungsModulus(Option<Pressure>),
}

impl MechanicalPropertiesChangeAction {
    pub fn apply(self, mechanical: &mut Option<MechanicalProperties>) {
        let mut props = mechanical.clone().unwrap_or_default();
        match self {
            Self::Density(d) => props.density = d,
            Self::YoungsModulus(y) => props.youngs_modulus = y,
        }
        if props.density.is_none() && props.youngs_modulus.is_none() {
            *mechanical = None;
        } else {
            *mechanical = Some(props);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MechanicalPropertiesChangeEvent {
    pub action: MechanicalPropertiesChangeAction,
}

#[component]
pub fn MechanicalPropertiesEditor(
    mechanical: ReadSignal<Option<MechanicalProperties>>,
    on_change: EventHandler<MechanicalPropertiesChangeEvent>,
    #[props(default = "mechanicalProps".to_string())] base_id: String,
    #[props(default = false)] readonly: bool,
) -> Element {
    debug!("🔄 Render: MechanicalPropertiesEditor");
    let density_memo = use_memo(move || mechanical.read().as_ref().and_then(|m| m.density));
    let youngs_memo = use_memo(move || mechanical.read().as_ref().and_then(|m| m.youngs_modulus));

    rsx! {
        Card {
            CardHeader {
                CardTitle { "Mechanical properties" }
            }
            CardContent {
                div { class: "row gy-3",
                    div { class: "col-md-6",
                        LabeledOptionalQuantityInput::<MassDensity> {
                            id: format!("{base_id}_density"),
                            label: "Density".to_string(),
                            value: density_memo,
                            default_unit: "g/cm³",
                            readonly,
                            onchange: move |v: Option<MassDensity>| {
                                on_change
                                    .call(MechanicalPropertiesChangeEvent {
                                        action: MechanicalPropertiesChangeAction::Density(v),
                                    });
                            },
                        }
                    }
                    div { class: "col-md-6",
                        LabeledOptionalQuantityInput::<Pressure> {
                            id: format!("{base_id}_youngs"),
                            label: "Young's Modulus".to_string(),
                            value: youngs_memo,
                            default_unit: "GPa",
                            readonly,
                            onchange: move |v: Option<Pressure>| {
                                on_change
                                    .call(MechanicalPropertiesChangeEvent {
                                        action: MechanicalPropertiesChangeAction::YoungsModulus(v),
                                    });
                            },
                        }
                    }
                }
            }
        }
    }
}
