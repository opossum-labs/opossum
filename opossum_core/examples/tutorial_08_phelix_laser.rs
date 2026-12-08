//! PHELIX Main Amplifier Optical System Example
//! This example demonstrates a large optical system implemented in
//! `opossum_core` using `NodeGroup`, paraxial optical elements,
//! tilted mirrors, and inverted `NodeReference` nodes for reverse
//! ray propagation through existing optical paths.
//! The system represents a beam transport and multi-pass amplifier setup
//! inspired by high-energy laser systems.
//!
//! System Overview
//! 1. Point-source ray emitter for diagnostic ray generation
//! 2. Paraxial optical elements for beam transport
//! 3. Mirrors for changing beam direction
//! 4. Periscope mirror pair for vertical beam displacement
//! 5. Long focal-length relay optics, plano-convex N-BK7 lenses that send back ghosts
//! 6. Double-pass amplifier section implemented using `NodeReference`
//! 7. Ray propagation visualizer for inspecting ray trajectories
//! 8. Energy meter for the output energy
//!
//! Each of the 12 disks amplifies by the same constant factor, which makes a gain of 100 in the
//! double pass. Each face of the two large lenses reflects 1 % of the light, and every surface of
//! a component has a damage threshold of 2 J/cm², so that a ghost focus analysis finds the surfaces
//! at risk. The source is no component: it is not checked against a damage threshold.
//!
//! Distances between connected components are specified in millimeters.
//!
//! Import `opossum_core` modules:
//! - `prelude::*` provides optical system infrastructure, analyzers,
//!   unit macros, and optical components
//! - Distribution modules define spatial, spectral, and energy ray distributions
//! - `apertures` shapes give the components their size, set through
//!   `core_optics::OpticNodeExt`
//! - `coatings` and `geometry` provide the coating of the large lenses and the faces it is set on
//! - `gain` provides the gain model of the laser disks
//! - `properties::Proptype` provides typed visualization properties
//!
//! External crates:
//! - `nalgebra::Point2` used for 2D source grid definition
//! - `nalgebra::Vector3` used for visualization direction vectors
//! - `uom` used for strongly typed physical units
//! - `num_traits::Zero` used for zero-valued unit initialization

use nalgebra::Point2;
use nalgebra::Vector3;
use num_traits::Zero;
use opossum_core::coatings::CoatingConstantR;
use opossum_core::core_optics::{NodeAttrExt, OpticNodeExt, optic_node::LIDT};
use opossum_core::gain::{ConstGain, GainModel};
use opossum_core::geometry::Extruded;
use opossum_core::material::Material;
use opossum_core::prelude::*;
use opossum_core::{
    J_per_cm2,
    apertures::{CircleShape, PolygonShape},
    distributions::{
        energy::UniformDist,
        position::{Grid, Hexapolar},
        spectral::LaserLines,
    },
    percent,
};
use std::env;
use std::path::Path;
use uom::si::f64::Length;
use uuid::Uuid;

/// Damage threshold of every surface in J/cm².
const DAMAGE_THRESHOLD: f64 = 2.0;

