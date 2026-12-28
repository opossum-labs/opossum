#![warn(missing_docs)]
//! The excited ions of a medium in absolute terms, and what becomes of them in an analysis.
use super::{
    depletion::{PassOutcome, Resolution},
    inversion_field::{CellIndex, InversionField},
    inversion_summary::InversionSummary,
    pass_summary::{AmplifierPasses, PassReliability, PassSummary},
    pass_warning::PassWarning,
};
use crate::{
    error::OpmResult,
    properties::Properties,
    reporting::{
        node_report::NodeReport,
        report_note::{ReportLevel, ReportNote},
    },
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
    /// What makes the results of these passes unreliable.
    pub(super) warnings: Vec<PassWarning>,
    /// What the share the pump left amounts to.
    pub(super) summary: InversionSummary,
    /// Whether the light depletes the medium.
    depletes: bool,
}
impl Population {
    /// Create the [`Population`] of a medium no light has passed yet.
    ///
    /// # Arguments
    ///
    /// * `pumped` - the share of excited ions the pump left.
    /// * `summary` - what that share amounts to.
    /// * `depletes` - whether the light depletes the medium.
    #[must_use]
    pub fn new(pumped: InversionField, summary: InversionSummary, depletes: bool) -> Self {
        Self {
            left: pumped.clone(),
            pumped,
            passes: Vec::new(),
            warnings: Vec::new(),
            summary,
            depletes,
        }
    }
    /// Take over what a pass did to the medium.
    ///
    /// # Arguments
    ///
    /// * `outcome` - what the pass did to the light and to the cells it crossed.
    /// * `small_signal_gain` - the small-signal gain the pass found.
    /// * `resolution` - how finely the light of the pass was resolved, if it depleted the medium.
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
        resolution: Option<Resolution>,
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
                reliability: resolution.map(|resolution| PassReliability {
                    rays_per_cell: resolution.rays_per_cell,
                    cells_per_radius: resolution.cells_per_radius,
                    slices: outcome.slices,
                    photon_balance: outcome.photon_balance,
                }),
            },
        });
        Ok(())
    }
    /// Report what the inversion of the medium amounts to, what the passes through it did, and what
    /// makes their results unreliable.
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
        let mut report = NodeReport::new(node_type, name, uuid, properties);
        if !self.depletes {
            report.add_note(ReportNote::new(
                ReportLevel::Info,
                "The depletion of the medium is turned off: every pass finds the inversion the pump \
                 left, and the energy the light takes is not missing in the medium.",
            ));
        }
        for warning in &self.warnings {
            report.add_note(ReportNote::new(
                ReportLevel::Warning,
                &format!("Unreliable result: {warning}"),
            ));
        }
        Ok(report)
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
