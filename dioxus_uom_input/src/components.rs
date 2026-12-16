//! Headless Dioxus 0.7 components for editing and displaying `uom` quantities.
#![allow(clippy::empty_enums)]

use crate::dimension::SiDimension;
use crate::format::{
    NumberFormat, UnitDisplayMode, auto_scale_unit, format_quantity_value_with_format,
};
use crate::parser::{UnitExpr, parse_quantity};
use crate::quantity::UnitQuantity;
use crate::step::step_quantity_digit;
use dioxus::prelude::*;

/// Snapshot of all external inputs that affect how [`QuantityInput`] formats its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SyncSnapshot {
    si_bits: u64,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    default_unit: &'static str,
}

/// Snapshot of all external inputs that affect how [`OptionalQuantityInput`] formats its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OptionalSyncSnapshot {
    si_bits: Option<u64>,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    default_unit: &'static str,
}

/// Properties for [`QuantityInput`].
#[derive(Props, Clone, PartialEq)]
pub struct QuantityInputProps<Q: UnitQuantity> {
    /// Reactive quantity value supplied by the parent component.
    pub value: ReadSignal<Q>,
    /// Callback invoked on `Enter`, `blur`, or `ArrowUp`/`ArrowDown` when the input parses to a
    /// valid quantity `Q` and differs from the previously committed SI value.
    pub onchange: EventHandler<Q>,
    /// Default unit used for initial formatting, [`UnitDisplayMode::DefaultUnit`] normalization,
    /// and bare numeric inputs without an explicit unit (e.g. `"mm"`, `"nm"`, `"J/cm²"`, `"\""`).
    pub default_unit: &'static str,
    /// Controls how the displayed unit behaves across initial render, user commits, and external
    /// updates to `value`. Defaults to [`UnitDisplayMode::KeepUnit`].
    #[props(default)]
    pub display_mode: UnitDisplayMode,
    /// Controls how numeric mantissas and exponents are formatted. Defaults to [`NumberFormat::Auto`].
    #[props(default)]
    pub number_format: NumberFormat,
    /// Optional maximum number of fractional digits (trailing zeroes are trimmed).
    #[props(default)]
    pub decimals: Option<usize>,
    /// Dynamically locks editing when `true` and adds the `uom-input--readonly` CSS class.
    #[props(default = false)]
    pub readonly: bool,
    /// Optional HTML `id` attribute forwarded to the `<input>` element.
    #[props(default)]
    pub id: Option<String>,
    /// Optional placeholder attribute for the `<input>` element.
    #[props(default)]
    pub placeholder: Option<String>,
    /// Optional extra CSS classes appended after the semantic `uom-input*` classes.
    #[props(default)]
    pub class: Option<String>,
    /// Optional callback notifying parent forms when uncommitted edits start (`true`) or finish (`false`).
    #[props(default)]
    pub on_dirty_change: Option<EventHandler<bool>>,
}

