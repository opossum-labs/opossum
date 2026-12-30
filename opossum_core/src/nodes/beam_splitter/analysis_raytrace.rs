use nalgebra::{Rotation3, Vector3};

use crate::{
    analyzers::{RayTraceConfig, raytrace::AnalysisRayTrace},
    core_optics::PortType,
    error::OpmResult,
    light::LightResult,
    meter,
    nodes::splitter::Splitter,
    utils::geom_transformation::Isometry,
};

use super::BeamSplitter;

impl AnalysisRayTrace for BeamSplitter {
    fn analyze(
        &mut self,
        incoming_data: LightResult,
        config: &RayTraceConfig,
    ) -> OpmResult<LightResult> {
        self.split_rays(incoming_data, config)
    }
    fn calc_node_positions(
        &mut self,
        incoming_data: LightResult,
        config: &RayTraceConfig,
    ) -> OpmResult<LightResult> {
        self.split_axis(incoming_data, config)
    }
    /// Return the local frame the optical axis enters the given input port from (see
    /// [`AnalysisRayTrace::axis_entrance_frame`]).
    ///
    /// The first input keeps the identity frame: its axis enters along local +z through the
    /// local origin. The second input arrives from the direction of the beam that leaves the
    /// second output, i.e. mirrored on the splitting plane, so its frame is the mirror image of
    /// the identity frame. See `doc/book` (geometry: beam combiners) for the convention.
    ///
    /// # Errors
    ///
    /// This function returns an error if the splitter does not have two inputs.
    fn axis_entrance_frame(&self, port_name: &str) -> OpmResult<Isometry> {
        if port_name != self.port_pair(PortType::Input)?.1 {
            return Ok(Isometry::identity());
        }
        // Splitting plane in node-local coordinates: unit normal `n` = alignment applied to +z,
        // through the alignment's translation `t`. The second input's axis is the +z axis mirrored
        // on that plane: entry point `q` (origin mirrored) and direction `d` (+z mirrored).
        let alignment = (*self.node_attr.alignment()).unwrap_or_else(Isometry::identity);
        let n = alignment.transform_vector_f64(&Vector3::z());
        let t = alignment.translation();
        let t_vec = Vector3::new(t.x.value, t.y.value, t.z.value);
        let q = 2.0 * n.dot(&t_vec) * n;
        let d = Vector3::z() - 2.0 * Vector3::z().dot(&n) * n;
        let up = Rotation3::rotation_between(&Vector3::z(), &d)
            .map_or_else(Vector3::y, |rot| rot * Vector3::y());
        Ok(Isometry::new_from_view(meter!(q.x, q.y, q.z), d, up))
    }
}

#[cfg(test)]
mod test {
    use approx::assert_abs_diff_eq;
    use nalgebra::Vector3;

    use crate::{
        analyzers::{RayTraceConfig, raytrace::AnalysisRayTrace},
        coatings::SplittingConfigBuilder,
        core_optics::{Alignable, NodeAttr, OpticNode, OpticNodeExt, node_attr::NodePositioning},
        degree,
        error::{OpmResult, OpossumError},
        joule,
        light::{LightData, LightResult, Ray, Rays, spectrum_helper::create_he_ne_spec},
        millimeter, nanometer,
        nodes::{
            BeamSplitter, Dummy, NodeGroup, NodeReference, SourcePort, ThinMirror,
            round_collimated_ray_builder,
        },
        percent,
        prelude::{AnalyzerType, OpmDocument},
        utils::geom_transformation::Isometry,
    };

