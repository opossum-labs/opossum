//! The profile the coherent fields give.

use super::coherent_field::profile_from_coherent_field;
use super::ray_tubes::profile_from_ray_tubes;
use super::test_helper::{
    beamlet_lit_in_the_middle, chirp, chirped_beamlet, energy_of, fourier_limit, one_beamlet,
    powers, rays_of, spectrum_of,
};
use super::time_profile::{ProfileMethod, ProfileResult};
use crate::distributions::energy::UniformDist;
use crate::distributions::position::Hexapolar;
use crate::distributions::spectral::temporal_envelope::{TempFlatTop, TemporalEnvelope};
use crate::distributions::spectral::{
    ContinuousSpectrum, Gaussian, LaserLines, NarrowbandPulse, SpecDistType,
};
use crate::error::OpmResult;
use crate::light::lightdata::ray_data_source::{CollimatedSrc, RayDataSource};
use crate::light::{Ray, Rays, SourceSample, SurfaceOutcome};
use crate::utils::physical_constants::speed_of_light_in_vacuum;
use crate::{joule, millimeter, nanometer};
use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::Complex;
use std::f64::consts::PI;
use uom::si::f64::Time;
use uom::si::time::picosecond;
use uuid::Uuid;

/// Without a phase the field is Fourier limited. Its FWHM is 4·ln2/Δω_S ≈ 163 fs, up to the
/// part of the λ² weight that is not Gaussian in ω, of order (10/1054)² ≈ 1e-4. The field is
/// sampled Δt ≈ 7.6 fs apart (an eighth of 2π/Δω over 1024 to 1084 nm), with σ ≈ 69 fs:
///
/// - The highest sample may miss the peak by Δt/2 and lie lower by (Δt/2)²/(2σ²) ≈ 0.15 %;
///   the half maximum drops with it and widens the FWHM by that over 2·ln2, 0.18 fs.
/// - The crossings are interpolated linearly: per side Δt²/8·|P″/P′| = Δt²/8·0.33/σ ≈ 0.04 fs.
///
/// The width is right to 0.5 fs. Over its window the profile holds the energy up to e^(−32),
/// and its samples, finer than |E|² needs, sum it exactly: 1 J to 1e-6.
#[test]
fn a_fourier_limited_gaussian_has_its_time_bandwidth_product() -> OpmResult<()> {
    let rays = chirped_beamlet(spectrum_of(121)?, 0.0)?;
    let result = profile_from_coherent_field(&rays);
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    let profile = result.profile.unwrap();
    assert_abs_diff_eq!(
        profile.fwhm().unwrap().value,
        fourier_limit(),
        epsilon = 0.5e-15
    );
    assert_relative_eq!(energy_of(&profile.samples), 1.0, max_relative = 1e-6);
    Ok(())
}
/// A linear chirp of 0.5 ps² stretches the Gaussian to τ₀·√(1 + (4·ln2·GDD/τ₀²)²) ≈ 8.5 ps,
/// τ₀ the Fourier limit. 2001 samples keep the period 2π/δω ≈ 123 ps longer than the pulse.
/// The λ² weight changes the width by order 1e-4, the sampling by less: right to 0.2 %.
#[test]
fn a_chirped_gaussian_has_its_analytic_width() -> OpmResult<()> {
    let rays = chirped_beamlet(spectrum_of(2001)?, 0.5)?;
    let result = profile_from_coherent_field(&rays);
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    let profile = result.profile.unwrap();
    let tau_0 = fourier_limit();
    let expected = tau_0 * (4.0 * f64::ln(2.0) * 0.5e-24 / (tau_0 * tau_0)).hypot(1.0);
    assert_relative_eq!(profile.fwhm().unwrap().value, expected, max_relative = 2e-3);
    assert_relative_eq!(energy_of(&profile.samples), 1.0, max_relative = 1e-6);
    Ok(())
}
/// The same chirp over 121 samples: the pulse is longer than the period, so the field would
/// overlap itself. The note names how many samples it needs, and with them the field fits.
#[test]
fn too_strong_a_chirp_for_its_sampling_is_noted() -> OpmResult<()> {
    let coarse = profile_from_coherent_field(&chirped_beamlet(spectrum_of(121)?, 0.5)?);
    assert!(coarse.profile.is_none());
    let note = coarse
        .notes
        .iter()
        .find(|n| n.contains("at least"))
        .unwrap();
    let needed: usize = note
        .split("at least ")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap();
    let fine = profile_from_coherent_field(&chirped_beamlet(spectrum_of(needed)?, 0.5)?);
    assert!(fine.notes.is_empty(), "{:?}", fine.notes);
    assert!(fine.profile.is_some());
    Ok(())
}
/// Three laser lines at 1050, 1054 and 1060 nm are no equidistant frequency grid: they are
/// left out of the coherent profile with a note.
#[test]
fn laser_lines_are_left_out_of_the_coherent_profile() -> OpmResult<()> {
    let lines = LaserLines::new(vec![
        (nanometer!(1050.0), 1.0),
        (nanometer!(1054.0), 1.0),
        (nanometer!(1060.0), 1.0),
    ])?;
    let result = profile_from_coherent_field(&one_beamlet(&lines)?);
    assert!(result.profile.is_none());
    assert!(
        result.notes.iter().any(|n| n.contains("equidistant")),
        "{:?}",
        result.notes
    );
    Ok(())
}
/// A spectrum narrower than its sampling has no pulse width to rebuild: the beamlet is left out
/// with a note that asks for a finer sampling, not for one against too strong a chirp.
///
/// - One of 121 samples carries all the energy, as behind a narrow filter: σ_ω is zero.
/// - A Gaussian of 0.1 nm FWHM sampled 1 nm apart: the neighbors of the peak carry
///   e^(−4·ln2·100) of its energy, and the window would be about 1e60 periods long.
/// - Two neighboring samples share the energy as p to 1 − p, so σ_ω = √(p·(1 − p))·δω. The
///   limit of δω/4 lies at p = 0.933: 0.94 is left out as unresolved. At 0.92 the spectrum
///   counts as resolved, but its pulse is longer than the period, which its own note says.
#[test]
fn a_spectrum_narrower_than_its_sampling_is_noted() -> OpmResult<()> {
    let narrow = Gaussian::new(
        (nanometer!(1044.0), nanometer!(1064.0)),
        21,
        nanometer!(1054.0),
        nanometer!(0.1),
        1.0,
    )?;
    for (rays, expected) in [
        (beamlet_lit_in_the_middle(&[1.0])?, "one spectral sample"),
        (chirped_beamlet(narrow, 0.0)?, "one spectral sample"),
        (
            beamlet_lit_in_the_middle(&[0.94, 0.06])?,
            "one spectral sample",
        ),
        (beamlet_lit_in_the_middle(&[0.92, 0.08])?, "at least"),
    ] {
        let result = profile_from_coherent_field(&rays);
        assert!(result.profile.is_none());
        assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
        assert!(result.notes[0].contains(expected), "{:?}", result.notes);
    }
    Ok(())
}
/// A beamlet without energy, as behind a filter that blocks it all, adds nothing to the
/// profile and is no reason for a note.
#[test]
fn a_dark_beamlet_is_left_out_without_a_note() -> OpmResult<()> {
    let dark = beamlet_lit_in_the_middle(&[])?;
    let alone = profile_from_coherent_field(&dark);
    assert_eq!(alone, ProfileResult::default());

    let lit = chirped_beamlet(spectrum_of(121)?, 0.0)?;
    let expected = profile_from_coherent_field(&lit);
    assert!(expected.profile.is_some());
    let both = rays_of(lit.iter().chain(dark.iter()).cloned().collect());
    assert_eq!(profile_from_coherent_field(&both), expected);
    Ok(())
}
/// What speaks against a source before a run agrees with what both methods make of its rays:
/// raw rays and laser lines, one or several, form no pulse, a continuous spectrum and a
/// narrowband pulse do.
#[test]
fn a_source_without_a_pulse_has_no_profile() -> OpmResult<()> {
    let single_line = LaserLines::new(vec![(nanometer!(1054.0), 1.0)])?;
    let lines = LaserLines::new(vec![
        (nanometer!(1050.0), 1.0),
        (nanometer!(1054.0), 1.0),
        (nanometer!(1060.0), 1.0),
    ])?;
    let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
    let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
    let collimated = |spectrum: SpecDistType| {
        RayDataSource::Collimated(CollimatedSrc::new(
            Hexapolar::default().into(),
            UniformDist::default().into(),
            spectrum,
        ))
    };
    let raw_rays = rays_of(vec![Ray::origin_along_z(nanometer!(1054.0), joule!(1.0))?]);
    let cases = [
        (RayDataSource::Raw(raw_rays.clone()), raw_rays, false),
        (
            collimated(single_line.clone().into()),
            one_beamlet(&single_line)?,
            false,
        ),
        (
            collimated(lines.clone().into()),
            one_beamlet(&lines)?,
            false,
        ),
        (
            collimated(spectrum_of(2001)?.into()),
            chirped_beamlet(spectrum_of(2001)?, 0.5)?,
            true,
        ),
        (collimated(pulse.clone().into()), one_beamlet(&pulse)?, true),
    ];
    for (source, rays, is_pulse) in cases {
        assert_eq!(source.reason_against_pulse().is_none(), is_pulse);
        for method in [ProfileMethod::Coherent, ProfileMethod::Incoherent] {
            assert_eq!(method.profile(&rays).profile.is_some(), is_pulse);
        }
    }
    Ok(())
}
/// A narrowband pulse has no spectral samples: its coherent profile is its envelope, the steps
/// of its ray tubes, and its display is as open to choice as theirs.
#[test]
fn a_narrowband_pulse_is_its_envelope() -> OpmResult<()> {
    let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
    let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
    let rays = one_beamlet(&pulse)?;
    let coherent = profile_from_coherent_field(&rays);
    assert!(coherent.notes.is_empty(), "{:?}", coherent.notes);
    assert_eq!(coherent, profile_from_ray_tubes(&rays));
    Ok(())
}
/// A dichroic splitter sends a part of the spectrum over one arm and the rest over the other:
/// the blue half, or the sample in the middle alone. Where both arms meet again, they form the
/// pulse of the whole spectrum, though no wavelength arrives twice.
#[test]
fn the_parts_of_a_spectrum_join_to_one_pulse() -> OpmResult<()> {
    let whole = chirped_beamlet(spectrum_of(121)?, 0.0)?;
    let expected = profile_from_coherent_field(&whole).profile.unwrap();
    for reflected in [0..60, 60..61] {
        let mut rays = Vec::new();
        for (sample, ray) in whole.iter().enumerate() {
            let mut part = ray.clone();
            part.record_surface_outcome(if reflected.contains(&sample) {
                SurfaceOutcome::Reflected
            } else {
                SurfaceOutcome::Transmitted
            });
            rays.push(part);
        }
        let joined = profile_from_coherent_field(&rays_of(rays));
        assert!(joined.notes.is_empty(), "{:?}", joined.notes);
        let joined = joined.profile.unwrap();
        assert_relative_eq!(
            joined.fwhm().unwrap().value,
            expected.fwhm().unwrap().value,
            epsilon = 0.0,
            max_relative = 1e-9
        );
        assert_relative_eq!(energy_of(&joined.samples), 1.0, max_relative = 1e-6);
    }
    Ok(())
}
/// A Fourier-limited beamlet delayed by 100 ps in both its arrival times and its optical path
/// (30 mm of vacuum) peaks at 100 ps, within half a time step of 7.6 fs. With the sign of the
/// phase turned, its field would lie at −100 ps, outside its window.
#[test]
fn a_delayed_beamlet_peaks_at_its_delay() -> OpmResult<()> {
    let delay = Time::new::<picosecond>(100.0);
    let path = delay * crate::utils::physical_constants::speed_of_light_in_vacuum();
    let mut rays = chirped_beamlet(spectrum_of(121)?, 0.0)?;
    for ray in rays.iter_mut() {
        let tag = ray.source_sample().unwrap();
        ray.set_start(ray.time() + delay, ray.path_length() + path, tag);
    }
    let profile = profile_from_coherent_field(&rays).profile.unwrap();
    let (peak_time, _) = profile
        .samples
        .iter()
        .max_by(|a, b| a.1.value.total_cmp(&b.1.value))
        .unwrap();
    assert_abs_diff_eq!(peak_time.value, 100e-12, epsilon = 3.9e-15);
    assert_relative_eq!(energy_of(&profile.samples), 1.0, max_relative = 1e-6);
    Ok(())
}
/// The profile is that of the fields summed up directly, Σ_k √(E_k·δω/2π)·e^(i·ω_k·(L_k/c − t)), also
/// where no time grid suits all light: two chirped pulses with different spectra and samplings,
/// 3.7 ps apart, of which the first has lost two samples at its edge and one behind a gap.
///
/// Each field ends at the window of its pulse. The light outside it, of the cut edges and of the
/// gap, has less than 2e-9 of the power a² of the strongest sample. The bound below is 4e-11 of the
/// square of all amplitudes together, some (30·a)², so twenty times as much.
///
/// The phases reach ω·12 ps ≈ 2.2e4 rad. Some four roundings of 2^(−53) in each of both sums make
/// them err by 2e-11 rad, and the chirp of the transform adds less than 1e-12. The power errs by
/// at most twice that times the square of the sum of all amplitudes.
#[test]
fn pulses_of_different_spectra_are_summed_up_on_one_time_grid() -> OpmResult<()> {
    let early = chirped_beamlet(spectrum_of(121)?, 0.02)?;
    let range = (nanometer!(1032.0), nanometer!(1068.0));
    let spectrum = Gaussian::new(range, 90, nanometer!(1050.0), nanometer!(6.0), 1.0)?;
    let late = chirped_beamlet(spectrum, -0.03)?;
    let kept = |ray: &&Ray| ![0, 1, 6].contains(&ray.source_sample().unwrap().sample);
    let early: Vec<Ray> = early.iter().filter(kept).cloned().collect();
    let delay = Time::new::<picosecond>(3.7);
    let mut late: Vec<Ray> = late.iter().cloned().collect();
    for ray in &mut late {
        let path = ray.path_length() + delay * speed_of_light_in_vacuum();
        ray.set_start(ray.time() + delay, path, ray.source_sample().unwrap());
    }

    // for each pulse the amplitude, the frequency and the phase delay of each ray
    let terms_of = |rays: &[Ray]| -> Vec<(f64, f64, f64)> {
        let c = speed_of_light_in_vacuum();
        let omega = |ray: &Ray| 2.0 * PI * (c / ray.wavelength()).value;
        let sample = |ray: &Ray| f64::from(ray.source_sample().unwrap().sample);
        let (start, end) = (rays.first().unwrap(), rays.last().unwrap());
        let d_omega = ((omega(end) - omega(start)) / (sample(end) - sample(start))).abs();
        rays.iter()
            .map(|ray| {
                let amplitude = (ray.energy().value * d_omega / (2.0 * PI)).sqrt();
                (amplitude, omega(ray), (ray.path_length() / c).value)
            })
            .collect()
    };
    let pulses = [terms_of(&early), terms_of(&late)];
    let tolerance: f64 = pulses
        .iter()
        .map(|terms| 2.0 * terms.iter().map(|term| term.0).sum::<f64>().powi(2) * 2.1e-11)
        .sum();

    let result = profile_from_coherent_field(&rays_of([early, late].concat()));
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    for (time, power) in result.profile.unwrap().samples {
        let direct: f64 = pulses
            .iter()
            .map(|terms| {
                terms
                    .iter()
                    .map(|(a, omega, delay)| Complex::from_polar(*a, omega * (delay - time.value)))
                    .sum::<Complex<f64>>()
                    .norm_sqr()
            })
            .sum();
        assert_abs_diff_eq!(power.value, direct, epsilon = tolerance);
    }
    Ok(())
}
/// Light from 169 start points, more than there are parts, gives the profile of the same light from
/// one start point, and the very same numbers on one thread and on four.
///
/// Each beamlet holds 1/169 of the energy and has the same phases, so only the sum of the 169
/// powers is rounded, by 169·2^(−53) ≈ 2e-14 of it, and the energies and their square roots.
#[test]
fn the_profile_does_not_depend_on_the_number_of_threads() -> OpmResult<()> {
    let spectrum = ContinuousSpectrum::new(spectrum_of(121)?, chirp(0.02)?);
    let energy = UniformDist::new(joule!(1.0))?;
    let positions = Hexapolar::new(millimeter!(1.0), 7)?;
    let rays = Rays::new_collimated_with_spectrum(&spectrum, &energy, &positions)?;
    let profile_on = |threads| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
        let pool = pool.build().unwrap();
        pool.install(|| profile_from_coherent_field(&rays).profile.unwrap())
    };
    let profile = profile_on(1);
    assert_eq!(profile, profile_on(4));

    let single = profile_from_coherent_field(&one_beamlet(&spectrum)?);
    let reference = powers(&single.profile.unwrap());
    let peak = reference.iter().copied().fold(0.0, f64::max);
    assert_eq!(profile.samples.len(), reference.len());
    for (power, single) in powers(&profile).iter().zip(&reference) {
        assert_abs_diff_eq!(*power, *single, epsilon = 1e-13 * peak);
    }
    Ok(())
}
/// The same halves, half a wavelength apart, from two sources: beamlets of different sources
/// add in power and do not interfere, so together they give the power of the single beamlet.
#[test]
fn two_sources_add_in_power() -> OpmResult<()> {
    let single = chirped_beamlet(spectrum_of(121)?, 0.0)?;
    let reference = powers(&profile_from_coherent_field(&single).profile.unwrap());
    let peak = reference.iter().copied().fold(0.0, f64::max);
    let mut rays = Vec::new();
    for ray in single.iter() {
        let mut half = ray.clone();
        half.scale_energy(0.5)?;
        let mut other = half.clone();
        let tag = other.source_sample().unwrap();
        let moved = SourceSample::new(
            Uuid::from_u128(7),
            tag.beamlet as usize,
            tag.sample as usize,
        )?;
        let path = other.path_length() + other.wavelength() * 0.5;
        other.set_start(other.time(), path, moved);
        rays.extend([half, other]);
    }
    let profile = powers(&profile_from_coherent_field(&rays_of(rays)).profile.unwrap());
    for (power, single) in profile.iter().zip(&reference) {
        assert_abs_diff_eq!(*power, *single, epsilon = 1e-12 * peak);
    }
    Ok(())
}
/// The RMS duration holds the Fourier limit: σ_t² = σ₀² + (GDD·σ_ω)², with σ₀ = 1/(2·σ_ω) the
/// limit of a Gaussian, τ₀/√(8·ln2) ≈ 69 fs, and GDD·σ_ω the spread of the arrival times. The
/// spread is 0 without a chirp and 72 fs, about the limit, with 0.01 ps².
///
/// Joining the samples, Δt ≈ 7.6 fs apart, by straight lines adds Δt²/6 to σ_t², 0.1 % of σ_t
/// at the limit. The λ² weight changes the width by order 1e-4. 0.15 % covers both.
#[test]
fn the_rms_duration_holds_the_fourier_limit() -> OpmResult<()> {
    let limit = fourier_limit() / (8.0 * f64::ln(2.0)).sqrt();
    for gdd in [0.0, 0.01] {
        let rays = chirped_beamlet(spectrum_of(121)?, gdd)?;
        let profile = profile_from_coherent_field(&rays).profile.unwrap();
        let spread = gdd * 1e-24 / (2.0 * limit);
        assert_relative_eq!(
            profile.rms_duration().unwrap().value,
            limit.hypot(spread),
            epsilon = 0.0,
            max_relative = 1.5e-3
        );
    }
    Ok(())
}
