pub mod input_components;

use crate::OPOSSUM_UI_LOGS;
use dioxus::prelude::*;
use opossum_core::error::OpmResult;
use std::fmt::Display;
use strum::IntoEnumIterator;

/// Builds dropdown options `(is_selected, display_label)` from all variants of `T`,
/// optionally omitting variants listed in `exclude`.
pub fn select_options_from_enum_iterator<T: IntoEnumIterator + Display>(
    active_selection: &T,
    exclude: Option<&[&T]>,
) -> Vec<(bool, String)> {
    let mut options = Vec::<(bool, String)>::new();
    for enum_variant in T::iter() {
        if std::mem::discriminant(&enum_variant) == std::mem::discriminant(active_selection) {
            options.push((true, format!("{enum_variant}")));
        } else if !exclude.is_some_and(|ex| {
            ex.iter()
                .any(|e| std::mem::discriminant(*e) == std::mem::discriminant(&enum_variant))
        }) {
            options.push((false, format!("{enum_variant}")));
        }
    }
    options
}

/// Hands a rebuilt value on, or logs why the core refuses it.
pub fn save_if_valid<T: 'static>(rebuilt: OpmResult<T>, on_change: EventHandler<T>) {
    match rebuilt {
        Ok(value) => on_change.call(value),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("cannot apply that setting: {err}")),
    }
}
