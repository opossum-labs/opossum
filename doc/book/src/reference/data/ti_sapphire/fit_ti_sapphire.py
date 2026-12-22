"""Fits the cross sections of Ti:sapphire and writes the tables and figures that come from them.

Run from the repository root; needs numpy, scipy and matplotlib:

    python doc/book/src/reference/data/ti_sapphire/fit_ti_sapphire.py

It writes

    opossum_core/files_for_testing/spectroscopy/ti_sapphire_emission.csv
    opossum_core/files_for_testing/spectroscopy/ti_sapphire_absorption.csv
    doc/book/src/plots/ti_sapphire_{fit_emission,fit_absorption,cross_sections}.json   (interactive figures)
    doc/book/src/images/ti_sapphire_{fit_emission,fit_absorption,cross_sections}.svg   (their static fallback)

and prints the fit results. The handbook page reference/ti_sapphire_data.md says where every part comes from.

Emission (pi): two Gaussian bands in wavenumber, fitted jointly to the line shape of Burton et al. (2017) from
640 to 900 nm (free scale) and to the absolute gain cross sections of Stuart et al. (1995). The bands are a
parametrization, not single transitions.
Absorption (pi): not fitted here. Two Gaussian bands in wavenumber by Moulton et al. (2019), Table 3, fitted by
them to sample UC1a from 475 to 650 nm, scaled to 9.3e-20 cm^2 at 490 nm (Aggarwal et al. 1986).
"""

import json
from pathlib import Path

import matplotlib

matplotlib.use("svg")
import matplotlib.pyplot as plt  # noqa: E402
import numpy as np  # noqa: E402
from scipy.optimize import least_squares  # noqa: E402

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[5]
TABLES = ROOT / "opossum_core" / "files_for_testing" / "spectroscopy"
PLOTS = ROOT / "doc" / "book" / "src" / "plots"
IMAGES = ROOT / "doc" / "book" / "src" / "images"
SCRIPT = "doc/book/src/reference/data/ti_sapphire/fit_ti_sapphire.py"

FWHM = 2.0 * np.sqrt(2.0 * np.log(2.0))
# Moulton et al. (2019), Table 3: peak energy and FWHM in cm^-1, relative strength
ABSORPTION_BANDS = ((20461.0, 3068.0, 1.0), (17962.0, 2262.0, 0.499))
# Moulton et al. (2019), Fig. 11: sigma/pi absorption ratio with the same bands
SIGMA_OVER_PI = 0.424
# Aggarwal et al. (1986): pi absorption cross section at 490 nm in cm^2
SIGMA_ABSORPTION_490 = 9.3e-20
# Moulton et al. (2019), Table 1: pi absorption coefficient of sample UC1a at 490 nm in cm^-1
UC1A_ALPHA_490 = 0.86
# range of the line shape of Burton et al. used in the fit, in nm
BURTON_RANGE = (640.0, 900.0)
# weights of the joint fit: Burton points to 0.7 % of the maximum, counted as 12 points; Stuart to 5 %
BURTON_ERROR, BURTON_POINTS, STUART_ERROR = 0.007, 12, 0.05
# the tables: wavelengths in nm
TABLE_NM = np.arange(475, 1101)

PI, SIGMA, DATA = "rgb(155,95,205)", "rgb(240,165,60)", "rgb(110,110,110)"


def gauss(nu, amplitude, center, fwhm):
    """A Gaussian band in wavenumber nu (cm^-1) with its amplitude, center and full width at half maximum."""
    return amplitude * np.exp(-0.5 * ((nu - center) * FWHM / fwhm) ** 2)


def two_bands(nu, a1, c1, w1, a2, c2, w2):
    """The sum of two Gaussian bands."""
    return gauss(nu, a1, c1, w1) + gauss(nu, a2, c2, w2)


def wavenumber(nm):
    """The wavenumber in cm^-1 of a vacuum wavelength in nm."""
    return 1e7 / np.asarray(nm, float)


