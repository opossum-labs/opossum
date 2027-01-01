//! Rays and measures the tests of the pulse monitor share.

use super::time_profile::TimeProfile;
use crate::distributions::energy::UniformDist;
use crate::distributions::position::Hexapolar;
use crate::distributions::spectral::{
    ContinuousSpectrum, Gaussian, SpectralDistribution, SpectralPhase,
};
use crate::error::OpmResult;
use crate::light::{Ray, Rays, SourceSample, SurfaceOutcome};
use crate::{joule, millimeter, nanometer};
use num_traits::Zero;
use std::f64::consts::PI;
use uom::si::f64::{Length, Power, Time};
use uom::si::time::picosecond;
use uuid::Uuid;

/// A ray of 800 nm, or of `nm`, with `energy` J that arrives at `ps` as sample `sample` of
/// beamlet 0.
pub(super) fn tagged(ps: f64, energy: f64, sample: usize, nm: f64) -> OpmResult<Ray> {
    let mut ray = Ray::origin_along_z(nanometer!(nm), joule!(energy))?;
    let tag = SourceSample::new(Uuid::nil(), 0, sample)?;
    ray.set_start(Time::new::<picosecond>(ps), Length::zero(), tag);
    Ok(ray)
}
pub(super) fn rays_of(rays: Vec<Ray>) -> Rays {
    let mut bundle = Rays::default();
    for ray in rays {
        bundle.add_ray(ray);
    }
    bundle
}
/// The energy in J under the points of a profile, joined by straight lines.
pub(super) fn energy_of(points: &[(Time, Power)]) -> f64 {
    points
        .windows(2)
        .map(|pair| (0.5 * (pair[0].1 + pair[1].1) * (pair[1].0 - pair[0].0)).value)
        .sum()
}
/// The power of a step profile at `ps`, inside one of its steps.
pub(super) fn power_at(profile: &TimeProfile, ps: f64) -> f64 {
    let t = ps * 1e-12;
    profile
        .samples
        .windows(2)
        .find(|pair| pair[0].0.value <= t && t < pair[1].0.value)
        .map_or(0.0, |pair| pair[0].1.value)
}
/// One beamlet of a source at the origin with 1 J.
pub(super) fn one_beamlet(spectrum: &dyn SpectralDistribution) -> OpmResult<Rays> {
    Rays::new_collimated_with_spectrum(
        spectrum,
        &UniformDist::new(joule!(1.0))?,
        &Hexapolar::new(millimeter!(1.0), 0)?,
    )
}
/// One beamlet as [`one_beamlet`] of a Gaussian spectrum with a GDD of `gdd` ps².
pub(super) fn chirped_beamlet(shape: Gaussian, gdd: f64) -> OpmResult<Rays> {
    one_beamlet(&ContinuousSpectrum::new(shape, chirp(gdd)?))
}
/// The samples of one beamlet at 800 nm that a surface transmitted or reflected, each given as
/// its index and its arrival time in ps, with 0.1 J each.
pub(super) fn arm(outcome: SurfaceOutcome, samples: &[(usize, f64)]) -> OpmResult<Vec<Ray>> {
    samples
        .iter()
        .map(|&(sample, ps)| {
            let mut ray = tagged(ps, 0.1, sample, 800.0)?;
            ray.record_surface_outcome(outcome);
            Ok(ray)
        })
        .collect()
}
/// A Gaussian spectrum of 10 nm FWHM around 1054 nm, sampled from 1024 to 1084 nm.
pub(super) fn spectrum_of(samples: usize) -> OpmResult<Gaussian> {
    Gaussian::new(
        (nanometer!(1024.0), nanometer!(1084.0)),
        samples,
        nanometer!(1054.0),
        nanometer!(10.0),
        1.0,
    )
}
/// A spectral phase of `gdd` ps².
pub(super) fn chirp(gdd: f64) -> OpmResult<SpectralPhase> {
    let ps = Time::new::<picosecond>(1.0);
    SpectralPhase::new(ps * ps * gdd, ps * ps * ps * 0.0)
}
/// The Fourier-limited intensity FWHM 4·ln2/Δω_S of the test spectrum, Δω_S the FWHM of its
/// power spectrum over ω, from its half-maximum wavelengths 1049 and 1059 nm.
pub(super) fn fourier_limit() -> f64 {
    let c = 299_792_458.0;
    4.0 * f64::ln(2.0) / (2.0 * PI * c * (1.0 / 1049e-9 - 1.0 / 1059e-9))
}
/// The powers of a sampled profile.
pub(super) fn powers(profile: &TimeProfile) -> Vec<f64> {
    profile.samples.iter().map(|(_, p)| p.value).collect()
}
/// The test spectrum over 121 samples, its energies replaced by `energies` in J from the 60th
/// sample on and by zero elsewhere.
pub(super) fn beamlet_lit_in_the_middle(energies: &[f64]) -> OpmResult<Rays> {
    let mut rays = chirped_beamlet(spectrum_of(121)?, 0.0)?;
    for (sample, ray) in rays.iter_mut().enumerate() {
        let energy = sample
            .checked_sub(60)
            .and_then(|i| energies.get(i))
            .unwrap_or(&0.0);
        ray.scale_energy(energy / ray.energy().value)?;
    }
    Ok(rays)
}