/// Entry point for the optical simulation.
///
/// The function constructs the complete optical system,
/// configures the analyzers, and exports the
/// resulting simulation document.
///
/// Returns:
/// - `OpmResult<()>` indicating successful execution
///   or an optical-system error.
fn main() -> OpmResult<()> {
    // Create the top-level optical system container
    let mut scenery = NodeGroup::new("PHELIX MainAmp");
    // Add source node used for diagnostic ray injection
    let i_src = scenery.add_node(SourcePort::new("incoming rays DM"))?;

    // Constant refractive-index material
    let laser_disk_material: Material = RefrIndexConst::new(1.5)?.into();

    // Radii of the optic shapes, with room for a source of 60 mm diameter. The transport optics
    // meet that beam up to 74 mm off their centers. MM1 and the final lens carry it at up to
    // 125 mm. The return path passes the exit lens, MM3 and MM2 up to 227 mm off their centers.
    let transport_optics = millimeter!(100.0);
    let amplifier_optics = millimeter!(150.0);
    let large_optics = millimeter!(250.0);

    // Initial transport section
    // Paraxial transport optics
    let i_l_pa_4_input = scenery.add_node(with_shape_and_lidt(
        ParaxialSurface::new("T4 Input", millimeter!(931.0))?,
        transport_optics,
    )?)?;
    let i_l_pa_4_exit = scenery.add_node(with_shape_and_lidt(
        ParaxialSurface::new("T4 Exit", millimeter!(931.0))?,
        transport_optics,
    )?)?;
    // Mirror for changing beam direction
    let i_m_pa_45 = scenery.add_node(with_shape_and_lidt(
        ThinMirror::new("bridge_input").with_tilt(degree!(45.0, 0.0, 0.0))?,
        transport_optics,
    )?)?;
    // Additional steering mirror
    let i_m_bridge = scenery.add_node(with_shape_and_lidt(
        ThinMirror::new("bridge_input").with_tilt(degree!(0.0, 45.0, 0.0))?,
        transport_optics,
    )?)?;

    // Long-distance transport optics
    let i_br_input = scenery.add_node(with_shape_and_lidt(
        ParaxialSurface::new("bridge_input", millimeter!(2250.0))?,
        transport_optics,
    )?)?;
    let i_br_exit = scenery.add_node(with_shape_and_lidt(
        ParaxialSurface::new("bridge_exit", millimeter!(2250.0))?,
        transport_optics,
    )?)?;
    // Periscope section
    // Upper periscope mirror
    let i_per_oben = scenery.add_node(with_shape_and_lidt(
        ThinMirror::new("periscope_upper").with_tilt(degree!(0.0, 45.0, 0.0))?,
        transport_optics,
    )?)?;
    // Lower periscope mirror
    let i_per_unten = scenery.add_node(with_shape_and_lidt(
        ThinMirror::new("periscope_lower").with_tilt(degree!(-45.0, 0.0, 0.0))?,
        transport_optics,
    )?)?;

    // Main transport optics
    // First relay optic
    let lens1 = ParaxialSurface::new("Input lens", millimeter!(1890.0))?;
    let i_l1 = scenery.add_node(with_shape_and_lidt(lens1, transport_optics)?)?;
    // Mirrors for changing beam direction
    let i_m1 = scenery.add_node(with_shape_and_lidt(
        ThinMirror::new("mirror 1").with_tilt(degree!(0.0, 45.0, 0.0))?,
        transport_optics,
    )?)?;
    let i_m2 = scenery.add_node(with_shape_and_lidt(
        ThinMirror::new("mirror 2").with_tilt(degree!(0.0, 45.0, 0.0))?,
        transport_optics,
    )?)?;
    // Long focal-length relay optic
    let i_l2 = scenery.add_node(large_lens("Exit lens", large_optics)?)?;

    // Steering mirrors before the amplifier section
    let i_mm3 = scenery.add_node(with_shape_and_lidt(
        ThinMirror::new("MM3").with_tilt(degree!(0.0, 45.0, 0.0))?,
        large_optics,
    )?)?;
    let i_mm2 = scenery.add_node(with_shape_and_lidt(
        ThinMirror::new("MM2").with_tilt(degree!(0.0, 45.0, 0.0))?,
        large_optics,
    )?)?;

    // Reverse-propagation references
    // Create reverse-propagation reference for MM2
    let mut mm2_r = NodeReference::from_node(&scenery.node(i_mm2)?)?;
    mm2_r.set_inverted(true)?;
    let i_mm2_r = scenery.add_node(mm2_r)?;

    let mut mm3_r = NodeReference::from_node(&scenery.node(i_mm3)?)?;
    mm3_r.set_inverted(true)?;
    let i_mm3_r = scenery.add_node(mm3_r)?;

    // Create reverse-propagation reference for relay optic
    let mut l2_r = NodeReference::from_node(&scenery.node(i_l2)?)?;
    l2_r.set_inverted(true)?;
    let i_l2_r = scenery.add_node(l2_r)?;

    // Amplifier chain construction
    // Create amplifier-chain container
    let mut amps = NodeGroup::new("Amps");
    let mut disks = Vec::new();

    // Add amplifier stages
    let i_amp1 = amps.add_node(amp("Amp 1", laser_disk_material.clone(), &mut disks)?)?;
    let i_amp2 = amps.add_node(amp("Amp 2", laser_disk_material.clone(), &mut disks)?)?;
    let i_amp3 = amps.add_node(amp("Amp 3", laser_disk_material.clone(), &mut disks)?)?;
    let i_amp4 = amps.add_node(amp("Amp 4", laser_disk_material.clone(), &mut disks)?)?;
    let i_amp5 = amps.add_node(amp("Amp 5", laser_disk_material.clone(), &mut disks)?)?;
    let i_amp6 = amps.add_node(amp("Amp 6", laser_disk_material, &mut disks)?)?;

    // Connect amplifier stages
    amps.connect_nodes(i_amp1, "output", i_amp2, "input", millimeter!(880.0))?;
    amps.connect_nodes(i_amp2, "output", i_amp3, "input", millimeter!(880.0))?;
    amps.connect_nodes(i_amp3, "output", i_amp4, "input", millimeter!(880.0))?;
    amps.connect_nodes(i_amp4, "output", i_amp5, "input", millimeter!(880.0))?;
    amps.connect_nodes(i_amp5, "output", i_amp6, "input", millimeter!(880.0))?;

    // Map external ports
    amps.map_input_port(i_amp1, "input", "input")?;
    amps.map_output_port(i_amp6, "output", "output")?;

    // Double-pass amplifier section. The periscope turns the beam upside down (up is -y here),
    // which flips the sense of the tilts below and in `amp`.
    let mut main_amp = NodeGroup::new("Double-Pass Amps");

    // Add forward amplifier chain
    let i_amps = main_amp.add_node(amps)?;
    // Steering mirror for the return path. Tilted by 0.1°, it sends the beam back through the
    // disks at most 230 mm off their centers, within their octagonal outline.
    let i_mm1 = main_amp.add_node(with_shape_and_lidt(
        ThinMirror::new("MM1").with_tilt(degree!(0.0, -0.1, 0.0))?,
        amplifier_optics,
    )?)?;
    // Create inverted reference for reverse propagation
    let mut amps_r = NodeReference::from_node(&main_amp.node(i_amps)?)?;
    amps_r.set_inverted(true)?;
    let i_amps_r = main_amp.add_node(amps_r)?;

    // Connect forward pass to steering mirror
    main_amp.connect_nodes(i_amps, "output", i_mm1, "input_1", millimeter!(1200.0))?;

    // Route rays through the inverted reference for the second pass
    main_amp.connect_nodes(i_mm1, "output_1", i_amps_r, "output", millimeter!(1200.0))?;
    // Map external ports
    main_amp.map_input_port(i_amps, "input", "input")?;
    main_amp.map_output_port(i_amps_r, "input", "output")?;

    // Add amplifier section to the main optical system
    let i_main_amp = scenery.add_node(main_amp)?;

    // Final transport optics
    // Final relay optic
    let i_l3 = scenery.add_node(large_lens("MA exit lens", amplifier_optics)?)?;
    // Create ray propagation visualizer
    let mut ray_prop_vis = RayPropagationVisualizer::new("propagation", None)?;
    // Configure ray visualization transparency
    ray_prop_vis.set_property("ray transparency", 1.0.into())?;
    // Configure visualization direction
    ray_prop_vis.set_property("view direction", Vector3::y().into())?;
    // Add visualizer node
    let i_sd3 = scenery.add_node(ray_prop_vis.with_lidt(J_per_cm2!(DAMAGE_THRESHOLD))?)?;
    // Add energy meter, open to record all light
    let mut meter = EnergyMeter::new("energy meter", Metertype::IdealEnergyMeter)?;
    meter.set_optic_shape(OpticShape::Open)?;
    let i_meter = scenery.add_node(meter.with_lidt(J_per_cm2!(DAMAGE_THRESHOLD))?)?;

    // Connect optical system
    scenery.connect_nodes(
        i_src,
        "output_1",
        i_l_pa_4_input,
        "input_1",
        millimeter!(1310.0),
    )?;
    scenery.connect_nodes(
        i_l_pa_4_input,
        "output_1",
        i_l_pa_4_exit,
        "input_1",
        millimeter!(1862.0),
    )?;
    scenery.connect_nodes(
        i_l_pa_4_exit,
        "output_1",
        i_m_pa_45,
        "input_1",
        millimeter!(210.0),
    )?;
    scenery.connect_nodes(
        i_m_pa_45,
        "output_1",
        i_m_bridge,
        "input_1",
        millimeter!(1940.0),
    )?;
    scenery.connect_nodes(
        i_m_bridge,
        "output_1",
        i_br_input,
        "input_1",
        millimeter!(540.0),
    )?;
    scenery.connect_nodes(
        i_br_input,
        "output_1",
        i_br_exit,
        "input_1",
        millimeter!(4500.0),
    )?;
    scenery.connect_nodes(
        i_br_exit,
        "output_1",
        i_per_oben,
        "input_1",
        millimeter!(1000.0),
    )?; // originally 1250.0 mm
    scenery.connect_nodes(
        i_per_oben,
        "output_1",
        i_per_unten,
        "input_1",
        millimeter!(1660.0),
    )?;
    scenery.connect_nodes(
        i_per_unten,
        "output_1",
        i_l1,
        "input_1",
        millimeter!(1160.0),
    )?;
    scenery.connect_nodes(i_l1, "output_1", i_m1, "input_1", millimeter!(330.0))?;
    scenery.connect_nodes(i_m1, "output_1", i_m2, "input_1", millimeter!(870.0))?; // originally 1120.0mm
    scenery.connect_nodes(i_m2, "output_1", i_l2, "input_1", millimeter!(8030.0))?;
    scenery.connect_nodes(i_l2, "output_1", i_mm3, "input_1", millimeter!(800.0))?;
    scenery.connect_nodes(i_mm3, "output_1", i_mm2, "input_1", millimeter!(2200.0))?;
    scenery.connect_nodes(i_mm2, "output_1", i_main_amp, "input", millimeter!(1070.0))?;

    // Reverse-propagation connections
    scenery.connect_nodes(i_main_amp, "output", i_mm2_r, "output_1", millimeter!(0.0))?;
    scenery.connect_nodes(i_mm2_r, "input_1", i_mm3_r, "output_1", millimeter!(0.0))?;
    scenery.connect_nodes(i_mm3_r, "input_1", i_l2_r, "output_1", millimeter!(0.0))?;
    scenery.connect_nodes(i_l2_r, "input_1", i_l3, "input_1", millimeter!(15180.0))?;

    scenery.connect_nodes(i_l3, "output_1", i_sd3, "input_1", millimeter!(800.0))?;
    scenery.connect_nodes(i_sd3, "output_1", i_meter, "input_1", millimeter!(1.0))?;

    // Create simulation document

    let mut doc = OpmDocument::new(scenery);

    // Operating point: every disk amplifies by the same factor. The beam passes 24 disks in the
    // double pass, so the gain is 100 in total.
    let scenario_id = doc.add_pump_scenario("gain 100");
    for disk in disks {
        doc.set_is_amplifier_node(disk, true);
        doc.pump_scenario_mut(scenario_id)
            .expect("the scenario just added must be there")
            .set_gain_model(disk, GainModel::Const(ConstGain::new(1.211_527_66)?));
    }

    // Imaging analysis
    // Configure ray-tracing analyzer
    let mut imaging = RayTraceConfig::default();
    // Structured point-source sampling, 30 mm wide 1000 mm behind the source
    let ray_data_source = RayDataSource::PointSrc(PointSrc::new(
        Grid::new(
            Point2::new(millimeter!(30.0), Length::zero()),
            Point2::new(5, 1),
        )?
        .into(),
        UniformDist::new(joule!(2.0))?.into(),
        LaserLines::new(vec![(nanometer!(1053.0), 1.0)])?.into(),
        millimeter!(1000.0),
    )?);
    // Map source to optical system
    imaging.map_source(i_src, ray_data_source.into());

    // Round collimated beam of 30 mm diameter
    let beam = RayDataSource::Collimated(CollimatedSrc::new(
        Hexapolar::new(millimeter!(15.0), 10)?.into(),
        UniformDist::new(joule!(2.0))?.into(),
        LaserLines::new(vec![(nanometer!(1053.0), 1.0)])?.into(),
    ));
    // Collimation analysis
    let mut collimation = RayTraceConfig::default();
    collimation.map_source(i_src, beam.clone().into());
    // Ghost focus analysis of the same beam, first-order ghosts only (the default)
    let mut ghost_focus = GhostFocusConfig::default();
    ghost_focus.map_source(i_src, beam.into());

    // Add the analyzers, each run at the operating point
    for analyzer in [
        AnalyzerType::RayTrace(imaging),
        AnalyzerType::RayTrace(collimation),
        AnalyzerType::GhostFocus(ghost_focus),
    ] {
        let analyzer_id = doc.add_analyzer(analyzer);
        doc.analyzer_mut(analyzer_id)
            .expect("the analyzer just added must be there")
            .set_pump_scenarios(vec![scenario_id]);
    }

    // Read the output directory from the environment, fallback to playground
    let out_dir = env::var("OPOSSUM_EXAMPLES_OUT_DIR")
        .unwrap_or_else(|_| "./opossum_core/playground".to_string());
    let out_path = Path::new(&out_dir).join("tutorial_08_phelix_laser.opm");

    // Save the complete optical system to a file.
    // This file can be reopened in the framework for visualization or analysis.
    doc.save_to_file(&out_path)
}

