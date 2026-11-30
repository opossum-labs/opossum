use criterion::{
    BenchmarkGroup, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main,
    measurement::WallTime,
};
use opossum_core::{
    core_optics::hit_map::{
        fluence_estimator::FluenceEstimator,
        rays_hit_map::{HitPoint, RaysHitMap},
    },
    distributions::position::SobolDist,
    light::{RayMesh, Rays},
    prelude::*,
};
use strum::IntoEnumIterator;

/// The numbers of rays the maps and the ray tubes are measured for; `fluence_test` sends 64000.
const NR_OF_RAYS: [usize; 4] = [1_000, 4_000, 16_000, 64_000];
/// The numbers of points per side of the grids the maps are measured on.
const GRID_SIZES: [usize; 3] = [30, 100, 300];
/// The number of rays the maps on the different grids are measured for.
const RAYS_ON_GRIDS: usize = 16_000;

/// The given number of collimated rays over 50 mm × 50 mm, spread by a Sobol sequence.
fn sobol_rays(nr_of_rays: usize) -> Rays {
    let distribution = SobolDist::new(millimeter!(50.0), millimeter!(50.0), nr_of_rays).unwrap();
    Rays::new_uniform_collimated(nanometer!(1000.0), joule!(1.0), &distribution).unwrap()
}

/// The hits of [`sobol_rays`] where they start, each standing in the ray tubes its bundle spans,
/// as a Voronoi map needs them. The other estimators ignore the tubes.
fn sobol_hits(nr_of_rays: usize) -> RaysHitMap {
    let mut rays = sobol_rays(nr_of_rays);
    rays.attach_mesh().unwrap();
    let mut hit_map = RaysHitMap::default();
    for ray in rays.iter() {
        let hit_point = HitPoint::new(ray.position(), ray.energy()).unwrap();
        hit_map.add_hit_point(hit_point, ray.source()).unwrap();
    }
    hit_map
}

/// Measures the map of the given hits on a grid of the given points per side with every
/// estimator, each under the given parameter of the group.
fn bench_estimators(
    group: &mut BenchmarkGroup<'_, WallTime>,
    hit_map: &RaysHitMap,
    grid_size: usize,
    parameter: usize,
) {
    for estimator in FluenceEstimator::iter() {
        group.bench_function(BenchmarkId::new(estimator.to_string(), parameter), |b| {
            b.iter(|| {
                hit_map
                    .calc_fluence_map((grid_size, grid_size), &estimator, None, None)
                    .unwrap()
            });
        });
    }
}

/// How the time of a map on 30 × 30 points grows with the number of rays.
fn fluence_map_by_rays(c: &mut Criterion) {
    let mut group = c.benchmark_group("fluence map by rays");
    // a KDE map of many rays takes a second
    group.sample_size(10);
    for nr_of_rays in NR_OF_RAYS {
        group.throughput(Throughput::Elements(nr_of_rays as u64));
        bench_estimators(&mut group, &sobol_hits(nr_of_rays), 30, nr_of_rays);
    }
    group.finish();
}

/// How the time of a map of [`RAYS_ON_GRIDS`] rays grows with the number of grid points.
fn fluence_map_by_grid(c: &mut Criterion) {
    let mut group = c.benchmark_group("fluence map by grid");
    // a KDE map on many points takes seconds
    group.sample_size(10);
    let hit_map = sobol_hits(RAYS_ON_GRIDS);
    for grid_size in GRID_SIZES {
        group.throughput(Throughput::Elements((grid_size * grid_size) as u64));
        bench_estimators(&mut group, &hit_map, grid_size, grid_size);
    }
    group.finish();
}

/// How the time of spanning the ray tubes of a bundle grows with its number of rays, as a source
/// does for every bundle it sends out.
fn ray_tubes_by_rays(c: &mut Criterion) {
    let mut group = c.benchmark_group("ray tubes by rays");
    for nr_of_rays in NR_OF_RAYS {
        let rays = sobol_rays(nr_of_rays);
        group.throughput(Throughput::Elements(nr_of_rays as u64));
        group.bench_function(BenchmarkId::from_parameter(nr_of_rays), |b| {
            b.iter(|| RayMesh::new(&rays).unwrap());
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    fluence_map_by_rays,
    fluence_map_by_grid,
    ray_tubes_by_rays
);
criterion_main!(benches);
