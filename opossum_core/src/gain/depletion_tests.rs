//! Tests of how the rays of a pass deplete the medium of a spectral gain.
//!
//! Most of them send rays through a block of 1 cm² cross section on a grid of one cell across, so
//! an energy in J is a fluence in J/cm² and the closed forms of Frantz and Nodvik apply. Those hold
//! for any profile along the ray, as only `∫N₂ dz` counts, so the cells along the ray add no error.
use super::{
    GainModel, Inversion, InversionLevel, MappedQuantity, PassWarning, Population, PumpConfig,
    PumpSource, SpectralGain,
    inversion_field::cells,
    spectral::test::{LIFETIME, block, flat, medium, table},
};
use crate::{
    absorption::absorption_model::AbsorptionModel,
    analyzers::{AnalyzerType, RayTraceConfig, raytrace::AnalysisRayTrace},
    apertures::{Bore, CircleShape, Outline, RectangleShape},
    core_optics::{
        OpticNode,
        node_attr::{HasNodeAttr, NodePositioning},
    },
    degree,
    error::OpmResult,
    gain::{
        AnalyticPump, Extraction, LambertBeerProfile, LongitudinalProfile, PassSummary,
        PumpDirection, PumpScenario, TransversalProfile,
    },
    geometry::{Extruded, Face, GeometryKind, SurfaceShape, body::Body},
    joule,
    light::{LightData, LightResult, Ray, Rays, SourceSample, SurfaceOutcome},
    material::Material,
    millimeter, nanometer,
    nodes::{Lens, round_collimated_ray_builder, test_helper::helper::mach_zehnder},
    opm_document::OpmDocument,
    percent,
    properties::Proptype,
    reciprocal_centimeter,
    reporting::{
        node_report::NodeReport,
        report_note::{ReportLevel, ReportNote},
    },
    utils::{
        geom_transformation::Isometry, physical_constants::photon_energy,
        super_gaussian::SuperGaussianShape,
    },
};
use approx::{assert_abs_diff_eq, assert_relative_eq, relative_eq};
use nalgebra::Vector3;
use std::f64::consts::PI;
use uom::si::{
    energy::joule,
    f64::{Energy, Length, LinearNumberDensity, Time},
    linear_number_density::per_meter,
    time::picosecond,
    volume::cubic_centimeter,
};
use uuid::Uuid;

/// The emission cross section of the test medium in cm², without reabsorption.
const SIGMA_E: f64 = 3e-19;
/// The dopant density of the test medium in cm⁻³.
const DOPANTS: f64 = 3e19;

/// A spectral gain of the given small-signal gain along the axis at 800 nm, on one cell across and
/// eight along the axis.
fn amplifier(gain: f64) -> OpmResult<SpectralGain> {
    SpectralGain::new(
        InversionLevel::AxialGain(gain),
        Some(nanometer!(800.0)),
        (1, 1, 8),
    )
}
/// The block of the given material, prepared for the model and the pump.
fn prepared(model: &SpectralGain, pump: PumpSource, material: Material) -> OpmResult<Extruded> {
    let mut body = block(material)?;
    let inversion = model.build_inversion(&body, &PumpConfig::new(GainModel::None, pump))?;
    *body.inversion_mut() = inversion;
    Ok(body)
}
/// A ray of 800 nm along the axis with the given energy in J, which enters the block at the given
/// time in ps, `x` mm beside the axis.
fn arriving(energy: f64, time: f64, x: f64) -> OpmResult<Ray> {
    arriving_at(800.0, energy, time, x)
}
/// The ray of [`arriving`] at the given wavelength in nm.
fn arriving_at(nm: f64, energy: f64, time: f64, x: f64) -> OpmResult<Ray> {
    let mut ray = Ray::new(
        millimeter!(x, 0.0, 0.0),
        Vector3::z(),
        nanometer!(nm),
        Energy::new::<joule>(energy),
    )?;
    let sample = SourceSample::new(Uuid::new_v4(), 0, 0)?;
    ray.set_start(Time::new::<picosecond>(time), Length::default(), sample);
    Ok(ray)
}
/// Sends the rays through the medium in one pass and returns their energies behind it in J, in the
/// order the rays were given.
fn pass(model: &SpectralGain, body: &mut Extruded, rays: Vec<Ray>) -> OpmResult<Vec<f64>> {
    let mut bundle = [Rays::from(rays)];
    let body: &mut dyn Body = body;
    body.propagate_inside(Some(model), &mut bundle, true)?;
    Ok(bundle[0]
        .iter()
        .map(|ray| ray.energy().get::<joule>())
        .collect())
}
/// The fluence in J/cm² behind a medium of the small-signal gain `gain` that light of the fluence
/// `fluence` leaves, after Frantz and Nodvik: `F_sat·ln(1 + G₀·(exp(F_in/F_sat) − 1))`, with
/// `F_sat = hν/(σ_e + σ_a)` for the sum `sigma` of the cross sections in cm².
fn frantz_nodvik(fluence: f64, gain: f64, sigma: f64) -> f64 {
    let saturation = photon_energy(nanometer!(800.0)).get::<joule>() / sigma;
    saturation * (gain * (fluence / saturation).exp_m1()).ln_1p()
}
/// The share of excited ions in each cell of the medium.
fn excited(body: &Extruded) -> Vec<f64> {
    let population = body.inversion().and_then(Inversion::as_population);
    let Some(Population { left, .. }) = population else {
        panic!("the medium holds no populations");
    };
    cells(left.dimensions())
        .filter_map(|cell| left.population(cell))
        .collect()
}
/// The number of excited ions in the medium.
fn excited_ions(body: &Extruded) -> f64 {
    let population = body.inversion().and_then(Inversion::as_population);
    let Some(Population { left, .. }) = population else {
        panic!("the medium holds no populations");
    };
    DOPANTS * left.volume_integral().get::<cubic_centimeter>()
}
/// What the passes through the medium did so far.
fn summaries(body: &Extruded) -> Vec<PassSummary> {
    let population = body.inversion().and_then(Inversion::as_population);
    let Some(Population { passes, .. }) = population else {
        panic!("the medium holds no populations");
    };
    passes.iter().map(|pass| pass.summary).collect()
}
/// The medium without reabsorption, with the given absorption of its host.
fn absorbing(absorption: AbsorptionModel) -> OpmResult<Material> {
    let mut material = flat(SIGMA_E, 0.0, DOPANTS)?;
    material.optical.absorption = absorption;
    Ok(material)
}
/// A pump that decays along the axis with 2 /cm.
fn decaying_pump() -> OpmResult<PumpSource> {
    Ok(PumpSource::Analytic(AnalyticPump::new(
        TransversalProfile::Flat,
        LongitudinalProfile::LambertBeer(LambertBeerProfile::new(
            reciprocal_centimeter!(2.0),
            PumpDirection::Forward,
        )?),
    )))
}

