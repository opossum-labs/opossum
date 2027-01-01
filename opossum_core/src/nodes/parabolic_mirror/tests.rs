use std::f64::consts::FRAC_1_SQRT_2;

use crate::{
    analyzers::{
        GhostFocusConfig, RayTraceConfig,
        energy::{AnalysisEnergy, EnergyConfig},
        ghostfocus::AnalysisGhostFocus,
        raytrace::AnalysisRayTrace,
    },
    apertures::CircleShape,
    core_optics::{OpticNode, OpticNodeExt, node_attr::NodePositioning},
    degree,
    distributions::position::Hexapolar,
    error::OpmResult,
    joule,
    light::{
        LightRayBundles, LightRays, LightSpectra, Ray, Rays, spectrum_helper::create_he_ne_spec,
    },
    meter, millimeter, nanometer,
    nodes::{
        ParabolicMirror,
        test_helper::helper::{
            test_critical_fluence_is_incident, test_energy_analysis_reflects_by_coating,
            test_optic_shape_absent_in_file, test_reflections_beyond_optic_shape_are_lost,
            test_reflects_completely, test_weak_reflections_are_warned_about,
        },
    },
    properties::Proptype,
    utils::geom_transformation::Isometry,
};
use approx::{assert_abs_diff_eq, assert_relative_eq};
use nalgebra::{Matrix4, Vector2, Vector3};
#[test]
fn default() -> OpmResult<()> {
    let parabola = ParabolicMirror::default();
    assert_eq!(parabola.node_attr.name(), "parabolic mirror");

    let Proptype::Length(focal_length) = parabola.node_attr.get_property("focal length")? else {
        panic!()
    };
    assert_relative_eq!(focal_length.value, 1.);
    let Proptype::Bool(collimate) = parabola.node_attr.get_property("collimating")? else {
        panic!()
    };
    assert!(!collimate);

    let Proptype::Angle(angle) = parabola.node_attr.get_property("off-axis angle")? else {
        panic!()
    };
    assert_relative_eq!(angle.value, 0.);
    let Proptype::Vec2(dir) = parabola.node_attr.get_property("off-axis direction")? else {
        panic!()
    };
    assert_relative_eq!(*dir, Vector2::new(1., 0.));
    Ok(())
}
#[test]
fn reflects_completely() {
    test_reflects_completely::<ParabolicMirror>();
}
#[test]
fn optic_shape_absent_in_file() -> OpmResult<()> {
    test_optic_shape_absent_in_file::<ParabolicMirror>()
}
#[test]
fn reflections_beyond_optic_shape_are_lost() -> OpmResult<()> {
    test_reflections_beyond_optic_shape_are_lost::<ParabolicMirror>()
}
#[test]
fn weak_reflections_are_warned_about() -> OpmResult<()> {
    test_weak_reflections_are_warned_about::<ParabolicMirror>()
}
/// A collimating 90° off-axis parabola of 50 mm diameter, as a supplier quotes it: the circle is
/// measured perpendicular to the parent axis, around the point the chief ray hits. A ray
/// parallel to the parent axis therefore hits exactly when it passes within 25 mm of the chief
/// ray's reflection, however far the curved surface bends away in between.
#[test]
fn an_off_axis_parabola_measures_its_optic_shape_along_the_parent_axis() -> OpmResult<()> {
    let mut parabola =
        ParabolicMirror::new_with_off_axis_x("oap", millimeter!(100.0), true, degree!(90.0))?;
    parabola.set_optic_shape(CircleShape::new(millimeter!(25.0))?)?;
    parabola.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let mut reflect = |ray: Ray| -> OpmResult<Option<Ray>> {
        let input = LightRays::from([("input_1".into(), Rays::from(ray))]);
        let output = AnalysisRayTrace::analyze(&mut parabola, input, &RayTraceConfig::default())?;
        let Some(reflected) = output.get("output_1") else {
            panic!("expected ray data at the output port");
        };
        Ok(reflected.iter().find(|ray| ray.valid()).cloned())
    };
    // The chief ray comes from the focus along z and leaves parallel to the parent axis.
    let chief = reflect(Ray::new_collimated(
        millimeter!(0.0, 0.0, -10.0),
        nanometer!(1000.0),
        joule!(1.0),
    )?)?
    .expect("the chief ray hits the mirror");
    let parent_axis = chief.direction().normalize();
    let across = Vector3::y();
    let within = parent_axis.cross(&across);
    for direction in [across, -across, within, -within] {
        for (offset, hits) in [(24.9, true), (25.1, false)] {
            // Sent back along the reflected beam, from 100 mm out.
            let start = direction * offset + parent_axis * 100.0;
            let ray = Ray::new(
                millimeter!(start.x, start.y, start.z),
                -parent_axis,
                nanometer!(1000.0),
                joule!(1.0),
            )?;
            assert_eq!(
                reflect(ray)?.is_some(),
                hits,
                "{offset} mm off the chief ray towards {direction:?}"
            );
        }
    }
    Ok(())
}
#[test]
fn new() {
    assert!(ParabolicMirror::new("Parabola", meter!(1.), true).is_ok());
    assert!(ParabolicMirror::new("Parabola", meter!(-1.), true).is_ok());
    assert!(ParabolicMirror::new("Parabola", meter!(-1.), false).is_ok());
    assert!(ParabolicMirror::new("Parabola", meter!(1.), false).is_ok());

    assert!(ParabolicMirror::new("Parabola", meter!(0.), false).is_err());
    assert!(ParabolicMirror::new("Parabola", meter!(f64::NAN), false).is_err());
    assert!(ParabolicMirror::new("Parabola", meter!(f64::INFINITY), false).is_err());
    assert!(ParabolicMirror::new("Parabola", meter!(f64::NEG_INFINITY), false).is_err());
}
#[test]
fn name() -> OpmResult<()> {
    let p = ParabolicMirror::new("Parabola", meter!(1.), true)?;
    assert_eq!(p.node_attr.name(), "Parabola");
    Ok(())
}
#[test]
fn new_with_off_axis_x() {
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(45.)).is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(-45.)).is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(0.)).is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(180.)).is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(190.)).is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(-180.)).is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(-190.)).is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(f64::NAN))
            .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x("Parabola", meter!(1.), true, degree!(f64::INFINITY))
            .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_x(
            "Parabola",
            meter!(1.),
            true,
            degree!(f64::NEG_INFINITY)
        )
        .is_err()
    );
}
#[test]
fn new_with_off_axis_y() {
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(45.)).is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(-45.)).is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(0.)).is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(180.)).is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(190.)).is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(-180.)).is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(-190.)).is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(f64::NAN))
            .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y("Parabola", meter!(1.), true, degree!(f64::INFINITY))
            .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis_y(
            "Parabola",
            meter!(1.),
            true,
            degree!(f64::NEG_INFINITY)
        )
        .is_err()
    );
}
#[test]
fn new_with_off_axis() {
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(1., 0.)
        )
        .is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(-1., 0.)
        )
        .is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(0., 1.)
        )
        .is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(0., -1.)
        )
        .is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(-1., -1.)
        )
        .is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(1., -1.)
        )
        .is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(1., 1.)
        )
        .is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(-1., 1.)
        )
        .is_ok()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(0., 0.)
        )
        .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(f64::NAN, 0.)
        )
        .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(f64::INFINITY, 0.)
        )
        .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(f64::NEG_INFINITY, 0.)
        )
        .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(0., f64::NAN)
        )
        .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(0., f64::INFINITY)
        )
        .is_err()
    );
    assert!(
        ParabolicMirror::new_with_off_axis(
            "Parabola",
            meter!(1.),
            true,
            degree!(45.),
            Vector2::new(0., f64::NEG_INFINITY)
        )
        .is_err()
    );
}
#[test]
fn calc_off_axis_frames() -> OpmResult<()> {
    let parabola = ParabolicMirror::new_with_off_axis(
        "Parabola",
        meter!(1.),
        true,
        degree!(45.),
        Vector2::new(0., 1.),
    )?;
    let transform_mat = Matrix4::from_vec(vec![
        -0.,
        1.,
        -0.,
        -0.,
        -FRAC_1_SQRT_2,
        -0.,
        -FRAC_1_SQRT_2,
        -0.6035533905932736,
        -FRAC_1_SQRT_2,
        0.,
        FRAC_1_SQRT_2,
        -0.3964466094067264,
        0.,
        0.,
        0.,
        1.,
    ])
    .transpose();
    let (axis, vertex) = parabola.calc_off_axis_frames()?;
    assert_relative_eq!(
        transform_mat,
        axis.append(&vertex).get_transform().to_matrix(),
        epsilon = 3. * f64::EPSILON
    );
    // The parent axis passes through the node; the vertex is offset without a turn.
    assert_eq!(axis.translation(), millimeter!(0.0, 0.0, 0.0));
    assert_eq!(vertex.rotation(), degree!(0.0, 0.0, 0.0));
    Ok(())
}
/// The off-axis frame is parallel to the axis of the parent parabola: a collimating mirror
/// sends the chief ray from its focus along that axis, a focusing mirror receives it along it.
#[test]
fn the_off_axis_frame_is_parallel_to_the_parent_axis() -> OpmResult<()> {
    for collimating in [true, false] {
        let mut parabola = ParabolicMirror::new_with_off_axis_y(
            "oap",
            millimeter!(100.0),
            collimating,
            degree!(90.0),
        )?;
        parabola.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let chief_ray = Ray::new_collimated(
            millimeter!(0.0, 0.0, -10.0),
            nanometer!(1000.0),
            joule!(1.0),
        )?;
        let input = LightRays::from([("input_1".into(), Rays::from(chief_ray))]);
        let output = AnalysisRayTrace::analyze(&mut parabola, input, &RayTraceConfig::default())?;
        let Some(reflected) = output.get("output_1") else {
            panic!("the mirror reflects the chief ray");
        };
        let along_parent_axis = if collimating {
            reflected
                .iter()
                .next()
                .expect("one reflected ray")
                .direction()
        } else {
            Vector3::z()
        };
        let (axis, _) = parabola.calc_off_axis_frames()?;
        let frame_z = axis.transform_vector_f64(&Vector3::z());
        assert_abs_diff_eq!(
            frame_z.cross(&along_parent_axis.normalize()).norm(),
            0.0,
            epsilon = 1e-12
        );
    }
    Ok(())
}

