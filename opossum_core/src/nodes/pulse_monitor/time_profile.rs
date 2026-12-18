#![warn(missing_docs)]
//! The temporal profile of a pulse, its power over time, and how a
//! [`PulseMonitor`](super::PulseMonitor) builds it from its rays.

use std::{collections::HashMap, f64::consts::PI};

use crate::{
    light::Rays,
    properties::Proptype,
    types::SiScalarSchema,
    utils::{math_utils::full_width_at_half_maximum, physical_constants::speed_of_light_in_vacuum},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uom::si::{
    f64::{Power, Time},
    power::watt,
    time::second,
};
use uuid::Uuid;

/// The stretch, the product 2·σ_t·σ_ω of a beamlet, below which its ray tubes are not valid: the
/// stretch is 1 for a Fourier-limited Gaussian pulse.
const MIN_STRETCH: f64 = 10.0;

/// The power of a pulse over time, as points joined by straight lines.
///
/// A jump in power is two points at one time, so a profile of steps, as the ray tubes give it,
/// is drawn and measured exactly.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, JsonSchema)]
pub struct TimeProfile {
    /// The time and the power of each point, in ascending time.
    #[schemars(with = "Vec<(SiScalarSchema, SiScalarSchema)>")]
    pub samples: Vec<(Time, Power)>,
}

/// A temporal profile, if one could be built from the rays, and notes that qualify it or say why
/// there is none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileResult {
    /// The profile, or `None` if the rays do not allow one.
    pub profile: Option<TimeProfile>,
    /// Notes for the report.
    pub notes: Vec<String>,
}

/// One ray of a beamlet: its place in the beamlet and what the ray tubes read from it.
struct TubeSample {
    sample: u32,
    /// Arrival time, in s.
    time: f64,
    /// Energy, in J.
    energy: f64,
    /// Angular frequency, in rad/s.
    omega: f64,
}

/// A piece of energy spread evenly between two times, in s and J.
struct TubePiece {
    from: f64,
    to: f64,
    energy: f64,
}

