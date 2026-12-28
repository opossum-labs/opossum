#![warn(missing_docs)]
//! The excited ions of a medium in absolute terms, and what becomes of them in an analysis.
use super::{
    depletion::PassOutcome,
    inversion_field::{CellIndex, InversionField},
    inversion_summary::InversionSummary,
    pass_summary::{AmplifierPasses, PassSummary},
};
use crate::{
    error::OpmResult, properties::Properties, reporting::node_report::NodeReport,
    utils::physical_constants::photon_energy,
};
use uom::si::f64::{Time, VolumetricNumberDensity};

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
    /// The passes through the medium so far, in the order they were computed. Those of ghosts, which
    /// leave the medium as it is, are not among them.
    pub(super) passes: Vec<MediumPass>,
    /// What the share the pump left amounts to.
    pub(super) summary: InversionSummary,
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
    /// Take over what a pass did to the medium.
    ///
    /// # Arguments
    ///
    /// * `outcome` - what the pass did to the light and to the cells it crossed.
    /// * `small_signal_gain` - the small-signal gain the pass found.
    /// * `dopant_density` - the density of all dopant ions.
    ///
    /// # Errors
    ///
    /// This function returns an error if the pass crossed a cell that is not part of the medium's
    /// grid.
    pub(super) fn add_pass(
        &mut self,
        outcome: PassOutcome,
        small_signal_gain: Option<f64>,
        dopant_density: VolumetricNumberDensity,
    ) -> OpmResult<()> {
        let mut cells = Vec::with_capacity(outcome.excited.len());
        for (cell, share) in outcome.excited {
            self.left.set_population(cell, share)?;
            cells.push(cell);
        }
        let photon = photon_energy(self.summary.reference_wavelength);
        self.passes.push(MediumPass {
            leaves: outcome.leaves,
            cells,
            summary: PassSummary {
                energy_in: outcome.energy_in,
                energy_out: outcome.energy_out,
                small_signal_gain,
                extracted: outcome.extracted,
                stored_energy_left: photon * dopant_density * self.left.volume_integral(),
            },
        });
        Ok(())
    }
    /// Report what the inversion of the medium amounts to and what the passes through it did.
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
        properties.create(
            "Passes",
            "what each pass did to the light and to the medium",
            AmplifierPasses {
                stored_energy: self.summary.stored_energy,
                passes: self.passes.iter().map(|pass| pass.summary).collect(),
            }
            .into(),
        )?;
        Ok(NodeReport::new(node_type, name, uuid, properties))
    }
}

/// A pass through a medium: when and where it was there, to notice another one that meets it, and
/// what it did.
#[derive(Debug, Clone, PartialEq)]
pub struct MediumPass {
    /// When the light of the pass has left the medium.
    pub(super) leaves: Time,
    /// The cells the light crossed, sorted.
    pub(super) cells: Vec<CellIndex>,
    /// What the pass did to the light and to the medium.
    pub(super) summary: PassSummary,
}
