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

/// Snapshot of all external inputs that affect how an input field formats its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SyncSnapshot {
    si_bits: Option<u64>,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    default_unit: &'static str,
}

/// Shared reactive state bundle for both [`QuantityInput`] and [`OptionalQuantityInput`].
#[derive(Clone, Copy)]
struct QuantityFieldState {
    active_unit: Signal<UnitExpr>,
    text: Signal<String>,
    last_synced: Signal<SyncSnapshot>,
    is_invalid: Signal<bool>,
    is_focused: Signal<bool>,
    is_dirty: Signal<bool>,
    edit_seq: Signal<u64>,
    pending_selection: Signal<Option<(usize, usize)>>,
}

/// Formatting and behavior configuration extracted from component props.
#[derive(Clone, Copy)]
struct FieldConfig {
    default_unit: &'static str,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    readonly: bool,
    allow_empty: bool,
    on_dirty_change: Option<EventHandler<bool>>,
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
    let config = FieldConfig {
        default_unit: props.default_unit,
        display_mode: props.display_mode,
        number_format: props.number_format,
        decimals: props.decimals,
        readonly: props.readonly,
        allow_empty: false,
        on_dirty_change: props.on_dirty_change,
    };
    let value_signal = props.value;
    let onchange = props.onchange;
    let default_expr = resolve_default_unit(props.default_unit);

    let initial_si = Some(normalize_zero(value_signal.read().to_si_value()));
    let state = use_quantity_field_state(initial_si, &default_expr, config);

    let external_si = Some(normalize_zero(value_signal.read().to_si_value()));
    sync_external_state(state, external_si, &default_expr, config);

    let on_commit = move |opt: Option<Q>| {
        if let Some(quantity) = opt {
            onchange.call(quantity);
        }
    };
    let read_external_si = move || Some(normalize_zero(value_signal.peek().to_si_value()));

    render_quantity_input(
        state,
        config,
        default_expr,
        props.id,
        props.placeholder,
        props.class.as_ref(),
        read_external_si,
        on_commit,
    )
}

/// Properties for [`OptionalQuantityInput`].
#[derive(Props, Clone, PartialEq)]
pub struct OptionalQuantityInputProps<Q: UnitQuantity> {
    /// Reactive optional quantity value supplied by the parent component (`None` renders empty).
    pub value: ReadSignal<Option<Q>>,
    /// Callback invoked on `Enter`, `blur`, or `ArrowUp`/`ArrowDown` with `None` (when cleared) or `Some(Q)`.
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
    let config = FieldConfig {
        default_unit: props.default_unit,
        display_mode: props.display_mode,
        number_format: props.number_format,
        decimals: props.decimals,
        readonly: props.readonly,
        allow_empty: true,
        on_dirty_change: props.on_dirty_change,
    };
    let value_signal = props.value;
    let onchange = props.onchange;
    let default_expr = resolve_default_unit(props.default_unit);

    let initial_si = value_signal
        .read()
        .as_ref()
        .map(|q| normalize_zero(q.to_si_value()));
    let state = use_quantity_field_state(initial_si, &default_expr, config);

    let external_si = value_signal
        .read()
        .as_ref()
        .map(|q| normalize_zero(q.to_si_value()));
    sync_external_state(state, external_si, &default_expr, config);

    let on_commit = move |opt: Option<Q>| onchange.call(opt);
    let read_external_si = move || {
        value_signal
            .peek()
            .as_ref()
            .map(|q| normalize_zero(q.to_si_value()))
    };

    render_quantity_input(
        state,
        config,
        default_expr,
        props.id,
        props.placeholder,
        props.class.as_ref(),
        read_external_si,
        on_commit,
    )
}

fn use_quantity_field_state(
    initial_si: Option<f64>,
    default_expr: &UnitExpr,
    config: FieldConfig,
) -> QuantityFieldState {
    let (initial_unit, initial_text) = format_optional_si(
        initial_si,
        default_expr,
        default_expr,
        config.display_mode,
        config.decimals,
        config.number_format,
    );
    let initial_snapshot = SyncSnapshot {
        si_bits: initial_si.map(f64::to_bits),
        display_mode: config.display_mode,
        number_format: config.number_format,
        decimals: config.decimals,
        default_unit: config.default_unit,
    };

    let state = QuantityFieldState {
        active_unit: use_signal(move || initial_unit),
        text: use_signal(move || initial_text),
        last_synced: use_signal(move || initial_snapshot),
        is_invalid: use_signal(|| false),
        is_focused: use_signal(|| false),
        is_dirty: use_signal(|| false),
        edit_seq: use_signal(|| 0_u64),
        pending_selection: use_signal(|| None::<(usize, usize)>),
    };
    use_selection_effect(state.pending_selection, state.is_focused);
    state
}