#[test]
fn calc_parent_focal_length() -> OpmResult<()> {
    let parabola = ParabolicMirror::new_with_off_axis(
        "Parabola",
        meter!(1.),
        true,
        degree!(90.),
        Vector2::new(0., 1.),
    )?;
    assert_relative_eq!(parabola.calc_parent_focal_length()?.value, 0.5);
    Ok(())
}

#[test]
fn with_oap_angle() -> OpmResult<()> {
    let parabola = ParabolicMirror::default().with_oap_angle(degree!(45.))?;
    let Proptype::Angle(angle) = parabola.node_attr.get_property("off-axis angle")? else {
        panic!()
    };
    assert_relative_eq!(angle.value, 45. / 180. * std::f64::consts::PI);
    Ok(())
}
#[test]
fn with_oap_direction() -> OpmResult<()> {
    let parabola = ParabolicMirror::default().with_oap_direction(Vector2::new(0.35, 8.35))?;
    let Proptype::Vec2(oa_dir) = parabola.node_attr.get_property("off-axis direction")? else {
        panic!()
    };
    assert_relative_eq!(*oa_dir, Vector2::new(0.35, 8.35).normalize());
    Ok(())
}
#[test]
fn analysis_raytrace_empty_input() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    let input = LightRays::from([("input_1".into(), Rays::default())]);
    let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
    assert!(output.is_empty());
    Ok(())
}