/// Headless, right-aligned numeric input component bound to a typed `uom` physical quantity `Q`.
#[component]
pub fn QuantityInput<Q: UnitQuantity>(props: QuantityInputProps<Q>) -> Element {
    let display_mode = props.display_mode;
    let number_format = props.number_format;
    let decimals = props.decimals;
    let readonly = props.readonly;
    let value_signal = props.value;
    let onchange = props.onchange;
    let on_dirty_change = props.on_dirty_change;

    let default_expr = resolve_default_unit(props.default_unit);
    let initial_si = normalize_zero(value_signal.read().to_si_value());
    let initial_unit = compute_display_unit(&default_expr, &default_expr, display_mode, initial_si);
    let initial_text =
        format_quantity_value_with_format(initial_si, &initial_unit, decimals, number_format);
    let initial_snapshot = SyncSnapshot {
        si_bits: initial_si.to_bits(),
        display_mode,
        number_format,
        decimals,
        default_unit: props.default_unit,
    };

    let mut active_unit = use_signal(move || initial_unit);
    let mut text = use_signal(move || initial_text);
    let mut last_synced = use_signal(move || initial_snapshot);
    let mut is_invalid = use_signal(|| false);
    let mut is_focused = use_signal(|| false);
    let is_dirty = use_signal(|| false);
    let edit_seq = use_signal(|| 0_u64);
    let pending_selection = use_signal(|| None::<(usize, usize)>);
    use_selection_effect(pending_selection, is_focused);

    let external_si = normalize_zero(value_signal.read().to_si_value());
    let current_snapshot = SyncSnapshot {
        si_bits: external_si.to_bits(),
        display_mode,
        number_format,
        decimals,
        default_unit: props.default_unit,
    };

    if !*is_focused.peek() && !external_si.is_nan() && *last_synced.peek() != current_snapshot {
        let base_unit = if last_synced.peek().default_unit == props.default_unit {
            active_unit.peek().clone()
        } else {
            default_expr.clone()
        };
        let next_unit = compute_display_unit(&base_unit, &default_expr, display_mode, external_si);
        text.set(format_quantity_value_with_format(
            external_si,
            &next_unit,
            decimals,
            number_format,
        ));
        active_unit.set(next_unit);
        is_invalid.set(false);
        set_dirty_state(is_dirty, false, on_dirty_change);
        last_synced.set(current_snapshot);
    }

    let default_expr_input = default_expr.clone();
    let default_expr_blur = default_expr.clone();
    let default_expr_enter = default_expr.clone();
    let default_expr_escape = default_expr.clone();
    let default_expr_step = default_expr;
    let classes = build_input_classes(*is_invalid.read(), readonly, props.class.as_deref());

    rsx! {
        input {
            r#type: "text",
            id: props.id,
            class: "{classes}",
            style: "text-align: right;",
            value: "{text}",
            placeholder: props.placeholder,
            readonly: readonly,
            aria_invalid: *is_invalid.read(),
            oninput: move |evt| {
                if !readonly {
                    bump_sequence(edit_seq);
                    let current = evt.value();
                    is_invalid.set(parse_quantity::<Q>(&current, &default_expr_input).is_err());
                    text.set(current);
                    set_dirty_state(is_dirty, true, on_dirty_change);
                }
            },
            onfocus: move |_| is_focused.set(true),
            onblur: move |_| {
                is_focused.set(false);
                bump_sequence(edit_seq);
                if !readonly && *is_dirty.peek() {
                    commit_quantity_input(
                        &default_expr_blur,
                        display_mode,
                        number_format,
                        decimals,
                        active_unit,
                        text,
                        last_synced,
                        is_invalid,
                        is_dirty,
                        on_dirty_change,
                        onchange,
                        true,
                    );
                }
            },
            onkeydown: move |evt| {
                if readonly {
                    return;
                }
                match evt.key() {
                    Key::Enter => {
                        evt.prevent_default();
                        bump_sequence(edit_seq);
                        commit_quantity_input(
                            &default_expr_enter,
                            display_mode,
                            number_format,
                            decimals,
                            active_unit,
                            text,
                            last_synced,
                            is_invalid,
                            is_dirty,
                            on_dirty_change,
                            onchange,
                            false,
                        );
                    }
                    Key::ArrowUp | Key::ArrowDown => {
                        evt.prevent_default();
                        let direction = if evt.key() == Key::ArrowUp { 1 } else { -1 };
                        spawn_arrow_step(
                            direction,
                            default_expr_step.clone(),
                            display_mode,
                            number_format,
                            decimals,
                            active_unit,
                            text,
                            last_synced,
                            is_invalid,
                            is_dirty,
                            is_focused,
                            edit_seq,
                            on_dirty_change,
                            pending_selection,
                            onchange,
                        );
                    }
                    Key::Escape => {
                        evt.prevent_default();
                        bump_sequence(edit_seq);
                        revert_quantity_input(
                            value_signal,
                            &default_expr_escape,
                            display_mode,
                            number_format,
                            decimals,
                            active_unit,
                            text,
                            last_synced,
                            is_invalid,
                            is_dirty,
                            on_dirty_change,
                        );
                    }
                    _ => {}
                }
            },
        }
    }
}