    #[test]
    fn analyze_empty() -> OpmResult<()> {
        let mut node = BeamSplitter::default();
        let input = LightResult::default();
        let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
        assert!(output.is_empty());
        Ok(())
    }
    #[test]
    fn analyze_one_input() -> OpmResult<()> {
        let mut node =
            BeamSplitter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(60.0)))?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut input = LightResult::default();
        let rays = Rays::from(Ray::new_collimated(
            millimeter!(0., 0., 0.),
            nanometer!(1053.0),
            joule!(1.0),
        )?);
        input.insert("input_1".into(), LightData::Geometric(rays));
        let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
        let result = output.clone().get("out1_trans1_refl2").unwrap().clone();
        let energy = if let LightData::Geometric(r) = result {
            r.total_energy().get::<uom::si::energy::joule>()
        } else {
            0.0
        };
        assert_eq!(energy, 0.6);
        let result = output.clone().get("out2_trans2_refl1").unwrap().clone();
        let energy = if let LightData::Geometric(r) = result {
            r.total_energy().get::<uom::si::energy::joule>()
        } else {
            0.0
        };
        assert_eq!(energy, 0.4);
        Ok(())
    }
    #[test]
    fn analyze_two_input() -> OpmResult<()> {
        let mut node =
            BeamSplitter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(60.0)))?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        let mut input = LightResult::default();
        let rays = Rays::from(Ray::new_collimated(
            millimeter!(0., 0., -10.),
            nanometer!(1053.0),
            joule!(1.0),
        )?);
        input.insert("input_1".into(), LightData::Geometric(rays));
        let rays = Rays::from(Ray::new_collimated(
            millimeter!(0., 0., -10.),
            nanometer!(1053.0),
            joule!(0.5),
        )?);
        input.insert("input_2".into(), LightData::Geometric(rays));
        let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
        let energy_output1 = if let LightData::Geometric(r) =
            output.clone().get("out1_trans1_refl2").unwrap().clone()
        {
            r.total_energy().get::<uom::si::energy::joule>()
        } else {
            0.0
        };
        assert_abs_diff_eq!(energy_output1, &0.8);
        let energy_output2 = if let LightData::Geometric(r) =
            output.clone().get("out2_trans2_refl1").unwrap().clone()
        {
            r.total_energy().get::<uom::si::energy::joule>()
        } else {
            0.0
        };
        assert_abs_diff_eq!(energy_output2, &0.7);
        Ok(())
    }
    #[test]
    fn analyze_inverse() -> OpmResult<()> {
        let mut node =
            BeamSplitter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(60.0)))?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        node.set_inverted(true)?;
        let mut input = LightResult::default();
        let rays = Rays::from(Ray::new_collimated(
            millimeter!(0., 0., -10.),
            nanometer!(1053.0),
            joule!(1.0),
        )?);
        input.insert("out1_trans1_refl2".into(), LightData::Geometric(rays));
        let rays = Rays::from(Ray::new_collimated(
            millimeter!(0., 0., -10.),
            nanometer!(1053.0),
            joule!(0.5),
        )?);
        input.insert("out2_trans2_refl1".into(), LightData::Geometric(rays));
        let output = AnalysisRayTrace::analyze(&mut node, input, &RayTraceConfig::default())?;
        let energy_output1 =
            if let LightData::Geometric(r) = output.clone().get("input_1").unwrap().clone() {
                r.total_energy().get::<uom::si::energy::joule>()
            } else {
                0.0
            };
        assert_abs_diff_eq!(energy_output1, &0.8);
        let energy_output2 =
            if let LightData::Geometric(r) = output.clone().get("input_2").unwrap().clone() {
                r.total_energy().get::<uom::si::energy::joule>()
            } else {
                0.0
            };
        assert_abs_diff_eq!(energy_output2, &0.7);
        Ok(())
    }
    /// A 60:40 beam splitter at the origin, tilted by 45° about the y axis.
    fn tilted_beam_splitter() -> OpmResult<BeamSplitter> {
        let mut node =
            BeamSplitter::new("test", &SplittingConfigBuilder::FixedRatio(percent!(60.0)))?;
        node.set_positioning(NodePositioning::Absolute(Isometry::identity()))?;
        node.set_alignment(millimeter!(0., 0., 0.), degree!(0., 45., 0.))?;
        Ok(node)
    }
    /// A single collimated ray along the z axis, arriving at the given port.
    fn ray_along_z_at(port: &str) -> OpmResult<LightResult> {
        let rays = Rays::from(Ray::new_collimated(
            millimeter!(0., 0., -10.),
            nanometer!(1053.0),
            joule!(1.0),
        )?);
        Ok(LightResult::from([(
            port.into(),
            LightData::Geometric(rays),
        )]))
    }
    fn output_rays(output: &LightResult, port: &str) -> Rays {
        let Some(LightData::Geometric(rays)) = output.get(port) else {
            panic!("expected rays at port {port}");
        };
        rays.clone()
    }
    /// Asserts that the rays leaving `transmitted_port` still travel along z, while the rays leaving
    /// `reflected_port` travel perpendicular to it, as reflected by a surface tilted by 45°.
    fn assert_separated(output: &LightResult, transmitted_port: &str, reflected_port: &str) {
        let transmitted = output_rays(output, transmitted_port);
        let reflected = output_rays(output, reflected_port);
        let transmitted_dir = transmitted.iter().next().unwrap().direction();
        let reflected_dir = reflected.iter().next().unwrap().direction();
        assert_abs_diff_eq!(transmitted_dir, Vector3::z(), epsilon = 1e-12);
        assert_abs_diff_eq!(reflected_dir.x.abs(), 1.0, epsilon = 1e-12);
        assert_abs_diff_eq!(reflected_dir.z, 0.0, epsilon = 1e-12);
    }
    #[test]
    fn analyze_tilted_separates_outputs() -> OpmResult<()> {
        let mut node = tilted_beam_splitter()?;
        let output = AnalysisRayTrace::analyze(
            &mut node,
            ray_along_z_at("input_1")?,
            &RayTraceConfig::default(),
        )?;
        assert_separated(&output, "out1_trans1_refl2", "out2_trans2_refl1");
        let energy = |port| {
            output_rays(&output, port)
                .total_energy()
                .get::<uom::si::energy::joule>()
        };
        assert_abs_diff_eq!(energy("out1_trans1_refl2"), 0.6);
        assert_abs_diff_eq!(energy("out2_trans2_refl1"), 0.4);
        Ok(())
    }
    #[test]
    fn calc_node_positions_tilted_reflects_out2() -> OpmResult<()> {
        let mut node = tilted_beam_splitter()?;
        let output = AnalysisRayTrace::calc_node_positions(
            &mut node,
            ray_along_z_at("input_1")?,
            &RayTraceConfig::default(),
        )?;
        assert_separated(&output, "out1_trans1_refl2", "out2_trans2_refl1");
        Ok(())
    }
    #[test]
    fn calc_node_positions_tilted_inverted() -> OpmResult<()> {
        let mut node = tilted_beam_splitter()?;
        node.set_inverted(true)?;
        let output = AnalysisRayTrace::calc_node_positions(
            &mut node,
            ray_along_z_at("out1_trans1_refl2")?,
            &RayTraceConfig::default(),
        )?;
        assert_separated(&output, "input_1", "input_2");
        Ok(())
    }
    #[test]
    fn calc_node_positions_empty_input_errors() -> OpmResult<()> {
        let mut node = tilted_beam_splitter()?;
        let err = AnalysisRayTrace::calc_node_positions(
            &mut node,
            LightResult::default(),
            &RayTraceConfig::default(),
        )
        .expect_err("positioning without input must fail");
        assert!(
            matches!(err, OpossumError::Analysis(ref msg) if msg.contains("could not calc optical axis")),
            "unexpected error: {err}"
        );
        Ok(())
    }
    #[test]
    fn calc_node_positions_non_geometric_input_errors() -> OpmResult<()> {
        let mut node = tilted_beam_splitter()?;
        let input =
            LightResult::from([("input_1".into(), LightData::Energy(create_he_ne_spec(1.0)?))]);
        let err =
            AnalysisRayTrace::calc_node_positions(&mut node, input, &RayTraceConfig::default())
                .expect_err("positioning with non-geometric input must fail");
        assert!(
            matches!(err, OpossumError::Analysis(ref msg) if msg.contains("expected Rays value")),
            "unexpected error: {err}"
        );
        Ok(())
    }
    #[test]
    fn calc_node_positions_without_runtime_geometry_errors() -> OpmResult<()> {
        let mut node = BeamSplitter {
            node_attr: NodeAttr::new("beam splitter"),
        };
        let err = AnalysisRayTrace::calc_node_positions(
            &mut node,
            ray_along_z_at("input_1")?,
            &RayTraceConfig::default(),
        )
        .expect_err("positioning without runtime geometry must fail");
        assert!(
            matches!(err, OpossumError::OpticPort(ref msg) if msg.contains("input optic surface not found")),
            "unexpected error: {err}"
        );
        Ok(())
    }
    #[test]
    fn integration_not_connected_beam_splitter() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;
        scenery.add_node(BeamSplitter::default())?; // add unconnected beamsplitter
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(
            src,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        document.add_analyzer(AnalyzerType::RayTrace(config));
        document.analyze()?;
        Ok(())
    }
    /// The world position (in meters) and facing direction (world image of local +z) of a placed node.
    fn placed(scenery: &NodeGroup, uuid: uuid::Uuid) -> (Vector3<f64>, Vector3<f64>) {
        let iso = scenery
            .node(uuid)
            .unwrap()
            .effective_position()
            .cloned()
            .expect("node was not placed");
        let t = iso.translation();
        (
            Vector3::new(t.x.value, t.y.value, t.z.value),
            iso.transform_vector_f64(&Vector3::z()),
        )
    }
    /// A world position given in millimeters, expressed as raw meters for comparison.
    fn mm(x: f64, y: f64, z: f64) -> Vector3<f64> {
        Vector3::new(
            millimeter!(x).value,
            millimeter!(y).value,
            millimeter!(z).value,
        )
    }
    /// Pins today's group-level positioning through a beam splitter's first input.
    ///
    /// A source emits along +z into a 45°-tilted beam splitter 100 mm away; a dummy sits 50 mm
    /// behind each output. This captures the positions and facing directions that placement
    /// produces via `input_1`, so a later change to the placement or the axis split shows up here.
    #[test]
    fn pin_group_positioning_via_input_1() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;
        let mut bs = BeamSplitter::new("bs", &SplittingConfigBuilder::FixedRatio(percent!(50.0)))?;
        bs.set_alignment(millimeter!(0., 0., 0.), degree!(0., 45., 0.))?;
        let bs = scenery.add_node(bs)?;
        let transmitted = scenery.add_node(Dummy::new("transmitted"))?;
        let reflected = scenery.add_node(Dummy::new("reflected"))?;
        scenery.connect_nodes(src, "output_1", bs, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(
            bs,
            "out1_trans1_refl2",
            transmitted,
            "input_1",
            millimeter!(50.0),
        )?;
        scenery.connect_nodes(
            bs,
            "out2_trans2_refl1",
            reflected,
            "input_1",
            millimeter!(50.0),
        )?;

        let mut config = RayTraceConfig::default();
        config.map_source(
            src,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightResult::default(),
            &config.for_positioning(),
        )?;

        let (bs_pos, bs_dir) = placed(&scenery, bs);
        assert_abs_diff_eq!(bs_pos, mm(0., 0., 100.), epsilon = 1e-9);
        assert_abs_diff_eq!(bs_dir, Vector3::z(), epsilon = 1e-9);

        let (trans_pos, trans_dir) = placed(&scenery, transmitted);
        assert_abs_diff_eq!(trans_pos, mm(0., 0., 150.), epsilon = 1e-9);
        assert_abs_diff_eq!(trans_dir, Vector3::z(), epsilon = 1e-9);

        let (refl_pos, refl_dir) = placed(&scenery, reflected);
        assert_abs_diff_eq!(refl_pos, mm(-50., 0., 100.), epsilon = 1e-9);
        assert_abs_diff_eq!(refl_dir, -Vector3::x(), epsilon = 1e-9);
        Ok(())
    }
    /// A group positioning run through a beam splitter connected only on its second input.
    ///
    /// Regression for #1233: connecting only `input_2` used to fail the positioning run. The second
    /// input's transmission exits the second output and its reflection the first, so a 45°-tilted
    /// splitter sends the axis along +z out of `out2_trans2_refl1` and along +x out of
    /// `out1_trans1_refl2`, both from the splitter placed on the source axis at 100 mm.
    #[test]
    fn group_positioning_via_input_2_tilted() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;
        let mut bs = BeamSplitter::new("bs", &SplittingConfigBuilder::FixedRatio(percent!(50.0)))?;
        bs.set_alignment(millimeter!(0., 0., 0.), degree!(0., 45., 0.))?;
        let bs = scenery.add_node(bs)?;
        let out1 = scenery.add_node(Dummy::new("out1"))?;
        let out2 = scenery.add_node(Dummy::new("out2"))?;
        scenery.connect_nodes(src, "output_1", bs, "input_2", millimeter!(100.0))?;
        scenery.connect_nodes(bs, "out1_trans1_refl2", out1, "input_1", millimeter!(50.0))?;
        scenery.connect_nodes(bs, "out2_trans2_refl1", out2, "input_1", millimeter!(50.0))?;

        let mut config = RayTraceConfig::default();
        config.map_source(
            src,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightResult::default(),
            &config.for_positioning(),
        )?;

        let (bs_pos, _) = placed(&scenery, bs);
        assert_abs_diff_eq!(bs_pos, mm(0., 0., 100.), epsilon = 1e-9);

        // Transmission of input_2 leaves out2 along +z; reflection leaves out1 along +x.
        let (out2_pos, out2_dir) = placed(&scenery, out2);
        assert_abs_diff_eq!(out2_pos, mm(0., 0., 150.), epsilon = 1e-9);
        assert_abs_diff_eq!(out2_dir, Vector3::z(), epsilon = 1e-9);

        let (out1_pos, out1_dir) = placed(&scenery, out1);
        assert_abs_diff_eq!(out1_pos, mm(50., 0., 100.), epsilon = 1e-9);
        assert_abs_diff_eq!(out1_dir, Vector3::x(), epsilon = 1e-9);
        Ok(())
    }
    /// A group positioning run through an untilted beam splitter connected only on its second input.
    ///
    /// With no tilt, the second input's reflection travels straight back, so `out1_trans1_refl2` is
    /// placed on the source axis at 50 mm, facing −z, while the transmission continues to
    /// `out2_trans2_refl1` at 150 mm along +z.
    #[test]
    fn group_positioning_via_input_2_untilted() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;
        let bs = scenery.add_node(BeamSplitter::new(
            "bs",
            &SplittingConfigBuilder::FixedRatio(percent!(50.0)),
        )?)?;
        let out1 = scenery.add_node(Dummy::new("out1"))?;
        let out2 = scenery.add_node(Dummy::new("out2"))?;
        scenery.connect_nodes(src, "output_1", bs, "input_2", millimeter!(100.0))?;
        scenery.connect_nodes(bs, "out1_trans1_refl2", out1, "input_1", millimeter!(50.0))?;
        scenery.connect_nodes(bs, "out2_trans2_refl1", out2, "input_1", millimeter!(50.0))?;

        let mut config = RayTraceConfig::default();
        config.map_source(
            src,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightResult::default(),
            &config.for_positioning(),
        )?;

        let (out2_pos, out2_dir) = placed(&scenery, out2);
        assert_abs_diff_eq!(out2_pos, mm(0., 0., 150.), epsilon = 1e-9);
        assert_abs_diff_eq!(out2_dir, Vector3::z(), epsilon = 1e-9);

        let (out1_pos, out1_dir) = placed(&scenery, out1);
        assert_abs_diff_eq!(out1_pos, mm(0., 0., 50.), epsilon = 1e-9);
        assert_abs_diff_eq!(out1_dir, -Vector3::z(), epsilon = 1e-9);
        Ok(())
    }
    /// The world image of local +z under an entrance frame, for asserting its direction.
    fn entrance_dir(node: &BeamSplitter, port: &str) -> OpmResult<Vector3<f64>> {
        Ok(node
            .axis_entrance_frame(port)?
            .transform_vector_f64(&Vector3::z()))
    }
    #[test]
    fn axis_entrance_frame_first_input_is_identity() -> OpmResult<()> {
        let node = tilted_beam_splitter()?;
        assert_eq!(node.axis_entrance_frame("input_1")?, Isometry::identity());
        Ok(())
    }
    #[test]
    fn axis_entrance_frame_second_input_tilted() -> OpmResult<()> {
        let node = tilted_beam_splitter()?;
        let frame = node.axis_entrance_frame("input_2")?;
        // 45° about y mirrors +z onto −x; the plane runs through the origin, so no decenter.
        assert_abs_diff_eq!(
            frame.transform_vector_f64(&Vector3::z()),
            -Vector3::x(),
            epsilon = 1e-12
        );
        let t = frame.translation();
        assert_abs_diff_eq!(
            Vector3::new(t.x.value, t.y.value, t.z.value),
            Vector3::zeros(),
            epsilon = 1e-12
        );
        Ok(())
    }
    #[test]
    fn axis_entrance_frame_second_input_untilted() -> OpmResult<()> {
        let node = BeamSplitter::new("bs", &SplittingConfigBuilder::FixedRatio(percent!(50.0)))?;
        // No tilt mirrors +z straight back onto −z.
        assert_abs_diff_eq!(
            entrance_dir(&node, "input_2")?,
            -Vector3::z(),
            epsilon = 1e-12
        );
        Ok(())
    }
    #[test]
    fn axis_entrance_frame_second_input_decentered() -> OpmResult<()> {
        let mut node =
            BeamSplitter::new("bs", &SplittingConfigBuilder::FixedRatio(percent!(50.0)))?;
        node.set_alignment(millimeter!(0., 0., 10.), degree!(0., 0., 0.))?;
        let frame = node.axis_entrance_frame("input_2")?;
        // The plane sits 10 mm along +z; the origin mirrored on it lands at 20 mm, direction −z.
        assert_abs_diff_eq!(
            entrance_dir(&node, "input_2")?,
            -Vector3::z(),
            epsilon = 1e-12
        );
        let t = frame.translation();
        assert_abs_diff_eq!(
            Vector3::new(t.x.value, t.y.value, t.z.value),
            mm(0., 0., 20.),
            epsilon = 1e-12
        );
        Ok(())
    }
    #[test]
    fn axis_entrance_frame_inverted_uses_second_output_port() -> OpmResult<()> {
        let mut node = tilted_beam_splitter()?;
        node.set_inverted(true)?;
        // When inverted, the second input is out2_trans2_refl1; the other ports keep the identity.
        assert_abs_diff_eq!(
            entrance_dir(&node, "out2_trans2_refl1")?,
            -Vector3::x(),
            epsilon = 1e-12
        );
        assert_eq!(
            node.axis_entrance_frame("out1_trans1_refl2")?,
            Isometry::identity()
        );
        Ok(())
    }
    /// Two sources feeding an untilted combiner, with the second placed at the pose the axis
    /// requires, position the combiner without any warning.
    #[test]
    fn two_input_combiner_consistent_gives_no_warning() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let src1 = scenery.add_node(SourcePort::new("s1"))?;
        let mut s2 = SourcePort::new("s2");
        // The consistent pose for input_2 of an untilted combiner 100 mm behind each source: on the
        // axis at 200 mm, facing back along −z (turned 180° about y).
        s2.set_positioning(NodePositioning::Absolute(Isometry::new(
            millimeter!(0., 0., 200.),
            degree!(0., 180., 0.),
        )?))?;
        let src2 = scenery.add_node(s2)?;
        let bs = scenery.add_node(BeamSplitter::new(
            "bs",
            &SplittingConfigBuilder::FixedRatio(percent!(50.0)),
        )?)?;
        scenery.connect_nodes(src1, "output_1", bs, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(src2, "output_1", bs, "input_2", millimeter!(100.0))?;

        let mut config = RayTraceConfig::default();
        config.map_source(
            src1,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        config.map_source(
            src2,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );

        testing_logger::setup();
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightResult::default(),
            &config.for_positioning(),
        )?;
        testing_logger::validate(|logs| {
            let warnings: Vec<&str> = logs
                .iter()
                .filter(|l| l.level == log::Level::Warn)
                .map(|l| l.body.as_str())
                .collect();
            assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        });
        let (bs_pos, _) = placed(&scenery, bs);
        assert_abs_diff_eq!(bs_pos, mm(0., 0., 100.), epsilon = 1e-9);
        Ok(())
    }
    /// Two sources both at the origin feeding a combiner are inconsistent: the combiner is placed
    /// from `input_1`, and the warning names `input_2` and the pose its source would need.
    #[test]
    fn two_sources_at_origin_warn_with_suggested_start() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let src1 = scenery.add_node(SourcePort::new("s1"))?;
        let src2 = scenery.add_node(SourcePort::new("s2"))?;
        let bs = scenery.add_node(BeamSplitter::new(
            "bs",
            &SplittingConfigBuilder::FixedRatio(percent!(50.0)),
        )?)?;
        scenery.connect_nodes(src1, "output_1", bs, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(src2, "output_1", bs, "input_2", millimeter!(100.0))?;

        let mut config = RayTraceConfig::default();
        config.map_source(
            src1,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        config.map_source(
            src2,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );

        testing_logger::setup();
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightResult::default(),
            &config.for_positioning(),
        )?;
        testing_logger::validate(|logs| {
            let warnings = logs
                .iter()
                .filter(|l| l.level == log::Level::Warn)
                .map(|l| l.body.clone())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(warnings.contains("input_2"), "warnings: {warnings}");
            assert!(warnings.contains("180.0"), "warnings: {warnings}");
            assert!(warnings.contains("must start at"), "warnings: {warnings}");
            assert!(warnings.contains("200.000"), "warnings: {warnings}");
        });
        // The combiner is placed from input_1 (source on the axis at 100 mm), not from input_2.
        let (bs_pos, _) = placed(&scenery, bs);
        assert_abs_diff_eq!(bs_pos, mm(0., 0., 100.), epsilon = 1e-9);
        Ok(())
    }
    /// A forward reference to a tilted beam splitter, fed via its second input, is positioned using
    /// the target's mirrored entrance frame.
    ///
    /// The reference is placed before its target (a forward reference), so its placement runs through
    /// `set_node_isometry`, which must ask the referenced beam splitter for the `input_2` entrance
    /// frame. If that delegation were missing, the reference would be placed as for an ordinary first
    /// input (facing +z) instead of the mirrored +x, so the facing direction distinguishes the two.
    #[test]
    fn forward_reference_to_beam_splitter_via_input_2_uses_mirrored_frame() -> OpmResult<()> {
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;
        let mut bs = BeamSplitter::new("bs", &SplittingConfigBuilder::FixedRatio(percent!(50.0)))?;
        bs.set_alignment(millimeter!(0., 0., 0.), degree!(0., 45., 0.))?;
        let bs = scenery.add_node(bs)?;
        // The reference is reached while the beam splitter it refers to is still unplaced, so it is
        // a forward reference: it is positioned first and then places the target.
        let bs_ref = NodeReference::from_node(&scenery.node(bs)?)?;
        let bs_ref = scenery.add_node(bs_ref)?;
        let dummy = scenery.add_node(Dummy::new("out"))?;
        scenery.connect_nodes(src, "output_1", bs_ref, "input_2", millimeter!(100.0))?;
        scenery.connect_nodes(
            bs_ref,
            "out2_trans2_refl1",
            dummy,
            "input_1",
            millimeter!(50.0),
        )?;

        let mut config = RayTraceConfig::default();
        config.map_source(
            src,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            &mut scenery,
            LightResult::default(),
            &config.for_positioning(),
        )?;

        // The reference sits on the source axis at 100 mm and faces +x, the mirrored-frame signature
        // of a beam splitter fed via input_2 (an ordinary first input would leave it facing +z).
        let (ref_pos, ref_dir) = placed(&scenery, bs_ref);
        assert_abs_diff_eq!(ref_pos, mm(0., 0., 100.), epsilon = 1e-9);
        assert_abs_diff_eq!(ref_dir, Vector3::x(), epsilon = 1e-9);
        Ok(())
    }
    /// Run the positioning of `scenery`, fed by one centered collimated ray from `src`.
    fn position(scenery: &mut NodeGroup, src: uuid::Uuid) -> OpmResult<()> {
        let mut config = RayTraceConfig::default();
        config.map_source(
            src,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        AnalysisRayTrace::calc_node_positions(
            scenery,
            LightResult::default(),
            &config.for_positioning(),
        )?;
        Ok(())
    }
    /// A source feeding a 45°-tilted beam splitter only through a reference 100 mm away, with a dummy
    /// 50 mm behind each output of the reference.
    ///
    /// Returns the scenery, the source and the dummies behind the transmitted and the reflected
    /// output.
    fn behind_a_referenced_splitter(
        mut bs: BeamSplitter,
    ) -> OpmResult<(NodeGroup, uuid::Uuid, uuid::Uuid, uuid::Uuid)> {
        bs.set_alignment(millimeter!(0., 0., 0.), degree!(0., 45., 0.))?;
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;
        let bs = scenery.add_node(bs)?;
        let bs_ref = scenery.add_node(NodeReference::from_node(&scenery.node(bs)?)?)?;
        let transmitted = scenery.add_node(Dummy::new("transmitted"))?;
        let reflected = scenery.add_node(Dummy::new("reflected"))?;
        scenery.connect_nodes(src, "output_1", bs_ref, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(
            bs_ref,
            "out1_trans1_refl2",
            transmitted,
            "input_1",
            millimeter!(50.0),
        )?;
        scenery.connect_nodes(
            bs_ref,
            "out2_trans2_refl1",
            reflected,
            "input_1",
            millimeter!(50.0),
        )?;
        Ok((scenery, src, transmitted, reflected))
    }
    /// Reached through a reference without any axis to place by, a splitter passes nothing on in an
    /// alignment run, as it does in a ray trace, rather than failing.
    #[test]
    fn a_positioning_run_without_input_passes_nothing_on() -> OpmResult<()> {
        let mut bs = BeamSplitter::default();
        let output = AnalysisRayTrace::analyze(
            &mut bs,
            LightResult::default(),
            &RayTraceConfig::default().for_positioning(),
        )?;
        assert!(output.is_empty());
        Ok(())
    }
    /// Positioning through a reference to a beam splitter does not depend on how it splits the
    /// light: the axis also reaches the output a fully transmitting splitter sends no light to.
    #[test]
    fn a_referenced_splitter_places_the_branch_it_sends_no_light_to() -> OpmResult<()> {
        let bs = BeamSplitter::new("bs", &SplittingConfigBuilder::FixedRatio(percent!(100.0)))?;
        let (mut scenery, src, _, reflected) = behind_a_referenced_splitter(bs)?;
        position(&mut scenery, src)?;
        let (refl_pos, refl_dir) = placed(&scenery, reflected);
        assert_abs_diff_eq!(refl_pos, mm(-50., 0., 100.), epsilon = 1e-9);
        assert_abs_diff_eq!(refl_dir, -Vector3::x(), epsilon = 1e-9);
        Ok(())
    }
    /// Positioning through a reference to a group passes the axis through a beam splitter inside
    /// the group whatever its splitting ratio: on the way back through a fully reflecting splitter,
    /// the axis still runs out of the transmitting side towards the source.
    #[test]
    fn a_referenced_group_passes_the_axis_through_its_splitter() -> OpmResult<()> {
        let mut group = NodeGroup::new("splitter group");
        let mut bs = BeamSplitter::new("bs", &SplittingConfigBuilder::FixedRatio(percent!(0.0)))?;
        bs.set_alignment(millimeter!(0., 0., 0.), degree!(0., 45., 0.))?;
        let bs = group.add_node(bs)?;
        group.map_input_port(bs, "input_1", "input_1")?;
        group.map_output_port(bs, "out1_trans1_refl2", "output_1")?;
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;
        let group = scenery.add_node(group)?;
        let mirror = scenery.add_node(ThinMirror::default())?;
        let mut group_ref = NodeReference::from_node(&scenery.node(group)?)?;
        group_ref.set_inverted(true)?;
        let group_ref = scenery.add_node(group_ref)?;
        let back = scenery.add_node(Dummy::new("back"))?;
        scenery.connect_nodes(src, "output_1", group, "input_1", millimeter!(100.0))?;
        scenery.connect_nodes(group, "output_1", mirror, "input_1", millimeter!(50.0))?;
        scenery.connect_nodes(mirror, "output_1", group_ref, "output_1", millimeter!(50.0))?;
        scenery.connect_nodes(group_ref, "input_1", back, "input_1", millimeter!(50.0))?;
        position(&mut scenery, src)?;
        let (back_pos, back_dir) = placed(&scenery, back);
        assert_abs_diff_eq!(back_pos, mm(0., 0., 50.), epsilon = 1e-9);
        assert_abs_diff_eq!(back_dir, -Vector3::z(), epsilon = 1e-9);
        Ok(())
    }
    /// A Mach-Zehnder interferometer in the x-z plane, every leg 100 mm and a dummy 50 mm behind
    /// each output of the second splitter.
    ///
    /// The first splitter at z = 100 mm passes the axis on along +z to a mirror that turns it to −x,
    /// and reflects it along −x to a mirror that turns it to +z. Both arms meet at the second
    /// splitter at (−100, 0, 200) mm: the first through `input_1`, the second through `input_2`.
    ///
    /// Returns the scenery and the source, the splitters, the mirrors and the dummies, in the order
    /// the light meets them.
    fn mach_zehnder() -> OpmResult<(NodeGroup, [uuid::Uuid; 7])> {
        let mut scenery = NodeGroup::default();
        let src = scenery.add_node(SourcePort::default())?;
        let mut first =
            BeamSplitter::new("first", &SplittingConfigBuilder::FixedRatio(percent!(50.0)))?;
        first.set_alignment(millimeter!(0., 0., 0.), degree!(0., 45., 0.))?;
        let first = scenery.add_node(first)?;
        let along = scenery.add_node(ThinMirror::new("along").with_tilt(degree!(0., 45., 0.))?)?;
        let aside = scenery.add_node(ThinMirror::new("aside").with_tilt(degree!(0., -45., 0.))?)?;
        let mut second = BeamSplitter::new(
            "second",
            &SplittingConfigBuilder::FixedRatio(percent!(50.0)),
        )?;
        second.set_alignment(millimeter!(0., 0., 0.), degree!(0., -45., 0.))?;
        let second = scenery.add_node(second)?;
        let out_1 = scenery.add_node(Dummy::new("out 1"))?;
        let out_2 = scenery.add_node(Dummy::new("out 2"))?;
        let leg = millimeter!(100.0);
        scenery.connect_nodes(src, "output_1", first, "input_1", leg)?;
        scenery.connect_nodes(first, "out1_trans1_refl2", along, "input_1", leg)?;
        scenery.connect_nodes(first, "out2_trans2_refl1", aside, "input_1", leg)?;
        scenery.connect_nodes(along, "output_1", second, "input_1", leg)?;
        scenery.connect_nodes(aside, "output_1", second, "input_2", leg)?;
        let behind = millimeter!(50.0);
        scenery.connect_nodes(second, "out1_trans1_refl2", out_1, "input_1", behind)?;
        scenery.connect_nodes(second, "out2_trans2_refl1", out_2, "input_1", behind)?;
        Ok((scenery, [src, first, along, aside, second, out_1, out_2]))
    }
    /// Pins the placement of a Mach-Zehnder interferometer: the second splitter is placed by its
    /// first input, the second arm agrees with it, and each output goes on along both arms alike.
    #[test]
    fn a_mach_zehnder_is_placed_by_the_first_input_of_its_second_splitter() -> OpmResult<()> {
        let (mut scenery, [src, first, along, aside, second, out_1, out_2]) = mach_zehnder()?;

        testing_logger::setup();
        position(&mut scenery, src)?;

        testing_logger::validate(|logs| {
            let warnings: Vec<&str> = logs
                .iter()
                .filter(|l| l.level == log::Level::Warn)
                .map(|l| l.body.as_str())
                .collect();
            assert!(warnings.is_empty(), "the arms agree: {warnings:?}");
        });
        for (node, position, facing) in [
            (first, mm(0., 0., 100.), Vector3::z()),
            (along, mm(0., 0., 200.), Vector3::z()),
            (aside, mm(-100., 0., 100.), -Vector3::x()),
            (second, mm(-100., 0., 200.), -Vector3::x()),
            (out_1, mm(-150., 0., 200.), -Vector3::x()),
            (out_2, mm(-100., 0., 250.), Vector3::z()),
        ] {
            let (placed_at, placed_facing) = placed(&scenery, node);
            assert_abs_diff_eq!(placed_at, position, epsilon = 1e-9);
            assert_abs_diff_eq!(placed_facing, facing, epsilon = 1e-9);
        }
        Ok(())
    }
    /// The optical axis of both arms of a Mach-Zehnder interferometer is drawn: the second
    /// splitter passes on what arrives at its second input as well, not only what places it.
    #[test]
    fn the_axis_of_both_arms_of_a_mach_zehnder_leaves_it() -> OpmResult<()> {
        let (scenery, [src, _, _, aside, ..]) = mach_zehnder()?;
        let mut document = OpmDocument::new(scenery);
        let mut config = RayTraceConfig::default();
        config.map_source(
            src,
            round_collimated_ray_builder(millimeter!(10.0), joule!(1.0), 1)?,
        );
        document.add_analyzer(AnalyzerType::RayTrace(config));
        let run = document.run_positioning()?;
        let (aside_at, _) = placed(run.positioned_scenery()?, aside);

        let axes = run.optical_axis();

        assert_eq!(axes.len(), 2, "one end behind each output");
        for axis in axes {
            let via_aside = axis.iter().any(|ray| {
                ray.position_history_with_current().row_iter().any(|point| {
                    let point = Vector3::new(point[0].value, point[1].value, point[2].value);
                    (point - aside_at).norm() < 1e-9
                })
            });
            assert!(
                via_aside,
                "an axis leaves through each output by the second arm"
            );
        }
        Ok(())
    }
}
