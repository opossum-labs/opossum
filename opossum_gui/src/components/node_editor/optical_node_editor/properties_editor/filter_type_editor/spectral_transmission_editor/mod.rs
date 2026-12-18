mod band_filter_editor;
mod edge_filter_editor;

use crate::components::node_editor::{
    accordion::ElementList,
    hooks::use_synced_signal,
    inputs::{
        input_components::{LabeledFileInput, LabeledSelect},
        select_options_from_enum_iterator,
    },
};
use band_filter_editor::BandFilterEditor;
use dioxus::prelude::*;
use edge_filter_editor::EdgeFilterEditor;
use opossum_core::{prelude::SpectralFilterBuilder, utils::default_from_name::DefaultFromName};
use std::path::Path;

#[component]
pub fn SpectralFilterTypeSelector(
    spectral_filter_builder_sig: ReadSignal<SpectralFilterBuilder>,
    on_spectral_filter_change: EventHandler<SpectralFilterBuilder>,
    readonly: bool,
) -> Element {
    rsx! {
        LabeledSelect {
            id: "nodeSpectralFilterBuilderSelector",
            label: "Spectral filter type",
            options: select_options_from_enum_iterator(&*spectral_filter_builder_sig.read(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                let val = e.value();
                if let Some(sfb) = SpectralFilterBuilder::default_from_name(val.as_str()) {
                    on_spectral_filter_change.call(sfb);
                }
            },
        }
    }
}

#[component]
pub fn SpectralFilterTypeEditor<T: From<SpectralFilterBuilder> + PartialEq + Clone + 'static>(
    spectral_filter_builder: SpectralFilterBuilder,
    on_spectral_filter_change: EventHandler<T>,
    readonly: bool,
) -> Element {
    let mut spectral_filter_builder_sig = use_synced_signal(spectral_filter_builder);
    let on_spectral_filter_change = EventHandler::new(move |new_builder: SpectralFilterBuilder| {
        if new_builder != *spectral_filter_builder_sig.read() {
            on_spectral_filter_change.call(new_builder.clone().into());
            spectral_filter_builder_sig.set(new_builder);
        }
    });
    let mut element_list = vec![rsx! {
        SpectralFilterTypeSelector {
            spectral_filter_builder_sig,
            on_spectral_filter_change,
            readonly,
        }
    }];
    let editor = match spectral_filter_builder_sig() {
        SpectralFilterBuilder::EdgeFilter(edge_filter) => rsx! {
            EdgeFilterEditor {
                edge_filter,
                on_spectral_filter_change,
                readonly,
            }
        },
        SpectralFilterBuilder::BandFilter(band_filter) => rsx! {
            BandFilterEditor {
                band_filter,
                on_spectral_filter_change,
                readonly,
            }
        },
        SpectralFilterBuilder::FromFile(path) => {
            let display_path = path
                .file_name()
                .and_then(|f| f.to_str())
                .unwrap_or("no file selected")
                .to_string();
            rsx! {
                LabeledFileInput {
                    id: "spectralFilterParamFilePathInput".to_string(),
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
                            on_spectral_filter_change.call(SpectralFilterBuilder::FromFile(
                                Path::new(&path_str).to_path_buf(),
                            ));
                        }
                    },
                }
            }
        }
    };
    element_list.push(editor);
    rsx! {
        ElementList { element_list }
    }
}
