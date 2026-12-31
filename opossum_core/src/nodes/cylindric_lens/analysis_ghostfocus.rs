use super::CylindricLens;
use crate::{
    analyzers::{GhostFocusConfig, ghostfocus::AnalysisGhostFocus},
    core_optics::OpticNodeExt,
    error::OpmResult,
    light::{LightRayBundles, Rays},
};

impl AnalysisGhostFocus for CylindricLens {
    fn analyze(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        _bounce_lvl: usize,
    ) -> OpmResult<LightRayBundles> {
        self.unified_analyze_volume_node_ghost_focus(incoming_data, config)
    }
}
