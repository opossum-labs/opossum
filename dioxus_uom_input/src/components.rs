//! Headless Dioxus 0.7 components for editing and displaying `uom` quantities.
#![allow(clippy::empty_enums)]

use crate::format::{
    NumberFormat, UnitDisplayMode, auto_scale_unit, format_quantity_value_with_format,
};
use crate::parser::{UnitExpr, parse_quantity};
use crate::quantity::UnitQuantity;
use crate::step::step_quantity_digit;
use dioxus::prelude::*;

/// Properties for [`QuantityInput`].
#[derive(Props, Clone, PartialEq)]
pub struct QuantityInputProps<Q: UnitQuantity> {
    /// Reactive quantity value supplied by the parent component.
    pub value: ReadSignal<Q>,
    /// Callback invoked on `Enter` or `blur` when the input parses to a valid quantity `Q`
    /// and differs from the previously committed SI value.
    pub onchange: EventHandler<Q>,
    /// Default unit used for initial formatting, [`UnitDisplayMode::DefaultUnit`] normalization,
    /// and bare numeric inputs without an explicit unit (e.g. `"mm"`, `"nm"`, `"J/cm²"`, `"\""`).
    pub default_unit: &'static str,
    /// Controls how the displayed unit behaves across initial render, user commits, and external
    /// updates to `value`. Defaults to [`UnitDisplayMode::KeepUnit`].
    #[props(default)]
    pub display_mode: UnitDisplayMode,
    /// Controls how numeric mantissas and exponents are formatted (e.g. always scientific for
    /// vacuum pressures such as `1.3e-3 mbar`). Defaults to [`NumberFormat::Auto`].
    #[props(default)]
    pub number_format: NumberFormat,
    /// Optional maximum number of fractional digits (trailing zeroes and dangling decimal points
    /// are always trimmed).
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
}

