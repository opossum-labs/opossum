use crate::{
    OPOSSUM_UI_LOGS,
    components::node_editor::{
        hooks::use_synced_signal,
        inputs::{
            input_components::{LabeledQuantityInput, LabeledSelect, RowedElements},
            select_options_from_enum_iterator,
        },
    },
};
use dioxus::prelude::*;
use dioxus_uom_input::UnitDisplayMode;
use opossum_core::{
    error::OpmResult,
    prelude::{EdgeFilter, EdgeFilterType, SpectralFilterBuilder, meter},
    utils::default_from_name::DefaultFromName,
};
use uom::si::f64::{Length, Ratio};

/// Applies a fallible mutation to the current [`EdgeFilter`] and emits it on success,
/// logging validation errors without dispatching a spurious save event.
fn update_edge_filter(
    edge_filter_sig: ReadSignal<EdgeFilter>,
    context: &str,
    on_change: EventHandler<EdgeFilter>,
    mutate: impl FnOnce(&mut EdgeFilter) -> OpmResult<()>,
) {
    let mut updated = edge_filter_sig.peek().clone();
    match mutate(&mut updated) {
        Ok(()) => on_change.call(updated),
        Err(err) => OPOSSUM_UI_LOGS
            .write()
            .add_log(&format!("Validation failed in {context}: {err}")),
    }
}

fn edge_filter_elements(
    current: &EdgeFilter,
    edge_filter_sig: ReadSignal<EdgeFilter>,
    on_change: EventHandler<EdgeFilter>,
    readonly: bool,
) -> Vec<Element> {
    let smooth_step = current.smooth_step_width().unwrap_or_else(|| meter!(0.0));
    let wvl_range = current.range();
    let trans_range = current.transmission_range();

    vec![
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "edgeFilterEdgeWvl".to_string(),
                label: "Edge λ".to_string(),
                value: current.edge_wavelength(),
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| update_edge_filter(edge_filter_sig, "edge wavelength", on_change, |ef| ef.set_edge_wavelength(val)),
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "edgeFilterSmoothingWidth".to_string(),
                label: "Smoothing".to_string(),
                value: smooth_step,
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| {
                    // Preserve existing UX: entering zero or a negative width disables smoothing.
                    let opt = (val.value > 0.0).then_some(val);
                    update_edge_filter(edge_filter_sig, "smoothing step width", on_change, |ef| ef.set_smooth_step_width(opt));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "edgeFilterStartWvl".to_string(),
                label: "Start λ".to_string(),
                value: wvl_range.start,
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| update_edge_filter(edge_filter_sig, "range start", on_change, |ef| ef.set_range_start(val)),
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "edgeFilterEndWvl".to_string(),
                label: "End λ".to_string(),
                value: wvl_range.end,
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| update_edge_filter(edge_filter_sig, "range end", on_change, |ef| ef.set_range_end(val)),
            }
        },
        rsx! {
            LabeledQuantityInput::<Ratio> {
                id: "edgeFilterTransmissionStart".to_string(),
                label: "Min. transmission".to_string(),
                value: trans_range.start,
                default_unit: "%",
                display_mode: UnitDisplayMode::DefaultUnit,
                decimals: Some(3),
                readonly,
                onchange: move |val: Ratio| {
                    let ctx = format!("minimum transmission ({:.3} %)", val.value * 100.0);
                    update_edge_filter(edge_filter_sig, &ctx, on_change, |ef| ef.set_transmission_range_start(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Ratio> {
                id: "edgeFilterTransmissionEnd".to_string(),
                label: "Max. transmission".to_string(),
                value: trans_range.end,
                default_unit: "%",
                display_mode: UnitDisplayMode::DefaultUnit,
                decimals: Some(3),
                readonly,
                onchange: move |val: Ratio| {
                    let ctx = format!("maximum transmission ({:.3} %)", val.value * 100.0);
                    update_edge_filter(edge_filter_sig, &ctx, on_change, |ef| ef.set_transmission_range_end(val));
                },
            }
        },
        rsx! {
            LabeledQuantityInput::<Length> {
                id: "edgeFilterResolution".to_string(),
                label: "Resolution".to_string(),
                value: current.resolution(),
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly,
                onchange: move |val: Length| update_edge_filter(edge_filter_sig, "edge-filter resolution", on_change, |ef| ef.set_resolution(val)),
            }
        },
    ]
}

/// Editor for a spectral long-pass or short-pass edge filter ([`EdgeFilter`]).
#[component]
pub fn EdgeFilterEditor(
    edge_filter: EdgeFilter,
    on_spectral_filter_change: EventHandler<SpectralFilterBuilder>,
    readonly: bool,
) -> Element {
    let mut edge_filter_sig = use_synced_signal(edge_filter);
    let on_edge_filter_change = EventHandler::new(move |new_edge_filter: EdgeFilter| {
        if new_edge_filter != *edge_filter_sig.read() {
            on_spectral_filter_change
                .call(SpectralFilterBuilder::EdgeFilter(new_edge_filter.clone()));
            edge_filter_sig.set(new_edge_filter);
        }
    });
    let current = edge_filter_sig.read().clone();
    let elements = edge_filter_elements(
        &current,
        edge_filter_sig.into(),
        on_edge_filter_change,
        readonly,
    );

    rsx! {
        LabeledSelect {
            id: "edgeFilterType".to_string(),
            label: "Edge filter type".to_string(),
            options: select_options_from_enum_iterator(current.edge_filter_type(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(eft) = EdgeFilterType::default_from_name(&e.value()) {
                    let mut updated = edge_filter_sig.peek().clone();
                    updated.set_edge_filter_type(eft);
                    on_edge_filter_change.call(updated);
                }
            },
        }
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