impl TimeProfile {
    /// Returns the full width at half maximum of the profile.
    ///
    /// # Returns
    ///
    /// `None` for a profile of fewer than two samples or without power.
    #[must_use]
    pub fn fwhm(&self) -> Option<Time> {
        let data: Vec<(f64, f64)> = self
            .samples
            .iter()
            .map(|(time, power)| (time.value, power.value))
            .collect();
        full_width_at_half_maximum(&data).map(Time::new::<second>)
    }
    /// Builds the temporal profile from 1D ray tubes.
    ///
    /// The rays of a beamlet, those a source sent out from one position, are ordered by their
    /// sample in the source (see [`SourceSample`](crate::light::SourceSample)). Between two
    /// neighboring samples lies a tube: half the energy of each is spread evenly between their
    /// arrival times, so the power is high where the rays arrive close together. The end samples
    /// spread their outer half over half a tube beyond them. Tubes that fold back in time add up.
    /// A gap in the samples, where rays were lost, ends a chain of tubes.
    ///
    /// The profile is the sum of the tubes: a step at every end of a tube, with no time grid of
    /// its own. Energy that arrives at a single instant, from a lone sample or a tube of no
    /// length, has no width and is left out with a note.
    ///
    /// The tubes follow the arrival times, the group delays, alone. They hold for a pulse that is
    /// stretched far beyond its Fourier limit, and for a narrowband pulse. Near the Fourier limit
    /// they fail: the tubes collapse, and a note says so.
    ///
    /// # Arguments
    ///
    /// * `rays` - the rays the monitor recorded.
    ///
    /// # Returns
    ///
    /// The profile and notes on it. There is no profile, but a note, if no ray knows its place in
    /// its source, if one sample arrives more than once, as over two paths, or if all light
    /// arrives at single instants.
    #[must_use]
    pub fn from_ray_tubes(rays: &Rays) -> ProfileResult {
        let mut notes = Vec::new();
        let mut beamlets: Vec<Vec<TubeSample>> = Vec::new();
        let mut index_of: HashMap<(Uuid, u32), usize> = HashMap::new();
        let mut untagged = 0_usize;
        let c = speed_of_light_in_vacuum().value;
        for ray in rays.iter().filter(|ray| ray.valid()) {
            let Some(tag) = ray.source_sample() else {
                untagged += 1;
                continue;
            };
            let index = *index_of
                .entry((tag.bundle, tag.beamlet))
                .or_insert_with(|| {
                    beamlets.push(Vec::new());
                    beamlets.len() - 1
                });
            if let Some(beamlet) = beamlets.get_mut(index) {
                beamlet.push(TubeSample {
                    sample: tag.sample,
                    time: ray.time().get::<second>(),
                    energy: ray.energy().value,
                    omega: 2.0 * PI * c / ray.wavelength().value,
                });
            }
        }
        if untagged > 0 {
            notes.push(format!(
                "{untagged} rays do not know their place in a source, as raw rays do, and are left \
                 out of the temporal profile."
            ));
        }
        let mut pieces = Vec::new();
        let (mut collapsed, mut broadband) = (0_usize, 0_usize);
        for beamlet in &mut beamlets {
            beamlet.sort_by_key(|s| s.sample);
            if beamlet
                .windows(2)
                .any(|pair| pair[0].sample == pair[1].sample)
            {
                notes.push(
                    "Light of one source reaches the monitor over more than one path. The ray \
                     tubes cannot tell the paths apart, so there is no temporal profile."
                        .into(),
                );
                return ProfileResult {
                    profile: None,
                    notes,
                };
            }
            for chain in beamlet.chunk_by(|a, b| a.sample.checked_add(1) == Some(b.sample)) {
                add_tube_pieces(chain, &mut pieces);
                if let Some(stretch) = stretch(chain) {
                    broadband += 1;
                    if stretch < MIN_STRETCH {
                        collapsed += 1;
                    }
                }
            }
        }
        if collapsed > 0 {
            notes.push(format!(
                "In {collapsed} of {broadband} beamlets the pulse is stretched less than \
                 {MIN_STRETCH} times its Fourier limit (2·σ_t·σ_ω). Ray tubes do not hold there."
            ));
        }
        let total: f64 = pieces.iter().map(|p| p.energy).sum();
        let instant: f64 = pieces
            .iter()
            .filter(|p| p.length() <= 0.0)
            .map(|p| p.energy)
            .sum();
        let profile = step_profile(&pieces);
        if profile.is_none() && !pieces.is_empty() {
            notes.push("All light arrives at single instants, so the pulse has no profile.".into());
        } else if instant > 0.0 {
            notes.push(format!(
                "{:.1} % of the energy arrives at single instants, where the ray tubes have no \
                 width, and is left out of the profile.",
                100.0 * instant / total
            ));
        }
        ProfileResult { profile, notes }
    }
}

/// Adds the tubes of a chain of neighboring samples, with half a tube beyond each end. A single
/// sample arrives at one instant.
fn add_tube_pieces(chain: &[TubeSample], pieces: &mut Vec<TubePiece>) {
    match chain {
        [] => {}
        [only] => pieces.push(TubePiece {
            from: only.time,
            to: only.time,
            energy: only.energy,
        }),
        [first, next, ..] => {
            pieces.push(TubePiece {
                from: first.time - 0.5 * (next.time - first.time),
                to: first.time,
                energy: 0.5 * first.energy,
            });
            for pair in chain.windows(2) {
                if let [a, b] = pair {
                    pieces.push(TubePiece {
                        from: a.time,
                        to: b.time,
                        energy: 0.5 * (a.energy + b.energy),
                    });
                }
            }
            if let [.., before, last] = chain {
                pieces.push(TubePiece {
                    from: last.time,
                    to: last.time + 0.5 * (last.time - before.time),
                    energy: 0.5 * last.energy,
                });
            }
        }
    }
}

/// Returns the stretch 2·σ_t·σ_ω of a chain, its energy-weighted spreads of arrival time and
/// angular frequency, or `None` for a chain of one frequency or without energy.
fn stretch(chain: &[TubeSample]) -> Option<f64> {
    let total: f64 = chain.iter().map(|s| s.energy).sum();
    let one_frequency = chain
        .windows(2)
        .all(|pair| pair[0].omega.to_bits() == pair[1].omega.to_bits());
    if one_frequency || total <= 0.0 {
        return None;
    }
    let mean =
        |f: &dyn Fn(&TubeSample) -> f64| chain.iter().map(|s| f(s) * s.energy).sum::<f64>() / total;
    let (t0, w0) = (mean(&|s| s.time), mean(&|s| s.omega));
    let sigma_t = mean(&|s| (s.time - t0).powi(2)).sqrt();
    let sigma_w = mean(&|s| (s.omega - w0).powi(2)).sqrt();
    Some(2.0 * sigma_t * sigma_w)
}