/// Properties for [`OptionalQuantityInput`].
#[derive(Props, Clone, PartialEq)]
pub struct OptionalQuantityInputProps<Q: UnitQuantity> {
    /// Reactive optional quantity value supplied by the parent component (`None` renders empty).
    pub value: ReadSignal<Option<Q>>,
    /// Callback invoked on `Enter` or `blur` with `None` (when cleared) or `Some(Q)`.
    pub onchange: EventHandler<Option<Q>>,
    /// Default unit used when the user enters a bare number without an explicit unit.
    pub default_unit: &'static str,
    /// Unit selection strategy after commits or external updates.
    #[props(default)]
    pub display_mode: UnitDisplayMode,
    /// Numeric formatting mode (`Auto`, `Scientific`, `ScientificUpper`).
    #[props(default)]
    pub number_format: NumberFormat,
    /// Optional maximum number of fractional digits (trailing zeroes are trimmed).
    #[props(default)]
    pub decimals: Option<usize>,
    /// Dynamically locks editing when `true`.
    #[props(default = false)]
    pub readonly: bool,
    /// Optional HTML `id` attribute forwarded to the `<input>` element.
    #[props(default)]
    pub id: Option<String>,
    /// Optional placeholder attribute for the `<input>` element.
    #[props(default)]
    pub placeholder: Option<String>,
    /// Optional extra CSS classes appended after the semantic `uom-input*` classes.
    #[props(default)]
    pub class: Option<String>,
    /// Optional callback notifying parent forms when uncommitted edits start (`true`) or finish (`false`).
    #[props(default)]
    pub on_dirty_change: Option<EventHandler<bool>>,
}

