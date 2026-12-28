#![warn(missing_docs)]
//! The excited ions of a medium in absolute terms, and what becomes of them in an analysis.
use super::{
    inversion_field::{CellIndex, InversionField},
    inversion_summary::InversionSummary,
};
use crate::{error::OpmResult, properties::Properties, reporting::node_report::NodeReport};
use uom::si::f64::Time;

/// The share `N₂/N_tot` of the dopant ions that is excited, resolved on a grid, for a model that
/// computes with absolute populations.
///
/// An unpumped medium holds 0 everywhere, and no cell can hold more than 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Population {
    /// The share the pump left, for light that does not deplete the medium.
    pub(super) pumped: InversionField,
    /// The share that is left after the light so far.
    pub(super) left: InversionField,
    /// The passes that depleted the medium so far, in the order they were computed.
    pub(super) passes: Vec<MediumPass>,
    /// What the share the pump left amounts to.
    summary: InversionSummary,
}
impl Population {
    /// Create the [`Population`] of a medium no light has passed yet.
    ///
    /// # Arguments
    ///
    /// * `pumped` - the share of excited ions the pump left.
    /// * `summary` - what that share amounts to.
    #[must_use]
    pub fn new(pumped: InversionField, summary: InversionSummary) -> Self {
        Self {
            left: pumped.clone(),
            pumped,
            passes: Vec::new(),
            summary,
        }
    }
    /// Report what the inversion of the medium amounts to.
    ///
    /// # Arguments
    ///
    /// * `node_type`, `name`, `uuid` - the node the medium belongs to, as in [`NodeReport::new`].
    ///
    /// # Errors
    ///
    /// This function returns an error if a property of the report cannot be created.
    pub(crate) fn node_report(
        &self,
        node_type: &str,
        name: &str,
        uuid: &str,
    ) -> OpmResult<NodeReport> {
        let mut properties = Properties::default();
        properties.create(
            "Inversion after pumping",
            "what the inversion of the medium amounts to before light passes it",
            self.summary.into(),
        )?;
        Ok(NodeReport::new(node_type, name, uuid, properties))
    }
}

/// When and where a pass depleted a medium, to notice another one that meets it there.
#[derive(Debug, Clone, PartialEq)]
pub struct MediumPass {
    /// When the light of the pass has left the medium.
    pub(crate) leaves: Time,
    /// The cells the light crossed, sorted.
    pub(crate) cells: Vec<CellIndex>,
}
