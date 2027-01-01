#![warn(missing_docs)]
//! The temporal profile of a pulse from ray tubes: the energy of neighboring samples is spread between
//! their arrival times, without any phase.

use super::{
    beamlet::{BeamletSample, collect_beamlets, energy_of_samples, one_frequency, untagged_note},
    footprint::{Footprints, MIN_OVERLAP},
    time_profile::{ProfileResult, TimeProfile, noted_share},
};
use crate::light::{Rays, SourceSample, ray::TIME_ROUNDING, spectral_samples::rms_widths};
use num_traits::Zero;
use uom::si::f64::{Energy, Power, Time};

/// The stretch, the product `2·σ_t·σ_ω` of a beamlet, below which its ray tubes are not valid: the
/// stretch is 1 for a Fourier-limited Gaussian pulse.
const MIN_TUBE_STRETCH: f64 = 10.0;

/// A piece of energy spread evenly between two times. Interference that takes light away has a
/// negative energy.
pub(super) struct TubePiece {
    pub(super) from: Time,
    pub(super) to: Time,
    pub(super) energy: Energy,
}
impl TubePiece {
    /// Returns the length of this piece in time.
    pub(super) fn length(&self) -> Time {
        (self.to - self.from).abs()
    }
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
/// A tube joins only rays that took the same path (see [`LightPath`](crate::light::LightPath)).
/// The paths of a beamlet add up in power. Where their beams overlap and arrive at the same time
/// they would interfere, which the tubes leave out; a note says so.
///
/// The profile is the sum of the tubes: a step at every end of a tube, with no time grid of
/// its own. Energy that arrives at a single instant, from a lone sample or a tube of no
/// length, has no width and is left out with a note.
///
/// The tubes follow the arrival times, the group delays, alone. They hold for a pulse that is
/// stretched far beyond its Fourier limit, and for a narrowband pulse. Near the Fourier limit
/// they fail: the tubes collapse, and a note says so.
///
/// The notes on light that interferes, has no width or collapsed come only if it is more than
/// 1 % of the energy.
///
/// # Arguments
///
/// * `rays` - the rays the monitor recorded.
///
/// # Returns
///
/// The profile and notes on it. There is no profile, but a note, if no ray knows its place in
/// its source, or if all light arrives at single instants.
pub(super) fn profile_from_ray_tubes(rays: &Rays) -> ProfileResult {
    let (beamlets, untagged) = collect_beamlets(rays);
    let mut notes: Vec<String> = untagged_note(untagged).into_iter().collect();
    let footprints = Footprints::from(&beamlets[..]);
    let total = energy_of_samples(beamlets.iter().flatten());
    let mut pieces = Vec::new();
    let (mut overlap, mut collapsed) = (Energy::zero(), Energy::zero());
    for beamlet in &beamlets {
        overlap += add_tubes_of_paths(beamlet, &footprints, &mut pieces);
        collapsed += chains(beamlet)
            .filter(|chain| stretch(chain).is_some_and(|stretch| stretch < MIN_TUBE_STRETCH))
            .map(energy_of_samples)
            .sum::<Energy>();
    }
    if noted_share(overlap, total).is_some() {
        notes.push(
            "Light of one beamlet arrives over several paths at the same time. The profile \
             method 'Incoherent' adds up its power and leaves out its interference, which the \
             method 'Coherent' computes for a continuous spectrum or a narrowband pulse."
                .into(),
        );
    }
    notes.extend(noted_share(collapsed, total).map(|share| {
        format!(
            "{share:.1} % of the energy belongs to pulses stretched less than {MIN_TUBE_STRETCH} \
             times their Fourier limit (2·σ_t·σ_ω). The profile method 'Incoherent' does not \
             hold there."
        )
    }));
    let profile = step_profile(&pieces);
    notes.extend(instant_note(&pieces, total, profile.is_some()));
    ProfileResult { profile, notes }
}

/// Splits a beamlet, sorted by path and sample, into chains of neighboring samples on one path: a
/// gap where rays were lost ends a chain.
fn chains(beamlet: &[BeamletSample]) -> impl Iterator<Item = &[BeamletSample]> {
    beamlet.chunk_by(|a, b| {
        a.tag.path == b.tag.path && a.tag.sample.checked_add(1) == Some(b.tag.sample)
    })
}

/// Returns the tubes of one path of a beamlet, sorted by sample.
pub(super) fn tubes_of_path(path: &[BeamletSample]) -> Vec<TubePiece> {
    let mut tubes = Vec::new();
    chains(path).for_each(|chain| add_tube_pieces(chain, &mut tubes));
    tubes
}

/// Adds the tubes of a beamlet, sorted by path and sample, each path with tubes of its own.
///
/// # Returns
///
/// The energy that arrives together over two paths whose beams overlap, where the light interferes:
/// of each such pair of paths the integral of the lower power over time.
fn add_tubes_of_paths(
    beamlet: &[BeamletSample],
    footprints: &Footprints,
    pieces: &mut Vec<TubePiece>,
) -> Energy {
    let mut overlap = Energy::zero();
    let mut profiles: Vec<(SourceSample, TimeProfile)> = Vec::new();
    for path in beamlet.chunk_by(|a, b| a.tag.path == b.tag.path) {
        let mut tubes = tubes_of_path(path);
        if let (Some(ray), Some(profile)) = (path.first(), step_profile(&tubes)) {
            overlap += profiles
                .iter()
                .filter(|(tag, _)| footprints.overlap(tag, &ray.tag).factor >= MIN_OVERLAP)
                .map(|(_, other)| profile.shared_energy(other))
                .sum::<Energy>();
            profiles.push((ray.tag, profile));
        }
        pieces.append(&mut tubes);
    }
    overlap
}

/// Adds the tubes of a chain of neighboring samples, with half a tube beyond each end. A single
/// sample arrives at one instant.
fn add_tube_pieces(chain: &[BeamletSample], pieces: &mut Vec<TubePiece>) {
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

/// Returns the stretch `2·σ_t·σ_ω` of a chain, its energy-weighted spreads of arrival time and
/// angular frequency, or `None` for a chain of one frequency or without energy.
fn stretch(chain: &[BeamletSample]) -> Option<f64> {
    if one_frequency(chain) || energy_of_samples(chain) <= Energy::zero() {
        return None;
    }
    let (duration, bandwidth) = rms_widths(&chain.iter().map(|s| (s.time, s.omega, s.energy)));
    Some(2.0 * (duration * bandwidth).value)
}

/// Returns how far the times of the pieces may lie apart by rounding alone (see [`TIME_ROUNDING`]).
pub(super) fn rounding_of_times(pieces: &[TubePiece]) -> Time {
    let latest = pieces
        .iter()
        .flat_map(|piece| [piece.from.abs(), piece.to.abs()])
        .fold(Time::zero(), Time::max);
    TIME_ROUNDING * latest
}

/// Sums the pieces into steps of power: each piece adds its energy over its length from its
/// earlier to its later end. A point pair marks each time where the power changes. Where no piece
/// lies, the power is exactly zero.
///
/// Times that differ only by rounding (see [`rounding_of_times`]) count as one: rays that arrive
/// together would otherwise split an edge into steps of no real length, whose middles
/// [`displayed`](TimeProfile::displayed) would show. Likewise a piece no longer than that carries no
/// power.
///
/// # Returns
///
/// `None` if no piece has a length.
pub(super) fn step_profile(pieces: &[TubePiece]) -> Option<TimeProfile> {
    let rounding = rounding_of_times(pieces);
    // the time, the change of the power, and that of the number of pieces
    let mut changes: Vec<(Time, Power, i64)> = pieces
        .iter()
        .filter(|piece| piece.length() > rounding)
        .flat_map(|piece| {
            let power = piece.energy / piece.length();
            let (from, to) = (piece.from.min(piece.to), piece.from.max(piece.to));
            [(from, power, 1), (to, -power, -1)]
        })
        .collect();
    if changes.is_empty() {
        return None;
    }
    changes.sort_by(|a, b| a.0.value.total_cmp(&b.0.value));
    let mut samples = Vec::with_capacity(changes.len());
    let (mut power, mut count) = (Power::zero(), 0);
    let mut rest = changes.as_slice();
    while let Some(&(time, _, _)) = rest.first() {
        // measured from the first time, so that many close times do not chain up to a long group
        let (group, later) = rest.split_at(rest.partition_point(|(t, _, _)| *t - time <= rounding));
        rest = later;
        let before = power;
        power += group.iter().map(|(_, change, _)| *change).sum::<Power>();
        count += group.iter().map(|(_, _, change)| change).sum::<i64>();
        if count == 0 {
            power = Power::zero();
        }
        samples.push((time, before));
        samples.push((time, power));
    }
    Some(TimeProfile {
        samples,
        ..TimeProfile::default()
    })
}

/// Returns the note on energy left out because it arrives at single instants: all of it, if
/// there is no profile, or its share in the energy `total` of all light.
pub(super) fn instant_note(
    pieces: &[TubePiece],
    total: Energy,
    has_profile: bool,
) -> Option<String> {
    if pieces.is_empty() {
        return None;
    }
    if !has_profile {
        return Some("All light arrives at single instants, so the pulse has no profile.".into());
    }
    let rounding = rounding_of_times(pieces);
    let instant: Energy = pieces
        .iter()
        .filter(|p| p.length() <= rounding)
        .map(|p| p.energy)
        .sum();
    noted_share(instant, total).map(|share| {
        format!(
            "{share:.1} % of the energy arrives at single instants, so it has no duration, and is \
             left out of the profile."
        )
    })
}