/// Headless numeric input component bound to `Option<Q>`, treating an empty string as `None`.
#[component]
pub fn OptionalQuantityInput<Q: UnitQuantity>(props: OptionalQuantityInputProps<Q>) -> Element {
    let display_mode = props.display_mode;
    let number_format = props.number_format;
    let decimals = props.decimals;
    let readonly = props.readonly;
    let value_signal = props.value;
    let onchange = props.onchange;
    let on_dirty_change = props.on_dirty_change;

    let default_expr = resolve_default_unit(props.default_unit);
    let initial_si_opt = value_signal
        .read()
        .as_ref()
        .map(|q| normalize_zero(q.to_si_value()));
    let (initial_unit, initial_text) = format_optional_si(
        initial_si_opt,
        &default_expr,
        &default_expr,
        display_mode,
        decimals,
        number_format,
    );
    let initial_snapshot = OptionalSyncSnapshot {
        si_bits: initial_si_opt.map(f64::to_bits),
        display_mode,
        number_format,
        decimals,
        default_unit: props.default_unit,
    };

    let mut active_unit = use_signal(move || initial_unit);
    let mut text = use_signal(move || initial_text);
    let mut last_synced = use_signal(move || initial_snapshot);
    let mut is_invalid = use_signal(|| false);
    let mut is_focused = use_signal(|| false);
    let is_dirty = use_signal(|| false);

    let external_si_opt = value_signal
        .read()
        .as_ref()
        .map(|q| normalize_zero(q.to_si_value()));
    let has_nan = external_si_opt.is_some_and(f64::is_nan);
    let current_snapshot = OptionalSyncSnapshot {
        si_bits: external_si_opt.map(f64::to_bits),
        display_mode,
        number_format,
        decimals,
        default_unit: props.default_unit,
    };

    if !*is_focused.peek() && !has_nan && *last_synced.peek() != current_snapshot {
        let base_unit = if last_synced.peek().default_unit == props.default_unit {
            active_unit.peek().clone()
        } else {
            default_expr.clone()
        };
        let (next_unit, formatted) = format_optional_si(
            external_si_opt,
            &base_unit,
            &default_expr,
            display_mode,
            decimals,
            number_format,
        );
        active_unit.set(next_unit);
        text.set(formatted);
        is_invalid.set(false);
        set_dirty_state(is_dirty, false, on_dirty_change);
        last_synced.set(current_snapshot);
    }

    let default_expr_input = default_expr.clone();
    let default_expr_blur = default_expr.clone();
    let default_expr_enter = default_expr.clone();
    let default_expr_escape = default_expr;
    let classes = build_input_classes(*is_invalid.read(), readonly, props.class.as_deref());

    rsx! {
        input {
            r#type: "text",
            id: props.id,
            class: "{classes}",
            style: "text-align: right;",
            value: "{text}",
            placeholder: props.placeholder,
            readonly: readonly,
            aria_invalid: *is_invalid.read(),
            oninput: move |evt| {
                if !readonly {
                    let current = evt.value();
                    let invalid = !current.trim().is_empty()
                        && parse_quantity::<Q>(&current, &default_expr_input).is_err();
                    is_invalid.set(invalid);
                    text.set(current);
                    set_dirty_state(is_dirty, true, on_dirty_change);
                }
            },
            onfocus: move |_| is_focused.set(true),
            onblur: move |_| {
                is_focused.set(false);
                if !readonly && *is_dirty.peek() {
                    commit_optional_input(
                        &default_expr_blur,
                        display_mode,
                        number_format,
                        decimals,
                        active_unit,
                        text,
                        last_synced,
                        is_invalid,
                        is_dirty,
                        on_dirty_change,
                        onchange,
                        true,
                    );
                }
            },
            onkeydown: move |evt| {
                if readonly {
                    return;
                }
                match evt.key() {
                    Key::Enter => {
                        evt.prevent_default();
                        commit_optional_input(
                            &default_expr_enter,
                            display_mode,
                            number_format,
                            decimals,
                            active_unit,
                            text,
                            last_synced,
                            is_invalid,
                            is_dirty,
                            on_dirty_change,
                            onchange,
                            false,
                        );
                    }
                    Key::Escape => {
                        evt.prevent_default();
                        let revert_opt = value_signal
                            .peek()
                            .as_ref()
                            .map(|q| normalize_zero(q.to_si_value()));
                        let current_active = active_unit.peek().clone();
                        let (revert_unit, formatted) = format_optional_si(
                            revert_opt,
                            &current_active,
                            &default_expr_escape,
                            display_mode,
                            decimals,
                            number_format,
                        );
                        active_unit.set(revert_unit);
                        text.set(formatted);
                        last_synced.with_mut(|snap| {
                            snap.si_bits = revert_opt.map(f64::to_bits);
                        });
                        is_invalid.set(false);
                        set_dirty_state(is_dirty, false, on_dirty_change);
                    }
                    _ => {}
                }
            },
        }
    }
}

/// Increments the monotonic edit sequence counter and returns the new ticket value.
fn bump_sequence(mut seq: Signal<u64>) -> u64 {
    let next = seq.peek().wrapping_add(1);
    seq.set(next);
    next
}

fn use_selection_effect(
    mut pending_selection: Signal<Option<(usize, usize)>>,
    is_focused: Signal<bool>,
) {
    use_effect(move || {
        let sel = *pending_selection.read();
        if let Some((start, end)) = sel {
            pending_selection.set(None);
            if *is_focused.peek() {
                spawn(async move {
                    let js = format!(
                        "const el = document.activeElement; \
                         if (el && el.tagName === 'INPUT') {{ el.setSelectionRange({start}, {end}); }}"
                    );
                    let _ = dioxus::document::eval(&js).await;
                });
            }
        }
    });
}

