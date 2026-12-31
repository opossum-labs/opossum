use super::BeamSplitter;
use crate::{
    analyzers::{GhostFocusConfig, ghostfocus::AnalysisGhostFocus},
    error::OpmResult,
    light::{LightRayBundles, Rays},
    nodes::splitter::Splitter,
};

impl AnalysisGhostFocus for BeamSplitter {
    fn analyze(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
        _ray_collection: &mut Vec<Rays>,
        _bounce_lvl: usize,
    ) -> OpmResult<LightRayBundles> {
        self.split_ghost_bundles(incoming_data, config)
    }
}
