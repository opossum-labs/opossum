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
    prelude::{BandFilter, BandFilterType, SpectralFilterBuilder, meter},
    utils::default_from_name::DefaultFromName,
};
use uom::si::f64::{Length, Ratio};

/// Shared editor context passed to the individual parameter field builders.
#[derive(Clone, Copy)]
struct BandFilterContext {
    band_filter_sig: ReadSignal<BandFilter>,
    on_change: EventHandler<BandFilter>,
    readonly: bool,
}

impl BandFilterContext {
    /// Applies a fallible mutation to the current [`BandFilter`] and emits it on success,
    /// logging validation errors without dispatching a spurious save event.
    fn update(self, context: &str, mutate: impl FnOnce(&mut BandFilter) -> OpmResult<()>) {
        let mut updated = self.band_filter_sig.peek().clone();
        match mutate(&mut updated) {
            Ok(()) => self.on_change.call(updated),
            Err(err) => OPOSSUM_UI_LOGS
                .write()
                .add_log(&format!("Validation failed in {context}: {err}")),
        }
    }

    /// Builds a wavelength input field defaulting to `"nm"` (`UnitDisplayMode::KeepUnit`).
    fn wavelength_input(
        self,
        id: &str,
        label: &str,
        value: Length,
        context: &'static str,
        setter: fn(&mut BandFilter, Length) -> OpmResult<()>,
    ) -> Element {
        rsx! {
            LabeledQuantityInput::<Length> {
                id: id.to_string(),
                label: label.to_string(),
                value,
                default_unit: "nm",
                display_mode: UnitDisplayMode::KeepUnit,
                readonly: self.readonly,
                onchange: move |val: Length| self.update(context, |bf| setter(bf, val)),
            }
        }
    }

    /// Builds a transmission ratio input field displayed in `"%"` (`UnitDisplayMode::DefaultUnit`).
    fn ratio_input(
        self,
        id: &str,
        label: &str,
        value: Ratio,
        context: &'static str,
        setter: fn(&mut BandFilter, Ratio) -> OpmResult<()>,
    ) -> Element {
        rsx! {
            LabeledQuantityInput::<Ratio> {
                id: id.to_string(),
                label: label.to_string(),
                value,
                default_unit: "%",
                display_mode: UnitDisplayMode::DefaultUnit,
                decimals: Some(3),
                readonly: self.readonly,
                onchange: move |val: Ratio| {
                    let ctx = format!("{context} ({:.3} %)", val.value * 100.0);
                    self.update(&ctx, |bf| setter(bf, val));
                },
            }
        }
    }
}

fn band_filter_elements(current: &BandFilter, ctx: BandFilterContext) -> Vec<Element> {
    let smooth_step = current.smooth_step_width().unwrap_or_else(|| meter!(0.0));
    let wvl_range = current.range();
    let trans_range = current.transmission_range();

    vec![
        ctx.wavelength_input(
            "bandFilterCenterWvl",
            "Center λ",
            current.center_wavelength(),
            "center wavelength",
            BandFilter::set_center_wavelength,
        ),
        ctx.wavelength_input(
            "bandFilterWidth",
            "FWHM",
            current.width(),
            "band-filter width",
            BandFilter::set_width,
        ),
        ctx.wavelength_input(
            "bandFilterSmoothingWidth",
            "Smoothing",
            smooth_step,
            "smoothing step width",
            // Preserve existing UX: entering zero or a negative width disables smoothing.
            |bf, val| bf.set_smooth_step_width((val.value > 0.0).then_some(val)),
        ),
        ctx.wavelength_input(
            "bandFilterResolution",
            "Resolution",
            current.resolution(),
            "band-filter resolution",
            BandFilter::set_resolution,
        ),
        ctx.wavelength_input(
            "bandFilterStartWvl",
            "Start λ",
            wvl_range.start,
            "range start",
            BandFilter::set_range_start,
        ),
        ctx.wavelength_input(
            "bandFilterEndWvl",
            "End λ",
            wvl_range.end,
            "range end",
            BandFilter::set_range_end,
        ),
        ctx.ratio_input(
            "bandFilterTransmissionStart",
            "Min. transmission",
            trans_range.start,
            "minimum transmission",
            BandFilter::set_transmission_range_start,
        ),
        ctx.ratio_input(
            "bandFilterTransmissionEnd",
            "Max. transmission",
            trans_range.end,
            "maximum transmission",
            BandFilter::set_transmission_range_end,
        ),
    ]
}

/// Editor for a spectral band-pass or notch filter ([`BandFilter`]).
#[component]
pub fn BandFilterEditor(
    band_filter: BandFilter,
    on_spectral_filter_change: EventHandler<SpectralFilterBuilder>,
    readonly: bool,
) -> Element {
    let mut band_filter_sig = use_synced_signal(band_filter);
    let on_band_filter_change = EventHandler::new(move |new_band_filter: BandFilter| {
        if new_band_filter != *band_filter_sig.read() {
            on_spectral_filter_change
                .call(SpectralFilterBuilder::BandFilter(new_band_filter.clone()));
            band_filter_sig.set(new_band_filter);
        }
    });
    let current = band_filter_sig.read().clone();
    let ctx = BandFilterContext {
        band_filter_sig: band_filter_sig.into(),
        on_change: on_band_filter_change,
        readonly,
    };
    let elements = band_filter_elements(&current, ctx);

    rsx! {
        LabeledSelect {
            id: "bandFilterType".to_string(),
            label: "Band filter type".to_string(),
            options: select_options_from_enum_iterator(current.band_filter_type(), None),
            readonly,
            onchange: move |e: Event<FormData>| {
                if let Some(bft) = BandFilterType::default_from_name(&e.value()) {
                    let mut updated = band_filter_sig.peek().clone();
                    updated.set_band_filter_type(bft);
                    on_band_filter_change.call(updated);
                }
            },
        }
        RowedElements { elements, num_per_row: 2, fixed_cols: true }
    }
}