fn set_dirty_state(
    mut is_dirty: Signal<bool>,
    next: bool,
    on_dirty_change: Option<EventHandler<bool>>,
) {
    if *is_dirty.peek() != next {
        is_dirty.set(next);
        if let Some(cb) = on_dirty_change {
            cb.call(next);
        }
    }
}

fn format_optional_si(
    si_opt: Option<f64>,
    current_unit: &UnitExpr,
    default_unit: &UnitExpr,
    display_mode: UnitDisplayMode,
    decimals: Option<usize>,
    number_format: NumberFormat,
) -> (UnitExpr, String) {
    si_opt.map_or_else(
        || (default_unit.clone(), String::new()),
        |si| {
            let next_unit = compute_display_unit(current_unit, default_unit, display_mode, si);
            let formatted =
                format_quantity_value_with_format(si, &next_unit, decimals, number_format);
            (next_unit, formatted)
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn commit_quantity_input<Q: UnitQuantity>(
    default_expr: &UnitExpr,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    mut active_unit: Signal<UnitExpr>,
    mut text: Signal<String>,
    mut last_synced: Signal<SyncSnapshot>,
    mut is_invalid: Signal<bool>,
    is_dirty: Signal<bool>,
    on_dirty_change: Option<EventHandler<bool>>,
    onchange: EventHandler<Q>,
    clear_dirty_on_err: bool,
) {
    let raw = text.read().clone();
    if let Ok(parsed) = parse_quantity::<Q>(&raw, default_expr) {
        is_invalid.set(false);
        let normalized_si = normalize_zero(parsed.si_value);
        let previous_bits = last_synced.peek().si_bits;
        let next_unit = match display_mode {
            UnitDisplayMode::KeepUnit => parsed.unit,
            UnitDisplayMode::DefaultUnit => default_expr.clone(),
            UnitDisplayMode::AutoSiPrefix => auto_scale_unit(&parsed.unit, normalized_si),
        };
        text.set(format_quantity_value_with_format(
            normalized_si,
            &next_unit,
            decimals,
            number_format,
        ));
        active_unit.set(next_unit);
        last_synced.with_mut(|snap| {
            snap.si_bits = normalized_si.to_bits();
        });
        set_dirty_state(is_dirty, false, on_dirty_change);
        if normalized_si.to_bits() != previous_bits {
            onchange.call(parsed.quantity);
        }
    } else {
        is_invalid.set(true);
        if clear_dirty_on_err {
            set_dirty_state(is_dirty, false, on_dirty_change);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn commit_optional_input<Q: UnitQuantity>(
    default_expr: &UnitExpr,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    mut active_unit: Signal<UnitExpr>,
    mut text: Signal<String>,
    mut last_synced: Signal<OptionalSyncSnapshot>,
    mut is_invalid: Signal<bool>,
    is_dirty: Signal<bool>,
    on_dirty_change: Option<EventHandler<bool>>,
    onchange: EventHandler<Option<Q>>,
    clear_dirty_on_err: bool,
) {
    let raw = text.read().clone();
    if raw.trim().is_empty() {
        is_invalid.set(false);
        text.set(String::new());
        active_unit.set(default_expr.clone());
        let was_some = last_synced.peek().si_bits.is_some();
        last_synced.with_mut(|snap| {
            snap.si_bits = None;
        });
        set_dirty_state(is_dirty, false, on_dirty_change);
        if was_some {
            onchange.call(None);
        }
        return;
    }
    if let Ok(parsed) = parse_quantity::<Q>(&raw, default_expr) {
        is_invalid.set(false);
        let normalized_si = normalize_zero(parsed.si_value);
        let previous_bits = last_synced.peek().si_bits;
        let next_unit = match display_mode {
            UnitDisplayMode::KeepUnit => parsed.unit,
            UnitDisplayMode::DefaultUnit => default_expr.clone(),
            UnitDisplayMode::AutoSiPrefix => auto_scale_unit(&parsed.unit, normalized_si),
        };
        text.set(format_quantity_value_with_format(
            normalized_si,
            &next_unit,
            decimals,
            number_format,
        ));
        active_unit.set(next_unit);
        last_synced.with_mut(|snap| {
            snap.si_bits = Some(normalized_si.to_bits());
        });
        set_dirty_state(is_dirty, false, on_dirty_change);
        if previous_bits != Some(normalized_si.to_bits()) {
            onchange.call(Some(parsed.quantity));
        }
    } else {
        is_invalid.set(true);
        if clear_dirty_on_err {
            set_dirty_state(is_dirty, false, on_dirty_change);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn revert_quantity_input<Q: UnitQuantity>(
    value_signal: ReadSignal<Q>,
    default_expr: &UnitExpr,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    mut active_unit: Signal<UnitExpr>,
    mut text: Signal<String>,
    mut last_synced: Signal<SyncSnapshot>,
    mut is_invalid: Signal<bool>,
    is_dirty: Signal<bool>,
    on_dirty_change: Option<EventHandler<bool>>,
) {
    let revert_si = normalize_zero(value_signal.peek().to_si_value());
    let revert_unit = compute_display_unit(
        &active_unit.peek().clone(),
        default_expr,
        display_mode,
        revert_si,
    );
    text.set(format_quantity_value_with_format(
        revert_si,
        &revert_unit,
        decimals,
        number_format,
    ));
    active_unit.set(revert_unit);
    last_synced.with_mut(|snap| {
        snap.si_bits = revert_si.to_bits();
    });
    is_invalid.set(false);
    set_dirty_state(is_dirty, false, on_dirty_change);
}

#[allow(clippy::too_many_arguments)]
fn spawn_arrow_step<Q: UnitQuantity>(
    direction: i32,
    default_expr: UnitExpr,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    mut active_unit: Signal<UnitExpr>,
    mut text: Signal<String>,
    mut last_synced: Signal<SyncSnapshot>,
    mut is_invalid: Signal<bool>,
    is_dirty: Signal<bool>,
    is_focused: Signal<bool>,
    edit_seq: Signal<u64>,
    on_dirty_change: Option<EventHandler<bool>>,
    mut pending_selection: Signal<Option<(usize, usize)>>,
    onchange: EventHandler<Q>,
) {
    let my_seq = bump_sequence(edit_seq);
    spawn(async move {
        let mut eval = dioxus::document::eval(
            "const el = document.activeElement; \
             if (el && el.tagName === 'INPUT' && el.selectionStart !== null && el.selectionEnd !== null) { \
                 dioxus.send([el.selectionStart, el.selectionEnd]); \
             } else { \
                 dioxus.send(null); \
             }",
        );
        if let Ok(Some([sel_start, sel_end])) = eval.recv::<Option<[usize; 2]>>().await {
            // Ignore stale JS responses if focus was lost or a newer edit occurred while awaiting.
            if !*is_focused.peek() || *edit_seq.peek() != my_seq {
                return;
            }
            let raw = text.read().clone();
            if let Some(stepped) = step_quantity_digit::<Q>(
                &raw,
                sel_start,
                sel_end,
                direction,
                &default_expr,
                display_mode,
                number_format,
                decimals,
            ) {
                let previous_bits = last_synced.peek().si_bits;
                active_unit.set(stepped.unit);
                text.set(stepped.formatted);
                last_synced.with_mut(|snap| {
                    snap.si_bits = stepped.si_value.to_bits();
                });
                is_invalid.set(false);
                set_dirty_state(is_dirty, false, on_dirty_change);
                pending_selection.set(Some(stepped.selection_utf16));
                if stepped.si_value.to_bits() != previous_bits {
                    onchange.call(stepped.quantity);
                }
            }
        }
    });
}

fn build_input_classes(is_invalid: bool, readonly: bool, extra_class: Option<&str>) -> String {
    let mut classes = String::from("uom-input");
    if is_invalid {
        classes.push_str(" uom-input--invalid");
    }
    if readonly {
        classes.push_str(" uom-input--readonly");
    }
    if let Some(extra) = extra_class
        && !extra.trim().is_empty()
    {
        classes.push(' ');
        classes.push_str(extra.trim());
    }
    classes
}

/// Properties for [`QuantityDisplay`].
#[derive(Props, Clone, PartialEq)]
pub struct QuantityDisplayProps<Q: UnitQuantity> {
    /// Reactive quantity value to format and render.
    pub value: ReadSignal<Q>,
    /// Target unit used for formatting (e.g. `"nm"`, `"J/cm²"`, `"mJ/mm²"`, or `""` for plain ratios).
    pub unit: &'static str,
    /// Controls whether `unit` is used verbatim or scaled with engineering SI prefixes.
    #[props(default)]
    pub display_mode: UnitDisplayMode,
    /// Controls how numeric mantissas and exponents are formatted. Defaults to [`NumberFormat::Auto`].
    #[props(default)]
    pub number_format: NumberFormat,
    /// Optional maximum number of fractional digits (trailing zeroes are trimmed).
    #[props(default)]
    pub decimals: Option<usize>,
    /// Optional HTML `id` attribute forwarded to the `<span>` element.
    #[props(default)]
    pub id: Option<String>,
    /// Optional extra CSS classes appended after `uom-display`.
    #[props(default)]
    pub class: Option<String>,
}

/// Lightweight, right-aligned read-only display component for rendering `uom` quantities.
#[component]
pub fn QuantityDisplay<Q: UnitQuantity>(props: QuantityDisplayProps<Q>) -> Element {
    let base_unit = resolve_default_unit(props.unit);
    let si_value = props.value.read().to_si_value();
    let effective_unit = match props.display_mode {
        UnitDisplayMode::AutoSiPrefix => auto_scale_unit(&base_unit, si_value),
        UnitDisplayMode::KeepUnit | UnitDisplayMode::DefaultUnit => base_unit,
    };
    let formatted = format_quantity_value_with_format(
        si_value,
        &effective_unit,
        props.decimals,
        props.number_format,
    );
    let mut classes = String::from("uom-display");
    if let Some(extra) = &props.class
        && !extra.trim().is_empty()
    {
        classes.push(' ');
        classes.push_str(extra.trim());
    }
    rsx! {
        span {
            id: props.id,
            class: "{classes}",
            style: "text-align: right;",
            "{formatted}"
        }
    }
}

#[inline]
fn normalize_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

fn resolve_default_unit(unit_str: &str) -> UnitExpr {
    let trimmed = unit_str.trim();
    if trimmed.is_empty() {
        return UnitExpr {
            text: String::new(),
            to_si_factor: 1.0,
            si_offset: 0.0,
            dimension: SiDimension::DIMENSIONLESS,
            simple_unit: None,
        };
    }
    match UnitExpr::parse(trimmed) {
        Ok(expr) => expr,
        Err(err) => {
            debug_assert!(false, "invalid unit string '{unit_str}': {err}");
            UnitExpr {
                text: trimmed.to_string(),
                to_si_factor: 1.0,
                si_offset: 0.0,
                dimension: SiDimension::DIMENSIONLESS,
                simple_unit: None,
            }
        }
    }
}

fn compute_display_unit(
    current_unit: &UnitExpr,
    default_unit: &UnitExpr,
    display_mode: UnitDisplayMode,
    si_value: f64,
) -> UnitExpr {
    match display_mode {
        UnitDisplayMode::KeepUnit => current_unit.clone(),
        UnitDisplayMode::DefaultUnit => default_unit.clone(),
        UnitDisplayMode::AutoSiPrefix => auto_scale_unit(current_unit, si_value),
    }
}
