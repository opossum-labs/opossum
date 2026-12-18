pub mod absorption_editor_component;
mod catalog_transmittance_editor;
mod constant_attenuation_model_editor;
mod extinction_model_editor;
mod lambert_beer_const_model_editor;
mod lambert_beer_spec_model_editor;

pub use absorption_editor_component::AbsorptionEditor;

use dioxus::{html::FileData, prelude::*};
use opossum_core::{light::Spectrum, micrometer};
use uom::si::length::nanometer;

/// Formats a compact human-readable summary of a [`Spectrum`] for display in file inputs.
pub(super) fn format_spectrum_summary(spectrum: &Spectrum) -> String {
    let count = spectrum.data().len();
    if count == 0 {
        "Empty spectrum".to_string()
    } else if count == 1 {
        let single_nm = micrometer!(spectrum.data()[0].0).get::<nanometer>();
        format!("1 pt ({single_nm:.1} nm)")
    } else {
        let range = spectrum.range();
        let start_nm = range.start.get::<nanometer>();
        let end_nm = range.end.get::<nanometer>();
        format!("{count} pts ({start_nm:.1} - {end_nm:.1} nm)")
    }
}

/// Extracts the selected path from a `LabeledFileInput` event, preferring the text value
/// written by the `rfd` dialog and falling back to standard browser files.
pub(super) fn selected_file_path(e: &Event<FormData>) -> Option<String> {
    let val = e.value();
    if !val.is_empty() {
        return Some(val);
    }
    let files = e.files();
    files.first().map(FileData::name)
}
