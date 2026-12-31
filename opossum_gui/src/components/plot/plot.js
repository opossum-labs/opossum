// plotly_integration.js
(function(global) {
    // Create an `opossumPlots` object in the global namespace
    global.opossumPlots = global.opossumPlots || {};

    // Function to create a plot
    global.opossumPlots.createPlot = function(plotId, plotData) {
        const plotElement = document.getElementById(plotId);
        const layout = {
            title: {
                text: plotData.layout.title
            },
            showlegend: plotData.layout.legend
        };

        // Create Plotly plot
        Plotly.newPlot(plotElement, [{
            x: plotData.x,
            y: plotData.y,
            type: plotData.type
        }], layout, {
            displayModeBar: true,
            displaylogo: false,
            modeBarButtonsToRemove: ["select2d", "lasso2d", "autoScale2d", "zoomIn2d", "zoomOut2d"]
        });
    };

})(window);
