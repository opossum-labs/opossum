//! The profile the ray tubes give.

use super::ray_tubes::profile_from_ray_tubes;
use super::test_helper::{
    arm, beamlet_lit_in_the_middle, chirped_beamlet, energy_of, one_beamlet, power_at, rays_of,
    spectrum_of, tagged,
};
use super::time_profile::{ProfileDisplay, ProfileMethod};
use crate::distributions::spectral::temporal_envelope::{
    TempFlatTop, TempGaussian, TemporalEnvelope,
};
use crate::distributions::spectral::{Gaussian, LaserLines, NarrowbandPulse, central_wavelength};
use crate::error::OpmResult;
use crate::light::{Ray, Rays, SourceSample, SurfaceOutcome};
use crate::utils::physical_constants::speed_of_light_in_vacuum;
use crate::utils::to_f64;
use crate::{joule, meter, nanometer};
use approx::{assert_abs_diff_eq, assert_relative_eq};
use num_traits::Zero;
use std::f64::consts::PI;
use uom::si::f64::{Length, Time};
use uom::si::time::{picosecond, second};
use uuid::Uuid;

/// Rays at 0, 2, 4, 2 and 0 ps with 1 J each fold back at 4 ps. Each tube carries 1 J over
/// 2 ps, the end halves 0.5 J over 1 ps before 0 ps. Both branches add up, so the power is
/// 1 J/ps from −1 to 4 ps; one branch alone would give half of it.
///
/// - As steps the FWHM is the full 5 ps.
/// - As midpoints the steps [−1, 0], [0, 2] and [2, 4] ps give the points (−0.5 ps, 1),
///   (1 ps, 1) and (3 ps, 1) between zero at −1 and at 4 ps. Half height is crossed at −0.75
///   and 3.5 ps: 4.25 ps.
#[test]
fn tubes_that_fold_back_add_up() -> OpmResult<()> {
    let rays = (0..5)
        .zip([0.0, 2.0, 4.0, 2.0, 0.0])
        .map(|(sample, ps)| tagged(ps, 1.0, sample, 800.0))
        .collect::<OpmResult<Vec<Ray>>>()?;
    let result = profile_from_ray_tubes(&rays_of(rays));
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    let mut profile = result.profile.unwrap();
    for ps in [-0.5, 0.5, 1.5, 2.5, 3.5] {
        assert_relative_eq!(power_at(&profile, ps), 1e12, max_relative = 1e-12);
    }
    assert_eq!(power_at(&profile, -1.5), 0.0);
    assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 4.25);
    profile.display = ProfileDisplay::Exact;
    assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 5.0);
    assert_relative_eq!(energy_of(&profile.samples), 5.0, max_relative = 1e-12);
    Ok(())
}
/// A flat top of 300 ps sampled at the centers of 6 cells, 50 ps apart: the tubes rebuild it
/// exactly, 1 J over 300 ps from −150 to 150 ps.
///
/// - As steps the edges are as sharp as the flat top itself: the FWHM is 300 ps.
/// - As midpoints the curve rises from zero at −150 ps to the middle of the outer half tube at
///   −137.5 ps and crosses half its height at −143.75 ps, likewise at the end: 287.5 ps.
#[test]
fn a_narrowband_flat_top_is_rebuilt_exactly() -> OpmResult<()> {
    let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
    let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
    let rays = one_beamlet(&pulse)?;
    let result = profile_from_ray_tubes(&rays);
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    let mut profile = result.profile.unwrap();
    for ps in [-149.0, -100.0, 0.0, 75.0, 149.0] {
        assert_relative_eq!(power_at(&profile, ps), 1.0 / 300e-12, max_relative = 1e-9);
    }
    assert_eq!(profile.display, ProfileDisplay::Midpoints);
    assert_relative_eq!(
        profile.fwhm().unwrap().get::<picosecond>(),
        287.5,
        max_relative = 1e-9
    );
    profile.display = ProfileDisplay::Exact;
    assert_relative_eq!(
        profile.fwhm().unwrap().get::<picosecond>(),
        300.0,
        max_relative = 1e-9
    );
    Ok(())
}
/// The energies of a flat top of 300 ps in the samples of [`pulse_arriving`].
const FLAT_TOP: [f64; 6] = [1.0; 6];