/// Headless, right-aligned numeric input component bound to a typed `uom` physical quantity `Q`.
///
/// # Unit Handling ([`UnitDisplayMode`])
/// - [`UnitDisplayMode::KeepUnit`]: Retains the last unit explicitly entered by the user
///   (starting with `default_unit`). Entering a bare number without a unit resets to `default_unit`.
/// - [`UnitDisplayMode::AutoSiPrefix`]: Automatically picks an engineering SI prefix (`f`..`P`)
///   for simple units (e.g. `2500 m` $\rightarrow$ `2.5 km`) while leaving compound/powered units
///   such as `J/cm²` intact.
/// - [`UnitDisplayMode::DefaultUnit`]: Always converts and formats values back into `default_unit`.
///
/// # Keyboard & Focus Behavior
/// - **Typing (`oninput`):** Validates live against `Q::DIMENSION` and toggles `uom-input--invalid`
///   and `aria-invalid="true"` immediately without reformatting mid-keystroke.
/// - **`Enter` or `blur`:** Parses, formats, updates the active display unit, and emits `onchange`
///   if the physical SI value changed.
/// - **`ArrowUp` / `ArrowDown`:** Increments or decrements the currently selected (or caret-adjacent)
///   digit by `1` at its decimal place, immediately formatting and emitting `onchange` when valid,
///   while preserving the selection on that decimal place.
/// - **`Escape`:** Discards uncommitted text, clears any invalid state, and restores the last valid
///   value without triggering `onchange`.
///
/// # Semantic CSS Classes
/// - `uom-input` (always present)
/// - `uom-input--invalid` (present whenever current text fails parsing or dimensional checks)
/// - `uom-input--readonly` (present when `readonly` is `true`)
#[component]
pub fn QuantityInput<Q: UnitQuantity>(props: QuantityInputProps<Q>) -> Element {
    let display_mode = props.display_mode;
    let number_format = props.number_format;
    let decimals = props.decimals;
    let readonly = props.readonly;
    let value_signal = props.value;
    let onchange = props.onchange;

    let default_expr = resolve_default_unit(props.default_unit);
    let initial_si = normalize_zero(value_signal.read().to_si_value());
    let initial_unit = compute_display_unit(&default_expr, &default_expr, display_mode, initial_si);
    let initial_text =
        format_quantity_value_with_format(initial_si, &initial_unit, decimals, number_format);

    let mut active_unit = use_signal(move || initial_unit);
    let mut text = use_signal(move || initial_text);
    let mut last_synced_si = use_signal(move || initial_si);
    let mut is_invalid = use_signal(|| false);
    let mut is_focused = use_signal(|| false);
    let mut pending_selection = use_signal(|| None::<(usize, usize)>);

    // Apply selection range after Dioxus has flushed the updated `value` attribute to the DOM.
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

    // Synchronize external `value` updates within the same render cycle whenever unfocused.
    let external_si = normalize_zero(value_signal.read().to_si_value());
    if !*is_focused.peek() && last_synced_si.peek().to_bits() != external_si.to_bits() {
        let next_unit = compute_display_unit(
            &active_unit.peek().clone(),
            &default_expr,
            display_mode,
            external_si,
        );
        text.set(format_quantity_value_with_format(
            external_si,
            &next_unit,
            decimals,
            number_format,
        ));
        active_unit.set(next_unit);
        is_invalid.set(false);
        last_synced_si.set(external_si);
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
                    let current = evt.value();
                    is_invalid.set(parse_quantity::<Q>(&current, &default_expr_input).is_err());
                    text.set(current);
                }
            },
            onfocus: move |_| is_focused.set(true),
            onblur: move |_| {
                is_focused.set(false);
                if !readonly {
                    commit_quantity_input(
                        &default_expr_blur,
                        display_mode,
                        number_format,
                        decimals,
                        active_unit,
                        text,
                        last_synced_si,
                        is_invalid,
                        onchange,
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
                        commit_quantity_input(
                            &default_expr_enter,
                            display_mode,
                            number_format,
                            decimals,
                            active_unit,
                            text,
                            last_synced_si,
                            is_invalid,
                            onchange,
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
                            last_synced_si,
                            is_invalid,
                            pending_selection,
                            onchange,
                        );
                    }
                    Key::Escape => {
                        evt.prevent_default();
                        revert_quantity_input(
                            value_signal,
                            &default_expr_escape,
                            display_mode,
                            number_format,
                            decimals,
                            active_unit,
                            text,
                            last_synced_si,
                            is_invalid,
                        );
                    }
                    _ => {}
                }
            },
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn commit_quantity_input<Q: UnitQuantity>(
    default_expr: &UnitExpr,
    display_mode: UnitDisplayMode,
    number_format: NumberFormat,
    decimals: Option<usize>,
    mut active_unit: Signal<UnitExpr>,
    mut text: Signal<String>,
    mut last_synced_si: Signal<f64>,
    mut is_invalid: Signal<bool>,
    onchange: EventHandler<Q>,
) {
    let raw = text.read().clone();
    match parse_quantity::<Q>(&raw, default_expr) {
        Ok(parsed) => {
            is_invalid.set(false);
            let normalized_si = normalize_zero(parsed.si_value);
            let previous_si = *last_synced_si.peek();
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
            last_synced_si.set(normalized_si);
            if normalized_si.to_bits() != previous_si.to_bits() {
                onchange.call(parsed.quantity);
            }
        }
        Err(_) => is_invalid.set(true),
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
    mut last_synced_si: Signal<f64>,
    mut is_invalid: Signal<bool>,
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
    last_synced_si.set(revert_si);
    is_invalid.set(false);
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
    mut last_synced_si: Signal<f64>,
    mut is_invalid: Signal<bool>,
    mut pending_selection: Signal<Option<(usize, usize)>>,
    onchange: EventHandler<Q>,
) {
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
                let previous_si = *last_synced_si.peek();
                active_unit.set(stepped.unit);
                text.set(stepped.formatted);
                last_synced_si.set(stepped.si_value);
                is_invalid.set(false);
                pending_selection.set(Some(stepped.selection_utf16));
                if stepped.si_value.to_bits() != previous_si.to_bits() {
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
    /// Controls whether `unit` is used verbatim ([`UnitDisplayMode::KeepUnit`] /
    /// [`UnitDisplayMode::DefaultUnit`]) or scaled with engineering SI prefixes
    /// ([`UnitDisplayMode::AutoSiPrefix`]).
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

/// Lightweight, right-aligned read-only display component for rendering `uom` quantities in lists,
/// tables, and status bars.
///
/// Unlike [`QuantityInput`], `QuantityDisplay` is stateless: [`UnitDisplayMode::KeepUnit`] and
/// [`UnitDisplayMode::DefaultUnit`] both render directly in `unit`, whereas
/// [`UnitDisplayMode::AutoSiPrefix`] selects the closest engineering SI prefix for simple units.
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
    UnitExpr::parse(unit_str).unwrap_or_else(|_| UnitExpr {
        text: unit_str.trim().to_string(),
        to_si_factor: 1.0,
        dimension: crate::dimension::SiDimension::DIMENSIONLESS,
        simple_unit: None,
    })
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
