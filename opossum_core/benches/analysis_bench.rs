//! Benches of whole analyses: a model built in code and analyzed as the CLI analyzes a file it
//! has read, without reading or writing files.

use criterion::{BatchSize, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use opossum_core::{
    distributions::{energy::General2DGaussian, position::SobolDist, spectral::LaserLines},
    prelude::*,
};
use uuid::Uuid;

/// The numbers of rays the analyses are measured for; `fluence_test` sends 64000.
const NR_OF_RAYS: [usize; 4] = [1_000, 4_000, 16_000, 64_000];

/// A collimated source of the given number of rays over 15 mm × 15 mm, spread by a Sobol
/// sequence, with a Gaussian energy profile at 1000 nm. It fits the optics and detectors of 25 mm
/// the nodes start out with.
fn sobol_source(nr_of_rays: usize) -> RayDataSource {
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

/// Measures a ray trace of the given model with [`sobol_source`] for every number of rays of
/// [`NR_OF_RAYS`], each on a fresh copy of the document, as the CLI analyzes a model it has just
/// read.
///
/// # Panics
///
/// Panics if the analysis fails or no detector of the model drew a fluence map: the bench would
/// measure something else than intended.
fn bench_ray_trace(
    c: &mut Criterion,
    group_name: &str,
    model: fn() -> OpmResult<(NodeGroup, Uuid)>,
) {
    let mut group = c.benchmark_group(group_name);
    // an analysis of many rays takes a second
    group.sample_size(10);
    for nr_of_rays in NR_OF_RAYS {
        let (scenery, source) = model().unwrap();
        let mut doc = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(source, sobol_source(nr_of_rays).into());
        doc.add_analyzer(AnalyzerType::RayTrace(config));
        let reports = doc.clone().analyze().unwrap();
        assert!(
            reports
                .iter()
                .flat_map(|report| report.node_reports())
                .any(|node| node.properties().get("Fluence").is_ok()),
            "no detector drew a fluence map"
        );
        group.throughput(Throughput::Elements(nr_of_rays as u64));
        group.bench_function(BenchmarkId::from_parameter(nr_of_rays), |b| {
            b.iter_batched(
                || doc.clone(),
                |mut doc| doc.analyze().unwrap(),
                BatchSize::LargeInput,
            );
        });
    }
    group.finish();
}

/// A source port lighting a fluence detector, as in the `fluence_test` example.
fn detector_model() -> OpmResult<(NodeGroup, Uuid)> {
    let mut scenery = NodeGroup::default();
    let source = scenery.add_node(SourcePort::default())?;
    let detector = scenery.add_node(FluenceDetector::default())?;
    scenery.connect_nodes(source, "output_1", detector, "input_1", millimeter!(10.0))?;
    Ok((scenery, source))
}

/// A source port, a lens, a mirror folding the beam by 45° and a fluence detector: the rays are
/// refracted and reflected before the detector draws its map.
fn lens_mirror_detector_model() -> OpmResult<(NodeGroup, Uuid)> {
    let mut scenery = NodeGroup::default();
    let source = scenery.add_node(SourcePort::default())?;
    let lens = scenery.add_node(Lens::default())?;
    let mirror = scenery.add_node(ThinMirror::default().with_tilt(degree!(22.5, 0.0, 0.0))?)?;
    let detector = scenery.add_node(FluenceDetector::default())?;
    scenery.connect_nodes(source, "output_1", lens, "input_1", millimeter!(20.0))?;
    scenery.connect_nodes(lens, "output_1", mirror, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(mirror, "output_1", detector, "input_1", millimeter!(100.0))?;
    Ok((scenery, source))
}

/// How the time of a ray trace to a detector grows with the number of rays.
fn detector_by_rays(c: &mut Criterion) {
    bench_ray_trace(c, "ray trace to detector by rays", detector_model);
}

/// How the time of a ray trace through a lens and a mirror to a detector grows with the number of
/// rays.
fn lens_mirror_detector_by_rays(c: &mut Criterion) {
    bench_ray_trace(
        c,
        "ray trace through lens and mirror by rays",
        lens_mirror_detector_model,
    );
}

criterion_group!(benches, detector_by_rays, lens_mirror_detector_by_rays);
criterion_main!(benches);