/// A strong pulse extracts what Frantz and Nodvik derive, whether the medium is pumped evenly or
/// from one end, and also where the dopant reabsorbs.
///
/// At a fluence step of 0.01 the error stays below 0.5 %. Phase 0 of the plan found an error of
/// about 0.2 divided by the number of slices for this fluence and gain, here some hundred.
#[test]
fn a_strong_pulse_extracts_what_frantz_and_nodvik_derive() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    for (pump, sigma_a) in [
        (PumpSource::Const, 0.0),
        (decaying_pump()?, 0.0),
        (PumpSource::Const, 2e-20),
    ] {
        let mut body = prepared(&model, pump, flat(SIGMA_E, sigma_a, DOPANTS)?)?;
        let leaving = pass(&model, &mut body, vec![arriving(0.3, 0.0, 0.0)?])?;
        let exact = frantz_nodvik(0.3, 5.0, SIGMA_E + sigma_a);
        assert_relative_eq!(leaving[0], exact, max_relative = 5e-3);
    }
    Ok(())
}
/// What arrives first gains more, whatever the order the rays are given in: the first 0.1 J leave as
/// they would alone, the next 0.2 J with the rest of what 0.3 J extract. The error is that of the
/// fluence step, below 0.5 %.
#[test]
fn what_arrives_later_finds_less_gain() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let rays = vec![arriving(0.2, 10.0, 0.0)?, arriving(0.1, 0.0, 0.0)?];
    let leaving = pass(&model, &mut body, rays)?;
    let first = frantz_nodvik(0.1, 5.0, SIGMA_E);
    assert_relative_eq!(leaving[1], first, max_relative = 5e-3);
    assert_relative_eq!(
        leaving[0],
        frantz_nodvik(0.3, 5.0, SIGMA_E) - first,
        max_relative = 5e-3
    );
    Ok(())
}
/// The next pass finds what the last one left: 0.1 J and then 0.2 J in passes of their own leave
/// the medium as together in one pass.
#[test]
fn the_next_pass_finds_what_the_last_one_left() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let first = pass(&model, &mut body, vec![arriving(0.1, 0.0, 0.0)?])?[0];
    let second = pass(&model, &mut body, vec![arriving(0.2, 0.0, 0.0)?])?[0];
    assert_relative_eq!(
        first + second,
        frantz_nodvik(0.3, 5.0, SIGMA_E),
        max_relative = 5e-3
    );
    assert!(second / 0.2 < first / 0.1, "{first} J, then {second} J");
    Ok(())
}
/// Until the next light arrives the excited ions decay, and then they absorb again: after the time
/// `Δt`, weak light finds the exponent `(ln G₀ + σ_a·N·L)·exp(−Δt/τ_f) − σ_a·N·L`, whether it comes in
/// a pass of its own or in one with the light before. The first light finds the inversion of the
/// pump, however late it arrives.
///
/// The light of 10⁻¹⁴ J changes the exponent by less than 10⁻¹³ in all pulses together, and it is 0.2
/// at least: 10⁻¹².
#[test]
fn the_inversion_decays_until_the_next_light() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    for (pump, sigma_a, gain) in media()? {
        let absorption = sigma_a * DOPANTS;
        for pulses_per_pass in [1, 3] {
            let mut body = prepared(&model, pump, flat(SIGMA_E, sigma_a, DOPANTS)?)?;
            for waited in [0.0, 0.3, 1.0].chunks(pulses_per_pass) {
                let rays = waited
                    .iter()
                    .map(|waited| arriving(1e-14, (5.0 + waited) * LIFETIME, 0.0))
                    .collect::<OpmResult<Vec<_>>>()?;
                for (waited, leaving) in waited.iter().zip(pass(&model, &mut body, rays)?) {
                    assert_relative_eq!(
                        (leaving / 1e-14).ln(),
                        (gain.ln() + absorption) * f64::exp(-waited) - absorption,
                        max_relative = 1e-12
                    );
                }
            }
        }
    }
    Ok(())
}
/// The decay goes on from the latest light. Light that arrives with it, or in a pass computed after
/// it but earlier, finds the medium as that light left it, and a pass without light changes nothing.
/// Tolerance as in [`the_inversion_decays_until_the_next_light`].
#[test]
fn the_inversion_decays_from_the_latest_light_on() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    for (arrives, waited) in [(2.0, 0.0), (2.0, 0.0), (1.0, 0.0), (2.5, 0.5)] {
        let light = arriving(1e-14, arrives * LIFETIME, 0.0)?;
        let leaving = pass(&model, &mut body, vec![light])?[0];
        assert_relative_eq!(
            (leaving / 1e-14).ln(),
            5.0_f64.ln() * f64::exp(-waited),
            max_relative = 1e-12
        );
        pass(&model, &mut body, Vec::new())?;
    }
    Ok(())
}
/// Strong light bleaches an unpumped medium, which absorbs exp(−3) of weak light: Frantz and Nodvik
/// hold there too. It excites no more ions than transparency needs, σ_a/(σ_e + σ_a) = 1/4, and
/// comes close to it: after ten saturation fluences the rest is below e⁻¹⁰/(1 + …) of a few percent.
#[test]
fn strong_light_bleaches_an_unpumped_medium() -> OpmResult<()> {
    let sigma_a = SIGMA_E / 3.0;
    let model = amplifier(1.0)?;
    let mut body = prepared(
        &model,
        PumpSource::Unpumped,
        flat(SIGMA_E, sigma_a, DOPANTS)?,
    )?;
    assert!(excited(&body).iter().all(|share| *share == 0.0));
    let energy = 10.0 * photon_energy(nanometer!(800.0)).get::<joule>() / (SIGMA_E + sigma_a);
    let leaving = pass(&model, &mut body, vec![arriving(energy, 0.0, 0.0)?])?;
    let weak_light = (-sigma_a * DOPANTS).exp();
    assert_relative_eq!(
        leaving[0],
        frantz_nodvik(energy, weak_light, SIGMA_E + sigma_a),
        max_relative = 5e-3
    );
    for share in excited(&body) {
        assert!((0.24..=0.25).contains(&share), "{share}");
    }
    Ok(())
}
/// The extracted energy errs in proportion to the fluence step: half the step, half the error. The
/// next order of the step and the last slice, which is not filled, change the ratio by some
/// percent: 1.9 to 2.1.
#[test]
fn half_the_fluence_step_halves_the_error() -> OpmResult<()> {
    let exact = frantz_nodvik(0.3, 5.0, SIGMA_E);
    let error = |step: f64| -> OpmResult<f64> {
        let model = amplifier(5.0)?.with_fluence_step(step)?;
        let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
        Ok(pass(&model, &mut body, vec![arriving(0.3, 0.0, 0.0)?])?[0] - exact)
    };
    let ratio = error(0.01)? / error(0.005)?;
    assert!((1.9..2.1).contains(&ratio), "{ratio}");
    Ok(())
}
/// Light too weak to deplete the medium gains G₀. A pulse of 10⁻⁹ J/cm² lowers the gain by the share
/// (G₀ − 1)·F_in/(2·F_sat) ≈ 2·10⁻⁹: 10⁻⁸.
#[test]
fn weak_light_gains_the_small_signal_gain() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let leaving = pass(&model, &mut body, vec![arriving(1e-9, 0.0, 0.0)?])?;
    assert_relative_eq!(leaving[0] / 1e-9, 5.0, max_relative = 1e-8);
    Ok(())
}
/// With the depletion turned off, light of any energy gains G₀ and leaves the medium as it was, bit
/// for bit. The factor is a product of eight cells: 10⁻¹².
#[test]
fn without_depletion_strong_light_gains_the_small_signal_gain() -> OpmResult<()> {
    let model = amplifier(5.0)?.with_depletion(false);
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let before = excited(&body);
    let rays = vec![arriving(100.0, 0.0, 0.0)?, arriving(1.0, 10.0, 0.0)?];
    let leaving = pass(&model, &mut body, rays)?;
    assert_relative_eq!(leaving[0], 500.0, max_relative = 1e-12);
    assert_relative_eq!(leaving[1], 5.0, max_relative = 1e-12);
    assert_eq!(excited(&body), before);
    Ok(())
}
/// For light of one wavelength the extracted energy depends on the fluence alone: a pulse in five
/// uneven parts extracts what the same energy at one moment does.
///
/// Both fill the same slices, so the results differ by the rounding of some hundred sums: 10⁻¹².
#[test]
fn the_shape_of_a_pulse_does_not_change_what_it_extracts() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let extracted = |parts: &[f64]| -> OpmResult<f64> {
        let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
        let rays = (0_u8..)
            .zip(parts)
            .map(|(i, energy)| arriving(*energy, f64::from(i), 0.0))
            .collect::<OpmResult<Vec<_>>>()?;
        Ok(pass(&model, &mut body, rays)?.iter().sum())
    };
    assert_relative_eq!(
        extracted(&[0.3])?,
        extracted(&[0.01, 0.07, 0.12, 0.002, 0.098])?,
        max_relative = 1e-12
    );
    Ok(())
}
/// Every photon the light gains is an ion the medium loses, for two wavelengths and with
/// reabsorption. The bound of the plan is 10⁻¹⁰; the sums over some hundred slices round far below.
#[test]
fn every_photon_gained_is_an_ion_lost() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 2e-20, DOPANTS)?)?;
    let before = excited_ions(&body);
    let infrared = Ray::new(
        millimeter!(0.0, 0.0, 0.0),
        Vector3::z(),
        nanometer!(900.0),
        Energy::new::<joule>(0.2),
    )?;
    let leaving = pass(&model, &mut body, vec![arriving(0.3, 0.0, 0.0)?, infrared])?;
    let photon = |nm: f64| photon_energy(nanometer!(nm)).get::<joule>();
    let gained = (leaving[0] - 0.3) / photon(800.0) + (leaving[1] - 0.2) / photon(900.0);
    assert_relative_eq!(gained, before - excited_ions(&body), max_relative = 1e-10);
    Ok(())
}
/// What the host absorbs is not taken from the ions. With the gain `g` and the absorption `α` the
/// same everywhere, light too weak for more than one slice extracts `g·∫E ds`, which is
/// `g·E·(exp((g − α)·L) − 1)/(g − α)`. The change of the ions is 10⁻³ of their number, so its
/// rounding is about 10⁻¹³: 10⁻¹⁰.
#[test]
fn the_host_absorbs_without_exciting_ions() -> OpmResult<()> {
    let host = LinearNumberDensity::new::<per_meter>(50.0);
    let model = amplifier(5.0)?;
    let mut body = prepared(
        &model,
        PumpSource::Const,
        absorbing(AbsorptionModel::new_lambert_beer_constant(host)?)?,
    )?;
    let before = excited_ions(&body);
    let leaving = pass(&model, &mut body, vec![arriving(1e-3, 0.0, 0.0)?])?[0];
    // per cm, over a length of 1 cm
    let (gain, net) = (5.0_f64.ln(), 5.0_f64.ln() - 0.5);
    assert_relative_eq!(leaving, 1e-3 * net.exp(), max_relative = 1e-12);
    let extracted = gain * 1e-3 * net.exp_m1() / net;
    assert_relative_eq!(
        (before - excited_ions(&body)) * photon_energy(nanometer!(800.0)).get::<joule>(),
        extracted,
        max_relative = 1e-10
    );
    // The summary sums over eight cells, and its gain leaves the host out.
    let summary = summaries(&body)[0];
    assert_relative_eq!(
        summary.extracted.get::<joule>(),
        extracted,
        max_relative = 1e-12
    );
    assert_relative_eq!(
        summary.small_signal_gain.unwrap(),
        5.0,
        max_relative = 1e-12
    );
    Ok(())
}
/// The summary of a pass agrees with what goes in and comes out, and that of the next pass follows
/// from it: with the energy `E` a pulse extracts over 1 cm², `ln G₀` falls by `E/F_sat` and the stored
/// energy by `E`. That holds at any fluence step, as every photon counts. The medium reabsorbs, and
/// all light has the reference wavelength. The sums over some hundred slices round to 10⁻¹².
///
/// From one pulse to the next, within a pass and between two, the share `exp(−Δt/τ_f)` of the excited
/// ions is left. It multiplies the stored energy and `ln G₀ + σ_a·N·L`. A pass states the `G₀` its
/// first pulse finds and the energy its last one leaves.
///
/// A ghost, which leaves the medium as it is, is not among the passes.
#[test]
fn the_summary_of_a_pass_follows_from_the_last_one() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 2e-20, DOPANTS)?)?;
    let saturation = saturation_fluence(SIGMA_E + 2e-20);
    let photon = photon_energy(nanometer!(800.0)).get::<joule>();
    let absorption = 2e-20 * DOPANTS;
    let mut stored = photon * excited_ions(&body);
    let mut exponent = 5.0_f64.ln() + absorption;
    // The energy of each pulse and when it arrives, in lifetimes.
    let passes = [[(0.1, 0.0), (0.2, 0.1)], [(0.15, 0.3), (0.05, 0.4)]];
    let mut latest = 0.0;
    for (number, pulses) in passes.iter().enumerate() {
        let rays = pulses
            .iter()
            .map(|(energy, time)| arriving(*energy, time * LIFETIME, 0.0))
            .collect::<OpmResult<Vec<_>>>()?;
        let leaving = pass(&model, &mut body, rays)?;
        let gain = (exponent * f64::exp(latest - pulses[0].1) - absorption).exp();
        for ((entering, time), leaving) in pulses.iter().zip(&leaving) {
            let left = f64::exp(latest - time);
            exponent = exponent * left - (leaving - entering) / saturation;
            stored = stored * left - (leaving - entering);
            latest = *time;
        }
        let entering: f64 = pulses.iter().map(|(energy, _)| energy).sum();
        let leaving: f64 = leaving.iter().sum();
        let summary = summaries(&body)[number];
        for (value, expected) in [
            (summary.energy_in.get::<joule>(), entering),
            (summary.energy_out.get::<joule>(), leaving),
            (summary.gain().unwrap(), leaving / entering),
            (summary.extracted.get::<joule>(), leaving - entering),
            (summary.small_signal_gain.unwrap(), gain),
            (summary.stored_energy_left.get::<joule>(), stored),
        ] {
            assert_relative_eq!(value, expected, max_relative = 1e-12);
        }
    }
    let ghost: &mut dyn Body = &mut body;
    ghost.propagate_inside(
        Some(&model),
        &mut [Rays::from(vec![arriving(0.1, 0.0, 0.0)?])],
        false,
    )?;
    assert_eq!(summaries(&body).len(), 2);
    Ok(())
}
/// With the depletion turned off, the passes are summarized as well, so that the two can be
/// compared: each finds G₀ and leaves the stored energy as it was, also a lifetime of the excited
/// ions later. A product of eight cells: 10⁻¹².
#[test]
fn passes_without_depletion_are_summarized_too() -> OpmResult<()> {
    let model = amplifier(5.0)?.with_depletion(false);
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let stored = photon_energy(nanometer!(800.0)).get::<joule>() * excited_ions(&body);
    for time in [0.0, LIFETIME] {
        pass(&model, &mut body, vec![arriving(1.0, time, 0.0)?])?;
    }
    let summaries = summaries(&body);
    assert_eq!(summaries.len(), 2);
    for summary in summaries {
        for (value, expected) in [
            (summary.energy_out.get::<joule>(), 5.0),
            (summary.extracted.get::<joule>(), 4.0),
            (summary.small_signal_gain.unwrap(), 5.0),
            (summary.stored_energy_left.get::<joule>(), stored),
        ] {
            assert_relative_eq!(value, expected, max_relative = 1e-12);
        }
    }
    Ok(())
}
/// The small-signal gain of a pass is that of the line its light runs along: a weak ray gains just
/// that, wherever and in whatever direction it crosses a moved and tilted medium with a pump spot
/// that decays along the axis. The rays gain between 1 and 5, so the test tells the lines apart.
///
/// A ray of 10⁻¹² J in a cell of 1.25 mm × 1.25 mm lowers its gain by a share of some 10⁻¹⁰: 10⁻⁹.
#[test]
fn a_weak_ray_gains_the_small_signal_gain_of_its_line() -> OpmResult<()> {
    let pump = PumpSource::Analytic(AnalyticPump::new(
        TransversalProfile::SuperGaussian(SuperGaussianShape::new(
            millimeter!(1.0, 0.0),
            millimeter!(2.0, 1.5),
            1.0,
            degree!(0.0),
            false,
        )?),
        LongitudinalProfile::LambertBeer(LambertBeerProfile::new(
            reciprocal_centimeter!(2.0),
            PumpDirection::Forward,
        )?),
    ));
    let model = SpectralGain::new(
        InversionLevel::AxialGain(5.0),
        Some(nanometer!(800.0)),
        (8, 8, 8),
    )?;
    let mut body = prepared(&model, pump, flat(SIGMA_E, 2e-20, DOPANTS)?)?;
    let placement = Isometry::new(millimeter!(20.0, -5.0, 100.0), degree!(15.0, -10.0, 30.0))?;
    body.move_by(&placement);
    let mut gains = Vec::new();
    for (start, direction) in [
        (millimeter!(0.1, 0.1, 0.0), Vector3::z()),
        (millimeter!(3.1, 1.1, 0.0), Vector3::z()),
        (millimeter!(-2.0, 0.3, 0.0), Vector3::new(0.3, 0.1, 1.0)),
        (millimeter!(1.0, -1.1, 10.0), Vector3::new(-0.1, 0.2, -1.0)),
    ] {
        let ray = Ray::new(
            placement.transform_point(&start),
            placement.transform_vector_f64(&direction),
            nanometer!(800.0),
            Energy::new::<joule>(1e-12),
        )?;
        let gain = pass(&model, &mut body, vec![ray])?[0] / 1e-12;
        let summary = *summaries(&body).last().unwrap();
        assert_relative_eq!(
            summary.small_signal_gain.unwrap(),
            gain,
            max_relative = 1e-9
        );
        gains.push(gain);
    }
    for (i, gain) in gains.iter().enumerate() {
        assert!((1.0..5.5).contains(gain), "{gains:?}");
        for other in &gains[i + 1..] {
            assert!((gain / other - 1.0).abs() > 0.01, "{gains:?}");
        }
    }
    Ok(())
}
/// Light around the bore of a medium has its center where there is no medium, so the pass has
/// energies but no small-signal gain. A pass without light has neither gain and changes nothing.
#[test]
fn a_pass_may_have_no_small_signal_gain() -> OpmResult<()> {
    let bore = Bore::new(
        CircleShape::new(millimeter!(2.0))?,
        millimeter!(0.0, 0.0),
        degree!(0.0),
    );
    let mut body = Extruded::new(
        Isometry::identity(),
        Face::new(SurfaceShape::Plane, Isometry::identity()),
        Face::new(
            SurfaceShape::Plane,
            Isometry::new_along_z(millimeter!(10.0))?,
        ),
        Outline::new(
            RectangleShape::new(millimeter!(10.0), millimeter!(10.0))?,
            Some(bore),
        )?,
        flat(SIGMA_E, 0.0, DOPANTS)?,
    )?;
    let level = InversionLevel::StoredEnergy {
        energy: Energy::new::<joule>(0.5),
    };
    let model = SpectralGain::new(level, Some(nanometer!(800.0)), (8, 8, 8))?;
    let config = PumpConfig::new(GainModel::None, PumpSource::Const);
    let inversion = model.build_inversion(&body, &config)?;
    *body.inversion_mut() = inversion;
    let ring = vec![arriving(1e-3, 0.0, -4.0)?, arriving(1e-3, 0.0, 4.0)?];
    pass(&model, &mut body, ring)?;
    pass(&model, &mut body, Vec::new())?;
    let summaries = summaries(&body);
    let [around, dark] = summaries[..] else {
        panic!("expected two passes: {summaries:?}");
    };
    assert_eq!(around.small_signal_gain, None);
    assert!(around.gain().unwrap() > 1.0, "{around:?}");
    assert!(around.reliability.is_some(), "{around:?}");
    assert_eq!((dark.small_signal_gain, dark.gain()), (None, None));
    assert_eq!(dark.reliability, None);
    assert_eq!(dark.energy_out.value, 0.0);
    assert_eq!(dark.stored_energy_left, around.stored_energy_left);
    Ok(())
}
/// Absorption acts where the light is, cell by cell: strong light leaves with more than if the host
/// absorbed all of it behind the medium, and with less than if it did so in front of it, where the
/// medium would be depleted less. The bounds lie 13 % apart, the error of the step is 0.5 %.
#[test]
fn the_host_absorbs_along_the_way() -> OpmResult<()> {
    let host = LinearNumberDensity::new::<per_meter>(50.0);
    let model = amplifier(5.0)?;
    let mut body = prepared(
        &model,
        PumpSource::Const,
        absorbing(AbsorptionModel::new_lambert_beer_constant(host)?)?,
    )?;
    let leaving = pass(&model, &mut body, vec![arriving(0.3, 0.0, 0.0)?])?[0];
    let transmittance = (-0.5_f64).exp();
    let behind = transmittance * frantz_nodvik(0.3, 5.0, SIGMA_E);
    let in_front = frantz_nodvik(transmittance * 0.3, 5.0, SIGMA_E);
    assert!(
        behind * 1.01 < leaving && leaving < in_front * 0.99,
        "{behind} J < {leaving} J < {in_front} J"
    );
    Ok(())
}
/// A fixed attenuation takes its factor over the whole path, and an opaque host lets nothing pass
/// and extracts nothing.
#[test]
fn a_fixed_attenuation_acts_with_the_spectral_gain() -> OpmResult<()> {
    let host = |factor| absorbing(AbsorptionModel::new_constant_attenuation(factor)?);
    let frozen = amplifier(5.0)?.with_depletion(false);
    let mut body = prepared(&frozen, PumpSource::Const, host(0.8)?)?;
    let leaving = pass(&frozen, &mut body, vec![arriving(1.0, 0.0, 0.0)?])?;
    assert_relative_eq!(leaving[0], 4.0, max_relative = 1e-12);

    let model = amplifier(5.0)?;
    let mut opaque = prepared(&model, PumpSource::Const, host(0.0)?)?;
    let before = excited(&opaque);
    let leaving = pass(&model, &mut opaque, vec![arriving(1.0, 0.0, 0.0)?])?;
    assert_eq!(leaving[0], 0.0);
    assert_eq!(excited(&opaque), before);
    assert_eq!(summaries(&opaque)[0].extracted.value, 0.0);
    Ok(())
}
/// The result does not depend, bit for bit, on the order the rays are given in, on the random
/// numbers that name their bundles, or on the number of threads. Ten rays arrive at the same time,
/// several of them in one cell, so a sum in another order would round differently.
#[test]
fn the_order_of_the_rays_and_the_threads_do_not_change_the_result() -> OpmResult<()> {
    let model = SpectralGain::new(
        InversionLevel::AxialGain(5.0),
        Some(nanometer!(800.0)),
        (2, 1, 8),
    )?;
    let run = |threads: usize, turned_by: usize| -> OpmResult<(Vec<f64>, Vec<f64>)> {
        let mut body = prepared(&model, decaying_pump()?, flat(SIGMA_E, 2e-20, DOPANTS)?)?;
        let mut rays = Vec::new();
        let mut energy = 0.01;
        for x in [-3.0, -1.0, 0.7, 2.0, 3.3] {
            for time in [0.0, 0.0, 0.3, 1.1] {
                rays.push(arriving(energy, time, x)?);
                energy += 0.0031;
            }
        }
        rays.rotate_left(turned_by);
        let mut leaving = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| pass(&model, &mut body, rays))?;
        leaving.rotate_right(turned_by);
        Ok((leaving, excited(&body)))
    };
    let reference = run(1, 0)?;
    for (threads, turned_by) in [(1, 0), (4, 0), (1, 7), (3, 13)] {
        assert_eq!(run(threads, turned_by)?, reference);
    }
    Ok(())
}
/// The rays of one sample gain alike, also where a lens delays one of them by a picosecond, while of
/// two samples the later one finds less gain.
#[test]
fn the_rays_of_a_sample_pass_together() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let bundle = Uuid::new_v4();
    let factors = |samples: [usize; 2]| -> OpmResult<Vec<f64>> {
        let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
        let mut rays = vec![arriving(0.1, 0.0, -2.0)?, arriving(0.1, 1.0, 2.0)?];
        for (beamlet, (ray, sample)) in rays.iter_mut().zip(samples).enumerate() {
            let time = ray.time();
            ray.set_start(
                time,
                Length::default(),
                SourceSample::new(bundle, beamlet, sample)?,
            );
        }
        pass(&model, &mut body, rays)
    };
    let together = factors([0, 0])?;
    assert_relative_eq!(together[0], together[1], max_relative = 1e-12);
    let apart = factors([0, 1])?;
    assert!(apart[1] < 0.9 * apart[0], "{apart:?}");
    Ok(())
}
/// A beam gains the same over its cross section behind a tilted face, where one side enters the
/// medium later than the other: its rays pass the medium as one wavefront. They carry no sample,
/// so only their arrival tells that they belong together.
///
/// The faces are parallel, so all paths have the same length, and one cell covers the medium. The
/// energies differ by rounding only: 10⁻¹².
#[test]
fn a_beam_gains_evenly_behind_a_tilted_face() -> OpmResult<()> {
    let plane = millimeter!(f64::INFINITY);
    let mut slab = Lens::new(
        "slab",
        plane,
        plane,
        millimeter!(10.0),
        flat(SIGMA_E, 0.0, DOPANTS)?,
    )?;
    slab.set_positioning(NodePositioning::Absolute(Isometry::new(
        millimeter!(0.0, 0.0, 50.0),
        degree!(0.0, 30.0, 0.0),
    )?))?;
    let node = slab.node_attr().uuid();
    let model = SpectralGain::new(
        InversionLevel::AxialGain(5.0),
        Some(nanometer!(800.0)),
        (1, 1, 1),
    )?;
    let mut scenario = PumpScenario::new("pumped");
    scenario.set_gain_model(node, model.into());
    scenario.set_pump_source(node, PumpSource::Const);
    let mut config = RayTraceConfig::default();
    config.set_active_pump_scenario(Some(scenario));
    slab.prepare_volume(&config)?;
    let rays = [-6.0, -2.5, 0.0, 1.0, 5.0]
        .into_iter()
        .map(|x| {
            Ray::new_collimated(
                millimeter!(x, 0.0, 0.0),
                nanometer!(800.0),
                Energy::new::<joule>(0.5),
            )
        })
        .collect::<OpmResult<Vec<_>>>()?;
    let incoming = LightResult::from([("input_1".into(), LightData::Geometric(Rays::from(rays)))]);
    let outgoing = AnalysisRayTrace::analyze(&mut slab, incoming, &config)?;
    let Some(LightData::Geometric(rays)) = outgoing.get("output_1") else {
        panic!("no rays behind the slab");
    };
    let energies: Vec<f64> = rays.iter().map(|ray| ray.energy().get::<joule>()).collect();
    assert_eq!(energies.len(), 5);
    assert!(
        energies[0] < 2.2,
        "the medium is not depleted: {energies:?}"
    );
    for energy in &energies {
        assert_relative_eq!(*energy, energies[0], max_relative = 1e-12);
    }
    Ok(())
}
/// Light beyond any physical fluence is refused, instead of computed in endless slices.
#[test]
fn absurdly_strong_light_is_refused() -> OpmResult<()> {
    let model = amplifier(5.0)?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let message = pass(&model, &mut body, vec![arriving(1e30, 0.0, 0.0)?])
        .unwrap_err()
        .to_string();
    assert!(message.contains("too strong"), "{message}");
    Ok(())
}
/// A file keeps the depletion and the fluence step it states, and one that lacks either is refused
/// by the name of the field, rather than read with a value nobody chose.
#[test]
fn a_file_states_the_depletion_and_the_fluence_step() -> OpmResult<()> {
    let read = |text: &str| ron::from_str::<SpectralGain>(text);
    let model = SpectralGain::new(InversionLevel::AxialGain(2.0), None, (32, 32, 16))?;
    assert_eq!(model, model.with_fluence_step(0.01)?.with_depletion(true));
    let other = model.with_fluence_step(0.05)?.with_depletion(false);
    assert_ne!(other, model);
    let written = ron::to_string(&other).unwrap();
    assert_eq!(read(&written).unwrap(), other);
    for (field, stated) in [
        ("fluence_step", ",fluence_step:0.05"),
        ("depletion", ",depletion:false"),
    ] {
        let lacking = written.replace(stated, "");
        assert_ne!(lacking, written);
        let message = read(&lacking).unwrap_err().to_string();
        assert!(message.contains(field), "{message}");
    }
    Ok(())
}
/// Only a step between 0 and 1 brings the medium forward and keeps the share of excited ions
/// between 0 and 1, whether it is set or read from a file.
#[test]
fn an_impossible_fluence_step_is_refused() -> OpmResult<()> {
    for step in ["0.0", "1.0", "-0.1", "NaN", "inf"] {
        let file = format!(
            "(level:AxialGain(2.0),reference_wavelength:None,fluence_step:{step},depletion:true)"
        );
        let message = ron::from_str::<SpectralGain>(&file)
            .unwrap_err()
            .to_string();
        assert!(message.contains("between 0 and 1"), "{step}: {message}");
    }
    assert!(SpectralGain::default().with_fluence_step(0.5).is_ok());
    Ok(())
}
/// The media the limits of the exact solution are checked in: pumped evenly, pumped from one end,
/// pumped and reabsorbing, and unpumped and absorbing. Each comes with its cross section for
/// absorption in cm² and its small-signal gain.
fn media() -> OpmResult<[(PumpSource, f64, f64); 4]> {
    Ok([
        (PumpSource::Const, 0.0, 5.0),
        (decaying_pump()?, 0.0, 5.0),
        (PumpSource::Const, 2e-20, 5.0),
        (PumpSource::Unpumped, 2e-20, (-2e-20 * DOPANTS).exp()),
    ])
}
/// The saturation fluence at 800 nm in J/cm² for the sum of the cross sections in cm².
fn saturation_fluence(sigma: f64) -> f64 {
    photon_energy(nanometer!(800.0)).get::<joule>() / sigma
}
/// A single slice changes the gain exactly as the law behind the solution of Frantz and Nodvik,
/// `d(ln G)/dF = −(G − 1)/F_sat`, says for the gain it finds. The slices are steps along that law,
/// so infinitely thin ones follow it, however the medium is pumped and divided into cells.
///
/// The light fills at most 0.9 of the fluence step, so it is a single slice. The gain it leaves is
/// read with 10⁻¹⁴ J, which change it by some 10⁻¹⁴. Only rounding remains: 10⁻¹².
#[test]
fn a_slice_is_a_step_along_the_law_of_frantz_and_nodvik() -> OpmResult<()> {
    for (pump, sigma_a, gain) in media()? {
        let model = amplifier(5.0)?;
        let mut body = prepared(&model, pump, flat(SIGMA_E, sigma_a, DOPANTS)?)?;
        let read_gain = |body: &mut Extruded| -> OpmResult<f64> {
            Ok(pass(&model, body, vec![arriving(1e-14, 0.0, 0.0)?])?[0] / 1e-14)
        };
        assert_relative_eq!(read_gain(&mut body)?, gain, max_relative = 1e-12);
        let fluence = 0.0015;
        pass(&model, &mut body, vec![arriving(fluence, 0.0, 0.0)?])?;
        let change = -(gain - 1.0) * fluence / saturation_fluence(SIGMA_E + sigma_a);
        assert_relative_eq!(
            read_gain(&mut body)?.ln(),
            gain.ln() + change,
            max_relative = 1e-12
        );
    }
    Ok(())
}
/// With a vanishing fluence step the extracted energy is that of Frantz and Nodvik.
///
/// The error is `c₁·δ + O(δ²)`, so `2·E(δ/2) − E(δ)` is the energy at a step of zero up to `O(δ²)`.
/// For δ = 10⁻³ that leaves 10⁻⁶, where the energy at that step itself errs by some 10⁻⁴.
#[test]
fn a_vanishing_fluence_step_gives_the_exact_solution() -> OpmResult<()> {
    for (pump, sigma_a, gain) in media()? {
        let extracted = |step: f64| -> OpmResult<f64> {
            let model = amplifier(5.0)?.with_fluence_step(step)?;
            let mut body = prepared(&model, pump, flat(SIGMA_E, sigma_a, DOPANTS)?)?;
            Ok(pass(&model, &mut body, vec![arriving(0.3, 0.0, 0.0)?])?[0])
        };
        assert_relative_eq!(
            2.0 * extracted(5e-4)? - extracted(1e-3)?,
            frantz_nodvik(0.3, gain, SIGMA_E + sigma_a),
            max_relative = 1e-6
        );
    }
    Ok(())
}
/// Light far above the saturation fluence takes all the medium can give, `F_sat·ln G₀`, or gives all
/// it can absorb. That does not depend on how the light is split, so it holds at any fluence step.
///
/// After 40 saturation fluences the share e⁻⁴⁰ of it is left. The energy is summed from some 4000
/// slices, which round by up to 2·10⁻¹¹ J of the 33 J: 10⁻¹⁰ of the 0.5 to 1.3 J exchanged.
#[test]
fn very_strong_light_takes_all_that_is_stored() -> OpmResult<()> {
    for (pump, sigma_a, gain) in media()? {
        for step in [0.01, 0.2] {
            let model = amplifier(5.0)?.with_fluence_step(step)?;
            let mut body = prepared(&model, pump, flat(SIGMA_E, sigma_a, DOPANTS)?)?;
            let saturation = saturation_fluence(SIGMA_E + sigma_a);
            let energy = 40.0 * saturation;
            let leaving = pass(&model, &mut body, vec![arriving(energy, 0.0, 0.0)?])?[0];
            assert_relative_eq!(
                leaving - energy,
                saturation * gain.ln(),
                max_relative = 1e-10
            );
        }
    }
    Ok(())
}
/// A medium pumped to transparency emits as much as it absorbs: strong light leaves as it came, and
/// the share of excited ions stays σ_a/(σ_e + σ_a) = 1/16. The sums of some 40 slices round to 10⁻¹².
#[test]
fn a_transparent_medium_passes_strong_light_unchanged() -> OpmResult<()> {
    let model = amplifier(1.0)?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 2e-20, DOPANTS)?)?;
    let leaving = pass(&model, &mut body, vec![arriving(0.3, 0.0, 0.0)?])?[0];
    assert_relative_eq!(leaving, 0.3, max_relative = 1e-12);
    for share in excited(&body) {
        assert_relative_eq!(share, 1.0 / 16.0, max_relative = 1e-12);
    }
    Ok(())
}
/// A saturated pulse gains less and less: each of 100 samples of a Gaussian pulse leaves with what
/// Frantz and Nodvik derive for its part of the pulse, so the front gets steeper and the tail weaker.
///
/// Within a slice the medium is kept as it is, although `ln G` falls by up to `ln G₀·δ = 1.6·10⁻³`
/// at the fluence step 10⁻³. That bounds the error of a sample: 2·10⁻³.
#[test]
fn saturation_steepens_the_front_of_a_pulse() -> OpmResult<()> {
    let weights: Vec<f64> = (0..100)
        .map(|i| (-((f64::from(i) - 49.5) / 20.0).powi(2)).exp())
        .collect();
    let total: f64 = weights.iter().sum();
    let model = amplifier(5.0)?.with_fluence_step(1e-3)?;
    let mut body = prepared(&model, decaying_pump()?, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let rays = (0_u8..)
        .zip(&weights)
        .map(|(i, weight)| arriving(weight / total, f64::from(i), 0.0))
        .collect::<OpmResult<Vec<_>>>()?;
    let leaving = pass(&model, &mut body, rays)?;
    let mut arrived = 0.0;
    for (energy, weight) in leaving.iter().zip(&weights) {
        let before = frantz_nodvik(arrived, 5.0, SIGMA_E);
        arrived += weight / total;
        let exact = frantz_nodvik(arrived, 5.0, SIGMA_E) - before;
        assert_relative_eq!(*energy, exact, max_relative = 2e-3);
    }
    for (front, tail) in leaving[..50].iter().zip(leaving[50..].iter().rev()) {
        assert!(front > tail, "{front} J in front, {tail} J behind");
    }
    Ok(())
}
/// Sends a chirped pulse four times through the block and returns its energy in J and its mean
/// wavelength in nm behind each pass, both taken to a fluence step of zero as in
/// [`a_vanishing_fluence_step_gives_the_exact_solution`].
///
/// The medium and the pulse are those the Python oracle of plan 07 (`saettigung_orakel`, exact in
/// 1D, checked there against the closed forms) ran for: 1 cm, 3·10¹⁹ ions per cm³, σ_a = 10⁻²⁰ cm²
/// and a Gaussian σ_e of 3·10⁻¹⁹ cm² at 790 nm and 230 nm FWHM, pumped to a gain of 5 at 800 nm, and
/// 21 samples from 760 to 840 nm of a Gaussian spectrum of 40 nm FWHM.
///
/// # Arguments
///
/// * `grid` - the number of cells across and along the medium.
/// * `beam` - where the light crosses the middle of the block, in mm beside the axis, and the energy
///   in J it has there.
/// * `slopes` - how far each pass moves along x per length along the axis.
/// * `per_nm` - how much later the light arrives per nm of its wavelength, in ps.
/// * `step` - the coarser of the two fluence steps, the other is half of it.
fn four_passes_of_a_chirped_pulse(
    grid: (usize, usize, usize),
    beam: &[((f64, f64), f64)],
    slopes: [f64; 4],
    per_nm: f64,
    step: f64,
) -> OpmResult<Vec<(f64, f64)>> {
    let gaussian = |nm: f64, center: f64, fwhm: f64| {
        (-4.0 * 2.0_f64.ln() * ((nm - center) / fwhm).powi(2)).exp()
    };
    let colors: Vec<f64> = (0..21).map(|i| 760.0 + 4.0 * f64::from(i)).collect();
    let total: f64 = colors.iter().map(|nm| gaussian(*nm, 800.0, 40.0)).sum();
    let emission: Vec<(f64, f64)> = colors
        .iter()
        .map(|nm| (*nm, SIGMA_E * gaussian(*nm, 790.0, 230.0)))
        .collect();
    let absorption = [(760.0, 1e-20), (840.0, 1e-20)];
    let bundle = Uuid::new_v4();
    let mut entering = Vec::new();
    for (sample, nm) in colors.iter().enumerate() {
        let share = gaussian(*nm, 800.0, 40.0) / total;
        for (beamlet, (at, energy)) in beam.iter().enumerate() {
            let tag = SourceSample::new(bundle, beamlet, sample)?;
            entering.push((*nm, *at, tag, energy * share));
        }
    }
    let leaving = |step: f64| -> OpmResult<Vec<Vec<f64>>> {
        let level = InversionLevel::AxialGain(5.0);
        let model = SpectralGain::new(level, Some(nanometer!(800.0)), grid)?;
        let model = model.with_fluence_step(step)?;
        let material = medium(table(&emission)?, table(&absorption)?, DOPANTS)?;
        let mut body = prepared(&model, PumpSource::Const, material)?;
        let mut energies: Vec<f64> = entering.iter().map(|(.., energy)| *energy).collect();
        let mut passes = Vec::new();
        for slope in slopes {
            let mut rays = Vec::new();
            for ((nm, (x, y), tag, _), energy) in entering.iter().zip(&energies) {
                let mut ray = Ray::new(
                    millimeter!(x - 5.0 * slope, *y, 0.0),
                    Vector3::new(slope, 0.0, 1.0),
                    nanometer!(*nm),
                    Energy::new::<joule>(*energy),
                )?;
                let time = Time::new::<picosecond>(per_nm * nm);
                ray.set_start(time, Length::default(), *tag);
                rays.push(ray);
            }
            energies = pass(&model, &mut body, rays)?;
            passes.push(energies.clone());
        }
        Ok(passes)
    };
    let summary = |(fine, coarse): (Vec<f64>, Vec<f64>)| {
        let (mut sum, mut moment) = (0.0, 0.0);
        for ((nm, ..), (fine, coarse)) in entering.iter().zip(fine.iter().zip(&coarse)) {
            let exact = 2.0 * fine - coarse;
            sum += exact;
            moment += nm * exact;
        }
        (sum, moment / sum)
    };
    let (coarse, fine) = (leaving(step)?, leaving(step / 2.0)?);
    Ok(fine.into_iter().zip(coarse).map(summary).collect())
}
/// A Gaussian beam of the given energy in J and 1/e² radius in mm for
/// [`four_passes_of_a_chirped_pulse`]: one ray through the middle of each of `cells` × `cells` cells of
/// the block, with the fluence there times the area of the cell. The light beyond three radii, 10⁻⁸
/// of it, is left out.
fn gaussian_beam(cells: u32, energy: f64, waist: f64) -> Vec<((f64, f64), f64)> {
    let cell = 10.0 / f64::from(cells);
    let middle = |i: u32| cell * (f64::from(i) + 0.5) - 5.0;
    let peak = 2.0 * energy / (std::f64::consts::PI * waist * waist);
    (0..cells)
        .flat_map(|i| (0..cells).map(move |j| (middle(i), middle(j))))
        .filter(|(x, y)| x.hypot(*y) < 3.0 * waist)
        .map(|(x, y)| {
            let fluence = peak * (-2.0 * (x * x + y * y) / (waist * waist)).exp();
            ((x, y), fluence * cell * cell)
        })
        .collect()
}
/// A chirped pulse shifts towards the colors in front, because the front finds more gain: to the
/// red if the red arrives first, to the blue if the blue does. The number of cells along the axis
/// changes nothing, as only `∫N₂ dz` counts at every wavelength.
///
/// The energy and the centroid behind the first and the fourth pass are those of the oracle, which
/// ran the pulse of [`four_passes_of_a_chirped_pulse`] with 0.05 J/cm².
///
/// The fluence step of zero leaves `O(δ²)` = 10⁻⁶ per pass, which the later passes may amplify:
/// 10⁻⁵, and for the centroid that share of the 80 nm the samples span.
#[test]
fn a_chirped_pulse_shifts_towards_the_colors_in_front() -> OpmResult<()> {
    // The time of a color, and the energy in J and the centroid in nm behind passes 1 and 4.
    let red_first = (
        -1.0,
        [(0.2190846204, 800.47569515), (1.2773200157, 805.3653363)],
    );
    let blue_first = (
        1.0,
        [(0.2197526819, 798.63136504), (1.2998038728, 792.46314213)],
    );
    for (per_nm, oracle) in [red_first, blue_first] {
        for cells in [1, 8] {
            let beam = [((0.0, 0.0), 0.05)];
            let grid = (1, 1, cells);
            let passes = four_passes_of_a_chirped_pulse(grid, &beam, [0.0; 4], per_nm, 1e-3)?;
            for ((energy, centroid), exact) in [passes[0], passes[3]].into_iter().zip(oracle) {
                assert_relative_eq!(energy, exact.0, max_relative = 1e-5);
                assert_abs_diff_eq!(centroid, exact.1, epsilon = 80.0 * 1e-5);
            }
        }
    }
    Ok(())
}
/// A chirped pulse in a Gaussian beam gains in four passes what the exact solution says: the middle
/// of the beam saturates the medium and shifts to the red in front, the edge does neither.
///
/// Collimated light passes the medium at every radius on its own. So the exact energy and centroid
/// behind each pass come from the oracle, run for the pulse of [`four_passes_of_a_chirped_pulse`] at
/// 160 radii and integrated over a beam of 2 mJ with a 1/e² radius of 1.6 mm, 0.05 J/cm² in the
/// middle.
///
/// With one ray in the middle of each cell, the cells add up to the midpoint rule for that integral,
/// which is far better for a smooth beam than rays spread over the cells. For 24 × 24 cells it errs by 4·10⁻⁷ of the energy and 7·10⁻⁶ nm,
/// computed with the oracle alone. That is little against the fluence step, whose error is that of
/// [`a_chirped_pulse_shifts_towards_the_colors_in_front`]: 10⁻⁵ of the energy and of 80 nm.
#[test]
fn a_chirped_gaussian_beam_gains_what_the_exact_solution_says() -> OpmResult<()> {
    let oracle = [
        (9.2399072971e-3, 800.01281212),
        (34.3550632141e-3, 800.92681707),
        (87.7291935353e-3, 802.31188336),
        (160.3059882387e-3, 803.19308109),
    ];
    let beam = gaussian_beam(24, 2e-3, 1.6);
    let passes = four_passes_of_a_chirped_pulse((24, 24, 4), &beam, [0.0; 4], -1.0, 1e-3)?;
    assert_eq!(passes.len(), oracle.len());
    for ((energy, centroid), exact) in passes.into_iter().zip(oracle) {
        assert_relative_eq!(energy, exact.0, max_relative = 1e-5);
        assert_abs_diff_eq!(centroid, exact.1, epsilon = 80.0 * 1e-5);
    }
    Ok(())
}
/// Oblique passes that cross in the middle of the medium gain what the exact solution says. They meet
/// parts of it the others left alone and take a longer way through it, so behind the fourth pass there
/// is 11.5 % more energy than behind four straight ones, 0.9 nm further to the red.
///
/// The exact values come from a second solver beside the oracle (`tilted_passes.py` of plan 07). It
/// cuts the medium into layers in which the beam lies beside the axis, and every point of the beam
/// passes each layer after Frantz and Nodvik. For straight passes it gives the values of the oracle.
/// The beam has 1 mJ and a 1/e² radius of 1.2 mm.
///
/// An oblique ray crosses several cells, so the error of the cells stays: 1.6 % of the energy for
/// 20 × 20 × 5 of them, and a quarter of it for twice as many each way. `(4·E(h/2) − E(h))/3` takes it
/// to cells of zero size and leaves the next order, its square: 3·10⁻⁴. The fluence step leaves
/// `O(δ²)` = 10⁻⁴. Together that is less than 5·10⁻⁴ of the energy, and as much of the 4 nm the
/// centroid moves. On both faces the passes lie whole cells beside each other, so all meet the grid
/// alike.
#[test]
fn oblique_passes_gain_what_the_exact_solution_says() -> OpmResult<()> {
    let oracle = [
        (4.9507646e-3, 799.998540),
        (18.9016885e-3, 800.933017),
        (50.3571629e-3, 802.605358),
        (96.7896032e-3, 804.030460),
    ];
    let slopes = [-0.3, -0.1, 0.1, 0.3];
    let on_cells = |across: u32, along: usize| {
        let beam = gaussian_beam(across, 1e-3, 1.2);
        let grid = (across as usize, across as usize, along);
        four_passes_of_a_chirped_pulse(grid, &beam, slopes, -1.0, 1e-2)
    };
    let (coarse, fine) = (on_cells(20, 5)?, on_cells(40, 10)?);
    assert_eq!(fine.len(), oracle.len());
    for ((coarse, fine), exact) in coarse.into_iter().zip(fine).zip(oracle) {
        let energy = (4.0 * fine.0 - coarse.0) / 3.0;
        let centroid = (4.0 * fine.1 - coarse.1) / 3.0;
        assert_relative_eq!(energy, exact.0, max_relative = 5e-4);
        assert_abs_diff_eq!(centroid, exact.1, epsilon = 4.0 * 5e-4);
    }
    Ok(())
}
/// Sends the rays through the medium in one pass and returns what the pass is warned about.
fn warnings_of(
    model: &SpectralGain,
    body: &mut Extruded,
    rays: Vec<Ray>,
) -> OpmResult<Vec<PassWarning>> {
    let body: &mut dyn Body = body;
    body.propagate_inside(Some(model), &mut [Rays::from(rays)], true)
}
/// A beam that enters the block at the given time in ps: a square of `width` mm, `x` mm beside the
/// axis, of evenly spaced rays, `nx` by `ny` of them, each sent as a pulse of `samples` moments.
fn even_beam(
    x: f64,
    width: f64,
    (nx, ny): (u32, u32),
    samples: usize,
    time: f64,
) -> OpmResult<Vec<Ray>> {
    let at = |i: u32, n: u32| width * ((f64::from(i) + 0.5) / f64::from(n) - 0.5);
    let bundle = Uuid::new_v4();
    let mut rays = Vec::new();
    for (beamlet, (i, j)) in (0..nx)
        .flat_map(|i| (0..ny).map(move |j| (i, j)))
        .enumerate()
    {
        for sample in 0..samples {
            let mut ray = Ray::new(
                millimeter!(x + at(i, nx), at(j, ny), 0.0),
                Vector3::z(),
                nanometer!(800.0),
                Energy::new::<joule>(1e-4),
            )?;
            let tag = SourceSample::new(bundle, beamlet, sample)?;
            ray.set_start(Time::new::<picosecond>(time), Length::default(), tag);
            rays.push(ray);
        }
    }
    Ok(rays)
}
/// The warnings about the first pass of an [`even_beam`] along the axis of the block, on 8 × 8 cells
/// of 1.25 mm.
fn warnings_of_beam(width: f64, rays: (u32, u32), samples: usize) -> OpmResult<Vec<PassWarning>> {
    let level = InversionLevel::AxialGain(5.0);
    let model = SpectralGain::new(level, Some(nanometer!(800.0)), (8, 8, 1))?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    warnings_of(
        &model,
        &mut body,
        even_beam(0.0, width, rays, samples, 0.0)?,
    )
}
/// Four rays in every cell are too few and six are enough, however many moments of a pulse each of
/// them is sent out for. At five, the limit itself, the rounding of the mean decides.
#[test]
fn few_rays_per_cell_are_warned_about() -> OpmResult<()> {
    for samples in [1, 3] {
        assert_eq!(
            warnings_of_beam(10.0, (8, 32), samples)?,
            [PassWarning::FewRays {
                pass: 1,
                rays_per_cell: 4.0
            }]
        );
        assert_eq!(warnings_of_beam(10.0, (8, 48), samples)?, []);
    }
    Ok(())
}
/// A beam whose radius covers fewer than three cells is too narrow for the grid. The radius of an
/// even beam of the width `d` is `2·d/√12·√(1 − 1/n²)` for `n` rays across: 3.05 cells for 6.6 mm
/// and 2.96 cells for 6.4 mm. Rounding: 10⁻¹².
#[test]
fn a_beam_too_narrow_for_the_cells_is_warned_about() -> OpmResult<()> {
    assert_eq!(warnings_of_beam(6.6, (48, 48), 1)?, []);
    let warnings = warnings_of_beam(6.4, (48, 48), 1)?;
    let [
        PassWarning::CoarseCells {
            pass: 1,
            cells_per_radius,
            needed: 3.0,
        },
    ] = warnings[..]
    else {
        panic!("expected one warning about the cells: {warnings:?}");
    };
    let expected = 2.0 * 6.4 / 12.0_f64.sqrt() * (1.0 - 1.0 / 2304.0_f64).sqrt() / 1.25;
    assert_relative_eq!(cells_per_radius, expected, max_relative = 1e-12);
    Ok(())
}
/// A beam that crosses the same cells once more needs five cells per radius instead of three, and
/// the warning says so. Beside the first beam, three are enough again.
///
/// On 16 × 16 cells of 0.625 mm, a radius (see [`a_beam_too_narrow_for_the_cells_is_warned_about`])
/// covers 4.90 cells for a width of 5.3 mm, 5.08 for 5.5 mm and 3.14 for 3.4 mm. The second pass
/// enters after the 33 ps the first one takes, so the two do not overlap in time.
#[test]
fn another_pass_through_the_same_cells_needs_more_of_them() -> OpmResult<()> {
    let level = InversionLevel::AxialGain(5.0);
    let model = SpectralGain::new(level, Some(nanometer!(800.0)), (16, 16, 1))?;
    let of_two_passes = |width: f64, x: [f64; 2]| -> OpmResult<[Vec<PassWarning>; 2]> {
        let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
        let mut warnings = |x, time| {
            let rays = even_beam(x, width, (48, 48), 1, time)?;
            warnings_of(&model, &mut body, rays)
        };
        Ok([warnings(x[0], 0.0)?, warnings(x[1], 100.0)?])
    };
    assert_eq!(of_two_passes(5.5, [0.0, 0.0])?, [vec![], vec![]]);
    assert_eq!(of_two_passes(3.4, [-2.5, 2.5])?, [vec![], vec![]]);
    let [first, second] = of_two_passes(5.3, [0.0, 0.0])?;
    assert_eq!(first, []);
    assert!(
        matches!(
            second[..],
            [PassWarning::CoarseCells {
                pass: 2,
                needed: 5.0,
                ..
            }]
        ),
        "{second:?}"
    );
    let message = second[0].to_string();
    assert!(
        message.contains("only 4.9 cells") && message.contains("Below 5"),
        "{message}"
    );
    Ok(())
}
/// A pass that begins before an earlier one has left the medium is warned about, if both cross the
/// same cells.
///
/// The first pass enters over 10 ps and takes 10 mm/c = 33.36 ps through the medium, so it leaves
/// 43.36 ps after its beginning. A faint tail of 0.1 % of its energy does not count.
#[test]
fn a_pass_that_meets_an_earlier_one_is_warned_about() -> OpmResult<()> {
    let level = InversionLevel::AxialGain(5.0);
    let model = SpectralGain::new(level, Some(nanometer!(800.0)), (2, 1, 8))?;
    let transit = 10.0 / 0.299_792_458;
    let overlaps = |begins: f64, x: f64| -> OpmResult<Vec<PassWarning>> {
        let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
        let mut first = (0..=10)
            .map(|time| arriving(0.01, f64::from(time), 2.0))
            .collect::<OpmResult<Vec<_>>>()?;
        first.push(arriving(1.1e-4, 100.0, 2.0)?);
        let only_overlaps = |warnings: Vec<PassWarning>| -> Vec<PassWarning> {
            warnings
                .into_iter()
                .filter(|warning| matches!(warning, PassWarning::Overlap { .. }))
                .collect()
        };
        assert_eq!(only_overlaps(warnings_of(&model, &mut body, first)?), []);
        let second = vec![arriving(0.01, begins, x)?];
        Ok(only_overlaps(warnings_of(&model, &mut body, second)?))
    };
    assert_eq!(overlaps(44.0, 2.0)?, []);
    assert_eq!(overlaps(43.0, -2.0)?, []);
    let warnings = overlaps(43.0, 2.0)?;
    let [
        PassWarning::Overlap {
            pass: 2,
            earlier: 1,
            by,
        },
    ] = warnings[..]
    else {
        panic!("expected one overlap: {warnings:?}");
    };
    assert_relative_eq!(
        by.get::<picosecond>(),
        10.0 + transit - 43.0,
        max_relative = 1e-9
    );
    Ok(())
}
/// The wavelength in nm at the given distance, in rad/ps, from the angular frequency of 800 nm.
fn wavelength_at(distance: f64) -> f64 {
    let turn = 2.0 * PI * 299_792.458;
    turn / (turn / 800.0 + distance)
}
/// Light of one beamlet with a sample for each triple of a distance from the angular frequency of 800 nm,
/// in rad/ps, an arrival time in ps and an energy in J.
fn beamlet(samples: impl IntoIterator<Item = (f64, f64, f64)>) -> OpmResult<Vec<Ray>> {
    let bundle = Uuid::new_v4();
    let samples = samples.into_iter().enumerate();
    samples
        .map(|(sample, (distance, time, energy))| {
            let mut ray = arriving_at(wavelength_at(distance), energy, 0.0, 0.0)?;
            let tag = SourceSample::new(bundle, 0, sample)?;
            ray.set_start(Time::new::<picosecond>(time), Length::default(), tag);
            Ok(ray)
        })
        .collect()
}
/// A [`beamlet`] with a sample for each pair of a distance and an energy. Each arrives later by `gdd`, in
/// ps², times its distance.
fn chirped(spectrum: &[(f64, f64)], gdd: f64) -> OpmResult<Vec<Ray>> {
    beamlet(spectrum.iter().map(|(x, energy)| (*x, gdd * x, *energy)))
}
/// A Gaussian spectrum for [`chirped`], and its RMS width in rad/ps.
fn gaussian_spectrum() -> (Vec<(f64, f64)>, f64) {
    let steps = (-10..=10).map(|i| 5.0 * f64::from(i));
    let spectrum: Vec<_> = steps
        .map(|x| (x, 1e-6 * (-0.5 * (x / 20.0).powi(2)).exp()))
        .collect();
    let total: f64 = spectrum.iter().map(|(_, energy)| energy).sum();
    let variance = spectrum
        .iter()
        .map(|(x, energy)| x * x * energy)
        .sum::<f64>()
        / total;
    (spectrum, variance.sqrt())
}
/// The pulses the first pass of the given light is warned about as too short: how many times longer
/// each lasts than its spectrum allows at least, and how many times it should.
fn short_pulses(material: &Material, rays: Vec<Ray>) -> OpmResult<Vec<(f64, f64)>> {
    let model = amplifier(5.0)?;
    let mut body = prepared(&model, PumpSource::Const, material.clone())?;
    let short = |warning| match warning {
        PassWarning::ShortPulse {
            pass: 1,
            stretch,
            needed,
        } => Some((stretch, needed)),
        _ => None,
    };
    let warnings = warnings_of(&model, &mut body, rays)?;
    Ok(warnings.into_iter().filter_map(short).collect())
}
/// A pulse is warned about if it is too short for its colors to pass one after the other, also without
/// any chirp.
///
/// A group delay dispersion `φ₂` spreads the arrivals over `σ_t = φ₂·σ_ω`, and a Gaussian pulse then
/// lasts `S = √(1 + (2·φ₂·σ_ω²)²)` times as long as its spectrum allows. It has to be
/// `10·√((1 + q)·(1 + 4·q))` times, with `q` the square of the width of the spectrum over that of the
/// gain line, both at half maximum: 10.04 for the flat line, which counts from one end of its table to
/// the other, and √10 times 10 for one as wide as the spectrum. That one is a triangle in frequency,
/// which the table holds exactly. The frequencies pass through the wavelength, which rounds them by
/// 10⁻¹⁶, or 10⁻¹⁴ of the spectrum: 10⁻¹⁰.
#[test]
fn a_pulse_too_short_for_its_colors_is_warned_about() -> OpmResult<()> {
    let (spectrum, width) = gaussian_spectrum();
    let at_half_maximum = (8.0 * 2.0_f64.ln()).sqrt() * width;
    let turn = 2.0 * PI * 299_792.458;
    let emission: Vec<_> = [500.0, at_half_maximum, 0.0, -at_half_maximum, -500.0]
        .into_iter()
        .zip([0.0, 0.0, SIGMA_E, 0.0, 0.0])
        .map(|(distance, sigma)| (wavelength_at(distance), sigma))
        .collect();
    let absorption = [(wavelength_at(500.0), 0.0), (wavelength_at(-500.0), 0.0)];
    let narrow = medium(table(&emission)?, table(&absorption)?, DOPANTS)?;
    let wide = flat(SIGMA_E, 0.0, DOPANTS)?;
    for (material, line) in [
        (wide, turn / 600.0 - turn / 1100.0),
        (narrow, at_half_maximum),
    ] {
        let q = (at_half_maximum / line).powi(2);
        let needed = 10.0 * ((1.0 + q) * (1.0 + 4.0 * q)).sqrt();
        for stretch in [1.0, 0.99 * needed, 1.01 * needed] {
            let gdd = (stretch * stretch - 1.0).sqrt() / (2.0 * width * width);
            let warned = short_pulses(&material, chirped(&spectrum, gdd)?)?;
            if stretch > needed {
                assert_eq!(warned, []);
                continue;
            }
            let [(found, wanted)] = warned[..] else {
                panic!("expected one short pulse: {warned:?}");
            };
            assert_relative_eq!(found, stretch, max_relative = 1e-10);
            assert_relative_eq!(wanted, needed, max_relative = 1e-10);
        }
    }
    Ok(())
}
/// Only a pulse can be too short: laser lines and light of one wavelength are none, whenever they
/// arrive. Of two pulses in one pass, each is looked at on its own, and the warning names the shorter
/// one. Tolerance as in [`a_pulse_too_short_for_its_colors_is_warned_about`].
#[test]
fn laser_lines_are_no_short_pulse() -> OpmResult<()> {
    let material = flat(SIGMA_E, 0.0, DOPANTS)?;
    let lines = [(0.0, 1e-6), (10.0, 1e-6), (30.0, 1e-6)];
    for light in [lines, [(0.0, 1e-6); 3]] {
        assert_eq!(short_pulses(&material, chirped(&light, 1e-3)?)?, []);
    }
    let (spectrum, width) = gaussian_spectrum();
    let gdd = |stretch: f64| (stretch * stretch - 1.0).sqrt() / (2.0 * width * width);
    let mut both = chirped(&spectrum, gdd(100.0))?;
    both.extend(chirped(&spectrum, gdd(3.0))?);
    let warned = short_pulses(&material, both)?;
    let [(stretch, _)] = warned[..] else {
        panic!("expected one short pulse: {warned:?}");
    };
    assert_relative_eq!(stretch, 3.0, max_relative = 1e-10);
    let message = PassWarning::ShortPulse {
        pass: 2,
        stretch: 3.24,
        needed: 10.04,
    }
    .to_string();
    for part in ["in pass 2,", "only 3.2 times", "Below 10,"] {
        assert!(message.contains(part), "{message}");
    }
    Ok(())
}
/// By which share the interference in the first pass of the given light may change its fluence, if that
/// is warned about. The block has two cells across, one on either side of the axis.
fn interference_of(rays: Vec<Ray>) -> OpmResult<Option<f64>> {
    let level = InversionLevel::AxialGain(5.0);
    let model = SpectralGain::new(level, Some(nanometer!(800.0)), (2, 1, 8))?;
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let warnings = warnings_of(&model, &mut body, rays)?;
    Ok(warnings.into_iter().find_map(|warning| match warning {
        PassWarning::Interference { pass: 1, share } => Some(share),
        _ => None,
    }))
}
/// The given light of one start point again, sent by a splitter over another arm that takes `delay` ps
/// longer.
fn over_another_arm(rays: &[Ray], delay: f64) -> Vec<Ray> {
    let mut rays = rays.to_vec();
    for ray in &mut rays {
        let tag = ray
            .source_sample()
            .expect("the ray has a place in its source");
        let time = ray.time() + Time::new::<picosecond>(delay);
        ray.set_start(time, Length::default(), tag);
        ray.record_surface_outcome(SurfaceOutcome::Reflected);
    }
    rays
}
/// Two equal arms change the fluence by up to the autocorrelation of their field at the delay `τ`
/// between them, summed here over the samples: `|Σ E_s·exp(iω_s·τ)|/ΣE_s` for a spectrum of the RMS
/// width 20 rad/ps, and `Σ √(E(t)·E(t − τ))/ΣE(t)` for a pulse of one wavelength and the RMS duration
/// 20 ps. The warning comes from 1 % on: a spectrum gives 1.1 % at 0.15 ps and 0.8 % at 0.155 ps.
///
/// A chirp changes nothing. The longest one stretches the pulse to 100 ps, and still its arms do not
/// interfere if they lie 10 ps apart. Separate laser lines have no duration, so their arms only
/// interfere if they are equally long.
///
/// The samples reach ten RMS widths far and lie a quarter of one apart, so the sums are exact to
/// rounding: 10⁻⁹.
#[test]
fn arms_interfere_by_the_autocorrelation_of_their_field() -> OpmResult<()> {
    let gaussian: Vec<(f64, f64)> = (-40..=40)
        .map(|i| 5.0 * f64::from(i))
        .map(|x| (x, 1e-6 * (-0.5 * (x / 20.0).powi(2)).exp()))
        .collect();
    let total: f64 = gaussian.iter().map(|(_, energy)| energy).sum();
    let of_arms = |rays: &[Ray], delay| {
        interference_of([rays.to_vec(), over_another_arm(rays, delay)].concat())
    };
    for gdd in [0.0, 0.1, 5.0] {
        let pulse = chirped(&gaussian, gdd)?;
        for delay in [0.0, 0.05, 0.15] {
            let sum = |f: fn(f64) -> f64| -> f64 {
                gaussian.iter().map(|(omega, e)| e * f(omega * delay)).sum()
            };
            let expected = sum(f64::cos).hypot(sum(f64::sin)) / total;
            let share = of_arms(&pulse, delay)?.expect("the arms interfere");
            assert_abs_diff_eq!(share, expected, epsilon = 1e-9);
        }
        assert_eq!(of_arms(&pulse, 0.155)?, None);
        assert_eq!(of_arms(&pulse, 10.0)?, None);
    }
    let pulse = beamlet(gaussian.iter().map(|(time, energy)| (0.0, *time, *energy)))?;
    for (samples_later, delay) in [(0, 0.0), (4, 20.0), (12, 60.0)] {
        let later = gaussian.iter().skip(samples_later);
        let expected = gaussian
            .iter()
            .zip(later)
            .map(|((_, a), (_, b))| (a * b).sqrt());
        let share = of_arms(&pulse, delay)?.expect("the arms interfere");
        assert_abs_diff_eq!(share, expected.sum::<f64>() / total, epsilon = 1e-9);
    }
    assert_eq!(of_arms(&pulse, 150.0)?, None);
    let lines = beamlet([(0.0, 0.0, 1e-6), (10.0, 0.01, 1e-6), (30.0, 0.03, 1e-6)])?;
    let share = of_arms(&lines, 0.0)?.expect("the arms interfere");
    assert_abs_diff_eq!(share, 1.0, epsilon = 1e-9);
    assert_eq!(of_arms(&lines, 0.01)?, None);
    Ok(())
}
/// Only light that was split and meets again in the same cells interferes. Beside the first ray, none
/// of these does: an arm that is longer, one in another cell, light on the same path, and light of
/// another source or start point, as the part of a beam that ran beside a component. An arm that is
/// longer by rounding alone does.
#[test]
fn only_split_light_that_meets_again_interferes() -> OpmResult<()> {
    let source = Uuid::new_v4();
    let ray = |source, beamlet, x| -> OpmResult<Ray> {
        let mut ray = arriving(1e-6, 100.0, x)?;
        let tag = SourceSample::new(source, beamlet, 0)?;
        ray.set_start(ray.time(), Length::default(), tag);
        Ok(ray)
    };
    let first = ray(source, 0, 2.0)?;
    let other_arm = |ray, delay| over_another_arm(&[ray], delay);
    for beside in [
        other_arm(first.clone(), 1.0),
        other_arm(ray(source, 0, -2.0)?, 0.0),
        vec![ray(source, 1, 2.0)?],
        other_arm(ray(Uuid::new_v4(), 0, 2.0)?, 0.0),
        other_arm(ray(source, 1, 2.0)?, 0.0),
    ] {
        assert_eq!(
            interference_of([vec![first.clone()], beside].concat())?,
            None
        );
    }
    let both = [vec![first.clone()], other_arm(first, 1e-12)].concat();
    let share = interference_of(both)?.expect("the arms interfere");
    assert_relative_eq!(share, 1.0, max_relative = 1e-12);
    Ok(())
}
/// Splitters that transmit T = 0.9 send T² of the light over one arm of a Mach-Zehnder interferometer
/// into the output along the axis, and (1 − T)² over the other, which is equally long. In a crystal
/// behind it, the fluence may change by 2·T·(1 − T)/(T² + (1 − T)²) = 0.18/0.82 = 22 %, as its report
/// warns.
#[test]
fn the_report_warns_about_an_interferometer_in_front_of_the_medium() -> OpmResult<()> {
    let (mut scenery, [source, _, _, _, _, output, _]) = mach_zehnder(percent!(90.0))?;
    let plane = millimeter!(f64::INFINITY);
    let medium = flat(SIGMA_E, 0.0, DOPANTS)?;
    let crystal = Lens::new("crystal", plane, plane, millimeter!(10.0), medium)?;
    let crystal = scenery.add_node(crystal)?;
    scenery.connect_nodes(output, "output_1", crystal, "input_1", millimeter!(50.0))?;
    let mut document = OpmDocument::new(scenery);
    let scenario = document.add_pump_scenario("pumped");
    document
        .pump_scenario_mut(scenario)
        .expect("the scenario was just added")
        .set_config(
            crystal,
            PumpConfig::new(amplifier(2.0)?.into(), PumpSource::Const),
        );
    let mut config = RayTraceConfig::default();
    let light = round_collimated_ray_builder(millimeter!(1.0), joule!(1e-3), 3)?;
    config.map_source(source, light);
    let analyzer = document.add_analyzer(AnalyzerType::RayTrace(config));
    document
        .analyzer_mut(analyzer)
        .expect("the analyzer was just added")
        .set_pump_scenarios(vec![scenario]);
    let reports = document.analyze()?;
    let notes: Vec<&str> = reports[0]
        .node_reports()
        .iter()
        .flat_map(NodeReport::notes)
        .map(|note| note.message.as_str())
        .collect();
    let warns = |note: &&str| {
        note.contains("in pass 1, the same light arrives over several paths")
            && note.contains("off by up to 22 %")
    };
    assert!(notes.iter().any(warns), "{notes:?}");
    Ok(())
}
/// A pass that does not deplete the medium is exact with any rays, cells and times: every ray finds
/// the inversion of the pump.
#[test]
fn a_pass_without_depletion_is_not_warned_about() -> OpmResult<()> {
    let model = amplifier(5.0)?.with_depletion(false);
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    for _ in 0..2 {
        let rays = vec![arriving(0.1, 0.0, 0.0)?];
        assert_eq!(warnings_of(&model, &mut body, rays)?, []);
    }
    Ok(())
}
/// Another inversion or grid leaves the treatment of the light and the maps in the report as they
/// were set, so that an editor can change one without resetting the other.
#[test]
fn another_inversion_keeps_the_other_settings() -> OpmResult<()> {
    let model = amplifier(5.0)?
        .with_fluence_step(0.05)?
        .with_depletion(false)
        .with_inversion_maps(true);
    let level = InversionLevel::AxialGain(3.0);
    let other = model.with_inversion(level, None, (4, 5, 6))?;
    assert_eq!((other.level(), other.grid()), (level, (4, 5, 6)));
    assert_eq!(other.reference_wavelength(), None);
    assert_eq!((other.fluence_step(), other.depletion()), (0.05, false));
    assert!(other.inversion_maps());
    assert!(model.with_inversion(level, None, (0, 5, 6)).is_err());
    Ok(())
}
/// A round beam on 32 × 32 cells needs 5 · 32² · π/4 = 4021.2 rays, whatever the cells along the
/// axis; without depletion, their number does not matter.
#[test]
fn the_grid_tells_how_many_rays_a_beam_needs() -> OpmResult<()> {
    let model = SpectralGain::default();
    assert_eq!(model.rays_for_round_beam(), Some(4022.0));
    let level = model.level();
    let longer = model.with_inversion(level, None, (32, 32, 99))?;
    assert_eq!(longer.rays_for_round_beam(), Some(4022.0));
    assert_eq!(model.with_depletion(false).rays_for_round_beam(), None);
    Ok(())
}
/// The photons the light gains are the ions the medium loses, also where a tilted face cuts the
/// cells, for two wavelengths and with absorption by the dopant and the host. The balance compares
/// the energies of the rays with the grid, relative to all photons and excited ions there were, so
/// it also holds for light too weak to change the medium. The sums over some hundred slices round to
/// 10⁻¹⁴: 10⁻¹².
///
/// The strong light extracts more than 1 % of these photons and ions, so an error of 10⁻¹⁰ in what it
/// extracts would show. It arrives over 0.7 lifetimes of the excited ions, and those that decay in
/// between are not lost to the light.
#[test]
fn the_photon_balance_of_a_pass_closes() -> OpmResult<()> {
    let mut material = flat(SIGMA_E, 2e-20, DOPANTS)?;
    material.optical.absorption =
        AbsorptionModel::new_lambert_beer_constant(LinearNumberDensity::new::<per_meter>(20.0))?;
    let rear = Isometry::new(millimeter!(0.0, 0.0, 10.0), degree!(0.0, 10.0, 0.0))?;
    let mut body = Extruded::new(
        Isometry::identity(),
        Face::new(SurfaceShape::Plane, Isometry::identity()),
        Face::new(SurfaceShape::Plane, rear),
        Outline::new(
            RectangleShape::new(millimeter!(10.0), millimeter!(10.0))?,
            None,
        )?,
        material,
    )?;
    let level = InversionLevel::AxialGain(5.0);
    let model = SpectralGain::new(level, Some(nanometer!(800.0)), (8, 8, 8))?;
    let config = PumpConfig::new(GainModel::None, PumpSource::Const);
    let inversion = model.build_inversion(&body, &config)?;
    *body.inversion_mut() = inversion;
    for energy in [0.01, 1e-12] {
        let mut rays = Vec::new();
        for (number, x) in (0_u8..).zip([-4.4, -3.1, -1.9, -0.3, 0.9, 2.2, 3.4, 4.6]) {
            for nm in [800.0, 900.0] {
                rays.push(arriving_at(
                    nm,
                    energy,
                    0.1 * LIFETIME * f64::from(number),
                    x,
                )?);
            }
        }
        pass(&model, &mut body, rays)?;
        let summary = *summaries(&body).last().unwrap();
        let balance = summary.reliability.unwrap().photon_balance;
        assert!(balance.abs() < 1e-12, "{summary:?}");
        if energy > 1e-3 {
            let photon = photon_energy(nanometer!(800.0)).get::<joule>();
            let ions = excited_ions(&body) + 0.16 / photon;
            let turned_over = summary.extracted.get::<joule>() / photon;
            assert!(turned_over > 0.01 * ions, "{turned_over} of {ions}");
        }
    }
    Ok(())
}
/// In a medium without excited ions and without absorption the light stays as it is, so a cell sees
/// the fluence `F/F_sat` of the light alone, and the slices can be counted by hand. At a step of 0.1,
/// 0.35 in one pulse takes 4 slices, and so do 0.17 and 0.18 one after the other. The second slice
/// then holds the end of the first pulse and the beginning of the second.
#[test]
fn the_slices_of_a_pass_are_counted() -> OpmResult<()> {
    let model = amplifier(1.0)?.with_fluence_step(0.1)?;
    let saturation = saturation_fluence(SIGMA_E);
    for (pulses, slices) in [(&[0.35][..], 4), (&[0.17, 0.18][..], 4), (&[0.05][..], 1)] {
        let mut body = prepared(&model, PumpSource::Unpumped, flat(SIGMA_E, 0.0, DOPANTS)?)?;
        let rays = (0_u8..)
            .zip(pulses)
            .map(|(time, share)| arriving(share * saturation, f64::from(time), 0.0))
            .collect::<OpmResult<Vec<_>>>()?;
        pass(&model, &mut body, rays)?;
        let reliability = summaries(&body)[0].reliability.unwrap();
        assert_eq!(reliability.slices, slices, "{pulses:?}");
    }
    Ok(())
}
/// The report states how finely a pass is resolved. An even beam of 8 × 32 rays that fills 8 × 8 cells
/// has 4 rays in every cell, and the smaller radius along x, where `n = 8` rays cover `d = 8` cells:
/// `2·d/√12·√(1 − 1/n²)` (see [`a_beam_too_narrow_for_the_cells_is_warned_about`]).
///
/// Every warning of the passes is a note in the report as well: too few rays and too few cells for
/// two passes along the same path, of which the second begins before the first has left. Without
/// depletion there is nothing to warn about, and one note says that it is turned off. Rounding: 10⁻¹².
#[test]
fn the_report_tells_how_reliable_the_passes_are() -> OpmResult<()> {
    let level = InversionLevel::AxialGain(5.0);
    let model = SpectralGain::new(level, Some(nanometer!(800.0)), (8, 8, 1))?;
    let notes_of = |body: &Extruded| -> OpmResult<Vec<ReportNote>> {
        let population = body.inversion().and_then(Inversion::as_population).unwrap();
        let report = population.node_report("lens", "head", "uuid")?;
        Ok(report.notes().to_vec())
    };
    let mut body = prepared(&model, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    let mut warnings = warnings_of(&model, &mut body, even_beam(0.0, 10.0, (8, 32), 1, 0.0)?)?;
    let reliability = summaries(&body)[0].reliability.unwrap();
    let radius = 2.0 * 8.0 / 12.0_f64.sqrt() * (1.0 - 1.0 / 64.0_f64).sqrt();
    assert_relative_eq!(reliability.rays_per_cell, 4.0, max_relative = 1e-12);
    assert_relative_eq!(reliability.cells_per_radius, radius, max_relative = 1e-12);

    let narrow = even_beam(0.0, 2.5, (4, 4), 1, 10.0)?;
    warnings.extend(warnings_of(&model, &mut body, narrow)?);
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    let notes = notes_of(&body)?;
    assert_eq!(notes.len(), 4, "{notes:?}");
    for (note, warning) in notes.iter().zip(&warnings) {
        assert_eq!(note.level, ReportLevel::Warning);
        assert_eq!(note.message, format!("Unreliable result: {warning}"));
    }

    let frozen = model.with_depletion(false);
    let mut body = prepared(&frozen, PumpSource::Const, flat(SIGMA_E, 0.0, DOPANTS)?)?;
    pass(&frozen, &mut body, vec![arriving(1.0, 0.0, 0.0)?])?;
    assert_eq!(summaries(&body)[0].reliability, None);
    let notes = notes_of(&body)?;
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].level, ReportLevel::Info);
    assert!(notes[0].message.contains("turned off"), "{notes:?}");
    Ok(())
}
/// The report shows how the inversion is distributed only on request, across the beam and along the
/// axis, before the first and after the last pass. The maps across the beam add up to the energies
/// the tables of the report state.
/// Rounding: 10⁻¹².
///
/// Three pulses pass the same cells, 1 mm beside the axis, the last two of them in one pass. They span
/// half a lifetime of the excited ions, so the whole medium decays by the factor e⁻⁰·⁵, and only these
/// cells lose more.
#[test]
fn the_report_maps_the_inversion_on_request() -> OpmResult<()> {
    let level = InversionLevel::AxialGain(5.0);
    let plain = SpectralGain::new(level, Some(nanometer!(800.0)), (4, 4, 8))?;
    let mapped = plain.with_inversion_maps(true);
    let report_of = |model: &SpectralGain| -> OpmResult<NodeReport> {
        let mut body = prepared(model, decaying_pump()?, flat(SIGMA_E, 0.0, DOPANTS)?)?;
        let pulse = |energy, lifetimes: f64| arriving(energy, lifetimes * LIFETIME, 1.0);
        pass(model, &mut body, vec![pulse(0.05, 0.0)?])?;
        pass(model, &mut body, vec![pulse(0.1, 0.2)?, pulse(0.01, 0.5)?])?;
        let population = body.inversion().and_then(Inversion::as_population).unwrap();
        population.node_report("lens", "head", "uuid")
    };
    let names = |report: &NodeReport| -> Vec<String> {
        let properties = report.properties().iter();
        properties.map(|(name, _)| name.clone()).collect()
    };
    assert_eq!(
        names(&report_of(&plain)?),
        ["Inversion after pumping", "Passes"]
    );
    let report = report_of(&mapped)?;
    assert_eq!(
        names(&report)[2..],
        [
            "Stored fluence after pumping",
            "Stored fluence after the last pass",
            "Excited ions after pumping",
            "Excited ions after the last pass"
        ]
    );
    let Proptype::AmplifierPasses(passes) = report.properties().get("Passes")? else {
        panic!("the passes are reported as something else");
    };
    let quantity = |name: &str| -> OpmResult<MappedQuantity> {
        let Proptype::InversionMap(map) = report.properties().get(name)? else {
            panic!("'{name}' is not a map");
        };
        Ok(map.quantity.clone())
    };
    let fluence = |name: &str| -> OpmResult<Vec<f64>> {
        let MappedQuantity::StoredFluence { cells, .. } = quantity(name)? else {
            panic!("'{name}' is not a fluence");
        };
        Ok(cells
            .iter()
            .flatten()
            .map(|fluence| fluence.value)
            .collect())
    };
    let pumped = fluence("Stored fluence after pumping")?;
    let left = fluence("Stored fluence after the last pass")?;
    let left_in_table = passes.passes[1].stored_energy_left;
    for (map, stored) in [(&pumped, passes.stored_energy), (&left, left_in_table)] {
        let mapped = map.iter().sum::<f64>() * 0.0025_f64.powi(2);
        assert_relative_eq!(mapped, stored.value, max_relative = 1e-12);
    }
    let decay = f64::exp(-0.5);
    let shares = pumped
        .iter()
        .zip(&left)
        .map(|(before, after)| after / before);
    let (decayed, depleted): (Vec<f64>, Vec<f64>) =
        shares.partition(|share| relative_eq!(*share, decay, max_relative = 1e-12));
    assert_eq!((decayed.len(), depleted.len()), (15, 1), "{depleted:?}");
    assert!(depleted[0] < decay, "{depleted:?}");

    let share = |name: &str| -> OpmResult<f64> {
        let MappedQuantity::ExcitedShare { cells, .. } = quantity(name)? else {
            panic!("'{name}' is not a share");
        };
        Ok(cells[(2, 0)].unwrap())
    };
    // Along x, the light passes the third of four cells.
    let after_pumping = share("Excited ions after pumping")?;
    assert!(share("Excited ions after the last pass")? < decay * after_pumping);
    Ok(())
}
/// A file that does not say whether to show maps of the inversion is read without them, as they
/// change no result, and one that does is read as written.
#[test]
fn a_file_may_leave_out_the_maps() -> OpmResult<()> {
    let model = amplifier(2.0)?;
    let mapped = model.with_inversion_maps(true);
    let written = ron::to_string(&mapped).unwrap();
    assert_eq!(ron::from_str(&written), Ok(mapped));
    let lacking = written.replace(",inversion_maps:true", "");
    assert_ne!(lacking, written);
    assert_eq!(ron::from_str(&lacking), Ok(model));
    assert!(!SpectralGain::default().inversion_maps());
    Ok(())
}
