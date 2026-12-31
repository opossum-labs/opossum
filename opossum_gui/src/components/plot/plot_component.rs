use dioxus::prelude::*;
use serde::Serialize;

const PLOT_FUNCS: Asset = asset!("./src/components/plot/plot.js");

#[derive(Serialize)]
struct PlotLayout {
    title: &'static str,
    legend: bool,
}
impl PlotLayout {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            title: "nice title",
            legend: true,
        }
    }
}

#[derive(Serialize)]
struct PlotData {
    x: Vec<f64>,
    y: Vec<f64>,
    r#type: &'static str, // `type` is a reserved keyword in Rust -> `r#type`
    layout: PlotLayout,
}

#[component]
pub fn PlotComponent() -> Element {
    let plot_id = "plot_div";

    // Sample data for the plot
    let plot_data = PlotData {
        x: vec![1.0, 2.0, 3.0],
        y: vec![8.0, 6.0, 3.0],
        r#type: "scatter",
        layout: PlotLayout::new(),
    };

    use_future(move || {
        let plot_id = plot_id.to_owned();
        let plot_data_json = serde_json::to_string(&plot_data).unwrap();
        async move {
            let script = format!(
                r"
            function createPlot(){{
                if (typeof opossumPlots !== 'undefined' && typeof Plotly !== 'undefined'){{
                    const plotData = {plot_data_json}
                    opossumPlots.createPlot('{plot_id}', plotData)
                    clearInterval(interval);  // Stop polling once the plot has been created
                }}
            }}
            const interval = setInterval(createPlot, 100);  // Poll every 100ms for the target element
            "
            );

            document::eval(&script);
        }
    });
    rsx! {
        document::Script { src: PLOT_FUNCS }
        div { class: "plottt", id: plot_id }
    }
}
