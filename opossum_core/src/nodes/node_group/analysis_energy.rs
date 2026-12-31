#![warn(missing_docs)]
use super::NodeGroup;
use crate::{
    analyzers::energy::{AnalysisEnergy, EnergyConfig},
    error::OpmResult,
    light::LightSpectra,
};

impl AnalysisEnergy for NodeGroup {
    fn analyze(
        &mut self,
        incoming_data: LightSpectra,
        config: &EnergyConfig,
    ) -> OpmResult<LightSpectra> {
        self.graph.analyze_energy(&incoming_data, config)
    }
}
