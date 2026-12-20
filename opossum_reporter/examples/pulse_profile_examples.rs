//! Computes the example pulses of the handbook chapters on the pulse profile: temporal profiles of
//! OPOSSUM's two profile methods, written as SVG into `doc/book/src/images` and, for the
//! interactive ones, as Plotly JSON into `doc/book/src/plots`. Run it from the
//! workspace root:
//!
//! `cargo run -p opossum_reporter --example pulse_profile_examples`
#[path = "../../opossum_core/examples/grating_examples/treacy_compressor.rs"]
mod treacy_compressor;

use nalgebra::{DVector, MatrixXx3};
use opossum_core::{
    core_optics::OpticNodeExt,
    distributions::{
        energy::UniformDist,
        position::Hexapolar,
        spectral::{ContinuousSpectrum, Gaussian, SpectralPhase, central_wavelength},
    },
    light::Rays,
    nodes::{ProfileDisplay, ProfileMethod, PulseData, PulseMonitor, TimeProfile},
    prelude::*,
    reporting::node_report::NodeReport,
    utils::{math_utils::full_width_at_half_maximum, physical_constants::speed_of_light_in_vacuum},
};
use opossum_reporter::{ReporterError, ReporterResult};
use plotters::{
    chart::{ChartBuilder, SeriesLabelPosition},
    element::{PathElement, Rectangle, Text},
    prelude::{IntoDrawingArea, SVGBackend},
    series::LineSeries,
    style::{
        BLACK, Color, IntoFont, RGBAColor, ShapeStyle, WHITE,
        text_anchor::{HPos, Pos, VPos},
    },
};
use serde_json::{Value, json};
use std::{f64::consts::PI, fmt::Display, fs};
use treacy_compressor::treacy_compressor;
use uom::si::{
    energy::joule as joule_unit,
    f64::{Energy, Length, Time},
    length::nanometer as nanometer_unit,
    power::gigawatt,
    time::picosecond,
};

/// Where the figures go, seen from the workspace root.
const IMAGES: &str = "./doc/book/src/images/";
/// Where the interactive figures go, seen from the workspace root.
const PLOTS: &str = "./doc/book/src/plots/";
/// A line drawn thin over the others: the pulse they are compared with.
const REFERENCE: ShapeStyle = line(RGBAColor(26, 32, 44, 1.0), 1);
/// The line of the coherent method, wide enough to show under one that covers it.
const COHERENT: ShapeStyle = line(RGBAColor(99, 160, 220, 1.0), 5);
/// The line of the incoherent method.
const INCOHERENT: ShapeStyle = line(RGBAColor(214, 48, 49, 1.0), 2);
/// The steps of a profile as they are.
const EXACT: ShapeStyle = line(RGBAColor(240, 165, 60, 1.0), 3);
/// The middles of the steps joined.
const MIDPOINTS: ShapeStyle = line(RGBAColor(155, 95, 205, 1.0), 2);
/// The number of spectral samples of every pulse but those that show what the number does: enough
/// for the coherent method up to the strongest chirp drawn with it, 200 000 fs².
const SAMPLES: usize = 400;

/// The points of a line.
type Curve = Vec<(f64, f64)>;

/// One axis of a [`Panel`].
struct Axis {
    label: &'static str,
    from: f64,
    to: f64,
    /// Whether the axis is logarithmic; `from` and `to` are values, not exponents.
    log: bool,
}

