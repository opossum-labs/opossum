use super::{format_spectrum_summary, selected_file_path};
use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::inputs::input_components::{LabeledFileInput, LabeledQuantityInput},
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    absorption::{
        absorption_catalog_transmittance::AbsCatTrans, absorption_model::AbsorptionModel,
    },
    light::Spectrum,
};
use std::path::Path;
use uom::si::f64::Length;

/// Editor for the glass catalog internal transmittance absorption model ([`AbsCatTrans`]).
#[component]
pub fn CatalogTransmittanceEditor(
    model: AbsCatTrans,
    on_change: EventHandler<AbsorptionModel>,
    readonly: bool,
) -> Element {
    let model_thick = model.clone();
    let model_csv = model.clone();

    rsx! {
        LabeledQuantityInput::<Length> {
            id: "catTransThickness".to_string(),
            label: "Reference thickness".to_string(),
            value: model.reference_thickness(),
            default_unit: "mm",
            display_mode: UnitDisplayMode::AutoSiPrefix,
            readonly,
            onchange: move |val: Length| {
                if val.value > 0.0 && val.value.is_finite() {
                    let mut updated = model_thick.clone();
                    match updated.set_reference_thickness(val) {
                        Ok(()) => on_change.call(updated.into()),
                        Err(err) => OPOSSUM_UI_LOGS
                            .write()
                            .add_log(&format!("Validation failed in `set_reference_thickness`: {err}")),
                    }
                } else {
                    OPOSSUM_UI_LOGS.write().add_log(&format!(
                        "Reference thickness must be positive and finite (got {} m)",
                        val.value
                    ));
                }
            },
        }
        LabeledFileInput {
            id: "catTransCsv".to_string(),
            label: "Catalog Transmittance (CSV)".to_string(),
            value: format_spectrum_summary(model.spectrum()),
            accept: ".csv".to_string(),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(file_path) = selected_file_path(&e) {
                    match Spectrum::from_csv(Path::new(&file_path)) {
                        Ok(loaded_spectrum) => {
                            let mut updated = model_csv.clone();
                            updated.set_spectrum(loaded_spectrum);
                            on_change.call(updated.into());
                        }
                        Err(err) => {
                            let msg = format!("Failed to parse catalog CSV '{file_path}': {err}");
                            log::error!("{msg}");
                            OPOSSUM_UI_LOGS.write().add_log(&msg);
                        }
                    }
                }
            },
        }
    }
}
