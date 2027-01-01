//! How the paths of a beamlet interfere.

use super::coherent_field::profile_from_coherent_field;
use super::ray_tubes::profile_from_ray_tubes;
use super::test_helper::{
    chirped_beamlet, energy_of, fourier_limit, one_beamlet, power_at, powers, rays_of, spectrum_of,
};
use super::time_profile::{ProfileMethod, ProfileResult, TimeProfile};
use crate::distributions::spectral::NarrowbandPulse;
use crate::distributions::spectral::temporal_envelope::{TempFlatTop, TemporalEnvelope};
use crate::error::OpmResult;
use crate::light::{Ray, SourceSample, SurfaceOutcome};
use crate::utils::physical_constants::speed_of_light_in_vacuum;
use crate::utils::to_f64;
use crate::{meter, millimeter, nanometer};
use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::Vector3;
use num_traits::Zero;
use std::f64::consts::PI;
use uom::si::f64::{Length, Time};
use uom::si::time::picosecond;
use uuid::Uuid;

/// Two arms of 0.5 J each, flat tops of 300 ps the second of which arrives `delay` ps later,
/// share 0.5 J·(1 − delay/300 ps) of their 1 J. `Incoherent` notes that their interference is
/// missing while that is more than 1 %, so up to a delay of 294 ps. `Coherent` adds it, and the
/// arms, in phase, gain twice what they share. The same light from two sources never interferes
/// and gets no note.
#[test]
fn paths_that_arrive_together_interfere_or_are_noted() -> OpmResult<()> {
    let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
    let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
    let single = one_beamlet(&pulse)?;
    for (delay, one_source, noted) in [
        (0.0, true, true),
        (293.0, true, true),
        (295.0, true, false),
        (0.0, false, false),
    ] {
        let mut rays = Vec::new();
        for ray in single.iter() {
            let mut transmitted = ray.clone();
            transmitted.scale_energy(0.5)?;
            let mut reflected = transmitted.clone();
            let mut tag = reflected.source_sample().unwrap();
            if !one_source {
                tag.bundle = Uuid::from_u128(7);
            }
            let time = reflected.time() + Time::new::<picosecond>(delay);
            reflected.set_start(time, reflected.path_length(), tag);
            transmitted.record_surface_outcome(SurfaceOutcome::Transmitted);
            reflected.record_surface_outcome(SurfaceOutcome::Reflected);
            rays.extend([transmitted, reflected]);
        }
        let rays = rays_of(rays);
        let gain = if one_source { 1.0 - delay / 300.0 } else { 0.0 };
        for (method, energy, noted) in [
            (ProfileMethod::Incoherent, 1.0, noted),
            (ProfileMethod::Coherent, 1.0 + gain, false),
        ] {
            let result = method.profile(&rays);
            assert_relative_eq!(
                energy_of(&result.profile.unwrap().samples),
                energy,
                max_relative = 1e-9
            );
            assert_eq!(
                result.notes.len(),
                usize::from(noted),
                "{method}, {delay} ps: {:?}",
                result.notes
            );
            assert!(result.notes.iter().all(|n| n.contains("interference")));
        }
    }
    Ok(())
}
/// Light of one wavelength interferes over the whole time both arms share. Two flat tops of
/// 300 ps and 0.5 J, each with the power P, arrive `delay` ps apart, the second with the phase φ
/// of its longer path. Together they have the power 2P·(1 + cos φ) while both arrive, and P
/// while one does. They hold 1 J + 1 J·cos φ·(1 − delay/300 ps), in the profile and by the rays.
///
/// Half a wave apart and at the same time they cancel, so there is no profile, but a note.
#[test]
fn narrowband_arms_interfere_while_both_arrive() -> OpmResult<()> {
    let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
    let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
    let single = one_beamlet(&pulse)?;
    let alone = 0.5 / 300e-12;
    for delay in [0.0, 100.0, 400.0] {
        for waves in [0.0, 0.25, 0.5, 0.9] {
            let mut rays = Vec::new();
            for ray in single.iter() {
                let mut transmitted = ray.clone();
                transmitted.scale_energy(0.5)?;
                let mut reflected = transmitted.clone();
                let tag = reflected.source_sample().unwrap();
                let time = reflected.time() + Time::new::<picosecond>(delay);
                let path = reflected.path_length() + reflected.wavelength() * waves;
                reflected.set_start(time, path, tag);
                transmitted.record_surface_outcome(SurfaceOutcome::Transmitted);
                reflected.record_surface_outcome(SurfaceOutcome::Reflected);
                rays.extend([transmitted, reflected]);
            }
            let rays = rays_of(rays);
            let cosine = (2.0 * PI * waves).cos();
            let energy = (1.0 - delay / 300.0).max(0.0).mul_add(cosine, 1.0);
            let of_rays = rays.total_energy() + ProfileMethod::Coherent.interference(&rays);
            assert_abs_diff_eq!(of_rays.value, energy, epsilon = 1e-12);

            let result = profile_from_coherent_field(&rays);
            let is_dark = energy < 1e-12;
            assert_eq!(
                result.notes.len(),
                usize::from(is_dark),
                "{:?}",
                result.notes
            );
            assert!(result.notes.iter().all(|n| n.contains("cancels")));
            assert_eq!(result.profile.is_none(), is_dark);
            let Some(profile) = result.profile else {
                continue;
            };
            assert_abs_diff_eq!(energy_of(&profile.samples), energy, epsilon = 1e-12);
            // every 10 ps, between the steps at multiples of 50 ps
            for n in 0..60 {
                let ps = f64::from(n).mul_add(10.0, -165.0);
                let expected = match (ps.abs() < 150.0, (ps - delay).abs() < 150.0) {
                    (true, true) => 2.0 * alone * (1.0 + cosine),
                    (false, false) => 0.0,
                    _ => alone,
                };
                assert_abs_diff_eq!(power_at(&profile, ps), expected, epsilon = 1e-12 * alone);
            }
        }
    }
    Ok(())
}
/// Each ray of a Fourier-limited beamlet split into two halves over two paths. In phase their
/// amplitudes √(E/2) add to √(2E): twice the power of the single beamlet everywhere.
///
/// Half a wavelength apart they cancel. If one amplitude is smaller by the part ε, the share
/// ε²/2 of the energy is left. Below 1e-12, so up to ε = 1.41e-6, it counts as rounding: there is
/// no profile, but a note. Above it there is one.
#[test]
fn two_paths_interfere() -> OpmResult<()> {
    let single = chirped_beamlet(spectrum_of(121)?, 0.0)?;
    let reference = powers(&profile_from_coherent_field(&single).profile.unwrap());
    let peak = reference.iter().copied().fold(0.0, f64::max);
    for (shift, smaller_by, is_lit) in [
        (0.0, 0.0, true),
        (0.5, 0.0, false),
        (0.5, 1.3e-6, false),
        (0.5, 1.6e-6, true),
    ] {
        let mut rays = Vec::new();
        for ray in single.iter() {
            let mut half = ray.clone();
            half.scale_energy(0.5)?;
            let mut other = half.clone();
            other.scale_energy((1.0_f64 - smaller_by).powi(2))?;
            let tag = other.source_sample().unwrap();
            let path = other.path_length() + other.wavelength() * shift;
            other.set_start(other.time(), path, tag);
            half.record_surface_outcome(SurfaceOutcome::Transmitted);
            other.record_surface_outcome(SurfaceOutcome::Reflected);
            rays.extend([half, other]);
        }
        let result = profile_from_coherent_field(&rays_of(rays));
        assert_eq!(result.profile.is_some(), is_lit, "{shift}, {smaller_by}");
        if !is_lit {
            assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
            assert!(result.notes[0].contains("cancels"), "{:?}", result.notes);
            continue;
        }
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = powers(&result.profile.unwrap());
        assert_eq!(profile.len(), reference.len());
        for (power, single) in profile.iter().zip(&reference) {
            let expected = if shift > 0.0 { 0.0 } else { 2.0 * single };
            // the light left of 1.6e-6 adds 1.28e-12 of the peak
            assert_abs_diff_eq!(*power, expected, epsilon = 2e-12 * peak);
        }
    }
    Ok(())
}
/// The start points of a beam on one axis in mm, each with the length it stands for: even ones,
/// or ones that lie closer together in the middle.
fn axis_points(dense_in_the_middle: bool) -> Vec<(f64, f64)> {
    let (end, count) = if dense_in_the_middle {
        (3.0_f64.asinh(), 14)
    } else {
        (3.0, 12)
    };
    let step = 2.0 * end / f64::from(count);
    (0..=count)
        .map(|i| {
            let u = step.mul_add(f64::from(i), -end);
            if dense_in_the_middle {
                (u.sinh(), u.cosh() * step)
            } else {
                (u, step)
            }
        })
        .collect()
}
/// The start points of a beam in mm, at all pairs of [`axis_points`], each with the area it
/// stands for.
fn beam_points(dense_in_the_middle: bool) -> Vec<(f64, f64, f64)> {
    let axis = axis_points(dense_in_the_middle);
    axis.iter()
        .flat_map(|(x, dx)| axis.iter().map(move |(y, dy)| (*x, *y, dx * dy)))
        .collect()
}
/// Where and how an arm of light arrives: its start points moved by `offset` and scaled by
/// `scale`, along `direction`, after an optical path longer by `longer_by`.
struct Arm {
    offset: (f64, f64),
    scale: f64,
    direction: Vector3<f64>,
    longer_by: Length,
}
impl Arm {
    /// An arm that arrives along z, moved by `offset` in mm, longer by `longer_by` nm.
    fn moved(offset: (f64, f64), longer_by: f64) -> Self {
        Self {
            offset,
            scale: 1.0,
            direction: Vector3::z(),
            longer_by: nanometer!(longer_by),
        }
    }
    /// The rays of this arm with 0.5 J: a Gaussian beam of w = 1 mm, sampled at `points` in mm,
    /// each with the area it stands for, and the Fourier-limited test spectrum in 31 samples.
    fn rays(&self, points: &[(f64, f64, f64)], outcome: SurfaceOutcome) -> OpmResult<Vec<Ray>> {
        let lines = chirped_beamlet(spectrum_of(31)?, 0.0)?;
        let intensity = |x: f64, y: f64| f64::exp(-2.0 * x.mul_add(x, y * y));
        let total: f64 = points
            .iter()
            .map(|(x, y, area)| intensity(*x, *y) * area)
            .sum();
        let mut rays = Vec::new();
        for (beamlet, (x, y, area)) in points.iter().enumerate() {
            let share = 0.5 * intensity(*x, *y) * area / total;
            for (sample, line) in lines.iter().enumerate() {
                let position = millimeter!(
                    self.scale.mul_add(*x, self.offset.0),
                    self.scale.mul_add(*y, self.offset.1),
                    0.0
                );
                let energy = line.energy() * share;
                let mut ray = Ray::new(position, self.direction, line.wavelength(), energy)?;
                let tag = SourceSample::new(Uuid::nil(), beamlet, sample)?;
                ray.set_start(Time::zero(), self.longer_by, tag);
                ray.record_surface_outcome(outcome);
                rays.push(ray);
            }
        }
        Ok(rays)
    }
}
/// Words of the notes on two arms whose overlap is only estimated, or not known at all.
const ESTIMATED: &str = "only estimated";
const UNMEASURED: &str = "More start points";
/// The coherent profile of up to three arms with 0.5 J each, which must come with one note that
/// contains `note`, or without any. The monitor takes their paths in the order given. The energy
/// of the profile must be that of the rays with their interference, to the 1e-6 of the arms that
/// the profile may lack.
fn profile_of_arms(
    points: &[(f64, f64, f64)],
    arms: &[&Arm],
    note: Option<&str>,
) -> OpmResult<TimeProfile> {
    let outcomes = [
        SurfaceOutcome::Passed,
        SurfaceOutcome::Transmitted,
        SurfaceOutcome::Reflected,
    ];
    let mut rays = Vec::new();
    for (arm, outcome) in arms.iter().zip(outcomes) {
        rays.extend(arm.rays(points, outcome)?);
    }
    let rays = rays_of(rays);
    let result = profile_from_coherent_field(&rays);
    let notes = &result.notes;
    assert_eq!(notes.len(), usize::from(note.is_some()), "{notes:?}");
    assert!(
        notes.iter().zip(note).all(|(n, words)| n.contains(words)),
        "{notes:?}"
    );
    let profile = result.profile.unwrap();
    let of_rays = rays.total_energy() + ProfileMethod::Coherent.interference(&rays);
    assert_abs_diff_eq!(
        energy_of(&profile.samples),
        of_rays.value,
        epsilon = 1e-6 * to_f64(arms.len())
    );
    Ok(profile)
}
/// The energy-weighted mean of cos(ω·ΔL/c) over the test spectrum, ΔL given in nm: the
/// interference of two arms of 0.5 J that overlap completely.
fn interference(longer_by: f64) -> OpmResult<f64> {
    let lines = chirped_beamlet(spectrum_of(31)?, 0.0)?;
    Ok(lines
        .iter()
        .map(|ray| {
            let phase = 2.0 * PI * (nanometer!(longer_by) / ray.wavelength()).value;
            ray.energy().value * phase.cos()
        })
        .sum())
}
/// Two Gaussian beams of w = 1 mm and 0.5 J each interfere as far as their amplitudes overlap:
/// together they hold 1 J·(1 + γ·cos φ). The integral of the product of both amplitudes over
/// the plane is
///
/// - γ = exp(−δ²/(2w²)) for an offset δ, along an axis or across both, and
/// - γ = 2·w₁·w₂/(w₁² + w₂²) = 12/13 for one beam 1.5 times as wide as the other.
///
/// It does not matter whether the start points lie evenly, with energies that follow the
/// Gaussian, or closer together in the middle. The sums over them give the variance w²/4 of the
/// beams to 3e-7, and so γ to 1e-6. The profile holds the energy to 1e-6: 2e-6 in all.
#[test]
fn two_beams_interfere_as_far_as_they_overlap() -> OpmResult<()> {
    for (dense_in_the_middle, offset, scale, overlap) in [
        (false, (0.5, 0.0), 1.0, f64::exp(-0.125)),
        (false, (0.6, 0.8), 1.0, f64::exp(-0.5)),
        (true, (0.6, 0.8), 1.0, f64::exp(-0.5)),
        (false, (0.0, 2.0), 1.0, f64::exp(-2.0)),
        (false, (0.0, 0.0), 1.5, 12.0 / 13.0),
    ] {
        let points = beam_points(dense_in_the_middle);
        for longer_by in [0.0, 527.0] {
            let moved = Arm {
                scale,
                ..Arm::moved(offset, longer_by)
            };
            let arms = [&Arm::moved((0.0, 0.0), 0.0), &moved];
            let profile = profile_of_arms(&points, &arms, Some(ESTIMATED))?;
            assert_abs_diff_eq!(
                energy_of(&profile.samples),
                overlap.mul_add(interference(longer_by)?, 1.0),
                epsilon = 2e-6
            );
        }
    }
    Ok(())
}
/// Two beams 10 mm apart, ten times their size, do not interfere: the monitor holds their 1 J,
/// whatever the phase between them. Arriving at 45° to the monitor, they still arrive at the
/// same time, with the duration of one of them. Compared at a point in the middle between them,
/// one would come 24 ps before the other.
#[test]
fn beams_apart_add_in_power() -> OpmResult<()> {
    let points = beam_points(false);
    let oblique = |x: f64, longer_by: f64| Arm {
        direction: Vector3::new(1.0, 0.0, 1.0),
        ..Arm::moved((x, 0.0), longer_by)
    };
    let here = oblique(0.0, 0.0);
    let alone =
        profile_from_coherent_field(&rays_of(here.rays(&points, SurfaceOutcome::Transmitted)?))
            .profile
            .unwrap();
    for longer_by in [0.0, 263.5, 527.0] {
        let profile = profile_of_arms(&points, &[&here, &oblique(10.0, longer_by)], None)?;
        assert_relative_eq!(energy_of(&profile.samples), 1.0, max_relative = 1e-6);
        // One arm later by half a wave, 1.8 fs, adds (0.9 fs)² to the variance of (69 fs)².
        assert_relative_eq!(
            profile.rms_duration().unwrap().value,
            alone.rms_duration().unwrap().value,
            epsilon = 0.0,
            max_relative = 1e-4
        );
    }
    Ok(())
}
/// Start points on a line along x tell nothing about the size of the beam along y. An offset
/// along the line overlaps as the integral along it says, exp(−δ²/(2w²)); one across it counts
/// as complete, and so does any offset of a single start point. A note then asks for more start
/// points, unless the offset is below 1 µm, about a wavelength.
#[test]
fn only_the_extent_of_a_beam_limits_its_overlap() -> OpmResult<()> {
    let line: Vec<(f64, f64, f64)> = axis_points(false)
        .iter()
        .map(|(x, dx)| (*x, 0.0, *dx))
        .collect();
    let point = &[(0.0, 0.0, 1.0)][..];
    for (points, offset, overlap, note) in [
        (&line[..], (1.0, 0.0), f64::exp(-0.5), Some(ESTIMATED)),
        (&line[..], (1.0, 3.0), f64::exp(-0.5), Some(UNMEASURED)),
        (&line[..], (0.0, 3.0), 1.0, Some(UNMEASURED)),
        (point, (1.0, 3.0), 1.0, Some(UNMEASURED)),
        (point, (0.0, 1.1e-3), 1.0, Some(UNMEASURED)),
        (point, (0.0, 0.9e-3), 1.0, None),
    ] {
        let arms = [&Arm::moved((0.0, 0.0), 0.0), &Arm::moved(offset, 0.0)];
        let profile = profile_of_arms(points, &arms, note)?;
        assert_abs_diff_eq!(energy_of(&profile.samples), 1.0 + overlap, epsilon = 2e-6);
    }
    Ok(())
}
/// Three beams of 0.5 J in phase, 2.2·w apart in a row. Each interferes with the next one by
/// γ = e^(−2.42) = 0.089, the outer ones by e^(−9.68) = 6e-5, which alone would set them apart:
/// 1.5 J + 2·e^(−2.42) + e^(−9.68), whether the one in the middle comes first or last.
#[test]
fn a_beam_in_the_middle_joins_two_others() -> OpmResult<()> {
    let points = beam_points(false);
    let [left, middle, right] = [-2.2, 0.0, 2.2].map(|x| Arm::moved((x, 0.0), 0.0));
    let expected = 2.0_f64.mul_add(f64::exp(-2.42), 1.5) + f64::exp(-9.68);
    for arms in [[&middle, &left, &right], [&left, &right, &middle]] {
        let profile = profile_of_arms(&points, &arms, Some(ESTIMATED))?;
        assert_abs_diff_eq!(energy_of(&profile.samples), expected, epsilon = 3e-6);
    }
    Ok(())
}
/// How far two arms interfere is only estimated, and a note says so,
///
/// - if their overlap γ lies between 1 and 99 %. Offset by δ they have γ = exp(−δ²/(2w²)), which
///   is 99 % at δ = 0.1418·w and 1 % at 3.035·w.
/// - if their start points do not lie on each other. One arm m times as wide as the other has
///   the offsets (m − 1)·x, and their variance is 2·(m − 1)²/(1 + m²) of the mean variance of
///   both beams: 1 % at m = 1.1054, where γ = 99.5 % tells nothing. Nor does it for an arm turned
///   upside down, m = −1, with γ = 1.
///
/// Arms that arrive one after the other do not interfere and get no note. Of their 1 J, two
/// Gaussian pulses of the RMS duration σ, Δ apart, share ½·erfc(Δ/(2√2·σ)): 1 % at 4.653·σ.
/// The λ² weight of the spectrum changes σ by order 1e-4.
#[test]
fn an_estimated_interference_is_noted() -> OpmResult<()> {
    let points = beam_points(false);
    let sigma = fourier_limit() / (8.0 * f64::ln(2.0)).sqrt();
    let c = speed_of_light_in_vacuum().value;
    for (offset, scale, delay, noted) in [
        (0.0, 1.0, 0.0, false),
        (0.140, 1.0, 0.0, false),
        (0.143, 1.0, 0.0, true),
        (3.03, 1.0, 0.0, true),
        (3.04, 1.0, 0.0, false),
        (0.0, 1.10, 0.0, false),
        (0.0, 1.11, 0.0, true),
        (0.0, -1.0, 0.0, true),
        (1.0, 1.0, 4.6, true),
        (1.0, 1.0, 4.7, false),
    ] {
        let other = Arm {
            scale,
            ..Arm::moved((offset, 0.0), delay * sigma * c * 1e9)
        };
        let arms = [&Arm::moved((0.0, 0.0), 0.0), &other];
        profile_of_arms(&points, &arms, noted.then_some(ESTIMATED))?;
    }
    Ok(())
}
/// A grating without its counterpart leaves the wavelengths of a beam side by side. Each moves
/// by k times its distance to the mean of the spectrum. Over the spectrum these moves have the
/// variance k²·σ_λ², and a note comes once that is more than 1 % of the variance of the beam,
/// 2·w²/4 over both axes for w = 1 mm. `Incoherent` takes only the arrival times and has nothing
/// to note on it but its collapsed tubes. The start points give the variance of the beam to
/// 3e-7.
#[test]
fn wavelengths_side_by_side_are_noted() -> OpmResult<()> {
    let arm = Arm::moved((0.0, 0.0), 0.0).rays(&beam_points(false), SurfaceOutcome::Passed)?;
    let total: f64 = arm.iter().map(|ray| ray.energy().value).sum();
    let mean = |f: &dyn Fn(f64) -> f64| -> f64 {
        arm.iter()
            .map(|ray| f(ray.wavelength().value) * ray.energy().value / total)
            .sum()
    };
    let center = mean(&|wavelength| wavelength);
    let sigma = mean(&|wavelength| (wavelength - center).powi(2)).sqrt();
    let at_threshold = (0.01 * 0.5e-6_f64).sqrt() / sigma;
    for (dispersion, noted) in [(0.0, false), (0.99, false), (1.01, true)] {
        let mut rays = Vec::new();
        for ray in &arm {
            let aside = dispersion * at_threshold * (ray.wavelength().value - center);
            let position = ray.position() + Vector3::new(meter!(aside), meter!(0.0), meter!(0.0));
            let mut moved = Ray::new(position, ray.direction(), ray.wavelength(), ray.energy())?;
            moved.set_start(Time::zero(), Length::zero(), ray.source_sample().unwrap());
            rays.push(moved);
        }
        let rays = rays_of(rays);
        let notes = profile_from_coherent_field(&rays).notes;
        assert_eq!(notes.len(), usize::from(noted), "{notes:?}");
        assert!(
            notes
                .iter()
                .all(|n| n.starts_with("100.0 %") && n.contains("side by side"))
        );
        let notes = profile_from_ray_tubes(&rays).notes;
        assert!(!notes.iter().any(|n| n.contains("side by side")));
    }
    Ok(())
}
/// Two arms of a narrowband pulse, in phase and offset by δ, interfere as far as they overlap,
/// by γ = exp(−δ²/(2w²)), which is 1 % at 3.035·w. Below that they arrive side by side, and
/// neither method has anything to note, though both arrive at the same time.
///
/// - `Incoherent` notes the missing interference.
/// - `Coherent` adds γ times the energy of both arms, to 1e-6, and notes that a partial overlap
///   is only estimated. A single start point tells nothing of the overlap, so it counts as
///   complete, and a note asks for more of them.
#[test]
fn narrowband_arms_interfere_as_far_as_they_overlap() -> OpmResult<()> {
    let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
    let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
    let single = one_beamlet(&pulse)?;
    let missing = Some("leaves out its interference");
    let beam = &beam_points(false)[..];
    let point = &[(0.0, 0.0, 1.0)][..];
    let at_low_overlap = f64::exp(-0.5 * 3.03 * 3.03);
    for (points, offset, overlap, incoherent, coherent) in [
        (beam, 0.0, 1.0, missing, None),
        (beam, 1.0, f64::exp(-0.5), missing, Some(ESTIMATED)),
        (beam, 3.03, at_low_overlap, missing, Some(ESTIMATED)),
        (beam, 3.04, 0.0, None, None),
        (point, 1.0, 1.0, missing, Some(UNMEASURED)),
    ] {
        let mut rays = Vec::new();
        for (x, outcome) in [
            (0.0, SurfaceOutcome::Transmitted),
            (offset, SurfaceOutcome::Reflected),
        ] {
            for (beamlet, (px, py, area)) in points.iter().enumerate() {
                let share = area * f64::exp(-2.0 * px.mul_add(*px, py * py));
                for (sample, line) in single.iter().enumerate() {
                    let position = millimeter!(px + x, *py, 0.0);
                    let energy = line.energy() * share;
                    let mut ray = Ray::new(position, Vector3::z(), line.wavelength(), energy)?;
                    let tag = SourceSample::new(Uuid::nil(), beamlet, sample)?;
                    ray.set_start(line.time(), Length::zero(), tag);
                    ray.record_surface_outcome(outcome);
                    rays.push(ray);
                }
            }
        }
        let rays = rays_of(rays);
        for (method, overlap, note) in [
            (ProfileMethod::Incoherent, 0.0, incoherent),
            (ProfileMethod::Coherent, overlap, coherent),
        ] {
            let ProfileResult { profile, notes } = method.profile(&rays);
            assert_eq!(notes.len(), usize::from(note.is_some()), "{notes:?}");
            assert!(
                notes.iter().zip(note).all(|(n, words)| n.contains(words)),
                "{notes:?}"
            );
            assert_relative_eq!(
                energy_of(&profile.unwrap().samples),
                rays.total_energy().value * (1.0 + overlap),
                max_relative = 1e-6
            );
        }
    }
    Ok(())
}