/// Sums the pieces into steps of power: each piece adds its energy over its length from its
/// earlier to its later end. A point pair marks each time where the power changes. Pieces of no
/// length carry no power.
///
/// # Returns
///
/// `None` if no piece has a length.
fn step_profile(pieces: &[TubePiece]) -> Option<TimeProfile> {
    let mut changes: Vec<(f64, f64)> = pieces
        .iter()
        .filter(|piece| piece.length() > 0.0)
        .flat_map(|piece| {
            let power = piece.energy / piece.length();
            let (from, to) = (piece.from.min(piece.to), piece.from.max(piece.to));
            [(from, power), (to, -power)]
        })
        .collect();
    if changes.is_empty() {
        return None;
    }
    changes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut samples = Vec::with_capacity(changes.len());
    let mut power = 0.0;
    for group in changes.chunk_by(|a, b| a.0.total_cmp(&b.0).is_eq()) {
        let Some(&(time, _)) = group.first() else {
            continue;
        };
        let before = power;
        power += group.iter().map(|(_, change)| change).sum::<f64>();
        samples.push((Time::new::<second>(time), Power::new::<watt>(before)));
        samples.push((Time::new::<second>(time), Power::new::<watt>(power)));
    }
    Some(TimeProfile { samples })
}

impl TubePiece {
    /// Returns the length of this piece in time, in s.
    fn length(&self) -> f64 {
        (self.to - self.from).abs()
    }
}

impl From<TimeProfile> for Proptype {
    fn from(value: TimeProfile) -> Self {
        Self::TimeProfile(value)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        distributions::{
            energy::UniformDist,
            position::Hexapolar,
            spectral::{
                Gaussian, NarrowbandPulse, SpectralDistribution, SpectralPhase, central_wavelength,
                temporal_envelope::{TempFlatTop, TempGaussian, TemporalEnvelope},
            },
        },
        error::OpmResult,
        joule,
        light::{Ray, SourceSample},
        meter, millimeter, nanometer,
    };
    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use num_traits::Zero;
    use uom::si::{f64::Length, time::picosecond};

    /// A ray of 800 nm, or of `nm`, with `energy` J that arrives at `ps` as sample `sample` of
    /// beamlet 0.
    fn tagged(ps: f64, energy: f64, sample: usize, nm: f64) -> OpmResult<Ray> {
        let mut ray = Ray::origin_along_z(nanometer!(nm), joule!(energy))?;
        let tag = SourceSample::new(Uuid::nil(), 0, sample)?;
        ray.set_start(Time::new::<picosecond>(ps), Length::zero(), tag);
        Ok(ray)
    }
    fn rays_of(rays: Vec<Ray>) -> Rays {
        let mut bundle = Rays::default();
        for ray in rays {
            bundle.add_ray(ray);
        }
        bundle
    }
    /// The energy under the profile, its points joined by straight lines.
    fn energy_of(profile: &TimeProfile) -> f64 {
        profile
            .samples
            .windows(2)
            .map(|pair| 0.5 * (pair[0].1 + pair[1].1).value * (pair[1].0 - pair[0].0).value)
            .sum()
    }
    /// The power of a step profile at `ps`, inside one of its steps.
    fn power_at(profile: &TimeProfile, ps: f64) -> f64 {
        let t = ps * 1e-12;
        profile
            .samples
            .windows(2)
            .find(|pair| pair[0].0.value <= t && t < pair[1].0.value)
            .map_or(0.0, |pair| pair[0].1.value)
    }
    /// One beamlet of a source at the origin with 1 J.
    fn one_beamlet(spectrum: &dyn SpectralDistribution, phase: &SpectralPhase) -> OpmResult<Rays> {
        Rays::new_collimated_with_spectrum(
            spectrum,
            phase,
            &UniformDist::new(joule!(1.0))?,
            &Hexapolar::new(millimeter!(1.0), 0)?,
        )
    }