def read(name):
    """Reads a digitized table: two comma-separated columns, lines starting with # skipped."""
    return np.loadtxt(HERE / name, delimiter=",", comments="#")


def burton_points():
    """The Burton line shape in the fit range, averaged in 2-nm bins so that dense parts of the digitized curve do
    not weigh more."""
    data = read("burton_2017_fig3a_300K.csv")
    data = data[(data[:, 0] >= BURTON_RANGE[0]) & (data[:, 0] <= BURTON_RANGE[1])]
    bins = np.round(data[:, 0] / 2.0) * 2.0
    return np.array([data[bins == b].mean(axis=0) for b in np.unique(bins)])


def fit_emission(burton, stuart):
    """Fits two bands (amplitudes in 1e-20 cm^2) to both data sets; returns the Burton scale q and the bands."""
    nu_b, nu_s = wavenumber(burton[:, 0]), wavenumber(stuart[:, 0])
    burton_weight = BURTON_ERROR * np.sqrt(len(burton) / BURTON_POINTS)

    def residuals(p):
        q, bands = p[0], p[1:]
        return np.concatenate((
            (two_bands(nu_b, *bands) / q - burton[:, 1]) / burton_weight,
            (two_bands(nu_s, *bands) / stuart[:, 1] - 1.0) / STUART_ERROR,
        ))

    start = [25, 15, 12000, 3000, 10, 13500, 2200]
    lower = [5, 0, 9000, 600, 0, 9000, 600]
    upper = [60, 50, 16500, 6000, 50, 16500, 6000]
    result = least_squares(residuals, start, x_scale=np.abs(start), bounds=(lower, upper))
    return result.x[0], result.x[1:]


def absorption_pi(nm):
    """The pi absorption cross section in cm^2 after Moulton et al. (2019) and Aggarwal et al. (1986)."""
    def shape(nu):
        return sum(gauss(nu, strength, center, fwhm) for center, fwhm, strength in ABSORPTION_BANDS)
    return SIGMA_ABSORPTION_490 * shape(wavenumber(nm)) / shape(wavenumber(490.0))


def write_table(name, header, values):
    """Writes a table of the wavelengths TABLE_NM (nm) and cross sections (cm^2) for opossum."""
    lines = [f"# {line}" if line else "#" for line in header]
    lines += [f"{nm},{value:.6e}" for nm, value in zip(TABLE_NM, values)]
    (TABLES / name).write_text("\n".join(lines) + "\n", encoding="utf8", newline="\n")


def tables(scale, bands):
    """Writes the emission and the absorption table."""
    a1, c1, w1, a2, c2, w2 = bands
    common = [
        "Polarization pi (E parallel to the c axis), 300 K. Columns: wavelength in nm, cross section in cm^2.",
        f"Generated by {SCRIPT}; do not edit by hand.",
        "The sources of every part: doc/book/src/reference/ti_sapphire_data.md.",
    ]
    write_table("ti_sapphire_emission.csv", [
        "Ti:sapphire (Ti:Al2O3) emission (gain) cross section.", *common,
        "Two Gaussian bands in wavenumber, fitted jointly to the line shape of H. Burton et al., Opt. Express 25,",
        "  6954 (2017), Fig. 3(a), 640-900 nm (free scale), and to the absolute gain cross sections of B. C. Stuart",
        "  et al., IEEE J. Quantum Electron. 31, 528 (1995), Fig. 2, at 805, 830 and 999-1100 nm (+-15 % absolute).",
        "  900-999 nm: between the data, no measurement. Below 640 nm: the tail of the bands.",
        f"Bands (amplitude 1e-20 cm^2, center cm^-1, FWHM cm^-1): ({a1:.3f}, {c1:.2f}, {w1:.2f}), "
        f"({a2:.3f}, {c2:.2f}, {w2:.2f}); Burton scale {scale:.3f}e-20 cm^2.",
    ], two_bands(wavenumber(TABLE_NM), *bands) * 1e-20)
    write_table("ti_sapphire_absorption.csv", [
        "Ti:sapphire (Ti:Al2O3) absorption cross section of the Ti3+ pump band.", *common,
        "Shape: two Gaussian bands in wavenumber by P. F. Moulton et al., Opt. Mater. Express 9, 2216 (2019),",
        "  Table 3, fitted by them to sample UC1a from 475 to 650 nm. Scale: 9.3e-20 cm^2 at 490 nm (+-1.0e-20),",
        "  R. L. Aggarwal et al., Appl. Phys. Lett. 48, 1345 (1986). Below 475 nm crystals absorb more than this,",
        "  depending on the crystal, so the table starts there.",
        "The dopant density on this scale counts Ti3+ ions: N = alpha(490 nm) / 9.3e-20 cm^2.",
    ], absorption_pi(TABLE_NM))


