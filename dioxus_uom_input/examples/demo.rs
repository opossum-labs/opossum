//! Interactive browser playground for `dioxus_uom_input` components.
//!
//! Run in browser:
//! `dx serve --example demo --platform web --features web`
//!
//! Or as native desktop window:
//! `dx serve --example demo --platform desktop --features desktop`

use dioxus::prelude::*;
use dioxus_uom_input::{
    NumberFormat, QuantityDisplay, QuantityInput, UnitDisplayMode,
    quantity::{HeatFluxDensity, Pressure},
};
use uom::si::{
    angle::radian,
    energy::millijoule,
    f64::{Angle, Energy, Length, LinearNumberDensity, RadiantExposure, Ratio},
    heat_flux_density::watt_per_square_meter,
    length::{inch, meter, millimeter, nanometer},
    linear_number_density::per_meter,
    pressure::millibar,
    radiant_exposure::joule_per_square_centimeter,
    ratio::percent,
};

const DEMO_CSS: &str = r#"
body {
    font-family: system-ui, -apple-system, sans-serif;
    max-width: 820px;
    margin: 2rem auto;
    padding: 0 1rem;
    color: #1f2937;
    background: #f9fafb;
}
h1 {
    font-size: 1.5rem;
    margin-bottom: 0.5rem;
}
.toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem;
    align-items: center;
    margin-bottom: 1.5rem;
    padding: 0.75rem 1rem;
    background: #ffffff;
    border: 1px solid #e5e7eb;
    border-radius: 8px;
}
.grid {
    display: grid;
    grid-template-columns: 230px 220px 1fr;
    gap: 0.75rem 1rem;
    align-items: center;
    background: #ffffff;
    padding: 1.25rem;
    border: 1px solid #e5e7eb;
    border-radius: 8px;
}
.header {
    font-weight: 600;
    font-size: 0.85rem;
    color: #6b7280;
    text-transform: uppercase;
}
.uom-input {
    padding: 0.45rem 0.65rem;
    border: 1px solid #cbd5e1;
    border-radius: 6px;
    font-size: 0.95rem;
    width: 100%;
    box-sizing: border-box;
    text-align: right;
    transition: border-color 0.15s, background-color 0.15s, box-shadow 0.15s;
}
.uom-input:focus {
    outline: none;
    border-color: #2563eb;
    box-shadow: 0 0 0 3px rgba(37, 99, 235, 0.15);
}
.uom-input--invalid,
.uom-input--invalid:focus {
    border-color: #dc2626 !important;
    background-color: #fef2f2;
    box-shadow: 0 0 0 3px rgba(220, 38, 38, 0.2);
}
.uom-input--readonly {
    background-color: #f1f5f9;
    color: #64748b;
    cursor: not-allowed;
}
.uom-display {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 0.9rem;
    color: #334155;
    background: #f8fafc;
    padding: 0.25rem 0.5rem;
    border-radius: 4px;
    border: 1px solid #e2e8f0;
    display: inline-block;
    min-width: 7rem;
    text-align: right;
    margin-right: 0.4rem;
}
button {
    padding: 0.4rem 0.8rem;
    border-radius: 6px;
    border: 1px solid #cbd5e1;
    background: #ffffff;
    cursor: pointer;
    font-size: 0.9rem;
}
button:hover {
    background: #f1f5f9;
}
"#;

fn main() {
    #[cfg(any(feature = "web", feature = "desktop"))]
    dioxus::launch(DemoApp);
}

