//! What the benches share: the source they send rays from and the numbers of rays they measure,
//! so a whole analysis and its stages are measured on the same light.

use opossum_core::{
    distributions::{energy::General2DGaussian, position::SobolDist, spectral::LaserLines},
    prelude::*,
};

/// The numbers of rays the benches are measured for; `fluence_test` sends 64000.
pub const NR_OF_RAYS: [usize; 4] = [1_000, 4_000, 16_000, 64_000];

/// A collimated source of the given number of rays over 15 mm × 15 mm, spread by a Sobol
/// sequence, with a Gaussian energy profile at 1000 nm. It fits the optics and detectors of 25 mm
/// the nodes start out with.
pub fn sobol_source(nr_of_rays: usize) -> RayDataSource {
    let positions = SobolDist::new(millimeter!(15.0), millimeter!(15.0), nr_of_rays).unwrap();
    let energies = General2DGaussian::new(
        joule!(1.0),
        millimeter!(0.0, 0.0),
        millimeter!(5.0, 5.0),
        1.0,
        degree!(0.0),
        false,
    )
    .unwrap();
    let spectrum = LaserLines::new(vec![(nanometer!(1000.0), 1.0)]).unwrap();
    RayDataSource::Collimated(CollimatedSrc::new(
        positions.into(),
        energies.into(),
        spectrum.into(),
    ))
}
