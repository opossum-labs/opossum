use crate::{
    analyzers::ghostfocus::AnalysisGhostFocus,
    core_optics::{NodeAttrExt, OpticNodeExt, node_attr::HasNodeAttr},
    error::OpmResult,
    light::{LightRayBundles, Rays},
    nodes::SourcePort,
    prelude::GhostFocusConfig,
};
use num_traits::Zero;
use uom::si::f64::Length;

impl AnalysisGhostFocus for SourcePort {
    fn analyze(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        bounce_lvl: usize,
    ) -> OpmResult<LightRayBundles> {
        let rays = if self.passes_inverted() {
            // Light running back ends on the plane of the source. The source is no optical
            // component: it sends back no ghost and records no hit.
            let mut bundles = incoming_data.get("output_1").cloned().unwrap_or_default();
            let face = self.face_of_port("output_1")?;
            let geometry = self.node_attr().runtime_geometry();
            if let Some(plane) = geometry.and_then(|geometry| geometry.face(face)) {
                for ray in bundles.iter_mut().flat_map(Rays::iter_mut) {
                    if let Some((hit, _)) = plane.intersect(ray).filter(|_| ray.valid()) {
                        let (to_hit, along) = (hit - ray.position(), ray.direction());
                        let distance = to_hit.x * along.x + to_hit.y * along.y + to_hit.z * along.z;
                        if distance > Length::zero() {
                            ray.propagate(distance)?;
                        }
                    }
                }
            }
            bundles
        } else if bounce_lvl == 0 {
            // First pass: generate initial rays from RayDataBuilder in GhostFocusConfig
            match self.light_or_warn(config.get_source(&self.node_attr().uuid())) {
                Some(ray_data_builder) => {
                    let mut rays = self.sent_out_rays(ray_data_builder, config)?;
                    rays.set_node_origin_uuid(self.node_attr().uuid());
                    vec![rays]
                }
                None => Vec::new(),
            }
        } else {
            // Forward bounce > 0: source port does not generate new initial rays
            Vec::<Rays>::new()
        };

        let mut out_light_rays = LightRayBundles::default();
        out_light_rays.insert("output_1".into(), rays);
        Ok(out_light_rays)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        core_optics::OpticNode,
        joule,
        light::{Ray, lightdata::ray_data_builder::RayDataBuilder},
        millimeter, nanometer,
        nodes::round_collimated_ray_builder,
        prelude::RayDataSource,
    };
    use approx::assert_abs_diff_eq;
    use nalgebra::{Point3, Vector3};
    use uom::si::length::millimeter;

    /// A source spans ray tubes where its ghost focus analysis needs them, and only there. Raw
    /// rays span them too.
    #[test]
    fn a_source_spans_ray_tubes_where_its_analysis_needs_them() -> OpmResult<()> {
        let raw = RayDataBuilder::from(RayDataSource::Raw(
            round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?.build()?,
        ));
        for spanned in [true, false] {
            for builder in [
                round_collimated_ray_builder(millimeter!(1.0), joule!(1.0), 1)?,
                raw.clone(),
            ] {
                let mut node = SourcePort::default();
                let mut config = GhostFocusConfig::default();
                config.set_ray_tubes(spanned);
                config.map_source(node.node_attr().uuid(), builder);
                let output = AnalysisGhostFocus::analyze(
                    &mut node,
                    LightRayBundles::default(),
                    &config,
                    &mut Vec::new(),
                    0,
                )?;
                let rays = output.get("output_1").expect("port mapping exists");
                assert_eq!(rays.len(), 1, "{spanned}");
                assert!(
                    rays.iter()
                        .flat_map(Rays::iter)
                        .all(|ray| ray.source().is_some() == spanned),
                    "{spanned}"
                );
            }
        }
        Ok(())
    }

    /// A source the analysis defines no light for sends out none, and says so.
    #[test]
    fn analyze_ghostfocus_no_source_definition() -> OpmResult<()> {
        let mut node = SourcePort::default();
        testing_logger::setup();
        let output = AnalysisGhostFocus::analyze(
            &mut node,
            LightRayBundles::default(),
            &GhostFocusConfig::default(),
            &mut Vec::new(),
            0,
        )?;
        assert!(output.values().all(Vec::is_empty), "{output:?}");
        crate::utils::test_helper::helper::assert_warned("has no light in this analysis");
        Ok(())
    }

    #[test]
    fn analyze_ghostfocus_inverted_without_incoming_light() -> OpmResult<()> {
        let mut node = SourcePort::default();
        node.set_inverted(true)?;

        // Must succeed without error when no light arrives at the inverted source port
        let output = AnalysisGhostFocus::analyze(
            &mut node,
            LightRayBundles::default(),
            &GhostFocusConfig::default(),
            &mut Vec::new(),
            1,
        )?;

        let rays = output.get("output_1").expect("port mapping exists");
        assert!(rays.is_empty());
        Ok(())
    }

    #[test]
    fn analyze_ghostfocus_inverted_with_returning_rays() -> OpmResult<()> {
        let mut node = SourcePort::default();
        node.set_inverted(true)?;

        let ray = Ray::new_collimated(millimeter!(0.0, 0.0, 0.0), nanometer!(1064.0), joule!(1.0))?;
        let rays = Rays::from(ray);
        let input = LightRayBundles::from([("output_1".into(), vec![rays.clone()])]);

        let output = AnalysisGhostFocus::analyze(
            &mut node,
            input,
            &GhostFocusConfig::default(),
            &mut Vec::new(),
            1,
        )?;

        assert_eq!(output.get("output_1"), Some(&vec![rays]));
        Ok(())
    }
    /// A ray returning to the source ends on its plane, its direction and energy unchanged; the
    /// source records no hit.
    #[test]
    fn a_returning_ray_ends_on_the_plane_of_the_source() -> OpmResult<()> {
        let mut node = SourcePort::default();
        node.set_inverted(true)?;
        let ray = Ray::new(
            millimeter!(0.0, 1.0, 10.0),
            Vector3::new(0.0, 0.1, -1.0),
            nanometer!(1064.0),
            joule!(1.0),
        )?;
        let output = AnalysisGhostFocus::analyze(
            &mut node,
            LightRayBundles::from([("output_1".into(), vec![Rays::from(ray.clone())])]),
            &GhostFocusConfig::default(),
            &mut Vec::new(),
            1,
        )?;
        let arrived = output
            .get("output_1")
            .and_then(|bundles| bundles.first())
            .and_then(|bundle| bundle.iter().next())
            .expect("the ray at the output port");
        // 10 mm towards the plane at a slope of 0.1 it rises from 1 mm to 2 mm
        let at = arrived
            .position()
            .map(|coordinate| coordinate.get::<millimeter>());
        assert_abs_diff_eq!(at, Point3::new(0.0, 2.0, 0.0), epsilon = 1e-9);
        assert_eq!(arrived.ray_history_len(), ray.ray_history_len() + 1);
        assert_eq!(arrived.direction(), ray.direction());
        assert_eq!(arrived.energy(), ray.energy());
        assert_eq!(node.surfaces_with_hits(), Vec::new());
        Ok(())
    }
}
