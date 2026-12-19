// Draws the interactive figures of the book with Plotly.
//
// A page holds each figure as an image, followed by its Plotly JSON:
//
//     ![...](../images/name.svg)
//
//     <script type="application/json" class="book-plot">
//     {{#include ../plots/name.json}}
//     </script>
//
// The plot replaces the image. Without JavaScript or a connection the image stays.
(function () {
    "use strict";

    const figures = document.querySelectorAll("script.book-plot");
    // Only pages with a figure load Plotly.
    if (figures.length === 0) {
        return;
    }

    // The text color of the current theme of the book.
    function textColor() {
        return getComputedStyle(document.documentElement).getPropertyValue("--fg").trim() || "#333";
    }

    // The image right before a figure's JSON, if there is one.
    function imageBefore(script) {
        const previous = script.previousElementSibling;
        return previous && (previous.matches("img") ? previous : previous.querySelector("img"));
    }

    function draw(script) {
        const figure = JSON.parse(script.textContent);
        const grid = "rgba(128, 128, 128, 0.3)";
        figure.layout.paper_bgcolor = "rgba(0, 0, 0, 0)";
        figure.layout.plot_bgcolor = "rgba(0, 0, 0, 0)";
        figure.layout.font = { color: textColor(), size: 14 };
        for (const axis of Object.keys(figure.layout).filter((key) => /^[xy]axis/.test(key))) {
            Object.assign(figure.layout[axis], {
                gridcolor: grid,
                zerolinecolor: grid,
                // invisible ticks keep the labels of the two axes apart
                ticks: "outside",
                ticklen: 6,
                tickcolor: "rgba(0, 0, 0, 0)",
            });
        }
        // Lines without a color are drawn in that of the text.
        const textLines = [...figure.data.keys()].filter((i) => !figure.data[i].line.color);
        for (const i of textLines) {
            figure.data[i].line.color = textColor();
        }

        const plot = document.createElement("div");
        plot.style.width = "100%";
        plot.style.height = (figure.layout.height || 480) + "px";
        script.before(plot);
        return Plotly.newPlot(plot, figure.data, figure.layout, {
            responsive: true,
            displaylogo: false,
        }).then(function () {
            const image = imageBefore(plot);
            if (image) {
                image.hidden = true;
            }
            // Follow the reader when they switch the theme.
            new MutationObserver(function () {
                Plotly.relayout(plot, { "font.color": textColor() });
                if (textLines.length > 0) {
                    Plotly.restyle(plot, { "line.color": textColor() }, textLines);
                }
            }).observe(document.documentElement, {
                attributes: true,
                attributeFilter: ["class"],
            });
        });
    }

    const plotly = document.createElement("script");
    plotly.src = "https://cdn.plot.ly/plotly-basic-2.35.2.min.js";
    plotly.integrity = "sha384-wQ3lfCxuvLfhHGiSdHF5+e3NZ1zNwEMd8/nII+K7VKChF9llO/OwOcn/aVRkB7az";
    plotly.crossOrigin = "anonymous";
    plotly.onload = function () {
        figures.forEach(draw);
    };
    document.head.append(plotly);
})();
