use crate::components::{
    node_editor::inputs::input_components::LabeledOptionalQuantityInput,
    primitives::card::{Card, CardContent, CardHeader, CardTitle},
};
use dioxus::prelude::*;
use opossum_core::material::ThermalProperties;
use uom::si::f64::{TemperatureCoefficient, ThermalConductivity};

#[derive(Debug, Clone, PartialEq)]
pub enum ThermalPropertiesChangeAction {
    Conductivity(Option<ThermalConductivity>),
    Expansion(Option<TemperatureCoefficient>),
}

impl ThermalPropertiesChangeAction {
    pub fn apply(self, thermal: &mut Option<ThermalProperties>) {
        let mut props = thermal.clone().unwrap_or_default();
        match self {
            Self::Conductivity(c) => props.thermal_conductivity = c,
            Self::Expansion(e) => props.expansion_coefficient = e,
        }
        if props.thermal_conductivity.is_none() && props.expansion_coefficient.is_none() {
            *thermal = None;
        } else {
            *thermal = Some(props);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThermalPropertiesChangeEvent {
    pub action: ThermalPropertiesChangeAction,
}

#[component]
pub fn ThermalPropertiesEditor(
    thermal: ReadSignal<Option<ThermalProperties>>,
    on_change: EventHandler<ThermalPropertiesChangeEvent>,
    #[props(default = "thermalProps".to_string())] base_id: String,
    #[props(default = false)] readonly: bool,
) -> Element {
    debug!("🔄 Render: ThermalPropertiesEditor");
    let cond_memo = use_memo(move || thermal.read().as_ref().and_then(|t| t.thermal_conductivity));
    let exp_memo = use_memo(move || {
        thermal
            .read()
            .as_ref()
            .and_then(|t| t.expansion_coefficient)
    });

    rsx! {
        Card {
            CardHeader {
                CardTitle { "Thermal properties" }
            }
            CardContent {
                div { class: "row gy-3",
                    div { class: "col-md-6",
                        LabeledOptionalQuantityInput::<ThermalConductivity> {
                            id: format!("{base_id}_conductivity"),
                            label: "Heat Conductivity".to_string(),
                            value: cond_memo,
                            default_unit: "W/(m K)",
                            readonly,
                            onchange: move |v: Option<ThermalConductivity>| {
                                on_change
                                    .call(ThermalPropertiesChangeEvent {
                                        action: ThermalPropertiesChangeAction::Conductivity(v),
                                    });
                            },
                        }
                    }
                    div { class: "col-md-6",
                        LabeledOptionalQuantityInput::<TemperatureCoefficient> {
                            id: format!("{base_id}_expansion"),
                            label: "Thermal Expansion".to_string(),
                            value: exp_memo,
                            default_unit: "ppm/K",
                            readonly,
                            onchange: move |v: Option<TemperatureCoefficient>| {
                                on_change
                                    .call(ThermalPropertiesChangeEvent {
                                        action: ThermalPropertiesChangeAction::Expansion(v),
                                    });
                            },
                        }
                    }
                }
            }
        }
    }
}
