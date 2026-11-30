//! Benches of the stages of a fluence detector's work in `analysis_bench`, on the same light: the
//! ray tubes its source spans and the map it draws of the hits.

mod common;

use common::{NR_OF_RAYS, sobol_source};
use criterion::{
    BenchmarkGroup, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main,
    measurement::WallTime,
};
use opossum_core::{
    core_optics::hit_map::{HitMap, fluence_estimator::FluenceEstimator, rays_hit_map::HitPoint},
    light::RayMesh,
};
use strum::IntoEnumIterator;

/// The number of points per side of the map a fluence detector draws.
const DETECTOR_GRID_SIZE: usize = 101;
/// The numbers of points per side of the grids the maps are measured on.
const GRID_SIZES: [usize; 3] = [31, DETECTOR_GRID_SIZE, 301];
/// The number of rays the maps on the different grids are measured for.
const RAYS_ON_GRIDS: usize = 16_000;

/// The hits the rays of [`sobol_source`] leave on a detector right in front of it, each standing
/// in the ray tubes its bundle spans, as a Voronoi map needs them. The other estimators ignore the
/// tubes.
fn sobol_hits(nr_of_rays: usize) -> HitMap {
    let mut rays = sobol_source(nr_of_rays).build().unwrap();
    rays.attach_mesh().unwrap();
    let mut hit_map = HitMap::default();
    for ray in rays.iter() {
        let hit_point = HitPoint::new(ray.position(), ray.energy()).unwrap();
        hit_map
            .add_to_hitmap(hit_point, 0, rays.uuid(), ray.source())
            .unwrap();
    }
    hit_map
}

/// Measures the map of the given hits on a grid of the given points per side with every
/// estimator, each under the given parameter of the group.
fn bench_estimators(
    group: &mut BenchmarkGroup<'_, WallTime>,
    hit_map: &HitMap,
    grid_size: usize,
    parameter: usize,
) {
    for estimator in FluenceEstimator::iter() {
        group.bench_function(BenchmarkId::new(estimator.to_string(), parameter), |b| {
            b.iter(|| {
                hit_map
                    .calc_fluence_map((grid_size, grid_size), &estimator)
                    .unwrap()
            });
        });
    }
}

/// How the time of a map on the grid of a fluence detector grows with the number of rays.
fn fluence_map_by_rays(c: &mut Criterion) {
    let mut group = c.benchmark_group("fluence map by rays");
    // a KDE map of many rays takes seconds
    group.sample_size(10);
    for nr_of_rays in NR_OF_RAYS {
        group.throughput(Throughput::Elements(nr_of_rays as u64));
        bench_estimators(
            &mut group,
            &sobol_hits(nr_of_rays),
            DETECTOR_GRID_SIZE,
            nr_of_rays,
        );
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
        let rays = sobol_source(nr_of_rays).build().unwrap();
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
