use crate::OPOSSUM_UI_LOGS;
use dioxus::prelude::*;
use dioxus_uom_input::{
    NumberFormat, OptionalQuantityInput, QuantityInput, SiDimension, UnitDisplayMode, UnitExpr,
    UnitQuantity,
};
use opossum_core::opm_document::optimization::ParameterUnit;
use std::ops::{AddAssign, SubAssign};
use std::sync::atomic::{AtomicU64, Ordering};
use uom::si::f64::{Angle, Energy, Length, LinearNumberDensity, RadiantExposure, Ratio};

static NEXT_FLUSHABLE_FIELD_ID: AtomicU64 = AtomicU64::new(1);

fn escape_js_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FormContext {
    pub flush_trigger: Signal<usize>,
    pub dirty_count: Signal<usize>,
}

impl FormContext {
    /// Increments the count of fields with unsaved changes.
    pub fn mark_dirty(&mut self) {
        self.dirty_count.write().add_assign(1);
    }

    /// Decrements the count of fields with unsaved changes.
    pub fn mark_clean(&mut self) {
        self.dirty_count.write().sub_assign(1);
    }
}

/// Runtime-typed physical quantity specification for dynamic table inputs
/// (such as optimization variable bounds and merit function targets).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum QuantitySpec {
    /// Plain dimensionless scalar (`f64`).
    #[default]
    Dimensionless,
    /// Spatial length (`Length`), stored in meters (`m`).
    Length {
        default_unit: &'static str,
        display_mode: UnitDisplayMode,
    },
    /// Plane angle (`Angle`), stored in radians (`rad`).
    Angle {
        default_unit: &'static str,
        display_mode: UnitDisplayMode,
    },
    /// Optical energy (`Energy`), stored in joules (`J`).
    Energy {
        default_unit: &'static str,
        display_mode: UnitDisplayMode,
    },
    /// Optical fluence (`RadiantExposure`), stored in `J/m²`.
    Fluence {
        default_unit: &'static str,
        display_mode: UnitDisplayMode,
    },
    /// Linear number density (`LinearNumberDensity`), stored in `1/m`.
    LinearDensity {
        default_unit: &'static str,
        display_mode: UnitDisplayMode,
    },
    /// Dimensionless ratio (`Ratio`), e.g. `%` (`0.01`).
    Ratio {
        default_unit: &'static str,
        display_mode: UnitDisplayMode,
    },
}

impl From<&ParameterUnit> for QuantitySpec {
    fn from(unit: &ParameterUnit) -> Self {
        let display_mode = if unit.handle_prefix {
            UnitDisplayMode::AutoSiPrefix
        } else {
            UnitDisplayMode::KeepUnit
        };
        let Ok(parsed) = UnitExpr::parse(&unit.base_unit) else {
            return Self::Dimensionless;
        };
        match parsed.dimension {
            SiDimension::LENGTH => Self::Length {
                default_unit: if unit.base_unit == "m" { "mm" } else { "m" },
                display_mode,
            },
            SiDimension::ANGLE => Self::Angle {
                default_unit: if unit.base_unit == "rad" { "rad" } else { "°" },
                display_mode,
            },
            SiDimension::ENERGY => Self::Energy {
                default_unit: if unit.base_unit == "J" { "mJ" } else { "J" },
                display_mode,
            },
            SiDimension::FLUENCE => Self::Fluence {
                default_unit: "J/cm²",
                display_mode: UnitDisplayMode::KeepUnit,
            },
            SiDimension::LINEAR_NUMBER_DENSITY => Self::LinearDensity {
                default_unit: "1/mm",
                display_mode: UnitDisplayMode::KeepUnit,
            },
            SiDimension::DIMENSIONLESS if unit.base_unit == "%" => Self::Ratio {
                default_unit: "%",
                display_mode: UnitDisplayMode::KeepUnit,
            },
            _ => Self::Dimensionless,
        }
    }
}