/// Construct a simplified amplifier stage.
///
/// The amplifier stage consists of two tilted wedge elements that
/// represent transmissive disk-like optical elements.
///
/// Parameters:
/// - `name`: amplifier group name
/// - `disk_material`: material of the disks
/// - `disks`: receives the ids of the disks, which the pump scenario assigns their gain to
///
/// Returns:
/// - `NodeGroup` representing one amplifier stage
fn amp(name: &str, disk_material: Material, disks: &mut Vec<Uuid>) -> OpmResult<NodeGroup> {
    // Create amplifier node group
    let mut amp = NodeGroup::new(name);
    // The disks are octagons, 621.19 mm wide in their tilt plane and 330.18 mm high.
    let octagon: OpticShape = PolygonShape::new(
        [
            (310.595, 38.025),
            (183.53, 165.09),
            (-183.53, 165.09),
            (-310.595, 38.025),
            (-310.595, -38.025),
            (-183.53, -165.09),
            (183.53, -165.09),
            (310.595, -38.025),
        ]
        .into_iter()
        .map(|(x, y)| Point2::new(millimeter!(x), millimeter!(y)))
        .collect(),
    )?
    .into();
    // First wedge element
    let mut disk_a = Wedge::new(
        "disk A",
        millimeter!(45.0),
        degree!(0.0),
        disk_material.clone(),
    )?
    .with_tilt(degree!(0.0, 56.0, 0.0))?;
    disk_a.set_optic_shape(octagon.clone())?;
    let i_a1 = amp.add_node(disk_a.with_lidt(J_per_cm2!(DAMAGE_THRESHOLD))?)?;

    // Second wedge element
    let mut disk_b = Wedge::new("disk B", millimeter!(45.0), degree!(0.0), disk_material)?
        .with_tilt(degree!(0.0, -56.0, 0.0))?;
    disk_b.set_optic_shape(octagon)?;
    let i_a2 = amp.add_node(disk_b.with_lidt(J_per_cm2!(DAMAGE_THRESHOLD))?)?;
    disks.extend([i_a1, i_a2]);

    // Connect wedge elements
    amp.connect_nodes(i_a1, "output_1", i_a2, "input_1", millimeter!(900.0))?;
    // Map external ports
    amp.map_input_port(i_a1, "input_1", "input")?;
    amp.map_output_port(i_a2, "output_1", "output")?;
    Ok(amp)
}

