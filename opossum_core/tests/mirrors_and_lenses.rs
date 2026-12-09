//! Integration tests for optical setups consisting of lenses, mirrors,
//! parabolic mirrors, prisms, and basic telescope configurations.

use nalgebra::{Point2, Vector2, Vector3};
use num_traits::Zero;
use opossum_core::{
    analyzers::energy::EnergyConfig,
    apertures::{CircleShape, RectangleShape},
    coatings::CoatingConstantR,
    core_optics::{NodeAttrExt, OpticNodeExt, node_attr::NodePositioning},
    distributions::{
        energy::UniformDist,
        position::{Grid, Hexapolar},
        spectral::{Gaussian, LaserLines},
    },
    geometry::SurfaceGeometry,
    light::lightdata::ray_data_builder::RayDataBuilder,
    nodes::{SourcePort, round_collimated_ray_builder},
    percent,
    prelude::*,
    refractive_index::RefrIndexConst,
    utils::geom_transformation::Isometry,
};
use uom::si::f64::Length;

/// Serializes the given [`OpmDocument`] to an OPM string, reloads it, and runs all
/// configured analyzers to verify round-trip stability and error-free analysis.
fn assert_roundtrip_and_analyze(doc: &OpmDocument) -> OpmResult<()> {
    let opm_string = doc.to_opm_file_string()?;
    let mut reloaded_doc = OpmDocument::from_string(&opm_string)?;
    let _reports = reloaded_doc.analyze()?;
    Ok(())
}

