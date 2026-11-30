use criterion::{Criterion, criterion_group, criterion_main};
use opossum_core::{
    core_optics::hit_map::{
        fluence_estimator::FluenceEstimator,
        rays_hit_map::{HitPoint, RaysHitMap},
    },
    distributions::position::{Hexapolar, PositionDistribution, SobolDist},
    light::Rays,
    prelude::*,
};
use uom::si::f64::Ratio;

fn criterion_kde(c: &mut Criterion) {
    let distribution = Hexapolar::new(millimeter!(50.0), 3).unwrap();
    let points = distribution.generate();
    let weight = joule!(1.0) / Ratio::new::<uom::si::ratio::ratio>(points.len() as f64);
    let mut hit_map = RaysHitMap::default();
    for p in points {
        let hit_point = HitPoint::new(p, weight).unwrap();
        hit_map.add_hit_point(hit_point, None).unwrap();
    }
    c.bench_function("kde", |b| {
        b.iter(|| hit_map.calc_fluence_map((30, 30), &FluenceEstimator::KDE, None, None));
    });
}

fn criterion_binning(c: &mut Criterion) {
    let distribution = SobolDist::new(millimeter!(50.0), millimeter!(50.0), 10000).unwrap();
    let points = distribution.generate();
    let weight = joule!(1.0) / Ratio::new::<uom::si::ratio::ratio>(points.len() as f64);
    let mut hit_map = RaysHitMap::default();
    for p in points {
        let hit_point = HitPoint::new(p, weight).unwrap();
        hit_map.add_hit_point(hit_point, None).unwrap();
    }
    c.bench_function("binning", |b| {
        b.iter(|| hit_map.calc_fluence_map((30, 30), &FluenceEstimator::Binning, None, None));
    });
}

/// The map of the default estimator: the same hits as `binning`, each standing in the ray tubes
/// its bundle spans, as a Voronoi map needs them.
fn criterion_voronoi(c: &mut Criterion) {
    let distribution = SobolDist::new(millimeter!(50.0), millimeter!(50.0), 10000).unwrap();
    let mut rays =
        Rays::new_uniform_collimated(nanometer!(1000.0), joule!(1.0), &distribution).unwrap();
    rays.attach_mesh().unwrap();
    let mut hit_map = RaysHitMap::default();
    for ray in rays.iter() {
        let hit_point = HitPoint::new(ray.position(), ray.energy()).unwrap();
        hit_map.add_hit_point(hit_point, ray.source()).unwrap();
    }
    // measure the map, not an error
    hit_map
        .calc_fluence_map((30, 30), &FluenceEstimator::Voronoi, None, None)
        .unwrap();
    c.bench_function("voronoi", |b| {
        b.iter(|| hit_map.calc_fluence_map((30, 30), &FluenceEstimator::Voronoi, None, None));
    });
}

criterion_group!(benches, criterion_kde, criterion_binning, criterion_voronoi);
criterion_main!(benches);