/// One plot of a figure.
struct Panel {
    title: String,
    x: Axis,
    y: Axis,
    /// Where the legend stands, if the panel has one.
    legend: Option<SeriesLabelPosition>,
    /// A range of x shaded in gray, with the text that says what is missing there.
    missing: Option<(f64, f64, &'static str)>,
    /// The lines, the later ones on top, with their names in the legend.
    lines: Vec<(Curve, ShapeStyle, &'static str)>,
}

fn main() -> ReporterResult<()> {
    chirp_series()?;
    chirp_slider()?;
    chirp_limits()?;
    samples_needed()?;
    displays()?;
    third_order()?;
    compressor()?;
    Ok(())
}

/// One pulse with less and less chirp, by both methods from the same samples: they agree while the
/// pulse is long, and part as it nears its Fourier limit, which the ray tubes do not know.
fn chirp_series() -> ReporterResult<()> {
    let limit = fwhm(&curve(&profile(
        ProfileMethod::Coherent,
        &chirped_pulse(SAMPLES, 0.0, 0.0)?,
    )?));
    let panels = [
        (0.2, "200 000"),
        (0.05, "50 000"),
        (0.02, "20 000"),
        (0.01, "10 000"),
        (0.005, "5 000"),
        (0.001, "1 000"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (gdd, name))| {
        let pulse = chirped_pulse(SAMPLES, gdd, 0.0)?;
        let coherent = curve(&profile(ProfileMethod::Coherent, &pulse)?);
        let incoherent = curve(&profile(ProfileMethod::Incoherent, &pulse)?);
        let (width, highest) = (fwhm(&coherent), peak(&coherent).max(peak(&incoherent)));
        println!(
            "GDD {name} fs²: FWHM coherent {width:.4} ps, incoherent {:.4} ps; peak coherent \
             {:.4} GW, incoherent {:.4} GW; stretch {:.2}",
            fwhm(&incoherent),
            peak(&coherent),
            peak(&incoherent),
            fwhm(&incoherent) / limit
        );
        Ok(Panel {
            title: format!("GDD {name} fs²"),
            x: Axis::linear("time in ps", -1.6 * width, 1.6 * width),
            y: Axis::linear("power in GW", 0.0, 1.15 * highest),
            legend: (index == 0).then_some(SeriesLabelPosition::UpperLeft),
            missing: None,
            lines: vec![
                (coherent, COHERENT, "Coherent"),
                (incoherent, INCOHERENT, "Incoherent"),
            ],
        })
    })
    .collect::<ReporterResult<Vec<_>>>()?;
    draw_svg("pulse_profile_chirp_series", 2, &panels)
}

/// The pulse of [`chirp_series`] as an interactive figure with a slider for the GDD, written as
/// Plotly JSON into `doc/book/src/plots`. The legend tells the FWHM and the peak of both methods.
fn chirp_slider() -> ReporterResult<()> {
    let short = |value| rounded(value, 2);
    let names = ["Coherent", "Incoherent"];
    let mut steps = Vec::new();
    for gdd in [
        200_000_u32,
        150_000,
        100_000,
        70_000,
        50_000,
        30_000,
        20_000,
        15_000,
        10_000,
        7_000,
        5_000,
        3_000,
        2_000,
        1_500,
        1_000,
    ] {
        let pulse = chirped_pulse(SAMPLES, f64::from(gdd) * 1e-6, 0.0)?;
        let curves = [ProfileMethod::Coherent, ProfileMethod::Incoherent]
            .into_iter()
            .map(|method| Ok(curve(&profile(method, &pulse)?)))
            .collect::<ReporterResult<Vec<_>>>()?;
        let side = 1.6 * fwhm(&curves[0]);
        let highest = curves.iter().map(peak).fold(0.0, f64::max);
        let (mut times, mut powers, mut labels) = (Vec::new(), Vec::new(), Vec::new());
        for (curve, name) in curves.iter().zip(names) {
            let shown: Vec<_> = curve.iter().filter(|(t, _)| t.abs() <= side).collect();
            let shown: Vec<_> = shown.iter().step_by(shown.len() / 120 + 1).collect();
            times.push(shown.iter().map(|p| short(p.0)).collect::<Vec<_>>());
            powers.push(shown.iter().map(|p| short(p.1)).collect::<Vec<_>>());
            labels.push(format!(
                "{name}: {:.0} fs, {:.2} GW",
                fwhm(curve) * 1e3,
                peak(curve)
            ));
        }
        steps.push(json!({
            "label": format!("{} {:03}", gdd / 1000, gdd % 1000),
            "method": "update",
            "args": [
                { "x": times, "y": powers, "name": labels },
                {
                    "xaxis.range": [short(-side), short(side)],
                    "yaxis.range": [0.0, short(1.15 * highest)],
                },
            ],
        }));
    }
    let first = &steps[0]["args"];
    let traces: Vec<_> = [COHERENT, INCOHERENT]
        .iter()
        .enumerate()
        .map(|(index, style)| {
            json!({
                "type": "scatter",
                "mode": "lines",
                "x": first[0]["x"][index],
                "y": first[0]["y"][index],
                "name": first[0]["name"][index],
                "line": plotly_line(style),
            })
        })
        .collect();
    let figure = json!({
        "data": traces,
        "layout": {
            "xaxis": { "title": { "text": "time in ps", "standoff": 8 }, "range": first[1]["xaxis.range"] },
            "yaxis": { "title": { "text": "power in GW" }, "range": first[1]["yaxis.range"] },
            "legend": { "orientation": "h", "x": 0.0, "y": 1.12 },
            "margin": { "l": 60, "r": 20, "t": 50, "b": 50 },
            "sliders": [{
                "active": 0,
                "currentvalue": { "prefix": "GDD ", "suffix": " fs²" },
                "pad": { "t": 45 },
                "steps": steps,
            }],
        },
    });
    write_plot("pulse_profile_chirp_series", &figure)
}

/// The duration and the peak power of the pulse of [`chirp_series`] over its GDD: the coherent
/// method levels off at the Fourier limit, the incoherent one runs to no duration and unbounded
/// power.
fn chirp_limits() -> ReporterResult<()> {
    let limit = curve(&profile(
        ProfileMethod::Coherent,
        &chirped_pulse(SAMPLES, 0.0, 0.0)?,
    )?);
    let gdds = (0..=24).map(|step| 1e-4 * 2000_f64.powf(f64::from(step) / 24.0));
    let over_gdd = |method| {
        gdds.clone()
            .map(|gdd| {
                let curve = curve(&profile(method, &chirped_pulse(SAMPLES, gdd, 0.0)?)?);
                Ok((gdd * 1e6, fwhm(&curve) * 1e3, peak(&curve)))
            })
            .collect::<ReporterResult<Vec<_>>>()
    };
    let coherent = over_gdd(ProfileMethod::Coherent)?;
    let incoherent = over_gdd(ProfileMethod::Incoherent)?;
    let panel = |y, limit: f64, value: fn(&(f64, f64, f64)) -> f64, legend| {
        let points = |of: &[(f64, f64, f64)]| of.iter().map(|p| (p.0, value(p))).collect();
        Panel {
            title: String::new(),
            x: Axis::log("GDD in fs²", 1e2, 3e5),
            y,
            legend: Some(legend),
            missing: None,
            lines: vec![
                (points(&coherent), COHERENT, "Coherent"),
                (points(&incoherent), INCOHERENT, "Incoherent"),
                (vec![(1e2, limit), (3e5, limit)], REFERENCE, "Fourier limit"),
            ],
        }
    };
    draw(
        "pulse_profile_chirp_limits",
        2,
        &[
            panel(
                Axis::log("FWHM in fs", 1.0, 1e4),
                fwhm(&limit) * 1e3,
                |p| p.1,
                SeriesLabelPosition::UpperLeft,
            ),
            panel(
                Axis::log("peak power in GW", 0.1, 1e3),
                peak(&limit),
                |p| p.2,
                SeriesLabelPosition::UpperRight,
            ),
        ],
    )
}

/// What the number of spectral samples does: the error of the FWHM over that number at a GDD of
/// 200 000 fs², and the number each method needs for an error of at most 2 % over the GDD.
fn samples_needed() -> ReporterResult<()> {
    // the FWHM by a method, or `None` where it gives no profile
    let width = |method: ProfileMethod, samples, gdd| -> ReporterResult<Option<f64>> {
        let result = method.profile(&chirped_pulse(samples, gdd, 0.0)?);
        Ok(result.profile.map(|profile| fwhm(&curve(&profile))))
    };
    let exact = |gdd| -> ReporterResult<f64> {
        width(ProfileMethod::Coherent, 801, gdd)?
            .ok_or_else(|| ReporterError::Other("801 samples are too few".into()))
    };

    let strong = exact(0.2)?;
    let error_over_samples = |method| -> ReporterResult<Curve> {
        let mut errors = Vec::new();
        for samples in (11..=500_usize).step_by(2) {
            if let Some(width) = width(method, samples, 0.2)? {
                let error = 100.0 * (width / strong - 1.0);
                if [21, 41, 101].contains(&samples) || errors.is_empty() {
                    println!("{method}, {samples} samples: FWHM {error:+.2} %");
                }
                errors.push((samples as f64, error));
            }
        }
        Ok(errors)
    };

    let mut needed = [
        (ProfileMethod::Coherent, vec![]),
        (ProfileMethod::Incoherent, vec![]),
    ];
    for step in 0..=60 {
        let gdd = 1e-3 * 400_f64.powf(f64::from(step) / 60.0);
        let exact = exact(gdd)?;
        for (method, points) in &mut needed {
            let good = |samples| -> ReporterResult<bool> {
                Ok(width(*method, samples, gdd)?.is_some_and(|w| (w / exact - 1.0).abs() <= 0.02))
            };
            // halves the range between too few and enough samples
            let (mut too_few, mut enough) = (4_usize, 700_usize);
            if !good(enough)? {
                println!("{method}, GDD {:.0} fs²: never within 2 %", gdd * 1e6);
                continue;
            }
            while enough - too_few > 1 {
                let middle = usize::midpoint(too_few, enough);
                if good(middle)? {
                    enough = middle;
                } else {
                    too_few = middle;
                }
            }
            println!("{method}, GDD {:.0} fs²: needs {enough} samples", gdd * 1e6);
            points.push((gdd * 1e6, enough as f64));
        }
    }
    let [(_, coherent), (_, incoherent)] = needed;
    let coherent_error = error_over_samples(ProfileMethod::Coherent)?;
    // where a line begins; below, its method gives no useful profile
    let start = |line: &Curve| line.first().map_or(0.0, |(at, _)| *at);
    draw(
        "pulse_profile_samples",
        2,
        &[
            Panel {
                title: "Error at GDD 200 000 fs²".into(),
                x: Axis::linear("spectral samples", 0.0, 500.0),
                y: Axis::linear("error of the FWHM in %", -5.0, 35.0),
                legend: Some(SeriesLabelPosition::UpperRight),
                missing: Some((0.0, start(&coherent_error), "Coherent: no profile")),
                lines: vec![
                    (coherent_error, COHERENT, "Coherent"),
                    (
                        error_over_samples(ProfileMethod::Incoherent)?,
                        INCOHERENT,
                        "Incoherent",
                    ),
                ],
            },
            Panel {
                title: "Samples needed for an error below 2 %".into(),
                x: Axis::log("GDD in fs²", 1e3, 5e5),
                y: Axis::log("spectral samples needed", 10.0, 1e3),
                legend: Some(SeriesLabelPosition::UpperLeft),
                missing: Some((1e3, start(&incoherent), "Incoherent: never within 2 %")),
                lines: vec![
                    (coherent, COHERENT, "Coherent"),
                    (incoherent, INCOHERENT, "Incoherent"),
                ],
            },
        ],
    )
}

/// The steps the ray tubes of a coarsely sampled pulse give, shown as they are and with their
/// middles joined, next to the same pulse sampled finely.
fn displays() -> ReporterResult<()> {
    let fine = profile(ProfileMethod::Coherent, &chirped_pulse(SAMPLES, 0.2, 0.0)?)?;
    let mut coarse = profile(ProfileMethod::Incoherent, &chirped_pulse(15, 0.2, 0.0)?)?;
    coarse.display = ProfileDisplay::Exact;
    let exact = curve(&coarse);
    coarse.display = ProfileDisplay::Midpoints;
    let midpoints = curve(&coarse);
    println!(
        "displays: FWHM finely sampled {:.3} ps, Exact {:.3} ps, Midpoints {:.3} ps",
        fwhm(&curve(&fine)),
        fwhm(&exact),
        fwhm(&midpoints)
    );
    draw(
        "pulse_profile_display",
        1,
        &[Panel {
            title: String::new(),
            x: Axis::linear("time in ps", -6.0, 6.0),
            y: Axis::linear("power in GW", 0.0, 0.4),
            legend: Some(SeriesLabelPosition::UpperLeft),
            missing: None,
            lines: vec![
                (exact, EXACT, "Exact, 15 samples"),
                (midpoints, MIDPOINTS, "Midpoints, 15 samples"),
                (curve(&fine), REFERENCE, "finely sampled"),
            ],
        }],
    )
}

/// A pulse with a TOD of 20 000 fs³ and no GDD. The central wavelength arrives first and every
/// later time holds two wavelengths: their fields interfere in the coherent profile, while the
/// incoherent one adds up their power and grows without bound where the arrival time turns.
fn third_order() -> ReporterResult<()> {
    let pulse = chirped_pulse(SAMPLES, 0.0, 0.02)?;
    let arrivals: Curve = PulseData::from(&pulse)
        .samples
        .iter()
        .map(|s| {
            (
                s.time.get::<picosecond>(),
                s.wavelength.get::<nanometer_unit>(),
            )
        })
        .collect();
    let coherent = curve(&profile(ProfileMethod::Coherent, &pulse)?);
    let incoherent = curve(&profile(ProfileMethod::Incoherent, &pulse)?);
    println!(
        "TOD 20 000 fs³: peak coherent {:.3} GW, incoherent {:.3} GW",
        peak(&coherent),
        peak(&incoherent)
    );
    draw(
        "pulse_profile_third_order",
        1,
        &[
            Panel {
                title: "arrival of each wavelength".into(),
                x: Axis::linear("time in ps", -0.5, 3.0),
                y: Axis::linear("wavelength in nm", 1040.0, 1066.0),
                legend: None,
                missing: None,
                lines: vec![(arrivals, REFERENCE, "")],
            },
            Panel {
                title: "temporal profile".into(),
                x: Axis::linear("time in ps", -0.5, 3.0),
                y: Axis::linear("power in GW", 0.0, 4.0),
                legend: Some(SeriesLabelPosition::UpperRight),
                missing: None,
                lines: vec![
                    (coherent, COHERENT, "Coherent"),
                    (incoherent, INCOHERENT, "Incoherent"),
                ],
            },
        ],
    )
}

/// A pulse of 1 J with a spectral FWHM of 4 nm sent through a four-grating Treacy compressor, its
/// gratings 100 mm apart, with the opposite GDD and TOD at the source: before the compressor, and
/// behind it next to the Fourier-limited pulse of the same spectrum.
fn compressor() -> ReporterResult<()> {
    let spectrum = Gaussian::new(
        (nanometer!(1047.0), nanometer!(1061.0)),
        SAMPLES,
        nanometer!(1054.0),
        nanometer!(4.0),
        1.0,
    )?;
    let pulse = |phase: &SpectralPhase| beamlet(&spectrum, phase, joule!(1.0));
    let unchirped = pulse(&SpectralPhase::default())?;
    let dispersed = behind_compressor(unchirped.clone())?;
    let Proptype::PulseData(dispersed) = dispersed.properties().get("Pulse samples")? else {
        return Err(ReporterError::Other("the monitor recorded no pulse".into()));
    };
    let reference = central_wavelength(&spectrum.samples()?);
    let prechirped = pulse(&opposite_phase(dispersed, reference)?)?;
    let before = curve(&profile(ProfileMethod::Incoherent, &prechirped)?);
    let limit = curve(&profile(ProfileMethod::Coherent, &unchirped)?);
    let report = behind_compressor(prechirped)?;
    for note in report.notes() {
        println!("behind the compressor: {note:?}");
    }
    let Proptype::TimeProfile(behind) = report.properties().get("Time profile")? else {
        return Err(ReporterError::Other("the monitor shows no profile".into()));
    };
    let behind = from_peak(&curve(behind));
    for (name, curve) in [("before", &before), ("behind", &behind), ("limit", &limit)] {
        println!(
            "compressor, {name}: FWHM {:.4} ps, peak {:.1} GW",
            fwhm(curve),
            peak(curve)
        );
    }
    draw(
        "pulse_profile_compressor",
        2,
        &[
            Panel {
                title: "before the compressor".into(),
                x: Axis::linear("time in ps", -75.0, 75.0),
                y: Axis::linear("power in GW", 0.0, 30.0),
                legend: Some(SeriesLabelPosition::UpperLeft),
                missing: None,
                lines: vec![(before, INCOHERENT, "Incoherent")],
            },
            Panel {
                title: "behind the compressor".into(),
                x: Axis::linear("time in ps", -1.5, 1.5),
                y: Axis::linear("power in GW", 0.0, 3000.0),
                legend: Some(SeriesLabelPosition::UpperLeft),
                missing: None,
                lines: vec![
                    (behind, COHERENT, "Coherent"),
                    (from_peak(&limit), REFERENCE, "Fourier limit"),
                ],
            },
        ],
    )
}

/// A pulse of 1 mJ around 1053 nm with a spectral FWHM of 10 nm, sampled at `samples`
/// wavelengths, with the given GDD in ps² and TOD in ps³, as a source sends it out from one
/// position.
fn chirped_pulse(samples: usize, gdd: f64, tod: f64) -> ReporterResult<Rays> {
    let ps = Time::new::<picosecond>(1.0);
    beamlet(
        &Gaussian::new(
            (nanometer!(1025.0), nanometer!(1081.0)),
            samples,
            nanometer!(1053.0),
            nanometer!(10.0),
            1.0,
        )?,
        &SpectralPhase::new(gdd * ps * ps, tod * ps * ps * ps)?,
        joule!(0.001),
    )
}
/// The rays of a collimated source with a single position on the optical axis.
fn beamlet(spectrum: &Gaussian, phase: &SpectralPhase, energy: Energy) -> ReporterResult<Rays> {
    Ok(Rays::new_collimated_with_spectrum(
        &ContinuousSpectrum::new(spectrum.clone(), phase.clone()),
        &UniformDist::new(energy)?,
        &Hexapolar::new(millimeter!(1.0), 0)?,
    )?)
}
/// The temporal profile of the given rays by the given method.
///
/// # Errors
///
/// This function returns an error if the method gives no profile.
fn profile(method: ProfileMethod, rays: &Rays) -> ReporterResult<TimeProfile> {
    let result = method.profile(rays);
    result
        .profile
        .ok_or_else(|| OpossumError::Other(format!("{method} gives no profile")).into())
}
/// The report of a pulse monitor behind a Treacy compressor, its gratings 100 mm apart, the given
/// rays are sent through.
fn behind_compressor(rays: Rays) -> ReporterResult<NodeReport> {
    let alignment = nanometer!(1054.0);
    let mut scenery = NodeGroup::default();
    let source = scenery.add_node(SourcePort::default().with_alignment_wavelength(alignment)?)?;
    let gratings = scenery.add_node(treacy_compressor(alignment, millimeter!(100.0))?)?;
    let mut monitor = PulseMonitor::default();
    monitor.set_optic_shape(OpticShape::Open)?;
    let monitor = scenery.add_node(monitor)?;
    scenery.connect_nodes(source, "output_1", gratings, "input_1", millimeter!(400.0))?;
    scenery.connect_nodes(gratings, "output_1", monitor, "input_1", millimeter!(400.0))?;
    let mut config = RayTraceConfig::default();
    config.map_source(source, RayDataSource::Raw(rays).into());
    let mut document = OpmDocument::new(scenery);
    document.add_analyzer(AnalyzerType::RayTrace(config));
    document
        .analyze()?
        .iter()
        .flat_map(|report| report.node_reports())
        .find(|report| report.uuid() == monitor.simple().to_string())
        .cloned()
        .ok_or_else(|| OpossumError::Other("the monitor gave no report".into()).into())
}
/// The spectral phase that cancels the GDD and the TOD of the given pulse, which left its source
/// without a phase: the energy-weighted fit of τ = a + GDD·Δω + TOD/2·Δω² to its arrival times,
/// with Δω from the `reference` wavelength, and both values reversed.
fn opposite_phase(pulse: &PulseData, reference: Length) -> ReporterResult<SpectralPhase> {
    let ps = Time::new::<picosecond>(1.0);
    let c = speed_of_light_in_vacuum();
    // in 1/ps, which keeps the columns of the fit at similar sizes
    let delta_omega = |wavelength: Length| 2.0 * PI * ((c / wavelength - c / reference) * ps).value;
    let rows = pulse.samples.len();
    let weight = |row: usize| pulse.samples[row].energy.get::<joule_unit>().sqrt();
    let basis = MatrixXx3::from_fn(rows, |row, column| {
        let dw = delta_omega(pulse.samples[row].wavelength);
        weight(row) * [1.0, dw, dw * dw / 2.0][column]
    });
    let delays = DVector::from_fn(rows, |row, _| {
        weight(row) * pulse.samples[row].time.get::<picosecond>()
    });
    let fit = basis
        .svd(true, true)
        .solve(&delays, 1e-12)
        .map_err(|e| OpossumError::Other(format!("cannot fit the dispersion: {e}")))?;
    println!("compressor: GDD {:.4e} ps², TOD {:.4e} ps³", fit[1], fit[2]);
    Ok(SpectralPhase::new(
        -fit[1] * ps * ps,
        -fit[2] * ps * ps * ps,
    )?)
}
/// The points of the given profile as its display shows them: the time in ps, counted from the
/// arrival of the first ray at a monitor, or from the start of the source without one, and the
/// power in GW.
fn curve(profile: &TimeProfile) -> Curve {
    profile
        .displayed()
        .iter()
        .map(|(time, power)| {
            (
                (*time - profile.first_arrival).get::<picosecond>(),
                power.get::<gigawatt>(),
            )
        })
        .collect()
}
/// The given profile with its time counted from its highest point.
fn from_peak(curve: &Curve) -> Curve {
    let at = curve
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0.0, |(time, _)| *time);
    curve.iter().map(|(time, p)| (time - at, *p)).collect()
}
/// The highest power of the given profile.
fn peak(curve: &Curve) -> f64 {
    curve.iter().map(|(_, power)| *power).fold(0.0, f64::max)
}
/// The full width at half maximum of the given profile.
fn fwhm(curve: &Curve) -> f64 {
    full_width_at_half_maximum(curve).unwrap_or(f64::NAN)
}

/// A line of the given color and width.
const fn line(color: RGBAColor, width: u32) -> ShapeStyle {
    ShapeStyle {
        color,
        filled: false,
        stroke_width: width,
    }
}

impl Axis {
    /// A linear axis between two values.
    const fn linear(label: &'static str, from: f64, to: f64) -> Self {
        Self {
            label,
            from,
            to,
            log: false,
        }
    }
    /// A logarithmic axis between two positive values.
    const fn log(label: &'static str, from: f64, to: f64) -> Self {
        Self {
            label,
            from,
            to,
            log: true,
        }
    }
    /// This axis as Plotly describes it.
    fn interactive(&self) -> Value {
        let mut axis = json!({
            "title": { "text": self.label, "standoff": 8 },
            "range": [self.place(self.from), self.place(self.to)],
        });
        if self.log {
            axis["type"] = json!("log");
            // a tick at each power of ten, written out
            axis["dtick"] = json!(1);
            axis["exponentformat"] = json!("none");
            axis["separatethousands"] = json!(true);
        }
        axis
    }
    /// Where a value lies on this axis: itself, or its exponent on a logarithmic one.
    fn place(&self, value: f64) -> f64 {
        if self.log { value.log10() } else { value }
    }
    /// The label of a tick at a place on this axis, with as many decimals as `ticks` ticks over
    /// the axis need. Between the powers of ten of a logarithmic axis there is none.
    fn tick(&self, place: f64, ticks: usize) -> String {
        if self.log {
            return if (place - place.round()).abs() < 1e-6 {
                format!("{}", 10_f64.powi(place.round() as i32))
            } else {
                String::new()
            };
        }
        let step = (self.to - self.from) / ticks as f64;
        let decimals = (-step.log10()).ceil().clamp(0.0, 3.0) as usize;
        // no tick reads "-0"
        let shown = if place.abs() < 1e-9 { 0.0 } else { place };
        format!("{shown:.decimals$}")
    }
}

/// Draws the given panels, `columns` side by side, as `name`.svg and as an interactive figure,
/// which replaces the image in a browser.
fn draw(name: &str, columns: usize, panels: &[Panel]) -> ReporterResult<()> {
    draw_svg(name, columns, panels)?;
    write_plot(name, &interactive(columns, panels))
}
/// Writes a Plotly figure into `name`.json among the interactive figures of the handbook.
fn write_plot(name: &str, figure: &Value) -> ReporterResult<()> {
    fs::create_dir_all(PLOTS)?;
    fs::write(format!("{PLOTS}{name}.json"), format!("{figure}\n"))?;
    Ok(())
}
/// The given value with `decimals` digits behind its first one, to keep a figure small.
fn rounded(value: f64, decimals: usize) -> f64 {
    format!("{value:.decimals$e}").parse().unwrap_or(value)
}
/// A Plotly line of the given style. The reference gets no color: the book draws it in that of its
/// text, as it would vanish on a dark theme.
fn plotly_line(style: &ShapeStyle) -> Value {
    let mut line = json!({ "width": style.stroke_width, "simplify": false });
    if style.color != REFERENCE.color {
        let RGBAColor(r, g, b, _) = style.color;
        line["color"] = json!(format!("rgb({r},{g},{b})"));
    }
    line
}
/// The given panels, `columns` side by side, as a Plotly figure. Lines of one name share their
/// entry in the legend, and panels below each other their x axis.
fn interactive(columns: usize, panels: &[Panel]) -> Value {
    let rows = panels.len().div_ceil(columns);
    let (mut traces, mut shapes, mut annotations) = (Vec::new(), Vec::new(), Vec::new());
    let mut named = Vec::new();
    let mut layout = json!({
        "height": if rows == 1 { 420 } else { 320 * rows },
        "margin": { "l": 70, "r": 20, "t": 80, "b": 55 },
        "legend": { "orientation": "h", "x": 0.0, "yanchor": "bottom", "y": 1.0 + 0.11 / rows as f64 },
        // a point for the decimals, a space for the thousands
        "separators": ". ",
        "grid": {
            "rows": rows,
            "columns": columns,
            "pattern": "independent",
            "xgap": 0.22,
            "ygap": 0.35,
        },
    });
    for (index, panel) in panels.iter().enumerate() {
        // Plotly calls its axes x, x2, x3, ...
        let number = if index == 0 {
            String::new()
        } else {
            (index + 1).to_string()
        };
        let (x, y) = (format!("x{number}"), format!("y{number}"));
        layout[format!("xaxis{number}")] = panel.x.interactive();
        layout[format!("yaxis{number}")] = panel.y.interactive();
        if columns == 1 && index > 0 {
            layout[format!("xaxis{number}")]["matches"] = json!("x");
        }
        annotations.push(json!({
            "text": panel.title, "showarrow": false, "font": { "size": 14 }, "yshift": 3,
            "xref": format!("{x} domain"), "x": 0.5,
            "yref": format!("{y} domain"), "y": 1.0, "yanchor": "bottom",
        }));
        if let Some((from, to, text)) = panel.missing {
            shapes.push(json!({
                "type": "rect", "layer": "below", "line": { "width": 0 },
                "fillcolor": "rgba(128,128,128,0.2)",
                "xref": x, "x0": from, "x1": to,
                "yref": format!("{y} domain"), "y0": 0, "y1": 1,
            }));
            annotations.push(json!({
                "text": text.replace(": ", ":<br>"), "showarrow": false,
                "xref": x, "x": f64::midpoint(panel.x.place(from), panel.x.place(to)),
                "yref": format!("{y} domain"), "y": 0.58,
            }));
        }
        for (points, style, name) in &panel.lines {
            let shown: Vec<_> = points
                .iter()
                .filter(|(at, _)| (panel.x.from..=panel.x.to).contains(at))
                .collect();
            let shown: Vec<_> = shown.iter().step_by(shown.len() / 300 + 1).collect();
            let first = !name.is_empty() && !named.contains(name);
            named.push(*name);
            traces.push(json!({
                "type": "scatter", "mode": "lines",
                "x": shown.iter().map(|p| rounded(p.0, 4)).collect::<Vec<_>>(),
                "y": shown.iter().map(|p| rounded(p.1, 4)).collect::<Vec<_>>(),
                "xaxis": x, "yaxis": y,
                "name": name, "legendgroup": name, "showlegend": first,
                "line": plotly_line(style),
            }));
        }
    }
    layout["shapes"] = json!(shapes);
    layout["annotations"] = json!(annotations);
    json!({ "data": traces, "layout": layout })
}

/// Draws the given panels, `columns` side by side, into `name`.svg among the images of the
/// handbook. A line is cut off at the sides of its panel and runs along the top where it leaves it.
fn draw_svg(name: &str, columns: usize, panels: &[Panel]) -> ReporterResult<()> {
    let plot_error = |e: &dyn Display| ReporterError::Plot(format!("{name}: {e}"));
    let rows = panels.len().div_ceil(columns);
    let size = (
        if columns == 1 {
            720
        } else {
            480 * columns as u32
        },
        330 * rows as u32,
    );
    let path = format!("{IMAGES}{name}.svg");
    let root = SVGBackend::new(&path, size).into_drawing_area();
    root.fill(&WHITE).map_err(|e| plot_error(&e))?;
    for (area, panel) in root.split_evenly((rows, columns)).iter().zip(panels) {
        let (x, y) = (&panel.x, &panel.y);
        let mut chart = ChartBuilder::on(area);
        chart.margin(12).x_label_area_size(48).y_label_area_size(68);
        if !panel.title.is_empty() {
            chart.caption(&panel.title, ("sans-serif", 19));
        }
        let mut chart = chart
            .build_cartesian_2d(
                x.place(x.from)..x.place(x.to),
                y.place(y.from)..y.place(y.to),
            )
            .map_err(|e| plot_error(&e))?;
        chart
            .configure_mesh()
            .x_labels(6)
            .y_labels(6)
            .max_light_lines(0)
            .x_label_formatter(&|place| x.tick(*place, 6))
            .y_label_formatter(&|place| y.tick(*place, 6))
            .x_desc(x.label)
            .y_desc(y.label)
            .label_style(("sans-serif", 16))
            .axis_desc_style(("sans-serif", 17))
            .draw()
            .map_err(|e| plot_error(&e))?;
        if let Some((from, to, text)) = panel.missing {
            let (from, to) = (x.place(from), x.place(to));
            let (bottom, top) = (y.place(y.from), y.place(y.to));
            // a little above the middle, clear of the grid lines
            let at = (
                f64::midpoint(from, to),
                0.58_f64.mul_add(top - bottom, bottom),
            );
            let centered = Pos::new(HPos::Center, VPos::Center);
            chart
                .draw_series([Rectangle::new(
                    [(from, bottom), (to, top)],
                    BLACK.mix(0.08).filled(),
                )])
                .map_err(|e| plot_error(&e))?;
            chart
                .draw_series([Text::new(
                    text,
                    at,
                    ("sans-serif", 16).into_font().color(&BLACK).pos(centered),
                )])
                .map_err(|e| plot_error(&e))?;
        }
        for (points, style, label) in &panel.lines {
            let shown = points
                .iter()
                .filter(|(at, _)| (x.from..=x.to).contains(at))
                .map(|(at, value)| (x.place(*at), y.place(value.clamp(y.from, y.to))));
            let style = *style;
            chart
                .draw_series(LineSeries::new(shown, style))
                .map_err(|e| plot_error(&e))?
                .label(*label)
                .legend(move |(x, y)| PathElement::new(vec![(x, y), (x + 22, y)], style));
        }
        if let Some(position) = &panel.legend {
            chart
                .configure_series_labels()
                .position(position.clone())
                .legend_area_size(28)
                .background_style(WHITE.mix(0.85))
                .border_style(BLACK.mix(0.3))
                .label_font(("sans-serif", 16))
                .draw()
                .map_err(|e| plot_error(&e))?;
        }
    }
    root.present().map_err(|e| plot_error(&e))
}