def plotly_trace(x, y, name, color, panel, mode="lines", dash=None, legend=True, error=None):
    """One trace of a Plotly figure with two panels side by side."""
    suffix = "" if panel == 1 else "2"
    trace = {
        "type": "scatter", "mode": mode, "x": [round(float(v), 2) for v in x],
        "y": [round(float(v), 4) for v in y], "xaxis": f"x{suffix}", "yaxis": f"y{suffix}",
        "name": name, "legendgroup": name, "showlegend": legend,
        "line": {"width": 2, "simplify": False, "color": color},
        "marker": {"size": 5, "color": color},
    }
    if dash:
        trace["line"]["dash"] = dash
    if error:
        trace["error_y"] = {"type": "percent", "value": error, "color": color}
    return trace


def plotly_layout(panels):
    """The layout of a figure with two panels: (title, x range, x label, y range, y label) each."""
    layout = {
        "height": 440,
        "margin": {"l": 70, "r": 20, "t": 100, "b": 55},
        "legend": {"orientation": "h", "x": 0.0, "yanchor": "bottom", "y": 1.11},
        "separators": ". ",
        "grid": {"rows": 1, "columns": 2, "pattern": "independent", "xgap": 0.22},
        "annotations": [],
    }
    for number, (title, xr, xlabel, yr, ylabel) in enumerate(panels, start=1):
        suffix = "" if number == 1 else "2"
        layout[f"xaxis{suffix}"] = {"title": {"text": xlabel, "standoff": 8}, "range": list(xr)}
        layout[f"yaxis{suffix}"] = {"title": {"text": ylabel, "standoff": 8}, "range": list(yr)}
        layout["annotations"].append({
            "text": title, "showarrow": False, "font": {"size": 14}, "yshift": 3,
            "xref": f"x{suffix} domain", "x": 0.5, "yref": f"y{suffix} domain", "y": 1.0, "yanchor": "bottom",
        })
    return layout


def rgb(color):
    """A Plotly rgb() color as a matplotlib color."""
    return tuple(int(v) / 255 for v in color[4:-1].split(","))


