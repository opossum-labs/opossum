//! Defines the Strategy Pattern for optical ray propagation.
//!
//! This module abstracts the analyzer-specific behavior (e.g., sequential ray tracing, ghost focus, or energy analysis)
//! away from the core physical surface interactions. By implementing the [`PropagationStrategy`] trait,
//! different analysis modes can inject custom rules—such as handling missed surfaces, evaluating fluences,
//! or applying energy thresholds—directly into the propagation pipeline without modifying the optical nodes themselves.
use std::fmt::Display;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::EnumIter;

use crate::{
    core_optics::optic_surface::OpticSurface,
    error::OpmResult,
    gain::PumpConfig,
    light::{LightAmount, Ray, Rays},
    refractive_index::RefractiveIndexType,
    utils::default_from_name::DefaultFromName,
};
use uuid::Uuid;

/// Strategy to use if a [`Ray`] misses a surface
#[derive(
    Default, PartialEq, Eq, Debug, Clone, Copy, Serialize, Deserialize, EnumIter, JsonSchema,
)]
pub enum MissedSurfaceStrategy {
    /// The [`Ray`] it is set as invalid and does no longer propagate.
    #[default]
    Stop,
    /// The [`Ray`] is not altered in any way, thus skipping the surface and propagating
    /// further through the system.
    Ignore,
}
impl DefaultFromName for MissedSurfaceStrategy {}

impl MissedSurfaceStrategy {
    /// Let a ray miss a surface: lose it or let it pass unchanged.
    ///
    /// # Arguments
    ///
    /// * `ray` - the ray that missed the surface.
    pub const fn apply_to(self, ray: &mut Ray) {
        match self {
            Self::Stop => ray.set_invalid(),
            Self::Ignore => {}
        }
    }
}

impl Display for MissedSurfaceStrategy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stop => write!(f, "Stop"),
            Self::Ignore => write!(f, "Ignore"),
        }
    }
}

/// Defines analyzer-specific behavior during surface propagation.
pub trait PropagationStrategy {
    /// Determines how rays missing a surface should be handled.
    fn missed_surface_strategy(&self) -> MissedSurfaceStrategy;

    ///Return the refractive index type of the ambient medium defined in this analyzer
    fn ambient_refractive_index(&self) -> RefractiveIndexType;
    /// The whole [`PumpConfig`] the node with the given [`Uuid`] runs under in this analysis.
    ///
    /// Whether a component amplifies is a property of the operating point being analyzed, not of the
    /// component - so it is the analysis that has to be asked, not the node. This is the one way the
    /// [`PumpScenario`](crate::gain::PumpScenario) of a run reaches the medium it applies to: the
    /// strategy is the only analyzer-specific object handed all the way down into the propagation.
    ///
    /// The operating point arrives as **one object** rather than as two independent lookups: a gain
    /// model that reads the state of the medium needs both halves at once, and asking for them
    /// separately would make it possible to see the extraction model of one scenario next to the
    /// pumping of another.
    ///
    /// The default is [`PumpConfig::default`], which neither pumps nor amplifies - an analysis that
    /// knows no operating point leaves every component passive.
    ///
    /// # Arguments
    ///
    /// * `node_id` - the node asking on its own behalf.
    ///
    /// # Returns
    ///
    /// What that node does in this analysis.
    fn pump_config(&self, _node_id: Uuid) -> PumpConfig {
        PumpConfig::default()
    }

    /// Returns `true` if this config is driving the geometry-positioning run.
    ///
    /// During the positioning run [`OpticNode::prepare_volume`](crate::core_optics::OpticNode::prepare_volume)
    /// has not been called yet, so no medium is available and gain models must skip amplification.
    /// The default is `false`; analyzers override this for the config they pass to
    /// [`AnalysisRayTrace::calc_node_positions`](crate::analyzers::raytrace::AnalysisRayTrace::calc_node_positions).
    fn is_positioning_run(&self) -> bool {
        false
    }

    /// Whether the sources of this analysis span ray tubes, because a fluence map of the run
    /// follows them (see [`RayMesh`](crate::light::RayMesh)).
    fn needs_ray_tubes(&self) -> bool;

    /// Whether the sources of this run spread the energy they sample over the area each ray
    /// stands for (see [`Rays::spread_energy_over_cells`](crate::light::Rays::spread_energy_over_cells)):
    /// in an analysis they do, while light that is only drawn is sent out as it is built.
    fn spreads_energy_over_cells(&self) -> bool;

    /// Whether the light the analysis sends through a medium right now depletes its inversion.
    ///
    /// Only light that is followed in the order it arrives can do so. Light that does not deplete a
    /// medium finds the inversion the pump left in it, however much other light has taken from it.
    fn depletes_inversion(&self) -> bool;

    /// Takes the ghosts a surface kept from the last pass for this one, before the surface acts
    /// on the bundles of the pass: a ghost focus analysis sends each ghost on once (see
    /// [`OpticSurface::take_ghosts`]). The default takes none.
    ///
    /// # Arguments
    ///
    /// * `surf` - the surface.
    fn take_ghosts(&self, _surf: &mut OpticSurface) -> Vec<Rays> {
        Vec::new()
    }

    /// Hook executed immediately after a ray bundle interacts with a surface.
    /// Allows the analyzer to perform specific tasks, like evaluating fluence, keeping the ghost
    /// for the next pass (e.g., for `GhostFocus`) or invalidating rays below an energy threshold.
    ///
    /// # Returns
    ///
    /// The light of the beam the analysis dropped at the surface, e.g. below its energy
    /// threshold, so that the node can warn about it. The default drops none.
    ///
    /// # Errors
    ///
    /// Returns an error if the analyzer-specific interaction tasks (such as fluence
    /// evaluation, hit-map calculations or energy thresholding) fail
    fn on_surface_interaction(
        &self,
        _surf: &mut OpticSurface,
        _rays: &mut Rays,
        _reflected_rays: Rays,
    ) -> OpmResult<LightAmount> {
        Ok(LightAmount::default())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{error::OpmResult, joule, millimeter, nanometer};

    /// A ray that misses a surface is lost with `Stop` and passes unchanged with `Ignore`.
    #[test]
    fn a_missed_surface_strategy_loses_or_keeps_the_ray() -> OpmResult<()> {
        let ray = Ray::new_collimated(millimeter!(0.0, 0.0, 0.0), nanometer!(1000.0), joule!(1.0))?;
        for (strategy, valid) in [
            (MissedSurfaceStrategy::Stop, false),
            (MissedSurfaceStrategy::Ignore, true),
        ] {
            let mut missed = ray.clone();
            strategy.apply_to(&mut missed);
            assert_eq!(missed.valid(), valid, "{strategy}");
            assert_eq!(missed.position(), ray.position());
        }
        Ok(())
    }
}
