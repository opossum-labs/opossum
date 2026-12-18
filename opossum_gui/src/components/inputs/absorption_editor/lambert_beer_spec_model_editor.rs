use super::{format_spectrum_summary, selected_file_path};
use crate::{OPOSSUM_UI_LOGS, components::node_editor::inputs::input_components::LabeledFileInput};
use dioxus::prelude::*;
use opossum_core::{absorption::absorption_model::AbsorptionModel, light::Spectrum};
use std::path::Path;

/// Editor for the spectral Lambert-Beer absorption model backed by a CSV [`Spectrum`].
#[component]
pub fn LambertBeerSpecModelEditor(
    spectrum: Spectrum,
    on_change: EventHandler<AbsorptionModel>,
    readonly: bool,
) -> Element {
    rsx! {
        LabeledFileInput {
            id: "lbSpecCsv".to_string(),
            label: "Absorption Spectrum (CSV)".to_string(),
            value: format_spectrum_summary(&spectrum),
            accept: ".csv".to_string(),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(file_path) = selected_file_path(&e) {
                    match Spectrum::from_csv(Path::new(&file_path)) {
                        Ok(loaded_spectrum) => on_change.call(loaded_spectrum.into()),
                        Err(err) => {
                            let msg = format!("Failed to parse spectrum CSV '{file_path}': {err}");
                            log::error!("{msg}");
                            OPOSSUM_UI_LOGS.write().add_log(&msg);
                        }
                    }
                }
            },
        }
    }
}