def save(name, panels, traces):
    """Writes a figure as Plotly JSON and, drawn with matplotlib, as SVG."""
    figure = {"data": traces, "layout": plotly_layout(panels)}
    (PLOTS / f"{name}.json").write_text(
        json.dumps(figure, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf8", newline="\n")

    plt.rcParams.update({"svg.hashsalt": name, "svg.fonttype": "none", "font.family": "sans-serif",
                         "font.size": 10})
    fig, axes = plt.subplots(1, 2, figsize=(7.5, 3.6), facecolor="white")
    for ax, (title, xr, xlabel, yr, ylabel) in zip(axes, panels):
        ax.set(title=title, xlim=xr, ylim=yr, xlabel=xlabel, ylabel=ylabel)
        ax.grid(alpha=0.3)
    for t in traces:
        ax = axes[0] if t["xaxis"] == "x" else axes[1]
        style = {"color": rgb(t["line"]["color"]), "label": t["name"] if t["showlegend"] else None}
        if t["mode"] == "markers":
            if "error_y" in t:
                y = np.array(t["y"])
                ax.errorbar(t["x"], y, yerr=y * t["error_y"]["value"] / 100, fmt="o", ms=3, **style)
            else:
                ax.plot(t["x"], t["y"], "o", ms=2, **style)
        else:
            ax.plot(t["x"], t["y"], "--" if t["line"].get("dash") else "-", lw=1.5, **style)
    fig.legend(loc="upper left", ncol=3, frameon=False, fontsize=9)
    fig.tight_layout(rect=(0, 0, 1, 0.82))
    fig.savefig(IMAGES / f"{name}.svg", metadata={"Date": None, "Creator": None})
    plt.close(fig)


def emission_figure(burton, stuart, scale, bands):
    """Draws the joint emission fit with its data and the deviations."""
    nm = np.arange(600, 1101)
    nu = wavenumber(nm)
    fit_b = two_bands(wavenumber(burton[:, 0]), *bands)
    fit_s = two_bands(wavenumber(stuart[:, 0]), *bands)
    traces = [
        plotly_trace(burton[:, 0], burton[:, 1] * scale, "Burton 2017 (shape, scaled)", DATA, 1, "markers"),
        plotly_trace(stuart[:, 0], stuart[:, 1], "Stuart 1995 (absolute)", SIGMA, 1, "markers",
                     error=100 * STUART_ERROR),
        plotly_trace(nm, two_bands(nu, *bands), "fit", PI, 1),
        plotly_trace(nm, gauss(nu, *bands[:3]), "bands of the fit", PI, 1, dash="dash"),
        plotly_trace(nm, gauss(nu, *bands[3:]), "bands of the fit", PI, 1, dash="dash", legend=False),
        plotly_trace(burton[:, 0], 100 * (fit_b / scale - burton[:, 1]), "Burton 2017 (shape, scaled)",
                     DATA, 2, "markers", legend=False),
        plotly_trace(stuart[:, 0], 100 * (fit_s / stuart[:, 1] - 1), "Stuart 1995 (absolute)", SIGMA, 2,
                     "markers", legend=False),
    ]
    save("ti_sapphire_fit_emission", [
        ("emission cross section (π)", (600, 1100), "wavelength in nm", (0, 26), "cross section in 10⁻²⁰ cm²"),
        ("fit − data", (600, 1100), "wavelength in nm", (-12, 12), "deviation in %"),
    ], traces)


def absorption_figure():
    """Draws the absorption bands of Moulton et al. against their data of sample UC1a."""
    pi_data = read("moulton_2019_fig10_uc1a_pi.csv")
    sigma_data = read("moulton_2019_fig11_uc1a_sigma.csv")
    to_cross_section = 1e20 * SIGMA_ABSORPTION_490 / UC1A_ALPHA_490
    nm = np.arange(400, 701)
    peak = 1e20 * absorption_pi(np.arange(400, 701)).max()
    traces = []
    for data, factor, name, color in ((pi_data, 1.0, "π", PI), (sigma_data, SIGMA_OVER_PI, "σ", SIGMA)):
        # every fourth digitized point is enough to see data and deviation
        data = data[(data[:, 0] >= 400) & (data[:, 0] <= 700)][::4]
        fit = 1e20 * factor * absorption_pi(data[:, 0])
        traces += [
            plotly_trace(data[:, 0], data[:, 1] * to_cross_section, f"UC1a {name} (Moulton 2019)", DATA
                         if name == "π" else "rgb(200,140,40)", 1, "markers"),
            plotly_trace(nm, 1e20 * factor * absorption_pi(nm), f"bands of Table 3, {name}", color, 1),
            plotly_trace(data[:, 0], 100 * (data[:, 1] * to_cross_section - fit) / peak, f"UC1a {name}",
                         color, 2, "markers", legend=False),
        ]
    save("ti_sapphire_fit_absorption", [
        ("absorption cross section", (400, 700), "wavelength in nm", (0, 11), "cross section in 10⁻²⁰ cm²"),
        ("data − bands", (400, 700), "wavelength in nm", (-4, 12), "deviation in % of the π maximum"),
    ], traces)


def cross_sections_figure(bands):
    """Draws both tables in one panel for the page on materials, as Plotly JSON and SVG."""
    nm = TABLE_NM
    curves = (("absorption", 1e20 * absorption_pi(nm), "rgb(70,140,210)"),
              ("emission", two_bands(wavenumber(nm), *bands), PI))
    name = "ti_sapphire_cross_sections"
    traces = [{
        "type": "scatter", "mode": "lines", "x": [int(v) for v in nm], "y": [round(float(v), 4) for v in y],
        "name": label, "line": {"width": 2, "simplify": False, "color": color},
    } for label, y, color in curves]
    layout = {
        "height": 400,
        "margin": {"l": 70, "r": 20, "t": 50, "b": 55},
        "legend": {"orientation": "h", "x": 0.0, "yanchor": "bottom", "y": 1.02},
        "separators": ". ",
        "xaxis": {"title": {"text": "wavelength in nm", "standoff": 8}, "range": [450, 1100]},
        "yaxis": {"title": {"text": "cross section in 10⁻²⁰ cm² (π)", "standoff": 8}, "range": [0, 25]},
    }
    (PLOTS / f"{name}.json").write_text(
        json.dumps({"data": traces, "layout": layout}, ensure_ascii=False, separators=(",", ":")) + "\n",
        encoding="utf8", newline="\n")

    plt.rcParams.update({"svg.hashsalt": name, "svg.fonttype": "none", "font.family": "sans-serif",
                         "font.size": 10})
    fig, ax = plt.subplots(figsize=(7.5, 3.6), facecolor="white")
    for label, y, color in curves:
        ax.plot(nm, y, lw=1.5, color=rgb(color), label=label)
    ax.set(xlim=(450, 1100), ylim=(0, 25), xlabel="wavelength in nm", ylabel="cross section in 10⁻²⁰ cm² (π)")
    ax.grid(alpha=0.3)
    ax.legend(loc="upper right", frameon=False)
    fig.tight_layout()
    fig.savefig(IMAGES / f"{name}.svg", metadata={"Date": None, "Creator": None})
    plt.close(fig)


def main():
    burton, stuart = burton_points(), read("stuart_1995_fig2.csv")
    scale, bands = fit_emission(burton, stuart)
    tables(scale, bands)
    emission_figure(burton, stuart, scale, bands)
    absorption_figure()
    cross_sections_figure(bands)

    fit_b = two_bands(wavenumber(burton[:, 0]), *bands) / scale - burton[:, 1]
    fit_s = two_bands(wavenumber(stuart[:, 0]), *bands) / stuart[:, 1] - 1
    print(f"Burton scale q = {scale:.3f}e-20 cm^2")
    for amplitude, center, fwhm in (bands[:3], bands[3:]):
        print(f"band: amplitude {amplitude:.3f}e-20 cm^2, center {center:.2f} cm^-1, FWHM {fwhm:.2f} cm^-1")
    print(f"rms deviation: Burton {100 * np.sqrt(np.mean(fit_b ** 2)):.2f} % of maximum, "
          f"Stuart {100 * np.sqrt(np.mean(fit_s ** 2)):.1f} %")
    h_c = 6.62607015e-34 * 299792458.0
    fine = np.arange(600.0, 1100.0, 0.01)
    emission = two_bands(wavenumber(fine), *bands) * 1e-20
    peak = fine[emission.argmax()]
    for nm in (peak, 800.0, 1053.0):
        sigma = (two_bands(wavenumber(nm), *bands) * 1e-20 + absorption_pi(nm)) * 1e-4
        print(f"{nm:.2f} nm: emission {two_bands(wavenumber(nm), *bands) * 1e-20:.4e} cm^2, "
              f"saturation fluence {h_c / (nm * 1e-9) / sigma * 1e-4:.3f} J/cm^2")


if __name__ == "__main__":
    main()