#[cfg_attr(not(any(feature = "web", feature = "desktop")), allow(dead_code))]
#[component]
fn DemoApp() -> Element {
    let mut focal_length = use_signal(|| Length::new::<millimeter>(500.0));
    let mut beam_path = use_signal(|| Length::new::<meter>(12.5));
    let mut wavelength = use_signal(|| Length::new::<nanometer>(1064.0));
    let mut fluence = use_signal(|| RadiantExposure::new::<joule_per_square_centimeter>(2.5));
    let mut pulse_energy = use_signal(|| Energy::new::<millijoule>(150.0));
    let mut divergence = use_signal(|| Angle::new::<radian>(1.2e-3));
    let mut transmission = use_signal(|| Ratio::new::<percent>(98.5));
    let mut optic_diameter = use_signal(|| Length::new::<inch>(2.0));
    let mut line_density = use_signal(|| LinearNumberDensity::new::<per_meter>(1.2e6));
    let mut chamber_pressure = use_signal(|| Pressure::new::<millibar>(1.3e-3));
    let mut irradiance = use_signal(|| HeatFluxDensity::new::<watt_per_square_meter>(1.4e12));
    let mut readonly = use_signal(|| false);

    rsx! {
        style { "{DEMO_CSS}" }

        h1 { "dioxus_uom_input Interactive Sandbox" }
        p {
            "Commit values with Enter or blur, or press Escape to revert. Try bare numbers (e.g. \"250\"), comma decimals (\"1,5\"), inch quotes (\"1.5\\\"\"), or compound units (\"15 mJ/mm²\", \"1800 lines/mm\")."
        }

        div { class: "toolbar",
            label {
                input {
                    id: "toggle-readonly",
                    r#type: "checkbox",
                    checked: *readonly.read(),
                    onchange: move |evt| readonly.set(evt.checked()),
                }
                " Lock inputs (readonly)"
            }
            button {
                id: "preset-shg",
                onclick: move |_| {
                    wavelength.set(Length::new::<nanometer>(532.0));
                    focal_length.set(Length::new::<millimeter>(250.0));
                    fluence.set(RadiantExposure::new::<joule_per_square_centimeter>(1.2));
                },
                "Load 532 nm Preset"
            }
            button {
                id: "preset-long-path",
                onclick: move |_| {
                    beam_path.set(Length::new::<meter>(2500.0));
                },
                "Set Beam Path = 2500 m"
            }
            button {
                id: "preset-grating",
                onclick: move |_| {
                    optic_diameter.set(Length::new::<inch>(1.0));
                    line_density.set(LinearNumberDensity::new::<per_meter>(1.74e6));
                },
                "Load 1\" / 1740 l/mm Preset"
            }
        }

        div { class: "grid",
            div { class: "header", "Parameter (Mode)" }
            div { class: "header", "QuantityInput" }
            div { class: "header", "Live QuantityDisplay" }

            // 1. KeepUnit with default "mm"
            label { r#for: "input-focal-length", "Focal Length (KeepUnit, mm)" }
            QuantityInput::<Length> {
                id: "input-focal-length".to_string(),
                value: focal_length,
                onchange: move |v| focal_length.set(v),
                default_unit: "mm",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(3),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<Length> {
                    id: "display-focal-mm".to_string(),
                    value: focal_length,
                    unit: "mm",
                    decimals: Some(3),
                }
                QuantityDisplay::<Length> {
                    id: "display-focal-m".to_string(),
                    value: focal_length,
                    unit: "m",
                    decimals: Some(4),
                }
            }

            // 2. AutoSiPrefix (e.g. 2500 m -> 2.5 km)
            label { r#for: "input-beam-path", "Beam Path (AutoSiPrefix)" }
            QuantityInput::<Length> {
                id: "input-beam-path".to_string(),
                value: beam_path,
                onchange: move |v| beam_path.set(v),
                default_unit: "m",
                display_mode: UnitDisplayMode::AutoSiPrefix,
                decimals: Some(3),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<Length> {
                    value: beam_path,
                    unit: "m",
                    display_mode: UnitDisplayMode::AutoSiPrefix,
                    decimals: Some(3),
                }
            }

            // 3. DefaultUnit normalization (always displays in "nm")
            label { r#for: "input-wavelength", "Wavelength (DefaultUnit, nm)" }
            QuantityInput::<Length> {
                id: "input-wavelength".to_string(),
                value: wavelength,
                onchange: move |v| wavelength.set(v),
                default_unit: "nm",
                display_mode: UnitDisplayMode::DefaultUnit,
                decimals: Some(2),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<Length> { value: wavelength, unit: "µm", decimals: Some(4) }
            }

            // 4. Compound power unit: Fluence (J/cm², mJ/mm²)
            label { r#for: "input-fluence", "LIDT Fluence (KeepUnit, J/cm²)" }
            QuantityInput::<RadiantExposure> {
                id: "input-fluence".to_string(),
                value: fluence,
                onchange: move |v| fluence.set(v),
                default_unit: "J/cm²",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(3),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<RadiantExposure> { value: fluence, unit: "J/cm²", decimals: Some(3) }
                QuantityDisplay::<RadiantExposure> { value: fluence, unit: "mJ/mm²", decimals: Some(3) }
            }

            // 5. Energy (eV, mJ, J)
            label { r#for: "input-energy", "Pulse Energy (KeepUnit, mJ)" }
            QuantityInput::<Energy> {
                id: "input-energy".to_string(),
                value: pulse_energy,
                onchange: move |v| pulse_energy.set(v),
                default_unit: "mJ",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(3),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<Energy> { value: pulse_energy, unit: "J", decimals: Some(5) }
            }

            // 6. Angle (mrad, deg, °)
            label { r#for: "input-divergence", "Divergence (KeepUnit, mrad)" }
            QuantityInput::<Angle> {
                id: "input-divergence".to_string(),
                value: divergence,
                onchange: move |v| divergence.set(v),
                default_unit: "mrad",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(3),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<Angle> { value: divergence, unit: "deg", decimals: Some(4) }
            }

            // 7. Dimensionless Ratio / Transmission (%)
            label { r#for: "input-transmission", "Transmission (KeepUnit, %)" }
            QuantityInput::<Ratio> {
                id: "input-transmission".to_string(),
                value: transmission,
                onchange: move |v| transmission.set(v),
                default_unit: "%",
                display_mode: UnitDisplayMode::DefaultUnit,
                decimals: Some(3),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<Ratio> {
                    id: "display-transmission-pct".to_string(),
                    value: transmission,
                    unit: "%",
                    decimals: Some(3),
                }
                QuantityDisplay::<Ratio> {
                    id: "display-transmission-ratio".to_string(),
                    value: transmission,
                    unit: "",
                    decimals: Some(5),
                }
            }

            // 8. Optic Diameter (inch symbol ")
            label { r#for: "input-diameter", "Optic Diameter (KeepUnit, \")" }
            QuantityInput::<Length> {
                id: "input-diameter".to_string(),
                value: optic_diameter,
                onchange: move |v| optic_diameter.set(v),
                default_unit: "\"",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(3),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<Length> {
                    id: "display-diameter-inch".to_string(),
                    value: optic_diameter,
                    unit: "\"",
                    decimals: Some(3),
                }
                QuantityDisplay::<Length> {
                    id: "display-diameter-mm".to_string(),
                    value: optic_diameter,
                    unit: "mm",
                    decimals: Some(2),
                }
            }

            // 9. Grating Line Density (1/mm, 1/cm)
            label { r#for: "input-line-density", "Grating Density (KeepUnit, 1/mm)" }
            QuantityInput::<LinearNumberDensity> {
                id: "input-line-density".to_string(),
                value: line_density,
                onchange: move |v| line_density.set(v),
                default_unit: "1/mm",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(2),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<LinearNumberDensity> {
                    id: "display-density-per-mm".to_string(),
                    value: line_density,
                    unit: "1/mm",
                    decimals: Some(2),
                }
                QuantityDisplay::<LinearNumberDensity> {
                    id: "display-density-per-cm".to_string(),
                    value: line_density,
                    unit: "1/cm",
                    decimals: Some(1),
                }
            }
            // 10. Irradiance (Scientific notation, W/cm²)
            label { r#for: "input-irradiance", "Irradiance (KeepUnit, W/cm²)" }
            QuantityInput::<HeatFluxDensity> {
                id: "input-irradiance".to_string(),
                value: irradiance,
                onchange: move |v| irradiance.set(v),
                default_unit: "W/cm²",
                display_mode: UnitDisplayMode::KeepUnit,
                decimals: Some(3),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<HeatFluxDensity> {
                    id: "display-irradiance-wcm2".to_string(),
                    value: irradiance,
                    unit: "W/cm²",
                    decimals: Some(3),
                }
                QuantityDisplay::<HeatFluxDensity> {
                    id: "display-irradiance-gwcm2".to_string(),
                    value: irradiance,
                    unit: "GW/cm²",
                    decimals: Some(3),
                }
            }
            // 11. Vacuum Pressure (Always scientific notation, mBar / Pa)
            label { r#for: "input-pressure", "Pressure (KeepUnit, Scientific, mBar)" }
            QuantityInput::<Pressure> {
                id: "input-pressure".to_string(),
                value: chamber_pressure,
                onchange: move |v| chamber_pressure.set(v),
                default_unit: "mBar",
                display_mode: UnitDisplayMode::KeepUnit,
                number_format: NumberFormat::Scientific,
                decimals: Some(2),
                readonly: *readonly.read(),
            }
            div {
                QuantityDisplay::<Pressure> {
                    id: "display-pressure-mbar".to_string(),
                    value: chamber_pressure,
                    unit: "mBar",
                    number_format: NumberFormat::Scientific,
                    decimals: Some(2),
                }
                QuantityDisplay::<Pressure> {
                    id: "display-pressure-pa".to_string(),
                    value: chamber_pressure,
                    unit: "Pa",
                    number_format: NumberFormat::Scientific,
                    decimals: Some(2),
                }
            }
        }
    }
}
