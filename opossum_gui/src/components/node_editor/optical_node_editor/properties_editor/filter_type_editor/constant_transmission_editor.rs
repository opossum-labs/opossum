use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::{
        hooks::use_synced_signal, inputs::input_components::LabeledQuantityInput,
    },
};
use approx::relative_ne;
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use std::fmt::Display;
use uom::si::f64::Ratio;

/// Editor for a constant (wavelength-independent) transmission ratio, displayed in `%`.
///
/// Generic over the target builder type `T` (such as `FilterTypeBuilder` or
/// `SplittingConfigBuilder`) for any `T` implementing `TryFrom<Ratio>`.
#[component]
pub fn ConstantFilterTypeEditor<T>(
    transmission: Ratio,
    on_transmission_change: EventHandler<T>,
    readonly: bool,
) -> Element
where
    T: TryFrom<Ratio> + PartialEq + Clone + 'static,
    T::Error: Display,
{
    let transmission_sig = use_synced_signal(transmission);
    rsx! {
        LabeledQuantityInput::<Ratio> {
            id: "constFilterTypeInput".to_string(),
            label: "Transmission".to_string(),
            value: transmission_sig,
            default_unit: "%",
            display_mode: UnitDisplayMode::DefaultUnit,
            decimals: Some(3),
            readonly,
            onchange: move |new_val: Ratio| {
                // Compare underlying SI values ([0.0, 1.0]) because `uom::Quantity`
                // does not implement `approx::RelativeEq`.
                if relative_ne!(transmission_sig.read().value, new_val.value, epsilon = 0.0) {
                    match T::try_from(new_val) {
                        Ok(converted) => on_transmission_change.call(converted),
                        Err(err) => {
                            OPOSSUM_UI_LOGS.write().add_log(&format!(
                                "Invalid input value for transmission ({:.3} %): {err}",
                                new_val.value * 100.0
                            ));
                        }
                    }
                }
            },
        }
    }
}
