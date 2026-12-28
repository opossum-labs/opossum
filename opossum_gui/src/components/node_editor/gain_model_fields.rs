//! Fields of the gain models that read the inversion of the medium.

use crate::components::node_editor::{
    inputs::input_components::{LabeledQuantityInput, NodeConfigUsizeInput},
    pump_source_editor::save,
};
use dioxus::prelude::*;
use opossum_core::gain::MonochromaticSmallSignalGain;
use uom::si::f64::ReciprocalLength;

/// The parameters of a [`MonochromaticSmallSignalGain`]: its peak gain coefficient and its grid.
#[component]
pub fn SmallSignalGainFields(
    id_prefix: String,
    model: MonochromaticSmallSignalGain,
    on_change: EventHandler<MonochromaticSmallSignalGain>,
) -> Element {
    let rebuilt = move |peak, cells| {
        save(
            MonochromaticSmallSignalGain::new(peak).and_then(|model| model.with_grid(cells)),
            on_change,
        );
    };
    let (peak, cells) = (model.peak_gain_coefficient(), model.grid());
    rsx! {
        LabeledQuantityInput::<ReciprocalLength> {
            id: format!("{id_prefix}-ssg-g0"),
            label: "Peak gain g₀".to_string(),
            value: peak,
            default_unit: "1/m",
            onchange: move |peak: ReciprocalLength| rebuilt(peak, cells),
        }
        MediumGridFields {
            id_prefix,
            cells,
            on_change: move |cells| rebuilt(peak, cells),
        }
    }
}

/// How many cells a gain model resolves the medium into along its x, y and z axis.
///
/// `tooltip` says on hover what the grid asks of the light, if anything.
#[component]
pub fn MediumGridFields(
    id_prefix: String,
    cells: (usize, usize, usize),
    on_change: EventHandler<(usize, usize, usize)>,
    #[props(default)] tooltip: String,
) -> Element {
    rsx! {
        div { class: "ssg-params-grid", title: tooltip,
            NodeConfigUsizeInput {
                id: format!("{id_prefix}-cells-x"),
                label: "Cells x".to_string(),
                value: cells.0,
                onchange: move |v| on_change.call((v, cells.1, cells.2)),
            }
            NodeConfigUsizeInput {
                id: format!("{id_prefix}-cells-y"),
                label: "Cells y".to_string(),
                value: cells.1,
                onchange: move |v| on_change.call((cells.0, v, cells.2)),
            }
            NodeConfigUsizeInput {
                id: format!("{id_prefix}-cells-z"),
                label: "Cells z".to_string(),
                value: cells.2,
                onchange: move |v| on_change.call((cells.0, cells.1, v)),
            }
        }
    }
}