/// Construct a large relay lens: plano-convex, N-BK7, 7.59 m focal length at 1053 nm.
///
/// The flat face points to the focus between the lenses, the convex one to the collimated beam.
/// Both faces reflect 1 % of the light. The center thickness is an assumed value.
///
/// Parameters:
/// - `name`: name of the lens
/// - `radius`: radius of its optic shape
///
/// Returns:
/// - the lens with its coatings, optic shape and damage threshold set
fn large_lens(name: &str, radius: Length) -> OpmResult<Lens> {
    let n_bk7 = Material::n_bk7();
    let refractive_index = n_bk7
        .refractive_index_type()
        .get_refractive_index(nanometer!(1053.0))?;
    let convex_radius = millimeter!(7590.0) * (refractive_index - 1.0);
    let mut lens = Lens::new(
        name,
        millimeter!(f64::INFINITY),
        -convex_radius,
        millimeter!(40.0),
        n_bk7,
    )?;
    let coating = CoatingConstantR::new(percent!(1.0))?.into();
    lens.set_coating(Extruded::FRONT, &coating)?;
    lens.set_coating(Extruded::REAR, &coating)?;
    with_shape_and_lidt(lens, radius)
}

/// Give a component a circular optic shape and the damage threshold of the setup.
///
/// Parameters:
/// - `node`: the component
/// - `radius`: radius of its optic shape
///
/// Returns:
/// - the component with its optic shape and damage threshold set
fn with_shape_and_lidt<T: OpticNodeExt + LIDT>(mut node: T, radius: Length) -> OpmResult<T> {
    node.set_optic_shape(CircleShape::new(radius)?)?;
    node.with_lidt(J_per_cm2!(DAMAGE_THRESHOLD))
}