/// Bootstrap MDB floating-label wrapper around [`QuantityInput`] with automatic [`FormContext`]
/// dirty-tracking so clicking another canvas node commits the active edit before unmounting.
#[component]
pub fn LabeledQuantityInput<Q: UnitQuantity>(
    id: String,
    label: String,
    value: ReadSignal<Q>,
    onchange: EventHandler<Q>,
    default_unit: &'static str,
    #[props(default)] display_mode: UnitDisplayMode,
    #[props(default)] number_format: NumberFormat,
    #[props(default = Some(4))] decimals: Option<usize>,
    #[props(default = false)] readonly: bool,
) -> Element {
    let form_ctx = try_use_context::<FormContext>();
    let on_dirty_change = EventHandler::new(move |dirty: bool| {
        if let Some(mut ctx) = form_ctx {
            if dirty {
                ctx.mark_dirty();
            } else {
                ctx.mark_clean();
            }
        }
    });

    rsx! {
        div {
            class: "form-floating border-start",
            "data-mdb-input-init": "",
            onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
            QuantityInput::<Q> {
                id: Some(id.clone()),
                value,
                onchange,
                default_unit,
                display_mode,
                number_format,
                decimals,
                readonly,
                placeholder: Some(label.clone()),
                class: Some("form-control bg-dark text-light form-control-sm noselect".to_string()),
                on_dirty_change: Some(on_dirty_change),
            }
            label { class: "form-label text-secondary", r#for: "{id}", "{label}" }
        }
    }
}

/// Bootstrap MDB floating-label wrapper around [`OptionalQuantityInput`] (`Option<Q>`).
#[component]
pub fn LabeledOptionalQuantityInput<Q: UnitQuantity>(
    id: String,
    label: String,
    value: ReadSignal<Option<Q>>,
    onchange: EventHandler<Option<Q>>,
    default_unit: &'static str,
    #[props(default)] display_mode: UnitDisplayMode,
    #[props(default)] number_format: NumberFormat,
    #[props(default = Some(4))] decimals: Option<usize>,
    #[props(default = false)] readonly: bool,
) -> Element {
    let form_ctx = try_use_context::<FormContext>();
    let on_dirty_change = EventHandler::new(move |dirty: bool| {
        if let Some(mut ctx) = form_ctx {
            if dirty {
                ctx.mark_dirty();
            } else {
                ctx.mark_clean();
            }
        }
    });

    rsx! {
        div {
            class: "form-floating border-start",
            "data-mdb-input-init": "",
            onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
            OptionalQuantityInput::<Q> {
                id: Some(id.clone()),
                value,
                onchange,
                default_unit,
                display_mode,
                number_format,
                decimals,
                readonly,
                placeholder: Some(label.clone()),
                class: Some("form-control bg-dark text-light form-control-sm noselect".to_string()),
                on_dirty_change: Some(on_dirty_change),
            }
            label { class: "form-label text-secondary", r#for: "{id}", "{label}" }
        }
    }
}

/// Compact runtime-dispatched numeric input backed by `dioxus_uom_input` for optimization tables
/// and dialogs.
#[component]
pub fn OptionalNumericInput(
    value: ReadSignal<Option<f64>>,
    on_commit: EventHandler<Option<f64>>,
    #[props(default = QuantitySpec::Dimensionless)] spec: QuantitySpec,
    #[props(default = false)] allow_empty: bool,
    #[props(default = false)] disabled: bool,
    #[props(default = String::new())] class: String,
    #[props(default = String::new())] style: String,
    #[props(default = String::new())] placeholder: String,
) -> Element {
    let effective_class = if class.is_empty() {
        "form-control form-control-sm bg-black text-light border-secondary p-0 px-1 font-monospace uom-input-compact"
            .to_string()
    } else if style.contains("12px") {
        format!("{class} uom-input-dialog")
    } else {
        class
    };
    let placeholder_opt = if placeholder.is_empty() {
        None
    } else {
        Some(placeholder)
    };

    rsx! {
        div { onkeydown: move |e: KeyboardEvent| e.stop_propagation(),
            match spec {
                QuantitySpec::Dimensionless => rsx! {
                    TypedOptionalField::<Ratio> {
                        value,
                        on_commit,
                        default_unit: "",
                        display_mode: UnitDisplayMode::KeepUnit,
                        allow_empty,
                        disabled,
                        class: effective_class,
                        placeholder: placeholder_opt,
                    }
                },
                QuantitySpec::Length { default_unit, display_mode } => rsx! {
                    TypedOptionalField::<Length> {
                        value,
                        on_commit,
                        default_unit,
                        display_mode,
                        allow_empty,
                        disabled,
                        class: effective_class,
                        placeholder: placeholder_opt,
                    }
                },
                QuantitySpec::Angle { default_unit, display_mode } => rsx! {
                    TypedOptionalField::<Angle> {
                        value,
                        on_commit,
                        default_unit,
                        display_mode,
                        allow_empty,
                        disabled,
                        class: effective_class,
                        placeholder: placeholder_opt,
                    }
                },
                QuantitySpec::Energy { default_unit, display_mode } => rsx! {
                    TypedOptionalField::<Energy> {
                        value,
                        on_commit,
                        default_unit,
                        display_mode,
                        allow_empty,
                        disabled,
                        class: effective_class,
                        placeholder: placeholder_opt,
                    }
                },
                QuantitySpec::Fluence { default_unit, display_mode } => rsx! {
                    TypedOptionalField::<RadiantExposure> {
                        value,
                        on_commit,
                        default_unit,
                        display_mode,
                        allow_empty,
                        disabled,
                        class: effective_class,
                        placeholder: placeholder_opt,
                    }
                },
                QuantitySpec::LinearDensity { default_unit, display_mode } => rsx! {
                    TypedOptionalField::<LinearNumberDensity> {
                        value,
                        on_commit,
                        default_unit,
                        display_mode,
                        allow_empty,
                        disabled,
                        class: effective_class,
                        placeholder: placeholder_opt,
                    }
                },
                QuantitySpec::Ratio { default_unit, display_mode } => rsx! {
                    TypedOptionalField::<Ratio> {
                        value,
                        on_commit,
                        default_unit,
                        display_mode,
                        allow_empty,
                        disabled,
                        class: effective_class,
                        placeholder: placeholder_opt,
                    }
                },
            }
        }
    }
}

#[component]
fn TypedOptionalField<Q: UnitQuantity>(
    value: ReadSignal<Option<f64>>,
    on_commit: EventHandler<Option<f64>>,
    default_unit: &'static str,
    display_mode: UnitDisplayMode,
    allow_empty: bool,
    disabled: bool,
    class: String,
    placeholder: Option<String>,
    #[props(default)] phantom: std::marker::PhantomData<Q>,
) -> Element {
    if allow_empty {
        let opt_memo = use_memo(move || (*value.read()).map(Q::from_si_value));
        rsx! {
            OptionalQuantityInput::<Q> {
                value: opt_memo,
                default_unit,
                display_mode,
                decimals: Some(4),
                readonly: disabled,
                class: Some(class),
                placeholder,
                onchange: move |opt_q: Option<Q>| {
                    on_commit.call(opt_q.map(|q| q.to_si_value()));
                },
            }
        }
    } else {
        let req_memo = use_memo(move || Q::from_si_value((*value.read()).unwrap_or_default()));
        rsx! {
            QuantityInput::<Q> {
                value: req_memo,
                default_unit,
                display_mode,
                decimals: Some(4),
                readonly: disabled,
                class: Some(class),
                placeholder,
                onchange: move |q: Q| {
                    on_commit.call(Some(q.to_si_value()));
                },
            }
        }
    }
}

#[component]
pub fn NodeConfigPlainF64Input(
    id: String,
    label: String,
    value: ReadSignal<f64>,
    onchange: EventHandler<f64>,
    #[props(default = false)] readonly: bool,
) -> Element {
    let ratio_memo = use_memo(move || Ratio::from_si_value(*value.read()));
    rsx! {
        LabeledQuantityInput::<Ratio> {
            id,
            label,
            value: ratio_memo,
            default_unit: "",
            decimals: None,
            readonly,
            onchange: move |r: Ratio| onchange.call(r.to_si_value()),
        }
    }
}

#[component]
pub fn FlushableTextInput(
    id: String,
    label: String,
    value: String,
    on_save: EventHandler<String>,
    #[props(optional)] form_context: Option<FormContext>,
    #[props(default = String::new())] container_class: String,
    #[props(default = String::new())] input_class: String,
    #[props(default = String::new())] label_class: String,
    #[props(default = "text")] r#type: &'static str,
    #[props(optional)] step: Option<&'static str>,
    #[props(optional)] min: Option<&'static str>,
    #[props(optional)] max: Option<&'static str>,
    #[props(default = false)] readonly: bool,
) -> Element {
    let resolved_ctx = form_context.or_else(try_use_context::<FormContext>);
    let field_uid = use_hook(|| NEXT_FLUSHABLE_FIELD_ID.fetch_add(1, Ordering::Relaxed));
    let mut dom_value = use_signal(|| value.clone());
    let mut draft_value = use_signal(|| value.clone());
    let mut dom_dirty = use_signal(|| false);
    let mut is_locally_dirty = use_signal(|| false);
    let mut last_prop_value = use_signal(|| value.clone());
    let mut input_seq = use_signal(|| 0_u64);
    let mut pending_dom_value = use_signal(|| None::<(u64, String)>);

    let mut sync_dom_value = move |next_text: String| {
        let prev_draft = draft_value.peek().clone();
        let prev_dom = dom_value.peek().clone();
        draft_value.set(next_text.clone());
        if prev_dom != next_text {
            dom_value.set(next_text.clone());
        }
        if *dom_dirty.peek() || prev_draft != next_text && prev_dom == next_text {
            pending_dom_value.set(Some((*input_seq.peek(), next_text)));
        }
    };

    if *last_prop_value.peek() != value {
        last_prop_value.set(value.clone());
        if !*is_locally_dirty.peek() {
            sync_dom_value(value);
        }
    }
    let mut perform_save = move || {
        if *is_locally_dirty.peek() {
            let val = draft_value.peek().clone();
            on_save.call(val);
            is_locally_dirty.set(false);
            if let Some(mut ctx) = resolved_ctx {
                ctx.mark_clean();
            }
        }
    };
    use_effect(move || {
        if let Some(ctx) = resolved_ctx {
            (ctx.flush_trigger)();
            perform_save();
        }
    });
    use_effect(move || {
        if !*is_locally_dirty.read() {
            sync_dom_value(last_prop_value.peek().clone());
        }
    });
    use_effect(move || {
        let queued = pending_dom_value.read().clone();
        let Some((seq, text)) = queued else {
            return;
        };
        pending_dom_value.set(None);
        spawn(async move {
            if *input_seq.peek() != seq {
                return;
            }
            let escaped = escape_js_string(&text);
            let js = format!(
                "const el = document.querySelector('input[data-flushable-field-id=\"{field_uid}\"]'); \
                 if (el && el.value !== \"{escaped}\") {{ el.value = \"{escaped}\"; }}"
            );
            let _ = dioxus::document::eval(&js).await;
        });
    });
    rsx! {
        div { class: container_class, "data-mdb-input-init": "",
            input {
                class: input_class,
                id: id.as_str(),
                name: id.as_str(),
                "data-flushable-field-id": "{field_uid}",
                placeholder: label,
                initial_value: "{dom_value}",
                readonly,
                disabled: readonly,
                r#type,
                step: step.unwrap_or_default(),
                min: min.unwrap_or_default(),
                max: max.unwrap_or_default(),
                oninput: move |e: Event<FormData>| {
                    let next_seq = input_seq.peek().wrapping_add(1);
                    input_seq.set(next_seq);
                    if !*dom_dirty.peek() {
                        dom_dirty.set(true);
                    }
                    let new_value = e.data.value();
                    draft_value.set(new_value);
                    if !*is_locally_dirty.peek() {
                        is_locally_dirty.set(true);
                        if let Some(mut ctx) = resolved_ctx {
                            ctx.mark_dirty();
                        }
                    }
                },
                onblur: move |_| perform_save(),
                onkeydown: move |e: Event<KeyboardData>| {
                    if e.key() == Key::Enter {
                        perform_save();
                    }
                    e.stop_propagation();
                },
            }
            label { class: label_class, r#for: id,
                "{label}"
                if *is_locally_dirty.read() {
                    span { class: "text-warning", " *" }
                }
            }
        }
    }
}

#[component]
pub fn LabeledCheckboxInput(
    id: String,
    label: String,
    value: String,
    onchange: EventHandler<Event<FormData>>,
    #[props(default = false)] readonly: bool,
) -> Element {
    rsx! {
        div {
            class: "form-floating-checkbox border-start",
            "data-mdb-input-init": "",
            label { class: "text-secondary", r#for: id.clone(), "{label}" }
            br {}
            input {
                class: "form-check-input text-light",
                id: id.clone(),
                name: id.as_str(),
                value: value.clone(),
                r#type: "checkbox",
                checked: value.parse::<bool>().unwrap_or_default(),
                onchange: move |e: Event<FormData>| onchange.call(e),
                disabled: readonly,
            }
        }
    }
}

#[component]
pub fn LabeledFileInput(
    id: String,
    label: String,
    value: String,
    onchange: EventHandler<Event<FormData>>,
    accept: String,
    #[props(default = false)] readonly: bool,
) -> Element {
    let id_target = id.clone();
    let onchange_input = onchange;
    rsx! {
        div { class: "form-file border-start file-selection-wrapper",
            div { class: "input-group",
                div { class: "form-floating",
                    input {
                        class: "form-control bg-dark text-light form-control-sm",
                        id: id.clone(),
                        r#type: "text",
                        value: "{value}",
                        readonly: true,
                        onchange: move |e| onchange.call(e),
                        oninput: move |e| onchange_input.call(e),
                    }
                    label { class: "text-secondary", r#for: id, "{label}" }
                }
                button {
                    class: "btn btn-secondary btn-sm",
                    r#type: "button",
                    disabled: readonly,
                    onclick: move |_| {
                        if readonly {
                            return;
                        }
                        let filter = accept.clone();
                        let target_id = id_target.clone();
                        spawn(async move {
                            let mut dialog = rfd::AsyncFileDialog::new().set_title("Select File");
                            if !filter.is_empty() {
                                let ext = filter.trim_start_matches('.');
                                dialog = dialog.add_filter("File Type", &[ext]);
                            }
                            if let Some(handle) = dialog.pick_file().await {
                                #[cfg(feature = "desktop")]
                                let selected_path = handle.path().to_string_lossy().to_string();
                                #[cfg(not(feature = "desktop"))]
                                let selected_path = handle.file_name();
                                let safe_path = selected_path.replace('\\', "\\\\").replace('\'', "\\'");
                                let js = format!(
                                    r#"let el=document.getElementById('{target_id}');if (el) {{let nativeInputValueSetter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value").set;nativeInputValueSetter.call(el, '{safe_path}');el.dispatchEvent(new Event('input', {{ bubbles: true }}));el.dispatchEvent(new Event('change', {{ bubbles: true }}));}}"#,
                                );
                                dioxus::document::eval(&js);
                            }
                        });
                    },
                    span { class: "fa-solid fa-folder-open", "" }
                    " Select"
                }
            }
        }
    }
}

/// Lays out `elements` in Bootstrap rows of `num_per_row` items.
///
/// When `fixed_cols` is `true`, each item receives a fixed column width (for example `col-sm-6`
/// when `num_per_row == 2`) plus bottom spacing, matching the former `RowedInputs` layout so a
/// single trailing item keeps its column width instead of stretching across the row.
#[component]
pub fn RowedElements(
    elements: Vec<Element>,
    num_per_row: usize,
    #[props(default = false)] fixed_cols: bool,
) -> Element {
    if num_per_row == 0 {
        return rsx! {};
    }
    let col_class = if fixed_cols {
        match num_per_row {
            1 => "col-sm-12",
            2 => "col-sm-6",
            3 => "col-sm-4",
            4 => "col-sm-3",
            6 => "col-sm-2",
            12 => "col-sm-1",
            _ => "col-sm",
        }
    } else {
        "col-sm"
    };
    let row_class = if fixed_cols {
        "row gy-1 gx-2 mb-1"
    } else {
        "row gy-1 gx-2"
    };
    rsx! {
        for (row_idx, chunk) in elements.chunks(num_per_row).enumerate() {
            div { key: "rowed_elements_{row_idx}", class: row_class,
                for elem in chunk {
                    div { class: col_class, {elem.clone()} }
                }
            }
        }
    }
}

#[component]
pub fn LabeledInput(
    id: String,
    label: String,
    value: ReadSignal<String>,
    onchange: EventHandler<Event<FormData>>,
    #[props(default = "text")] r#type: &'static str,
    #[props(optional)] step: Option<&'static str>,
    #[props(optional)] min: Option<&'static str>,
    #[props(optional)] max: Option<&'static str>,
    #[props(default = false)] readonly: bool,
) -> Element {
    rsx! {
        div { class: "form-floating border-start", "data-mdb-input-init": "",
            input {
                class: "form-control bg-dark text-light form-control-sm",
                id: id.as_str(),
                name: id.as_str(),
                placeholder: label,
                value,
                readonly,
                disabled: readonly,
                r#type,
                step: step.unwrap_or_default(),
                min: min.unwrap_or_default(),
                max: max.unwrap_or_default(),
                onchange: move |e: Event<FormData>| onchange.call(e),
            }
            label { class: "form-label text-secondary", r#for: id, "{label}" }
        }
    }
}

/// Integer input for `usize` values backed by [`FlushableTextInput`], validating on commit and
/// reverting invalid entries to the last confirmed prop value.
#[component]
pub fn NodeConfigUsizeInput(
    id: String,
    label: String,
    value: usize,
    onchange: EventHandler<usize>,
    #[props(optional)] min: Option<&'static str>,
    #[props(default = false)] readonly: bool,
) -> Element {
    let mut last_value = use_signal(|| value);
    let mut val_str = use_signal(|| format!("{value}"));
    if *last_value.peek() != value {
        last_value.set(value);
        val_str.set(format!("{value}"));
    }
    let on_input_submission = EventHandler::new(move |val: String| {
        if let Ok(parsed) = val.trim().parse::<usize>() {
            onchange.call(parsed);
        } else {
            OPOSSUM_UI_LOGS
                .write()
                .add_log(&format!("'{val}' is not a valid positive integer"));
        }
        // Revert displayed text to the last confirmed value; if `onchange` is accepted, the parent
        // re-renders with the new `value` and resyncs both signals above.
        val_str.set(format!("{}", *last_value.peek()));
    });
    rsx! {
        FlushableTextInput {
            id,
            label,
            value: val_str,
            r#type: "number",
            step: Some("1"),
            min: min.unwrap_or("0"),
            readonly,
            container_class: "form-floating border-start".to_string(),
            input_class: "form-control bg-dark text-light form-control-sm noselect".to_string(),
            label_class: "form-label text-secondary".to_string(),
            on_save: on_input_submission,
        }
    }
}
/// Integer input for `u8` values (`0..=255`) backed by [`FlushableTextInput`], validating on
/// commit and reverting invalid entries to the last confirmed prop value.
#[component]
pub fn NodeConfigU8Input(
    id: String,
    label: String,
    value: u8,
    onchange: EventHandler<u8>,
    #[props(default = false)] readonly: bool,
) -> Element {
    let mut last_value = use_signal(|| value);
    let mut val_str = use_signal(|| format!("{value}"));
    if *last_value.peek() != value {
        last_value.set(value);
        val_str.set(format!("{value}"));
    }
    let on_input_submission = EventHandler::new(move |val: String| {
        if let Ok(parsed) = val.trim().parse::<u8>() {
            onchange.call(parsed);
        } else {
            OPOSSUM_UI_LOGS
                .write()
                .add_log(&format!("'{val}' is not a valid integer between 0 and 255"));
        }
        val_str.set(format!("{}", *last_value.peek()));
    });
    rsx! {
        FlushableTextInput {
            id,
            label,
            value: val_str,
            r#type: "number",
            step: Some("1"),
            min: Some("0"),
            max: Some("255"),
            readonly,
            container_class: "form-floating border-start".to_string(),
            input_class: "form-control bg-dark text-light form-control-sm noselect".to_string(),
            label_class: "form-label text-secondary".to_string(),
            on_save: on_input_submission,
        }
    }
}

#[component]
pub fn LabeledSelect(
    id: String,
    label: String,
    options: Vec<(bool, String)>,
    onchange: EventHandler<Event<FormData>>,
    #[props(default = false)] readonly: bool,
) -> Element {
    debug!("🔄 Render: LabeledSelect");
    let select_class = if readonly {
        "form-select bg-dark text-light disabled-select"
    } else {
        "form-select bg-dark text-light"
    };
    rsx! {
        div { class: "form-floating border-start", "data-mdb-input-init": "",
            select {
                class: select_class,
                id: "{id}",
                disabled: readonly,
                "aria-label": "{label}",
                onchange: move |e: Event<FormData>| {
                    onchange.call(e);
                },
                for (is_selected, option) in &options {
                    option {
                        key: "{option}",
                        selected: *is_selected,
                        value: "{option}",
                        "{option}"
                    }
                }
            }
            label { class: "text-secondary", r#for: "{id}", "{label}" }
        }
    }
}