fn sync_external_state(
    mut state: QuantityFieldState,
    external_si: Option<f64>,
    default_expr: &UnitExpr,
    config: FieldConfig,
) {
    let has_nan = external_si.is_some_and(f64::is_nan);
    let current_snapshot = SyncSnapshot {
        si_bits: external_si.map(f64::to_bits),
        display_mode: config.display_mode,
        number_format: config.number_format,
        decimals: config.decimals,
        default_unit: config.default_unit,
    };

    if !*state.is_focused.peek() && !has_nan && *state.last_synced.peek() != current_snapshot {
        let base_unit = if state.last_synced.peek().default_unit == config.default_unit {
            state.active_unit.peek().clone()
        } else {
            default_expr.clone()
        };
        let (next_unit, formatted) = format_optional_si(
            external_si,
            &base_unit,
            default_expr,
            config.display_mode,
            config.decimals,
            config.number_format,
        );
        state.active_unit.set(next_unit);
        state.text.set(formatted);
        state.is_invalid.set(false);
        set_dirty_state(state.is_dirty, false, config.on_dirty_change);
        state.last_synced.set(current_snapshot);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_quantity_input<Q, FRead, FCommit>(
    mut state: QuantityFieldState,
    config: FieldConfig,
    default_expr: UnitExpr,
    id: Option<String>,
    placeholder: Option<String>,
    class: Option<&String>,
    read_external_si: FRead,
    on_commit: FCommit,
) -> Element
where
    Q: UnitQuantity,
    FRead: Fn() -> Option<f64> + Copy + 'static,
    FCommit: Fn(Option<Q>) + Copy + 'static,
{
    let default_expr_input = default_expr.clone();
    let default_expr_blur = default_expr.clone();
    let default_expr_enter = default_expr.clone();
    let default_expr_escape = default_expr.clone();
    let default_expr_step = default_expr;
    let classes = build_input_classes(
        *state.is_invalid.read(),
        config.readonly,
        class.map(String::as_str),
    );

    rsx! {
        input {
            r#type: "text",
            id: id,
            class: "{classes}",
            style: "text-align: right;",
            value: "{state.text}",
            placeholder: placeholder,
            readonly: config.readonly,
            aria_invalid: *state.is_invalid.read(),
            oninput: move |evt| {
                if !config.readonly {
                    bump_sequence(state.edit_seq);
                    let current = evt.value();
                    let invalid = !(config.allow_empty && current.trim().is_empty())
                        && parse_quantity::<Q>(&current, &default_expr_input).is_err();
                    state.is_invalid.set(invalid);
                    state.text.set(current);
                    set_dirty_state(state.is_dirty, true, config.on_dirty_change);
                }
            },
            onfocus: move |_| state.is_focused.set(true),
            onblur: move |_| {
                state.is_focused.set(false);
                bump_sequence(state.edit_seq);
                if !config.readonly && *state.is_dirty.peek() {
                    commit_field::<Q, _>(state, &default_expr_blur, config, true, on_commit);
                }
            },
            onkeydown: move |evt| {
                if config.readonly {
                    return;
                }
                match evt.key() {
                    Key::Enter => {
                        evt.prevent_default();
                        bump_sequence(state.edit_seq);
                        commit_field::<Q, _>(state, &default_expr_enter, config, false, on_commit);
                    }
                    Key::ArrowUp | Key::ArrowDown => {
                        evt.prevent_default();
                        let direction = if evt.key() == Key::ArrowUp { 1 } else { -1 };
                        spawn_field_arrow_step::<Q, _>(
                            state,
                            direction,
                            default_expr_step.clone(),
                            config,
                            on_commit,
                        );
                    }
                    Key::Escape => {
                        evt.prevent_default();
                        bump_sequence(state.edit_seq);
                        revert_field(state, read_external_si(), &default_expr_escape, config);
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

fn commit_field<Q, FCommit>(
    mut state: QuantityFieldState,
    default_expr: &UnitExpr,
    config: FieldConfig,
    clear_dirty_on_err: bool,
    on_commit: FCommit,
) where
    Q: UnitQuantity,
    FCommit: Fn(Option<Q>),
{
    let raw = state.text.read().clone();
    if config.allow_empty && raw.trim().is_empty() {
        state.is_invalid.set(false);
        state.text.set(String::new());
        state.active_unit.set(default_expr.clone());
        let was_some = state.last_synced.peek().si_bits.is_some();
        state.last_synced.with_mut(|snap| {
            snap.si_bits = None;
        });
        set_dirty_state(state.is_dirty, false, config.on_dirty_change);
        if was_some {
            on_commit(None);
        }
        return;
    }

    if let Ok(parsed) = parse_quantity::<Q>(&raw, default_expr) {
        state.is_invalid.set(false);
        let normalized_si = normalize_zero(parsed.si_value);
        let previous_bits = state.last_synced.peek().si_bits;
        let next_unit = match config.display_mode {
            UnitDisplayMode::KeepUnit => parsed.unit,
            UnitDisplayMode::DefaultUnit => default_expr.clone(),
            UnitDisplayMode::AutoSiPrefix => auto_scale_unit(&parsed.unit, normalized_si),
        };
        state.text.set(format_quantity_value_with_format(
            normalized_si,
            &next_unit,
            config.decimals,
            config.number_format,
        ));
        state.active_unit.set(next_unit);
        state.last_synced.with_mut(|snap| {
            snap.si_bits = Some(normalized_si.to_bits());
        });
        set_dirty_state(state.is_dirty, false, config.on_dirty_change);
        if previous_bits != Some(normalized_si.to_bits()) {
            on_commit(Some(parsed.quantity));
        }
    } else {
        state.is_invalid.set(true);
        if clear_dirty_on_err {
            set_dirty_state(state.is_dirty, false, config.on_dirty_change);
        }
    }
}

fn revert_field(
    mut state: QuantityFieldState,
    revert_si: Option<f64>,
    default_expr: &UnitExpr,
    config: FieldConfig,
) {
    let current_active = state.active_unit.peek().clone();
    let (revert_unit, formatted) = format_optional_si(
        revert_si,
        &current_active,
        default_expr,
        config.display_mode,
        config.decimals,
        config.number_format,
    );
    state.active_unit.set(revert_unit);
    state.text.set(formatted);
    state.last_synced.with_mut(|snap| {
        snap.si_bits = revert_si.map(f64::to_bits);
    });
    state.is_invalid.set(false);
    set_dirty_state(state.is_dirty, false, config.on_dirty_change);
}

fn spawn_field_arrow_step<Q, FCommit>(
    mut state: QuantityFieldState,
    direction: i32,
    default_expr: UnitExpr,
    config: FieldConfig,
    on_commit: FCommit,
) where
    Q: UnitQuantity,
    FCommit: Fn(Option<Q>) + 'static,
{
    let my_seq = bump_sequence(state.edit_seq);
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
            if !*state.is_focused.peek() || *state.edit_seq.peek() != my_seq {
                return;
            }
            let raw = state.text.read().clone();
            if let Some(stepped) = step_quantity_digit::<Q>(
                &raw,
                sel_start,
                sel_end,
                direction,
                &default_expr,
                config.display_mode,
                config.number_format,
                config.decimals,
            ) {
                let previous_bits = state.last_synced.peek().si_bits;
                state.active_unit.set(stepped.unit);
                state.text.set(stepped.formatted);
                state.last_synced.with_mut(|snap| {
                    snap.si_bits = Some(stepped.si_value.to_bits());
                });
                state.is_invalid.set(false);
                set_dirty_state(state.is_dirty, false, config.on_dirty_change);
                // Caret after the stepped digit, not a selection: the next step targets the digit before the caret.
                let (_, digit_end) = stepped.selection_utf16;
                state.pending_selection.set(Some((digit_end, digit_end)));
                if previous_bits != Some(stepped.si_value.to_bits()) {
                    on_commit(Some(stepped.quantity));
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