#[test]
fn cylindric_lens() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let src = scenery.add_node(SourcePort::new("round collimated ray source"))?;

    let mut lens = CylindricLens::new(
        "Lens 1",
        millimeter!(100.0),
        millimeter!(f64::INFINITY),
        millimeter!(5.0),
        RefrIndexConst::new(1.5068)?,
    )?;
    // A 2-inch lens, large enough for the beam of 20 mm radius.
    lens.set_optic_shape(CircleShape::new(millimeter!(25.4))?)?;
    let lens = lens.with_tilt(degree!(0.0, 0.0, 45.0))?;
    let l1 = scenery.add_node(lens)?;

    let det = scenery.add_node(RayPropagationVisualizer::new(
        "Ray_positions",
        Some(Vector3::y()),
    )?)?;

    // The beam reaches the detectors up to 16 mm off their center: they are 40 mm square.
    let window: OpticShape = RectangleShape::new(millimeter!(40.0), millimeter!(40.0))?.into();
    let mut spot_diagram = SpotDiagram::default();
    spot_diagram.set_optic_shape(window.clone())?;
    let det2 = scenery.add_node(spot_diagram)?;

    let mut energy_meter = EnergyMeter::default();
    energy_meter.set_optic_shape(window)?;
    let det3 = scenery.add_node(energy_meter)?;

    scenery.connect_nodes(src, "output_1", l1, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(l1, "output_1", det, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(det, "output_1", det2, "input_1", millimeter!(0.0))?;
    scenery.connect_nodes(det2, "output_1", det3, "input_1", millimeter!(0.0))?;

    let mut doc = OpmDocument::new(scenery);

    let mut ray_config = RayTraceConfig::default();
    let ray_data_builder = round_collimated_ray_builder(millimeter!(20.0), joule!(1.0), 10)?;
    ray_config.map_source(src, ray_data_builder);
    doc.add_analyzer(AnalyzerType::RayTrace(ray_config));

    let mut energy_config = EnergyConfig::default();
    let energy_data_builder = EnergyDataBuilder::LaserLines(EnergyLaserLines::new(
        vec![(nanometer!(633.0), joule!(1.0))],
        nanometer!(1.0),
    )?);
    energy_config.map_source(src, energy_data_builder);
    doc.add_analyzer(AnalyzerType::Energy(energy_config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn folded_telescope() -> OpmResult<()> {
    let alignment_wvl = nanometer!(1054.0);
    let nbk7 = RefrIndexSellmeier1::default();
    let mut scenery = NodeGroup::default();

    let i_src = scenery.add_node(
        SourcePort::new("collimated ray source").with_alignment_wavelength(alignment_wvl)?,
    )?;

    // Focal length = 996.7 mm (Thorlabs LA1779-B). The beam of 10 mm radius passes the lens
    // 20 mm off its center, so the lens is 3 inches in diameter.
    let mut lens1 = Lens::new(
        "Lens 1",
        millimeter!(515.1),
        millimeter!(f64::INFINITY),
        millimeter!(3.6),
        &nbk7,
    )?
    .with_decenter(centimeter!(2.0, 0.0, 0.0))?;
    lens1.set_optic_shape(CircleShape::new(millimeter!(38.1))?)?;
    let lens1 = scenery.add_node(lens1)?;

    // The focus lies 20 mm off the center of the mirror: it is 2 inches in diameter.
    let mut mir_1 = ThinMirror::new("mirr").align_like_node_at_distance(lens1, millimeter!(996.7));
    mir_1.set_optic_shape(CircleShape::new(millimeter!(25.4))?)?;
    let mir_1 = scenery.add_node(mir_1)?;

    let mut lens_1_ref = NodeReference::from_node(&scenery.node(lens1)?)?;
    lens_1_ref.set_inverted(true)?;
    let lens_1_ref = scenery.add_node(lens_1_ref)?;

    let i_prop_vis = scenery.add_node(RayPropagationVisualizer::new(
        "Ray_positions",
        Some(Vector3::y()),
    )?)?;

    scenery.connect_nodes(i_src, "output_1", lens1, "input_1", millimeter!(400.0))?;
    scenery.connect_nodes(lens1, "output_1", mir_1, "input_1", millimeter!(400.0))?;
    scenery.connect_nodes(
        mir_1,
        "output_1",
        lens_1_ref,
        "output_1",
        millimeter!(100.0),
    )?;
    scenery.connect_nodes(
        lens_1_ref,
        "input_1",
        i_prop_vis,
        "input_1",
        millimeter!(400.0),
    )?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    let ray_data_source = RayDataSource::Collimated(CollimatedSrc::new(
        Hexapolar::new(millimeter!(10.0), 10)?.into(),
        UniformDist::new(joule!(1.0))?.into(),
        Gaussian::new(
            (nanometer!(1054.0), nanometer!(1068.0)),
            1,
            nanometer!(1054.0),
            nanometer!(8.0),
            1.0,
        )?
        .into(),
    ));
    let ray_data_builder: RayDataBuilder = ray_data_source.into();
    config.map_source(i_src, ray_data_builder);
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn kepler_paraxial() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let i_src = scenery.add_node(SourcePort::default())?;

    let mut lens1 = ParaxialSurface::new("100 mm lens", millimeter!(100.0))?;
    lens1.set_optic_shape(CircleShape::new(millimeter!(25.0))?)?;
    let i_pl1 = scenery.add_node(lens1)?;

    let i_pl2 = scenery.add_node(ParaxialSurface::new("50 mm lens", millimeter!(50.0))?)?;
    let i_sd3 = scenery.add_node(RayPropagationVisualizer::new("after telescope", None)?)?;

    scenery.connect_nodes(i_src, "output_1", i_pl1, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(i_pl1, "output_1", i_pl2, "input_1", millimeter!(150.0))?;
    scenery.connect_nodes(i_pl2, "output_1", i_sd3, "input_1", millimeter!(50.0))?;

    let mut doc = OpmDocument::new(scenery);
    let ray_data_builder = RayDataSource::Collimated(CollimatedSrc::new(
        Grid::new(
            Point2::new(Length::zero(), millimeter!(20.0)),
            Point2::new(1, 3),
        )?
        .into(),
        UniformDist::new(joule!(1.0))?.into(),
        LaserLines::new(vec![(nanometer!(1000.0), 1.0)])?.into(),
    ));
    let mut ray_trace_config = RayTraceConfig::default();
    ray_trace_config.map_source(i_src, ray_data_builder.into());
    doc.add_analyzer(AnalyzerType::RayTrace(ray_trace_config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn lens_inverse() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let i_src = scenery.add_node(SourcePort::new("collimated line ray source"))?;

    // Tilted by 5 deg, the mirror sends the light back through the lens up to 26 mm off its axis:
    // the lens is 56 mm in diameter and still 2 mm thick at its edge.
    let mut lens = Lens::new(
        "lens",
        millimeter!(100.0),
        millimeter!(-100.0),
        millimeter!(10.0),
        RefrIndexConst::new(1.5)?,
    )?;
    lens.set_optic_shape(CircleShape::new(millimeter!(28.0))?)?;
    let i_l1 = scenery.add_node(lens)?;

    let i_m2 = scenery.add_node(ThinMirror::new("mirror").with_tilt(degree!(5.0, 0.0, 0.0))?)?;
    let mut l1_ref = NodeReference::from_node(&scenery.node(i_l1)?)?;
    l1_ref.set_inverted(true)?;
    let i_l1_ref = scenery.add_node(l1_ref)?;

    let i_sd3 = scenery.add_node(RayPropagationVisualizer::default())?;

    scenery.connect_nodes(i_src, "output_1", i_l1, "input_1", millimeter!(30.0))?;
    scenery.connect_nodes(i_l1, "output_1", i_m2, "input_1", millimeter!(90.0))?;
    scenery.connect_nodes(i_m2, "output_1", i_l1_ref, "output_1", millimeter!(0.0))?;
    scenery.connect_nodes(i_l1_ref, "input_1", i_sd3, "input_1", millimeter!(50.0))?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    config.map_source(
        i_src,
        collimated_line_ray_builder(millimeter!(20.0), joule!(1.0), 6)?,
    );
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn lens_and_wedge() -> OpmResult<()> {
    let mut scenery = NodeGroup::new("Lens Ray-trace test");
    let i_src = scenery.add_node(SourcePort::new("collimated line ray source"))?;

    let wedge = Wedge::new(
        "Wedge",
        millimeter!(10.0),
        degree!(0.0),
        RefrIndexConst::new(1.5068)?,
    )?
    .with_tilt(degree!(15.0, 0.0, 0.0))?;
    let l1 = scenery.add_node(wedge)?;

    let lens2 = Lens::new(
        "Lens 2",
        millimeter!(205.55),
        millimeter!(-205.55),
        millimeter!(2.79),
        RefrIndexConst::new(1.5068)?,
    )?
    .with_tilt(degree!(15.0, 0.0, 0.0))?;
    let l2 = scenery.add_node(lens2)?;

    let det = scenery.add_node(RayPropagationVisualizer::new("Ray plot", None)?)?;

    scenery.connect_nodes(i_src, "output_1", l1, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(l1, "output_1", l2, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(l2, "output_1", det, "input_1", millimeter!(50.0))?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    config.map_source(
        i_src,
        collimated_line_ray_builder(millimeter!(20.0), joule!(1.0), 6)?,
    );
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn mirrors() -> OpmResult<()> {
    // Both mirrors are 2 inches in diameter, large enough for the beam of 20 mm radius.
    let two_inch: OpticShape = CircleShape::new(millimeter!(25.4))?.into();
    let mut scenery = NodeGroup::default();
    let i_src = scenery.add_node(SourcePort::new("collimated ray source"))?;

    let mut mirror1 = ThinMirror::new("mirror 1").with_tilt(degree!(22.5, 0.0, 0.0))?;
    mirror1.set_optic_shape(two_inch.clone())?;
    mirror1.set_coating(
        SurfaceGeometry::FACE,
        &CoatingConstantR::new(percent!(50.0))?.into(),
    )?;
    let i_m1 = scenery.add_node(mirror1)?;

    let mut mirror2 = ThinMirror::new("mirror 2")
        .with_curvature(millimeter!(-100.0))?
        .with_tilt(degree!(-22.5, 0.0, 0.0))?;
    mirror2.set_optic_shape(two_inch)?;
    let i_m2 = scenery.add_node(mirror2)?;

    let i_prop_vis = scenery.add_node(RayPropagationVisualizer::default())?;

    // The beam reaches the detectors up to 21 mm off their center: they are 50 mm square.
    let window: OpticShape = RectangleShape::new(millimeter!(50.0), millimeter!(50.0))?.into();
    let mut spot_diagram = SpotDiagram::default();
    spot_diagram.set_optic_shape(window.clone())?;
    let i_sd = scenery.add_node(spot_diagram)?;

    let mut wavefront = WaveFront::default();
    wavefront.set_optic_shape(window.clone())?;
    let i_wf = scenery.add_node(wavefront)?;

    let mut energy_meter = EnergyMeter::default();
    energy_meter.set_optic_shape(window)?;
    let i_pm = scenery.add_node(energy_meter)?;

    scenery.connect_nodes(i_src, "output_1", i_m1, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(i_m1, "output_1", i_m2, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(i_m2, "output_1", i_prop_vis, "input_1", millimeter!(80.0))?;
    scenery.connect_nodes(i_prop_vis, "output_1", i_sd, "input_1", millimeter!(0.1))?;
    scenery.connect_nodes(i_sd, "output_1", i_wf, "input_1", millimeter!(0.1))?;
    scenery.connect_nodes(i_wf, "output_1", i_pm, "input_1", millimeter!(0.1))?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    config.map_source(
        i_src,
        round_collimated_ray_builder(millimeter!(20.0), joule!(1.0), 3)?,
    );
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn mirror_inverse() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let i_src = scenery.add_node(SourcePort::new("collimated line ray source"))?;

    // Turned by 45 deg, mirror 1 meets the beam on both passes up to about 19 mm from its center:
    // it is a 2-inch mirror.
    let mut mirror1 = ThinMirror::new("mirror 1").with_tilt(degree!(45.0, 0.0, 0.0))?;
    mirror1.set_optic_shape(CircleShape::new(millimeter!(25.4))?)?;
    let i_m1 = scenery.add_node(mirror1)?;

    let i_m2 = scenery.add_node(ThinMirror::new("mirror 2").with_tilt(degree!(2.0, 0.0, 0.0))?)?;
    let m1_ref = NodeReference::from_node(&scenery.node(i_m1)?)?;
    let i_m1_ref = scenery.add_node(m1_ref)?;

    let i_sd3 = scenery.add_node(RayPropagationVisualizer::default())?;

    // The beam reaches the spot diagram up to 17 mm off its center: it is 40 mm square.
    let mut spot_diagram = SpotDiagram::default();
    spot_diagram.set_optic_shape(RectangleShape::new(millimeter!(40.0), millimeter!(40.0))?)?;
    let i_sd = scenery.add_node(spot_diagram)?;
    let sd_ref = NodeReference::from_node(&scenery.node(i_sd)?)?;
    let i_sd_ref = scenery.add_node(sd_ref)?;

    scenery.connect_nodes(i_src, "output_1", i_sd, "input_1", millimeter!(40.0))?;
    scenery.connect_nodes(i_sd, "output_1", i_m1, "input_1", millimeter!(40.0))?;
    scenery.connect_nodes(i_m1, "output_1", i_m2, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(i_m2, "output_1", i_m1_ref, "input_1", millimeter!(0.0))?;
    scenery.connect_nodes(i_m1_ref, "output_1", i_sd_ref, "input_1", millimeter!(0.0))?;
    scenery.connect_nodes(i_sd_ref, "output_1", i_sd3, "input_1", millimeter!(20.0))?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    config.map_source(
        i_src,
        collimated_line_ray_builder(millimeter!(20.0), joule!(1.0), 10)?,
    );
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn parabolic_mirror() -> OpmResult<()> {
    let mut scenery = NodeGroup::default();
    let i_src = scenery.add_node(SourcePort::new("collimated ray source"))?;

    // The optic shape of a parabola is measured parallel to its parent axis, here parallel to
    // the collimated beam: parabola 1 takes the beam of 240 mm radius, parabola 2 sends it on with
    // 240 mm * 50 / 400 = 30 mm radius.
    let mut parabola1 = ParabolicMirror::new_with_off_axis_y(
        "parabola 1",
        millimeter!(400.0),
        false,
        degree!(45.0),
    )?;
    parabola1.set_optic_shape(CircleShape::new(millimeter!(250.0))?)?;
    let i_m1 = scenery.add_node(parabola1)?;

    let mut parabola2 = ParabolicMirror::new_with_off_axis_y(
        "parabola 2",
        millimeter!(50.0),
        true,
        degree!(-45.0),
    )?;
    parabola2.set_optic_shape(CircleShape::new(millimeter!(38.1))?)?;
    let i_m2 = scenery.add_node(parabola2)?;

    let rpv = RayPropagationVisualizer::new(
        "visualizer",
        Some(Vector3::new(10.0, 0.0, 0.0).normalize()),
    )?;
    let i_prop_vis = scenery.add_node(rpv)?;

    // The detectors take the beam of 30 mm radius: they are 70 mm square.
    let window: OpticShape = RectangleShape::new(millimeter!(70.0), millimeter!(70.0))?.into();
    let mut spot_diagram = SpotDiagram::default();
    spot_diagram.set_optic_shape(window.clone())?;
    let i_sd = scenery.add_node(spot_diagram)?;

    let mut wavefront = WaveFront::default();
    wavefront.set_optic_shape(window.clone())?;
    let i_wf = scenery.add_node(wavefront)?;

    let mut energy_meter = EnergyMeter::default();
    energy_meter.set_optic_shape(window)?;
    let i_pm = scenery.add_node(energy_meter)?;

    scenery.connect_nodes(i_src, "output_1", i_m1, "input_1", millimeter!(500.0))?;
    scenery.connect_nodes(i_m1, "output_1", i_m2, "input_1", millimeter!(450.0))?;
    scenery.connect_nodes(i_m2, "output_1", i_sd, "input_1", millimeter!(500.0))?;
    scenery.connect_nodes(i_sd, "output_1", i_wf, "input_1", millimeter!(0.1))?;
    scenery.connect_nodes(i_wf, "output_1", i_pm, "input_1", millimeter!(0.1))?;
    scenery.connect_nodes(i_pm, "output_1", i_prop_vis, "input_1", millimeter!(0.1))?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    config.map_source(
        i_src,
        round_collimated_ray_builder(millimeter!(240.0), joule!(1.0), 8)?,
    );
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn parabolic_mirror_ghost_focus() -> OpmResult<()> {
    let two_inch: OpticShape = CircleShape::new(millimeter!(25.4))?.into();
    let mut scenery = NodeGroup::default();
    let i_src = scenery.add_node(SourcePort::new("collimated ray source"))?;

    // Turned by 45 deg, the mirror meets the beam of 20 mm radius up to 28.3 mm from its center:
    // it is a 3-inch mirror.
    let mut mirror1 = ThinMirror::new("mirror 1").with_tilt(degree!(45.0, 0.0, 0.0))?;
    mirror1.set_optic_shape(CircleShape::new(millimeter!(38.1))?)?;
    mirror1.set_coating(
        SurfaceGeometry::FACE,
        &CoatingConstantR::new(percent!(50.0))?.into(),
    )?;
    let i_m1 = scenery.add_node(mirror1)?;

    let mut mirror2 = ThinMirror::new("mirror 2").with_tilt(degree!(-45.0, 0.0, 0.0))?;
    mirror2.set_coating(
        SurfaceGeometry::FACE,
        &CoatingConstantR::new(percent!(50.0))?.into(),
    )?;
    let i_m2 = scenery.add_node(mirror2)?;

    // Both parabolas are 2 inches in diameter, measured along their parent axes, parallel to the
    // collimated beam.
    let mut parabola1 = ParabolicMirror::new("parabola 1", millimeter!(100.0), false)?
        .with_oap_angle(degree!(-90.0))?
        .with_oap_direction(Vector2::new(0.0, 1.0))?;
    parabola1.set_optic_shape(two_inch.clone())?;
    let i_m3 = scenery.add_node(parabola1)?;

    let mut parabola2 = ParabolicMirror::new("parabola 2", millimeter!(100.0), true)?
        .with_oap_angle(degree!(90.0))?
        .with_oap_direction(Vector2::new(0.0, 1.0))?;
    parabola2.set_optic_shape(two_inch)?;
    let i_m4 = scenery.add_node(parabola2)?;

    let i_rpv = scenery.add_node(RayPropagationVisualizer::default())?;

    scenery.connect_nodes(i_src, "output_1", i_m1, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(i_m1, "output_1", i_m2, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(i_m2, "output_1", i_m3, "input_1", millimeter!(200.0))?;
    scenery.connect_nodes(i_m3, "output_1", i_m4, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(i_m4, "output_1", i_rpv, "input_1", millimeter!(50.0))?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    config.map_source(
        i_src,
        round_collimated_ray_builder(millimeter!(20.0), joule!(1.0), 10)?,
    );
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn prism_dispersion() -> OpmResult<()> {
    let refr_index_hk9l = RefrIndexSellmeier1::new(
        6.14555251E-1,
        6.56775017E-1,
        1.02699346E+0,
        1.45987884E-2,
        2.87769588E-3,
        1.07653051E+2,
        nanometer!(300.0)..nanometer!(2000.0),
    )?;
    let beam_size_y = millimeter!(10.0);
    let nr_of_rays = 5;
    let wedge_angle_in_degree = 10.0;

    let mut scenery = NodeGroup::default();
    let src = scenery.add_node(SourcePort::new("collimated ray source"))?;

    let w1 = scenery.add_node(
        Wedge::new(
            "prism 1",
            millimeter!(20.0),
            degree!(wedge_angle_in_degree),
            &refr_index_hk9l,
        )?
        .with_tilt(degree!(wedge_angle_in_degree / -2.0, 0.0, 0.0))?,
    )?;

    let w2 = scenery.add_node(
        Wedge::new(
            "prism 2",
            millimeter!(20.0),
            degree!(-wedge_angle_in_degree),
            &refr_index_hk9l,
        )?
        .with_tilt(degree!(wedge_angle_in_degree / 2.0, 0.0, 0.0))?,
    )?;

    let w3 = scenery.add_node(
        Wedge::new(
            "prism 3",
            millimeter!(20.0),
            degree!(-wedge_angle_in_degree),
            &refr_index_hk9l,
        )?
        .with_tilt(degree!(wedge_angle_in_degree / 2.0, 0.0, 0.0))?,
    )?;

    let w4 = scenery.add_node(
        Wedge::new(
            "prism 4",
            millimeter!(20.0),
            degree!(wedge_angle_in_degree),
            &refr_index_hk9l,
        )?
        .with_tilt(degree!(wedge_angle_in_degree / -2.0, 0.0, 0.0))?,
    )?;

    let mut rpv = RayPropagationVisualizer::default();
    rpv.set_property("ray transparency", 1.0.into())?;
    let det = scenery.add_node(rpv)?;
    let sd = scenery.add_node(SpotDiagram::default())?;

    scenery.connect_nodes(src, "output_1", w1, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(w1, "output_1", w2, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(w2, "output_1", w3, "input_1", millimeter!(150.0))?;
    scenery.connect_nodes(w3, "output_1", w4, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(w4, "output_1", det, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(det, "output_1", sd, "input_1", Length::zero())?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    let ray_data_source = RayDataSource::Collimated(CollimatedSrc::new(
        Grid::new(
            Point2::new(Length::zero(), beam_size_y),
            Point2::new(1, nr_of_rays),
        )?
        .into(),
        UniformDist::new(joule!(1.0))?.into(),
        LaserLines::new(vec![(nanometer!(1053.0), 1.0), (nanometer!(527.0), 1.0)])?.into(),
    ));
    config.map_source(src, ray_data_source.into());
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}

#[test]
fn prism_pair() -> OpmResult<()> {
    let mut scenery = NodeGroup::new("Prism Pair test");
    let src = scenery.add_node(SourcePort::new("collimated ray source"))?;

    // The beam meets the prisms up to 31 mm off their centers, so they are 64 mm in diameter and
    // still 1.5 mm thick at their thin edge. The outermost ray misses Prism2.
    let prism_size: OpticShape = CircleShape::new(millimeter!(32.0))?.into();

    let mut prism1 = Wedge::new(
        "Prism1",
        millimeter!(20.0),
        degree!(30.0),
        RefrIndexConst::new(1.5068)?,
    )?;
    prism1.set_optic_shape(prism_size.clone())?;
    let p1 = scenery.add_node(prism1)?;

    let mut prism2 = Wedge::new(
        "Prism2",
        millimeter!(20.0),
        degree!(-30.0),
        RefrIndexConst::new(1.5068)?,
    )?;
    prism2.set_optic_shape(prism_size)?;
    prism2.set_positioning(NodePositioning::Absolute(Isometry::new(
        millimeter!(0.0, 20.0, 110.0),
        degree!(30.0, 0.0, 0.0),
    )?))?;
    let p2 = scenery.add_node(prism2)?;

    let mut rpv = RayPropagationVisualizer::default();
    rpv.set_property("ray transparency", 1.0.into())?;
    let det = scenery.add_node(rpv)?;

    // The spot diagram takes the line of 50 mm: it is 60 mm square.
    let mut spot_diagram = SpotDiagram::default();
    spot_diagram.set_optic_shape(RectangleShape::new(millimeter!(60.0), millimeter!(60.0))?)?;
    let sd = scenery.add_node(spot_diagram)?;

    scenery.connect_nodes(src, "output_1", p1, "input_1", millimeter!(10.0))?;
    scenery.connect_nodes(p1, "output_1", p2, "input_1", millimeter!(100.0))?;
    scenery.connect_nodes(p2, "output_1", sd, "input_1", millimeter!(50.0))?;
    scenery.connect_nodes(sd, "output_1", det, "input_1", millimeter!(0.1))?;

    let mut doc = OpmDocument::new(scenery);
    let mut config = RayTraceConfig::default();
    config.map_source(
        src,
        collimated_line_ray_builder(millimeter!(50.0), joule!(1.0), 7)?,
    );
    doc.add_analyzer(AnalyzerType::RayTrace(config));

    assert_roundtrip_and_analyze(&doc)
}
