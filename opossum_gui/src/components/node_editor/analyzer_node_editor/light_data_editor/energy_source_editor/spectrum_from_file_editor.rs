use crate::{OPOSSUM_UI_LOGS, components::node_editor::inputs::input_components::LabeledFileInput};
use dioxus::prelude::*;
use opossum_core::{
    light::lightdata::energy_data_builder::SpectrumFile, prelude::EnergyDataBuilder,
};
use std::path::PathBuf;

/// Editor for selecting a CSV file backing an energy spectrum source.
#[component]
pub fn SpectrumFromFileEditor(
    spec_file: SpectrumFile,
    on_save: EventHandler<EnergyDataBuilder>,
    readonly: bool,
) -> Element {
    let path_str = spec_file.f_path().to_string_lossy();
    let display_path = if path_str.is_empty() {
        "no file selected".to_string()
    } else {
        path_str.into_owned()
    };

    rsx! {
        LabeledFileInput {
            id: "rayTypeEnergySrcfromFileInput".to_string(),
            label: "File:".to_string(),
            value: display_path,
            accept: ".csv".to_string(),
            readonly,
            onchange: move |e: Event<FormData>| {
                // Prefer the text value written by the rfd file dialog; fall back to browser files.
                let val = e.value();
                let selected = if val.is_empty() {
                    let files = e.files();
                    if files.is_empty() {
                        None
                    } else {
                        Some(files[0].name())
                    }
                } else {
                    Some(val)
                };
                if let Some(path_str) = selected {
                    let mut updated = spec_file.clone();
                    match updated.set_f_path(PathBuf::from(path_str)) {
                        Ok(()) => on_save.call(updated.into()),
                        Err(err) => OPOSSUM_UI_LOGS
                            .write()
                            .add_log(&format!("Validation failed in `set_f_path`: {err}")),
                    }
                }
            },
        }
    }
}