#[test]
fn analysis_raytrace_no_input() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    let input = LightRays::from([("output_1".into(), Rays::default())]);
    let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
    assert!(output.is_empty());
    Ok(())
}

#[test]
fn analysis_raytrace() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let rays = Rays::new_uniform_collimated(
        nanometer!(1000.),
        joule!(1.),
        &Hexapolar::new(millimeter!(1.), 3)?,
    )?;
    let input = LightRays::from([("input_1".into(), rays)]);
    assert!(AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default()).is_ok());
    Ok(())
}

#[test]
fn analysis_energy() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    let input = LightSpectra::from([("input_1".into(), create_he_ne_spec(1.0)?)]);
    let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default());
    assert!(output.is_ok());
    assert!(!output?.is_empty());
    Ok(())
}

#[test]
fn energy_analysis_reflects_by_coating() -> OpmResult<()> {
    test_energy_analysis_reflects_by_coating::<ParabolicMirror>()
}
#[test]
fn critical_fluence_is_incident() -> OpmResult<()> {
    test_critical_fluence_is_incident(|| Ok(ParabolicMirror::default()))
}
#[test]
fn analysis_energy_no_input() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    let input = LightSpectra::from([("output_1".into(), create_he_ne_spec(1.0)?)]);
    let output = AnalysisEnergy::analyze(&mut node, input, &EnergyConfig::default())?;
    assert!(output.is_empty());
    Ok(())
}

#[test]
fn analysis_ghost_focus_empty_input() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    let input = LightRayBundles::from([("input_1".into(), Vec::<Rays>::new())]);
    let output = AnalysisGhostFocus::analyze(
        &mut node,
        input,
        &GhostFocusConfig::default(),
        &mut Vec::<Rays>::new(),
        0,
    )?;
    assert!(output.values().last().unwrap().is_empty());
    Ok(())
}
#[test]
fn analysis_ghost_focus_no_input() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    let input = LightRayBundles::from([("output_1".into(), vec![Rays::default()])]);
    let output = AnalysisGhostFocus::analyze(
        &mut node,
        input,
        &GhostFocusConfig::default(),
        &mut Vec::<Rays>::new(),
        0,
    )?;
    assert!(output.values().last().unwrap().is_empty());
    Ok(())
}
#[test]
fn analysis_ghost_focus() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    node.set_positioning(NodePositioning::Absolute(Isometry::new_along_z(
        millimeter!(10.0),
    )?))?;
    let rays = Rays::new_uniform_collimated(
        nanometer!(1000.),
        joule!(1.),
        &Hexapolar::new(millimeter!(1.), 3)?,
    )?;
    let input = LightRayBundles::from([("input_1".into(), vec![rays])]);
    let output = AnalysisGhostFocus::analyze(
        &mut node,
        input,
        &GhostFocusConfig::default(),
        &mut Vec::<Rays>::new(),
        0,
    );
    assert!(output.is_ok());
    Ok(())
}
#[test]
fn calc_node_position() -> OpmResult<()> {
    let mut node = ParabolicMirror::default();
    node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
    let rays = Rays::new_uniform_collimated(
        nanometer!(1000.),
        joule!(1.),
        &Hexapolar::new(millimeter!(1.), 3)?,
    )?;
    let input = LightRays::from([("input_1".into(), rays)]);
    assert!(
        node.calc_node_positions(input, &RayTraceConfig::default())
            .is_ok()
    );
    Ok(())
}
