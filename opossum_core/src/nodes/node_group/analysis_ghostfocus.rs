#![warn(missing_docs)]

use super::NodeGroup;
use crate::{
    analyzers::{GhostFocusConfig, ghostfocus::AnalysisGhostFocus},
    error::OpmResult,
    light::{LightRayBundles, Rays},
};

impl AnalysisGhostFocus for NodeGroup {
    fn analyze(
        &mut self,
        incoming_data: LightRayBundles,
        config: &GhostFocusConfig,
        ray_collection: &mut Vec<Rays>,
        bounce_lvl: usize,
    ) -> OpmResult<LightRayBundles> {
        self.graph
            .analyze_ghostfocus(&incoming_data, config, ray_collection, bounce_lvl)
    }
}