    /// Rays at 0, 2, 4, 2 and 0 ps with 1 J each fold back at 4 ps. Each tube carries 1 J over
    /// 2 ps, the end halves 0.5 J over 1 ps before 0 ps. Both branches add up, so the power is
    /// 1 J/ps from −1 to 4 ps; one branch alone would give half of it.
    #[test]
    fn tubes_that_fold_back_add_up() -> OpmResult<()> {
        let rays = (0..5)
            .zip([0.0, 2.0, 4.0, 2.0, 0.0])
            .map(|(sample, ps)| tagged(ps, 1.0, sample, 800.0))
            .collect::<OpmResult<Vec<Ray>>>()?;
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        for ps in [-0.5, 0.5, 1.5, 2.5, 3.5] {
            assert_relative_eq!(power_at(&profile, ps), 1e12, max_relative = 1e-12);
        }
        assert_eq!(power_at(&profile, -1.5), 0.0);
        assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 5.0);
        assert_relative_eq!(energy_of(&profile), 5.0, max_relative = 1e-12);
        Ok(())
    }
    /// A flat top of 300 ps sampled at the centers of 6 cells: the tubes rebuild it exactly, 1 J
    /// over 300 ps from −150 to 150 ps, with edges as sharp as the flat top itself.
    #[test]
    fn a_narrowband_flat_top_is_rebuilt_exactly() -> OpmResult<()> {
        let envelope = TempFlatTop::new(Time::new::<picosecond>(300.0), 6)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::FlatTop(envelope))?;
        let rays = one_beamlet(&pulse, &SpectralPhase::default())?;
        let result = TimeProfile::from_ray_tubes(&rays);
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        for ps in [-149.0, -100.0, 0.0, 75.0, 149.0] {
            assert_relative_eq!(power_at(&profile, ps), 1.0 / 300e-12, max_relative = 1e-9);
        }
        assert_relative_eq!(
            profile.fwhm().unwrap().get::<picosecond>(),
            300.0,
            max_relative = 1e-9
        );
        Ok(())
    }
    /// A narrowband Gaussian pulse of 200 ps FWHM keeps its width. Its 401 samples span 4 FWHM,
    /// 800/401 ≈ 2 ps apart. The step profile changes only at the samples, so each half-maximum
    /// crossing lands on a sample within one spacing of the true crossing: the width is right to
    /// within two spacings, 2 %.
    #[test]
    fn a_narrowband_gaussian_keeps_its_width() -> OpmResult<()> {
        let envelope = TempGaussian::new(Time::new::<picosecond>(200.0), 1.0, 401)?;
        let pulse = NarrowbandPulse::new(nanometer!(1064.0), TemporalEnvelope::Gaussian(envelope))?;
        let profile = TimeProfile::from_ray_tubes(&one_beamlet(&pulse, &SpectralPhase::default())?)
            .profile
            .unwrap();
        assert_abs_diff_eq!(
            profile.fwhm().unwrap().get::<picosecond>(),
            200.0,
            epsilon = 2.0 * 800.0 / 401.0
        );
        assert_relative_eq!(energy_of(&profile), 1.0, max_relative = 1e-12);
        Ok(())
    }
    /// A linear chirp maps ω to t = GDD·(ω − ω₀). The power is the spectral energy density over
    /// ω, the Gaussian over λ times λ², over GDD; the profile follows it within 3 % of the peak.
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
        let ps = Time::new::<picosecond>(1.0);
        let phase = SpectralPhase::new(ps * ps * 50.0, ps * ps * ps * 0.0)?;
        let rays = one_beamlet(&spectrum, &phase)?;
        let result = TimeProfile::from_ray_tubes(&rays);
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        assert_relative_eq!(energy_of(&profile), 1.0, max_relative = 1e-12);

        let c = 299_792_458.0;
        let reference = central_wavelength(&spectrum.generate()?).value;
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
        let ps = Time::new::<picosecond>(1.0);
        let phase = SpectralPhase::new(ps * ps * 50.0, ps * ps * ps * 0.0)?;
        let blocked = 55..66;
        for drop in [false, true] {
            let mut rays = one_beamlet(&spectrum, &phase)?;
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
            let result = TimeProfile::from_ray_tubes(&rays);
            assert!(result.notes.is_empty(), "{:?}", result.notes);
            let profile = result.profile.unwrap();
            assert_relative_eq!(energy_of(&profile), passed, max_relative = 1e-12);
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
        let spectrum = Gaussian::new(
            (nanometer!(1024.0), nanometer!(1084.0)),
            61,
            nanometer!(1054.0),
            nanometer!(10.0),
            1.0,
        )?;
        let ps = Time::new::<picosecond>(1.0);
        let chirp = |gdd: f64| SpectralPhase::new(ps * ps * gdd, ps * ps * ps * 0.0);

        let unchirped = TimeProfile::from_ray_tubes(&one_beamlet(&spectrum, &chirp(0.0)?)?);
        assert!(unchirped.profile.is_none());
        assert_eq!(unchirped.notes.len(), 2, "{:?}", unchirped.notes);

        // σ_ω ≈ 7.2e12 rad/s: a GDD of 0.05 ps² stretches 2·GDD·σ_ω² ≈ 5 times, 5 ps² ≈ 500.
        let slight = TimeProfile::from_ray_tubes(&one_beamlet(&spectrum, &chirp(0.05)?)?);
        assert!(slight.profile.is_some());
        assert!(slight.notes.iter().any(|n| n.contains("1 of 1 beamlets")));

        let strong = TimeProfile::from_ray_tubes(&one_beamlet(&spectrum, &chirp(5.0)?)?);
        assert!(strong.profile.is_some());
        assert!(strong.notes.is_empty(), "{:?}", strong.notes);
        Ok(())
    }
    /// One sample arriving twice, as over two arms of an interferometer, gives no profile.
    #[test]
    fn a_sample_over_two_paths_gives_no_profile() -> OpmResult<()> {
        let rays = vec![
            tagged(0.0, 1.0, 0, 800.0)?,
            tagged(1.0, 1.0, 1, 800.0)?,
            tagged(5.0, 1.0, 1, 800.0)?,
        ];
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        assert!(result.profile.is_none());
        assert!(
            result
                .notes
                .iter()
                .any(|n| n.contains("more than one path"))
        );
        Ok(())
    }
    /// Rays that do not know their place in a source are left out with a note: alone they give
    /// no profile, beside tagged rays they do not add to it.
    #[test]
    fn rays_without_a_place_in_a_source_are_left_out() -> OpmResult<()> {
        let raw = Ray::origin_along_z(nanometer!(800.0), joule!(3.0))?;
        let alone = TimeProfile::from_ray_tubes(&rays_of(vec![raw.clone()]));
        assert!(alone.profile.is_none());
        assert_eq!(alone.notes.len(), 1);

        let mixed = rays_of(vec![
            tagged(0.0, 1.0, 0, 800.0)?,
            tagged(2.0, 1.0, 1, 800.0)?,
            raw,
        ]);
        let result = TimeProfile::from_ray_tubes(&mixed);
        assert_relative_eq!(
            energy_of(&result.profile.unwrap()),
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
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        assert!(result.notes.is_empty(), "{:?}", result.notes);
        let profile = result.profile.unwrap();
        assert_relative_eq!(power_at(&profile, 0.5), 1e12, max_relative = 1e-12);
        assert_relative_eq!(power_at(&profile, 10.5), 1e12, max_relative = 1e-12);
        assert_eq!(power_at(&profile, 5.0), 0.0);
        assert_relative_eq!(energy_of(&profile), 4.0, max_relative = 1e-12);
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
        let result = TimeProfile::from_ray_tubes(&rays_of(rays));
        assert_relative_eq!(
            energy_of(&result.profile.unwrap()),
            2.0,
            max_relative = 1e-12
        );
        assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
        assert!(result.notes[0].starts_with("50.0 %"), "{:?}", result.notes);
        Ok(())
    }
    /// Half maximum 1 W: the profile 1, 2, 1 W at 1, 3, 5 ps is at half maximum on both outer
    /// samples, so the width is 4 ps.
    #[test]
    fn the_fwhm_follows_from_the_profile() {
        let profile = TimeProfile {
            samples: [(1.0, 1.0), (3.0, 2.0), (5.0, 1.0)]
                .into_iter()
                .map(|(ps, w)| (Time::new::<picosecond>(ps), Power::new::<watt>(w)))
                .collect(),
        };
        assert_relative_eq!(profile.fwhm().unwrap().get::<picosecond>(), 4.0);
        assert!(TimeProfile::default().fwhm().is_none());
    }
}
