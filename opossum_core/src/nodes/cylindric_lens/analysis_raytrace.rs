use super::CylindricLens;
use crate::{
    analyzers::{RayTraceConfig, raytrace::AnalysisRayTrace},
    core_optics::OpticNodeExt,
    error::OpmResult,
    light::LightRays,
};

impl AnalysisRayTrace for CylindricLens {
    fn analyze(
        &mut self,
        incoming_data: LightRays,
        config: &RayTraceConfig,
    ) -> OpmResult<LightRays> {
        self.unified_analyze_volume_node(incoming_data, config)
    }
}
