# `dioxus_uom_input`

Headless **Dioxus 0.7** input and display components for strongly typed physical quantities from the [`uom`](https://crates.io/crates/uom) crate (`uom::si::f64`).

`uom` encodes physical dimensions and units at compile time, whereas user interfaces must parse, validate, and format arbitrary unit strings at runtime. `dioxus_uom_input` bridges this gap with a zero-extra-dependency runtime unit parser, dimensional validator, and reactive Dioxus components (`QuantityInput<Q>` and `QuantityDisplay<Q>`).

## Features

- **Compile-time type safety with runtime unit flexibility:** Bind inputs directly to `uom::si::f64::Length`, `RadiantExposure`, `Energy`, `Angle`, `Ratio`, etc.
- **Compound & powered unit expressions:** Parses complex expressions such as `J/cm²`, `mJ/mm^2`, `mJ cm⁻²`, `GW/cm²`, or `kg*m/s^2`, respecting SI prefix binding (`mm² = (10⁻³ m)² = 10⁻⁶ m²`).
- **Default unit fallback:** Bare numeric inputs without a unit (e.g. `"500"`) automatically inherit `default_unit` (e.g. `"500 mm"`).
- **Configurable unit display modes (`UnitDisplayMode`):** Choose between preserving user-selected units (`KeepUnit`), automatic engineering SI prefix scaling (`AutoSiPrefix`), or strict normalization to `default_unit` (`DefaultUnit`).
- **Locale-friendly numeric parsing:** Accepts both `.` and `,` as decimal separators as well as scientific notation (`"1,5e-3 m"`), while unambiguously distinguishing `eV` (`"1 eV"`) from exponent markers.
- **Live validation & keyboard ergonomics:** Marks invalid syntax or dimensional mismatches immediately while typing (`uom-input--invalid`), commits on `Enter` or `blur`, and reverts uncommitted edits on `Escape`.
- **Headless styling:** Emits semantic CSS classes (`uom-input`, `uom-input--invalid`, `uom-input--readonly`, `uom-display`) with right-aligned text, ready for Bootstrap / MDB or custom stylesheets.

---

## Installation & Cargo Features

Add `dioxus_uom_input` to your workspace `Cargo.toml`:

```toml
[dependencies]
dioxus = { version = "0.7.10", features = ["web"] } # or "desktop"
uom = { version = "0.38.0", default-features = false, features = ["si", "f64", "std"] }
dioxus_uom_input = { path = "../dioxus_uom_input" }
```

The library crate itself keeps `default = []` (only enabling `dioxus/html`, `dioxus/hooks`, `dioxus/macro`, and `dioxus/signals`) so it remains renderer-agnostic across Web, Desktop, and native `cargo test` runs. Optional features (`web`, `desktop`) are provided for running the interactive `demo` example.

---

## Quick Start

```rust
use dioxus::prelude::*;
use dioxus_uom_input::{QuantityDisplay, QuantityInput, UnitDisplayMode};
use uom::si::f64::{Length, RadiantExposure};
use uom::si::length::millimeter;
use uom::si::radiant_exposure::joule_per_square_centimeter;

#[component]
fn LaserParameterPanel() -> Element {
    let mut focal_length = use_signal(|| Length::new::<millimeter>(500.0));
    let mut damage_threshold =
        use_signal(|| RadiantExposure::new::<joule_per_square_centimeter>(2.5));
    let locked = use_signal(|| false);

    rsx! {
        // Keeps the unit entered by the user (initially "mm")
        QuantityInput::<Length> {
            value: focal_length,
            onchange: move |new_len| focal_length.set(new_len),
            default_unit: "mm",
            display_mode: UnitDisplayMode::KeepUnit,
            decimals: Some(3),
            readonly: *locked.read(),
            class: "form-control".to_string(),
        }

        // Supports compound squared units like "J/cm²" and "mJ/mm²"
        QuantityInput::<RadiantExposure> {
            value: damage_threshold,
            onchange: move |new_fluence| damage_threshold.set(new_fluence),
            default_unit: "J/cm²",
            decimals: Some(3),
            class: "form-control".to_string(),
        }

        // Lightweight read-only display converting live to "mJ/mm²"
        QuantityDisplay::<RadiantExposure> {
            value: damage_threshold,
            unit: "mJ/mm²",
            decimals: Some(2),
        }
    }
}
```

---

## Understanding `UnitDisplayMode`

Because `uom` stores all physical quantities internally in canonical SI base units (e.g., `0.5 m` or `25_000 J/m²`), the UI needs a policy deciding **which unit string** to display initially, after user commits, and when the parent `ReadSignal<Q>` updates externally.

`UnitDisplayMode` provides three strategies:

### 1. `UnitDisplayMode::KeepUnit` *(Default)*

Preserves the unit chosen by the user across commits and external signal updates.

- **Initial render:** Formats `value` using `default_unit` (e.g., `500 mm`).
- **User enters explicit unit (e.g. `"0.75 m"` or `"15 mJ/mm²"`):** Displays `"0.75 m"` or `"15 mJ/mm²"` and remembers that unit as the field's active display unit.
- **External `value` update while unfocused:** Formats the new value using the **active display unit** (so if the user switched the field to `"m"`, an external update to `1.2 m` stays `"1.2 m"` instead of jumping back to `"1200 mm"`).
- **User enters a bare number (e.g. `"250"`):** Bare numbers without a unit always fall back to `default_unit`, resetting the active display unit to `default_unit` (`"250 mm"`).
- **Best for:** Optical design parameters where users intentionally work in specific units (`mm`, `µm`, `J/cm²`, `mJ/mm²`, `2"`).

### 2. `UnitDisplayMode::AutoSiPrefix`

Automatically selects an engineering SI prefix (`f`, `p`, `n`, `µ`, `m`, `""`, `k`, `M`, `G`, `T`, `P`) so that the displayed mantissa lies in the range $[1, 1000)$ for non-zero values.

- **Initial render & commits:** Converts e.g. `2500 m` $\rightarrow$ `"2.5 km"` and `532e-9 m` $\rightarrow$ `"532 nm"`.
- **External `value` update:** Re-evaluates the optimal SI prefix whenever `value` changes (e.g., updating from `12.5 m` to `2500 m` automatically switches from `"12.5 m"` to `"2.5 km"`).
- **Zero handling:** Exact `0` values keep the current unit instead of collapsing to femto-units (`"0 mm"`, not `"0 fm"`).
- **Compound & non-prefixable units:** Auto-scaling only applies to simple single-factor prefixable units (exponent `+1`, such as `m`, `W`, `J`, `s`, `Hz`, `rad`). Compound or powered units (`J/cm²`, `mJ/mm²`) and non-SI units (`"`, `%`, `deg`) remain untouched.
- **Best for:** Wide-dynamic-range values such as beam path lengths, pulse durations (`fs` to `ms`), or optical powers (`µW` to `TW`).

### 3. `UnitDisplayMode::DefaultUnit`

Strictly normalizes every committed or externally updated value back into `default_unit`.

- **Initial render:** Formats `value` in `default_unit`.
- **User enters any compatible unit (e.g. `"1.064 µm"` when `default_unit = "nm"`):** Parses the input, updates `value`, and immediately reformats the field to `"1064 nm"`.
- **External `value` update:** Always formats in `default_unit`.
- **Best for:** Standardized forms or tables where every row must display a uniform unit (e.g., wavelengths always shown in `nm`).

### Side-by-Side Comparison (`default_unit = "mm"`)

| Scenario | `KeepUnit` | `AutoSiPrefix` | `DefaultUnit` |
| :--- | :--- | :--- | :--- |
| Initial value `0.5 m` | `500 mm` | `500 mm` | `500 mm` |
| User types `"2500 m"` + `Enter` | `2500 m` | `2.5 km` | `2500000 mm` |
| Subsequent external update to `0.000532 m` | `0.000532 m` | `532 nm` | `0.532 mm` |
| User types bare `"120"` + `Enter` | `120 mm` | `120 mm` | `120 mm` |
| `RadiantExposure` (`default_unit = "J/cm²"`), user types `"15 mJ/mm²"` | `15 mJ/mm²` | `15 mJ/mm²` | `1.5 J/cm²` |

### Behavior in `QuantityDisplay<Q>`

`QuantityDisplay<Q>` is stateless and has no user-selected `active_unit`:

- `KeepUnit` and `DefaultUnit` both format `value` directly in `props.unit`.
- `AutoSiPrefix` scales `props.unit` using the same engineering SI prefix rules as `QuantityInput<Q>`.

---

## Component Props & Keyboard Interaction

### `QuantityInput<Q>`

| Prop | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `value` | `ReadSignal<Q>` | *(required)* | Reactive quantity from parent state. |
| `onchange` | `EventHandler<Q>` | *(required)* | Fires on `Enter` or `blur` if input is valid and its SI value changed. |
| `default_unit` | `&'static str` | *(required)* | Unit for initial display, `DefaultUnit` mode, and bare numeric inputs. |
| `display_mode` | `UnitDisplayMode` | `KeepUnit` | Controls unit retention, SI auto-scaling, or normalization. |
| `decimals` | `Option<usize>` | `None` | Max fractional digits; trailing zeroes and dangling `.` are trimmed. |
| `readonly` | `bool` | `false` | Dynamically locks editing and applies `uom-input--readonly`. |
| `id` | `Option<String>` | `None` | Forwarded to `<input id="...">`. |
| `placeholder` | `Option<String>` | `None` | Forwarded to `<input placeholder="...">`. |
| `class` | `Option<String>` | `None` | Extra CSS classes appended after `uom-input*`. |

**Keyboard & Focus Lifecycle:**

- **Typing (`oninput`):** Validates live against `Q::DIMENSION` and toggles `uom-input--invalid` + `aria-invalid="true"` immediately without reformatting mid-keystroke or firing `onchange`.
- **`Enter` or `blur`:** Parses the text, formats the canonical representation, updates `active_unit`, and calls `onchange` if the resulting SI value changed.
- **`Escape`:** Discards uncommitted edits, clears `uom-input--invalid`, and restores the last valid `value` without calling `onchange`.

### `QuantityDisplay<Q>`

| Prop | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `value` | `ReadSignal<Q>` | *(required)* | Reactive quantity to render. |
| `unit` | `&'static str` | *(required)* | Target display unit (e.g. `"nm"`, `"mJ/mm²"`, `""`). |
| `display_mode` | `UnitDisplayMode` | `KeepUnit` | Use `AutoSiPrefix` to scale simple units automatically. |
| `decimals` | `Option<usize>` | `None` | Max fractional digits (trailing zeroes trimmed). |
| `id` | `Option<String>` | `None` | Forwarded to `<span id="...">`. |
| `class` | `Option<String>` | `None` | Extra CSS classes appended after `uom-display`. |

---

## Supported Units & Custom `uom` Types

The parser validates runtime units against an 8-component SI dimension vector (`[m, kg, s, A, K, mol, cd, rad]`):

- **Length (`Length`):** `m` (SI-prefixed: `fm`..`Pm`, incl. `um`/`µm`), `in`, `inch`, `"`, `″` (formatted without space, e.g. `2"`), `ft`, `Å`
- **Mass (`Mass`):** `g` (SI-prefixed: `kg`, `mg`, `µg`, ...), `t`
- **Time (`Time`):** `s` (SI-prefixed: `fs`, `ps`, `ns`, `µs`, `ms`, ...), `sec`, `min`, `h`, `hr`, `d`
- **Powers of time (`TimeSquared`, `TimeCubed`):** `fs²`, `ps^2`, `fs³`, ..., for example the dispersion of a pulse
- **Angle (`Angle`) & Solid Angle (`SolidAngle`):** `rad` (SI-prefixed: `mrad`, `µrad`), `deg`, `°`, `arcmin`, `arcsec`, `sr`
- **Energy (`Energy`) & Power (`Power`):** `J`, `eV`, `W` (all SI-prefixed: `mJ`, `kJ`, `MeV`, `mW`, `GW`, `TW`, ...)
- **Fluence (`RadiantExposure`) & Irradiance (`HeatFluxDensity`):** Any valid compound expression such as `J/cm²`, `mJ/mm^2`, `mJ cm⁻²`, `W/cm²`, `GW/cm^2`
- **Frequency, Force, Pressure, EM:** `Hz`, `N`, `Pa`, `bar`, `A`, `K`, `mol`, `cd`, `C`, `V`, `Ohm` / `Ω`, `F`, `Wb`, `T`, `H` (all SI-prefixed)
- **Dimensionless (`Ratio`):** `%`, `percent`, `pct`, `‰`, `ppm`, `ppb`, or empty `""`

### Registering Custom `ISQ!` Quantities

For custom `uom` quantity types defined in downstream crates, use the `impl_unit_quantity!` macro:

```rust
use dioxus_uom_input::{SiDimension, impl_unit_quantity};

// impl_unit_quantity!(MyOpticalPower, SiDimension::LENGTH.powi(-1), my_units::diopter);
```

---

## Styling & Bootstrap MDB Integration

Both components render with inline `text-align: right;` and semantic classes:

- `.uom-input`: Base `<input type="text">` element
- `.uom-input--invalid`: Added whenever the current text cannot be parsed or fails dimensional validation
- `.uom-input--readonly`: Added when `readonly` is `true`
- `.uom-display`: Base `<span>` element in `QuantityDisplay`

Example stylesheet integration with Bootstrap / MDB (`class: "form-control".to_string()`):

```css
.uom-input--invalid,
.uom-input--invalid:focus {
    border-color: var(--mdb-danger, #dc4c64) !important;
    background-color: rgba(220, 76, 100, 0.06);
    box-shadow: 0 0 0 0.2rem rgba(220, 76, 100, 0.25);
}

.uom-input--readonly {
    background-color: var(--mdb-secondary-bg, #e9ecef);
    cursor: not-allowed;
}
```

---

## Testing & Interactive Playground

```bash
# Unit, doc, and VirtualDom integration tests
cargo test -p dioxus_uom_input

# Strict Clippy lints
cargo clippy -p dioxus_uom_input --all-targets -- -D warnings

# Interactive browser playground
cd dioxus_uom_input
dx serve --example demo --platform web --features web

# Playwright end-to-end tests
cd dioxus_uom_input/e2e
npx playwright test
```
