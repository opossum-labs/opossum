use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{
        LabeledQuantityInput, NodeConfigPlainF64Input, RowedElements,
    },
};
use dioxus::prelude::*;
use opossum_core::{
    error::OpmResult,
    refractive_index::{RefrIndexAir, RefractiveIndexType},
};
use uom::si::f64::{Pressure, ThermodynamicTemperature};

/// Applies a fallible mutation to a copy of `air` and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_air(
    air: &RefrIndexAir,
    context: &str,
    on_change: EventHandler<RefractiveIndexType>,
    mutate: impl FnOnce(&mut RefrIndexAir) -> OpmResult<()>,
) {
    let mut updated = air.clone();
    match mutate(&mut updated) {
        Ok(()) => on_change.call(updated.into()),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

/// Editor for the atmospheric air refractive index model ([`RefrIndexAir`]).
#[component]
pub fn AirModelEditor(
    model: RefrIndexAir,
    on_change: EventHandler<RefractiveIndexType>,
    readonly: bool,
) -> Element {
    let air_temp = model.clone();
    let air_press = model.clone();
    let air_hum = model.clone();

    let elements = vec![
        rsx! {
            LabeledQuantityInput::<ThermodynamicTemperature> {
                id: "refractiveIndexAirTemperature".to_string(),
                label: "Temperature".to_string(),
                value: model.temperature(),
                default_unit: "°C",
                readonly,
                onchange: move |val: ThermodynamicTemperature| {
                    update_air(&air_temp, "`set_temperature` of RefrIndexAir", on_change, |a| a.set_temperature(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Pressure> {
                id: "refractiveIndexAirPressure".to_string(),
                label: "Pressure".to_string(),
                value: model.pressure(),
                default_unit: "bar",
                readonly,
                onchange: move |val: Pressure| {
                    update_air(&air_press, "`set_pressure` of RefrIndexAir", on_change, |a| a.set_pressure(val));
                },
            }
        },
        rsx! {
            NodeConfigPlainF64Input {
                id: "refractiveIndexAirHumidity".to_string(),
                label: "rel. Humidity in %".to_string(),
                value: model.humidity(),
                readonly,
                onchange: move |val: f64| {
                    update_air(&air_hum, "`set_humidity` of RefrIndexAir", on_change, |a| a.set_humidity(val));
                },
            }
        },
    ];

    rsx! {
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