/// The same pulse from several start points, with one sample per 50 ps from 2.5 ns on.
///
/// # Arguments
///
/// * `energies` - the energy of each sample in J.
/// * `delays` - how much later than the first one each start point arrives.
fn pulse_arriving(energies: &[f64], delays: &[Time]) -> OpmResult<Rays> {
    let mut rays = Vec::new();
    for (beamlet, delay) in delays.iter().enumerate() {
        for (sample, energy) in energies.iter().enumerate() {
            let mut ray = Ray::origin_along_z(nanometer!(800.0), joule!(*energy))?;
            let time = Time::new::<picosecond>(2500.0 + 50.0 * to_f64(sample)) + *delay;
            let tag = SourceSample::new(Uuid::nil(), beamlet, sample)?;
            ray.set_start(time, Length::zero(), tag);
            rays.push(ray);
        }
    }
    Ok(rays_of(rays))
}
/// The spacing of two neighboring `f64` at 2.5 ns, 2^(−81) s.
fn last_digit() -> Time {
    Time::new::<second>(2.0_f64.powi(-81))
}
/// Light that arrives from seven start points at one time but for the last digits shows the same
/// pulse as light from one of them: 287.5 ps as in [`a_narrowband_flat_top_is_rebuilt_exactly`].
/// The edges move by two units of the last digit, 1e-24 s, and the tubes of 25 ps change their
/// length by as much, 4e-14 of it, so 1e-12 holds for the width and for the energy.
#[test]
fn rounded_arrival_times_make_no_steps() -> OpmResult<()> {
    let delays = [0.0, 1.0, 0.0, 2.0, 1.0, 2.0, 0.0].map(|digits| digits * last_digit());
    for method in [ProfileMethod::Incoherent, ProfileMethod::Coherent] {
        for count in [1, delays.len()] {
            let rays = pulse_arriving(&FLAT_TOP, delays.get(..count).unwrap())?;
            let profile = method.profile(&rays).profile.unwrap();
            assert_relative_eq!(
                profile.fwhm().unwrap().get::<picosecond>(),
                287.5,
                max_relative = 1e-12
            );
            let energy = 6.0 * to_f64(count);
            assert_relative_eq!(energy_of(&profile.samples), energy, max_relative = 1e-12);
            // the two ends of each of the 7 tubes, and zero before and behind them
            assert_eq!(profile.samples.len(), 16, "{method}, {count} start points");
            // the middles of the 7 tubes, and zero before and behind them
            assert_eq!(profile.displayed().len(), 9, "{method}, {count} points");
        }
    }
    Ok(())
}
/// Three start points send the same rising pulse, 30 fs apart. The shown curve rises as steadily as that
/// of one of them, without a jump where the steps of the three start points change.
///
/// Samples of 1, 3, 5 and 7 J, 50 ps apart, span tubes of 2, 4 and 6 J, whose middles lie at 25, 75 and
/// 125 ps with 0.04, 0.08 and 0.12 J/ps. Between the outer two, one start point delayed by d shows
/// 0.02 J/ps + 0.0008 J/ps²·(t − d), and all three 0.06 J/ps + 0.0024 J/ps²·(t − 0.03 ps). The five middles
/// from 25.06 to 125 ps lie on this line. If the steps were added up first, the curve would jump from
/// 0.16 to 0.20 J/ps at 50 ps, where the line is at 0.18 J/ps.
///
/// Times of 2.6 ns are rounded by 5e-25 s, 1e-14 of a tube, so 1e-12 holds for the power.
#[test]
fn start_points_slightly_apart_show_no_stairs() -> OpmResult<()> {
    let delays = [0.0, 0.03, 0.06].map(Time::new::<picosecond>);
    let rays = pulse_arriving(&[1.0, 3.0, 5.0, 7.0], &delays)?;
    for method in [ProfileMethod::Incoherent, ProfileMethod::Coherent] {
        let profile = method.profile(&rays).profile.unwrap();
        let on_the_line: Vec<(f64, f64)> = profile
            .displayed()
            .iter()
            .map(|(time, power)| (time.get::<picosecond>() - 2500.0, power.value * 1e-12))
            .filter(|(ps, _)| (25.05..125.01).contains(ps))
            .collect();
        assert_eq!(on_the_line.len(), 5, "{method}: {on_the_line:?}");
        for (ps, power) in on_the_line {
            let expected = 0.0024_f64.mul_add(ps - 0.03, 0.06);
            assert_relative_eq!(power, expected, max_relative = 1e-12);
        }
    }
    Ok(())
}
/// Two paths of one start position that arrive at the same time and in phase: the shown curve has the
/// shape of that of one path. `Incoherent` adds up the powers, twice that of one path, and `Coherent` the
/// amplitudes, which gives four times as much. The phases agree exactly, so only the sums of a few
/// powers round.
#[test]
fn the_midpoints_hold_all_paths_and_their_interference() -> OpmResult<()> {
    let samples = [(0, 0.0), (1, 10.0), (2, 30.0), (3, 35.0)];
    let one = arm(SurfaceOutcome::Transmitted, &samples)?;
    let other = arm(SurfaceOutcome::Reflected, &samples)?;
    let alone = profile_from_ray_tubes(&rays_of(one.clone()))
        .profile
        .unwrap();
    let both = rays_of(one.into_iter().chain(other).collect());
    for (method, factor) in [
        (ProfileMethod::Incoherent, 2.0),
        (ProfileMethod::Coherent, 4.0),
    ] {
        let profile = method.profile(&both).profile.unwrap();
        // the middles of the 5 tubes, and zero before and behind them
        assert_eq!(profile.displayed().len(), 7, "{method}");
        for ((time, power), (t, p)) in profile.displayed().iter().zip(alone.displayed().iter()) {
            assert_relative_eq!(time.value, t.value, max_relative = 1e-12);
            assert_relative_eq!(power.value, factor * p.value, max_relative = 1e-12);
        }
    }
    Ok(())
}
/// A path longer by 1 nm delays its light by 3.3e-18 s, far more than rounding does: both start
/// points keep their own steps.
#[test]
fn a_real_delay_keeps_its_steps() -> OpmResult<()> {
    let delay = nanometer!(1.0) / speed_of_light_in_vacuum();
    let rays = pulse_arriving(&FLAT_TOP, &[Time::zero(), delay])?;
    let profile = profile_from_ray_tubes(&rays).profile.unwrap();
    assert_eq!(profile.samples.len(), 32);
    Ok(())
}
/// Three wavelengths that arrive at one time but for the last digit arrive at one instant: their
/// tubes have no length, and the pulse no profile.
#[test]
fn wavelengths_apart_by_rounding_arrive_at_one_instant() -> OpmResult<()> {
    let mut rays = Vec::new();
    for (sample, digits) in [0.0, 1.0, 2.0].into_iter().enumerate() {
        let mut ray = tagged(2500.0, 1.0, sample, 800.0 + to_f64(sample))?;
        let time = ray.time() + digits * last_digit();
        let tag = ray.source_sample().unwrap();
        ray.set_start(time, Length::zero(), tag);
        rays.push(ray);
    }
    let result = profile_from_ray_tubes(&rays_of(rays));
    assert!(result.profile.is_none());
    assert!(
        result.notes.iter().any(|note| note.contains("All light")),
        "{:?}",
        result.notes
    );
    Ok(())
}
/// A narrowband Gaussian pulse of 200 ps FWHM keeps its width. Its 401 samples span 4 FWHM,
/// Δ = 800/401 ≈ 2 ps apart; σ = 200/2.355 ≈ 85 ps.
///
/// - As steps the power changes only at the samples, so each half-maximum crossing lands on a
///   sample within one spacing of the true crossing: the width is right to two spacings, 2 %.
/// - As midpoints the crossings are interpolated. A step holds the mean of its two samples, and
///   joining the middles errs by second order: per side about Δ²/8·|P″/P′| = Δ²/8·0.33/σ, below
///   0.002 ps, the same again from the mean. The width is right to 0.05 ps.
#[test]
fn a_narrowband_gaussian_keeps_its_width() -> OpmResult<()> {
    let envelope = TempGaussian::new(Time::new::<picosecond>(200.0), 1.0, 401)?;
    let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::Gaussian(envelope))?;
    let mut profile = profile_from_ray_tubes(&one_beamlet(&pulse)?)
        .profile
        .unwrap();
    assert_abs_diff_eq!(
        profile.fwhm().unwrap().get::<picosecond>(),
        200.0,
        epsilon = 0.05
    );
    profile.display = ProfileDisplay::Exact;
    assert_abs_diff_eq!(
        profile.fwhm().unwrap().get::<picosecond>(),
        200.0,
        epsilon = 2.0 * 800.0 / 401.0
    );
    assert_relative_eq!(energy_of(&profile.samples), 1.0, max_relative = 1e-12);
    Ok(())
}
/// A linear chirp maps ω to t = GDD·(ω − ω₀). The power is the spectral energy density over
/// ω, the Gaussian over λ times λ², over GDD; each step follows it at its middle within 1 % of
/// the peak.
#[test]
fn a_linear_chirp_follows_its_spectrum() -> OpmResult<()> {
    let (mu, fwhm) = (1054e-9, 10e-9);
    let spectrum = Gaussian::new(
        (nanometer!(1024.0), nanometer!(1084.0)),
        241,
        meter!(mu),
        meter!(fwhm),
        1.0,
    )?;
    let gdd = 1e-24 * 50.0;
    let rays = chirped_beamlet(spectrum.clone(), 50.0)?;
    let result = profile_from_ray_tubes(&rays);
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    let profile = result.profile.unwrap();
    assert_relative_eq!(energy_of(&profile.samples), 1.0, max_relative = 1e-12);

    let c = 299_792_458.0;
    let reference = central_wavelength(&spectrum.samples()?).value;
    let omega_0 = 2.0 * PI * c / reference;
    let density = |t: f64| {
        let lambda = 2.0 * PI * c / (omega_0 + t / gdd);
        let gauss = f64::exp(-4.0 * f64::ln(2.0) * ((lambda - mu) / fwhm).powi(2));
        gauss * lambda * lambda
    };
    // Each step of the profile against the expected curve at its middle, normalized to 1 J.
    let steps: Vec<(f64, f64, f64)> = profile
        .samples
        .windows(2)
        .filter(|pair| pair[0].0 < pair[1].0)
        .map(|pair| {
            let (from, to) = (pair[0].0.value, pair[1].0.value);
            (0.5 * (from + to), to - from, pair[0].1.value)
        })
        .collect();
    let norm: f64 = steps.iter().map(|(mid, len, _)| density(*mid) * len).sum();
    let peak = steps.iter().map(|(_, _, p)| *p).fold(0.0, f64::max);
    for (mid, _, power) in &steps {
        let expected = density(*mid) / norm;
        assert!(
            (power - expected).abs() < 0.01 * peak,
            "at {} ps: {power} W instead of {expected} W",
            mid * 1e12
        );
    }
    Ok(())
}
/// A spectral filter that blocks the middle of a chirped spectrum cuts a hole into the pulse,
/// whether the blocked rays stay with zero energy or are dropped. Neither is light over two
/// paths: the profile comes without notes, keeps the energy of the passed rays, and is dark
/// wherever only blocked rays arrive.
#[test]
fn a_spectral_gap_cuts_a_hole_into_a_chirped_pulse() -> OpmResult<()> {
    let spectrum = Gaussian::new(
        (nanometer!(1024.0), nanometer!(1084.0)),
        121,
        nanometer!(1054.0),
        nanometer!(10.0),
        1.0,
    )?;
    let blocked = 55..66;
    for drop in [false, true] {
        let mut rays = chirped_beamlet(spectrum.clone(), 50.0)?;
        let mut hole = (f64::INFINITY, f64::NEG_INFINITY);
        for ray in rays.iter_mut() {
            let sample = ray.source_sample().map_or(0, |tag| tag.sample as usize);
            if blocked.contains(&sample) {
                let t = ray.time().get::<second>();
                hole = (hole.0.min(t), hole.1.max(t));
                if drop {
                    ray.set_invalid();
                } else {
                    ray.scale_energy(0.0)?;
                }
            }
        }
        let passed: f64 = rays
            .iter()
            .filter(|ray| ray.valid())
            .map(|ray| ray.energy().value)
            .sum();
        let result = profile_from_ray_tubes(&rays);
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        assert_relative_eq!(energy_of(&profile.samples), passed, max_relative = 1e-12);
        let peak = profile
            .samples
            .iter()
            .map(|(_, p)| p.value)
            .fold(0.0, f64::max);
        // 50 times strictly inside the span of the blocked rays.
        for k in 1..=50 {
            let t = hole.0 + (hole.1 - hole.0) * f64::from(k) / 51.0;
            let power = power_at(&profile, t * 1e12);
            assert!(power < 1e-9 * peak, "{power} W at {} ps", t * 1e12);
        }
    }
    Ok(())
}
/// Without a phase all light of a broad spectrum arrives at once: there is no profile, and
/// the tubes have collapsed. A small chirp gives a profile, still with the note; a large
/// chirp gives none.
#[test]
fn collapsed_tubes_are_noted() -> OpmResult<()> {
    let unchirped = profile_from_ray_tubes(&chirped_beamlet(spectrum_of(61)?, 0.0)?);
    assert!(unchirped.profile.is_none());
    assert_eq!(unchirped.notes.len(), 2, "{:?}", unchirped.notes);

    // σ_ω ≈ 7.2e12 rad/s: a GDD of 0.05 ps² stretches 2·GDD·σ_ω² ≈ 5 times, 5 ps² ≈ 500.
    let slight = profile_from_ray_tubes(&chirped_beamlet(spectrum_of(61)?, 0.05)?);
    assert!(slight.profile.is_some());
    assert_eq!(slight.notes.len(), 1, "{:?}", slight.notes);
    assert!(slight.notes[0].starts_with("100.0 %"), "{:?}", slight.notes);

    let strong = profile_from_ray_tubes(&chirped_beamlet(spectrum_of(61)?, 5.0)?);
    assert!(strong.profile.is_some());
    assert!(strong.notes.is_empty(), "{:?}", strong.notes);
    Ok(())
}
/// A beamlet over two paths gives the sum of what each path gives alone: no tube joins rays of
/// different paths. `Incoherent` adds up their powers, `Coherent` the amplitudes of the one
/// wavelength they have, here in phase. The samples of one arm arrive 10 ps apart.
///
/// - The other arm arrives 1 ns later.
/// - It lost its samples 2 and 3, so it arrives as two chains. Taken as one beamlet, the
///   samples of the first arm would fill the gap.
/// - Its samples arrive in reverse order at the same times, so both arrival curves cross.
/// - A hole lets the samples 0 to 2 pass and a mirror sends the samples 3 to 5 after them
///   1 ns later. No sample arrives twice, and one tube from sample 2 to 3 would fill the 1 ns.
#[test]
fn each_path_has_its_own_tubes() -> OpmResult<()> {
    let first: Vec<(usize, f64)> = (0..6).zip([0.0, 10.0, 20.0, 30.0, 40.0, 50.0]).collect();
    let later: Vec<(usize, f64)> = first.iter().map(|(i, ps)| (*i, ps + 1000.0)).collect();
    let gap: Vec<(usize, f64)> = later
        .iter()
        .filter(|(i, _)| ![2, 3].contains(i))
        .copied()
        .collect();
    let reverse: Vec<(usize, f64)> = first.iter().map(|(i, ps)| (*i, 50.0 - ps)).collect();
    for (case, one, other) in [
        ("later", &first[..], &later[..]),
        ("with a gap", &first[..], &gap[..]),
        ("in reverse", &first[..], &reverse[..]),
        ("parted by a hole", &first[..3], &later[3..]),
    ] {
        let one = arm(SurfaceOutcome::Transmitted, one)?;
        let other = arm(SurfaceOutcome::Reflected, other)?;
        let alone = [&one, &other].map(|rays| {
            profile_from_ray_tubes(&rays_of(rays.clone()))
                .profile
                .unwrap()
        });
        let both = rays_of(one.into_iter().chain(other).collect());
        for method in [ProfileMethod::Incoherent, ProfileMethod::Coherent] {
            let profile = method.profile(&both).profile.unwrap();
            // Every 5 ps, between the ends of the tubes, which lie at multiples of 5 ps.
            for n in 0..220 {
                let ps = f64::from(n).mul_add(5.0, -17.5);
                let [one, other] = [&alone[0], &alone[1]].map(|profile| power_at(profile, ps));
                let expected = match method {
                    ProfileMethod::Incoherent => one + other,
                    ProfileMethod::Coherent => (one.sqrt() + other.sqrt()).powi(2),
                };
                assert_abs_diff_eq!(power_at(&profile, ps), expected, epsilon = 1e-3);
            }
            assert!(power_at(&profile, 502.5).abs() < 1e-3, "{case}: {method}");
            let of_rays = both.total_energy() + method.interference(&both);
            assert_relative_eq!(
                energy_of(&profile.samples),
                of_rays.value,
                max_relative = 1e-12
            );
        }
    }
    Ok(())
}
/// Only the light in collapsed tubes counts for their note, not all light of its beamlet: of two
/// arms with 0.5 J each, one is unchirped and one stretched about 500 times.
#[test]
fn only_the_collapsed_path_of_a_beamlet_is_noted() -> OpmResult<()> {
    let mut rays = Vec::new();
    for (gdd, outcome) in [
        (0.0, SurfaceOutcome::Transmitted),
        (5.0, SurfaceOutcome::Reflected),
    ] {
        for ray in chirped_beamlet(spectrum_of(61)?, gdd)?.iter() {
            let mut part = ray.clone();
            let tag = SourceSample {
                bundle: Uuid::nil(),
                ..part.source_sample().unwrap()
            };
            part.set_start(part.time(), part.path_length(), tag);
            part.scale_energy(0.5)?;
            part.record_surface_outcome(outcome);
            rays.push(part);
        }
    }
    let result = profile_from_ray_tubes(&rays_of(rays));
    let collapsed = result.notes.iter().find(|n| n.contains("stretched"));
    assert!(
        collapsed.is_some_and(|n| n.starts_with("50.0 %")),
        "{:?}",
        result.notes
    );
    Ok(())
}
/// A note on light the profile lacks or shows wrongly comes only if that light holds more than
/// 1 % of the energy, however many beamlets it is. Beside a pulse that suits the method, 100
/// beamlets that do not share 0.99 % of the energy, or 1.01 %. Unchirped light in ray tubes is
/// both collapsed and without duration, so it gets two notes.
#[test]
fn notes_go_by_the_share_of_the_energy() -> OpmResult<()> {
    let lines = LaserLines::new(vec![
        (nanometer!(1050.0), 1.0),
        (nanometer!(1054.0), 1.0),
        (nanometer!(1060.0), 1.0),
    ])?;
    let unchirped = chirped_beamlet(spectrum_of(121)?, 0.0)?;
    let chirped = chirped_beamlet(spectrum_of(121)?, 5.0)?;
    let coherent = ProfileMethod::Coherent;
    for (method, good, bad, expected) in [
        (
            coherent,
            &unchirped,
            one_beamlet(&lines)?,
            &["equidistant"][..],
        ),
        (
            coherent,
            &unchirped,
            beamlet_lit_in_the_middle(&[1.0])?,
            &["one spectral sample"],
        ),
        (coherent, &unchirped, chirped.clone(), &["at least"]),
        (
            ProfileMethod::Incoherent,
            &chirped,
            unchirped.clone(),
            &["stretched", "single instants"],
        ),
    ] {
        for (share, noted) in [(0.0099, false), (0.0101, true)] {
            let mut rays = Vec::new();
            for ray in good.iter() {
                let mut ray = ray.clone();
                ray.scale_energy(1.0 - share)?;
                rays.push(ray);
            }
            for beamlet in 0..100 {
                for ray in bad.iter() {
                    let mut ray = ray.clone();
                    let sample = ray.source_sample().unwrap().sample as usize;
                    let tag = SourceSample::new(Uuid::from_u128(7), beamlet, sample)?;
                    ray.set_start(ray.time(), ray.path_length(), tag);
                    ray.scale_energy(share / 100.0)?;
                    rays.push(ray);
                }
            }
            let result = method.profile(&rays_of(rays));
            assert!(result.profile.is_some());
            let expected = if noted { expected } else { &[] };
            assert_eq!(result.notes.len(), expected.len(), "{:?}", result.notes);
            for (note, words) in result.notes.iter().zip(expected) {
                assert!(note.starts_with("1.0 %") && note.contains(words), "{note}");
            }
        }
    }
    Ok(())
}
/// Rays that do not know their place in a source are left out with a note: alone they give
/// no profile, beside tagged rays they do not add to it.
#[test]
fn rays_without_a_place_in_a_source_are_left_out() -> OpmResult<()> {
    let raw = Ray::origin_along_z(nanometer!(800.0), joule!(3.0))?;
    let alone = profile_from_ray_tubes(&rays_of(vec![raw.clone()]));
    assert!(alone.profile.is_none());
    assert_eq!(alone.notes.len(), 1);

    let mixed = rays_of(vec![
        tagged(0.0, 1.0, 0, 800.0)?,
        tagged(2.0, 1.0, 1, 800.0)?,
        raw,
    ]);
    let result = profile_from_ray_tubes(&mixed);
    assert_relative_eq!(
        energy_of(&result.profile.unwrap().samples),
        2.0,
        max_relative = 1e-12
    );
    assert!(result.notes.iter().any(|n| n.starts_with("1 rays")));
    Ok(())
}
/// Two sources whose beamlets have the same index stay apart: samples 0 and 1 of one arrive at
/// 0 and 1 ps, those of the other at 10 and 11 ps. Each source spans its own tubes, from −0.5
/// to 1.5 ps and from 9.5 to 11.5 ps, and nothing lies between. Taken as one beamlet, the
/// samples would arrive twice and give no profile.
#[test]
fn beamlets_of_two_sources_stay_apart() -> OpmResult<()> {
    let mut rays = vec![tagged(0.0, 1.0, 0, 800.0)?, tagged(1.0, 1.0, 1, 800.0)?];
    for (sample, ps) in [(0, 10.0), (1, 11.0)] {
        let mut ray = tagged(ps, 1.0, sample, 800.0)?;
        let tag = SourceSample::new(Uuid::from_u128(1), 0, sample)?;
        ray.set_start(Time::new::<picosecond>(ps), Length::zero(), tag);
        rays.push(ray);
    }
    let result = profile_from_ray_tubes(&rays_of(rays));
    assert!(result.notes.is_empty(), "{:?}", result.notes);
    let profile = result.profile.unwrap();
    assert_relative_eq!(power_at(&profile, 0.5), 1e12, max_relative = 1e-12);
    assert_relative_eq!(power_at(&profile, 10.5), 1e12, max_relative = 1e-12);
    assert_eq!(power_at(&profile, 5.0), 0.0);
    assert_relative_eq!(energy_of(&profile.samples), 4.0, max_relative = 1e-12);
    Ok(())
}
/// A lone sample, between gaps where rays were lost, has no tube: its energy is left out with
/// a note that says how much.
#[test]
fn a_lone_sample_is_left_out_with_a_note() -> OpmResult<()> {
    let rays = vec![
        tagged(0.0, 1.0, 0, 800.0)?,
        tagged(1.0, 1.0, 1, 800.0)?,
        tagged(5.0, 2.0, 3, 800.0)?,
    ];
    let result = profile_from_ray_tubes(&rays_of(rays));
    assert_relative_eq!(
        energy_of(&result.profile.unwrap().samples),
        2.0,
        max_relative = 1e-12
    );
    assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
    assert!(result.notes[0].starts_with("50.0 %"), "{:?}", result.notes);
    Ok(())
}
