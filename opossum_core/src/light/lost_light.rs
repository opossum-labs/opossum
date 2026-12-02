//! How much of the light reaching a surface is lost there, and why.
//!
//! A surface hands this up to its node (see
//! [`Geometry::interact_with_rays`](crate::geometry::Geometry::interact_with_rays)), so that the
//! node can say where light of the beam was lost.
use std::{collections::BTreeMap, fmt::Display, ops::AddAssign};

use uom::si::{energy::joule, f64::Energy};

use crate::{
    joule,
    light::{Ray, Rays},
    properties::proptype::format_value_with_prefix,
};

/// How much light: a number of rays and their energy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightAmount {
    rays: usize,
    energy: Energy,
}

impl Default for LightAmount {
    fn default() -> Self {
        Self {
            rays: 0,
            energy: joule!(0.0),
        }
    }
}

impl LightAmount {
    /// Return the light a ray adds to the beam: the ray and its energy, or nothing if it has
    /// bounced.
    ///
    /// A ray that has bounced is a ghost. A ghost missing a surface is routine, so only the light
    /// of the beam is counted.
    ///
    /// # Arguments
    ///
    /// * `ray` - the ray, as it is now.
    #[must_use]
    pub fn in_beam(ray: &Ray) -> Self {
        if ray.number_of_bounces() > 0 {
            return Self::default();
        }
        Self {
            rays: 1,
            energy: ray.energy(),
        }
    }
    /// Return the energy of the rays.
    #[must_use]
    pub const fn energy(&self) -> Energy {
        self.energy
    }
}

impl AddAssign for LightAmount {
    fn add_assign(&mut self, other: Self) {
        self.rays += other.rays;
        self.energy += other.energy;
    }
}

/// Why light of the beam was lost at a surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LossCause {
    /// The ray missed the surface.
    Missed,
    /// The surface totally reflected the ray, which goes on, turned back.
    TotallyReflected,
    /// The surface stopped the ray, e.g. in a diffraction order that does not exist.
    Stopped,
    /// The ray fell below the minimum energy per ray of the analysis, which then dropped it.
    BelowThreshold,
}

/// What happened to the rays, as the warning about them says it.
impl Display for LossCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Missed => "missed the surface",
            Self::TotallyReflected => "were totally reflected",
            Self::Stopped => "were stopped",
            Self::BelowThreshold => "fell below the minimum energy per ray and were dropped",
        })
    }
}

/// How much light of the beam arrived at a surface, and how much of it was lost there for each
/// [`LossCause`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LostLight {
    arrived: LightAmount,
    lost: BTreeMap<LossCause, LightAmount>,
}

impl LostLight {
    /// Start with the light of the beam in a bundle, none of it lost yet. It is for a node that
    /// drops rays of the light it sends out, rather than at a surface.
    ///
    /// # Arguments
    ///
    /// * `rays` - the bundle, of which the valid rays count.
    #[must_use]
    pub fn none_of(rays: &Rays) -> Self {
        let mut lost = Self::default();
        for ray in rays.iter().filter(|ray| ray.valid()) {
            lost.add_arrived(LightAmount::in_beam(ray));
        }
        lost
    }
    /// Add light that arrived at the surface.
    pub fn add_arrived(&mut self, amount: LightAmount) {
        self.arrived += amount;
    }
    /// Add light that was lost at the surface. An amount without rays is left out.
    ///
    /// # Arguments
    ///
    /// * `cause` - why it was lost.
    /// * `amount` - how much was lost.
    pub fn add_lost(&mut self, cause: LossCause, amount: LightAmount) {
        if amount.rays > 0 {
            *self.lost.entry(cause).or_default() += amount;
        }
    }
    /// Describe the light lost for each cause, one sentence each in the order of [`LossCause`],
    /// without saying where, e.g. `12 of 1000 rays (3.100 mJ of 400.000 mJ) missed the surface`.
    ///
    /// The energy is what the rays carried on arrival. Rays dropped below the minimum energy per
    /// ray carry almost none by then, so their sentence gives the number of rays only.
    pub fn describe(&self) -> impl Iterator<Item = String> + '_ {
        let text = |energy: Energy| {
            format!(
                "{}J",
                format_value_with_prefix(energy.get::<joule>()).trim_start()
            )
        };
        self.lost.iter().map(move |(&cause, amount)| {
            let energy = if cause == LossCause::BelowThreshold {
                String::new()
            } else {
                format!(
                    " ({} of {})",
                    text(amount.energy),
                    text(self.arrived.energy)
                )
            };
            format!(
                "{} of {} rays{energy} {cause}",
                amount.rays, self.arrived.rays
            )
        })
    }
}

#[cfg(test)]
impl LightAmount {
    /// Return the number of rays.
    #[must_use]
    pub const fn rays(&self) -> usize {
        self.rays
    }
}

#[cfg(test)]
impl LostLight {
    /// Return how much light arrived at the surface.
    #[must_use]
    pub const fn arrived(&self) -> LightAmount {
        self.arrived
    }
    /// Return how much light was lost for each cause that lost any, in the order of [`LossCause`].
    pub fn lost(&self) -> impl Iterator<Item = (LossCause, LightAmount)> + '_ {
        self.lost.iter().map(|(cause, amount)| (*cause, *amount))
    }
}

impl AddAssign for LostLight {
    fn add_assign(&mut self, other: Self) {
        self.arrived += other.arrived;
        for (cause, amount) in other.lost {
            self.add_lost(cause, amount);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{error::OpmResult, millimeter, nanometer};

    fn ray_of(energy: f64) -> OpmResult<Ray> {
        Ray::new_collimated(
            millimeter!(0.0, 0.0, 0.0),
            nanometer!(1000.0),
            joule!(energy),
        )
    }
    /// A ray of the beam counts as one ray with its energy. (A ghost not counting is tested where
    /// a surface makes one, in `geometry::node_geometry`.)
    #[test]
    fn a_ray_of_the_beam_counts_with_its_energy() -> OpmResult<()> {
        assert_eq!(
            LightAmount::in_beam(&ray_of(2.0)?),
            LightAmount {
                rays: 1,
                energy: joule!(2.0)
            }
        );
        Ok(())
    }
    /// Each cause is described in one sentence, with the energy on arrival in SI prefixes, except
    /// for rays dropped below the minimum energy per ray, which carry almost none.
    #[test]
    fn each_loss_is_described_in_one_sentence() -> OpmResult<()> {
        let tenth = LightAmount::in_beam(&ray_of(0.1)?);
        let mut lost = LostLight::default();
        for cause in [
            LossCause::Missed,
            LossCause::TotallyReflected,
            LossCause::Stopped,
            LossCause::BelowThreshold,
        ] {
            lost.add_arrived(tenth);
            lost.add_lost(cause, tenth);
        }
        assert_eq!(
            lost.describe().collect::<Vec<_>>(),
            [
                "1 of 4 rays (100.000 mJ of 400.000 mJ) missed the surface",
                "1 of 4 rays (100.000 mJ of 400.000 mJ) were totally reflected",
                "1 of 4 rays (100.000 mJ of 400.000 mJ) were stopped",
                "1 of 4 rays fell below the minimum energy per ray and were dropped",
            ]
        );
        Ok(())
    }
    /// Of a bundle, only the valid rays count, and none of them is lost yet.
    #[test]
    fn a_bundle_starts_with_none_of_its_light_lost() -> OpmResult<()> {
        let mut stopped = ray_of(2.0)?;
        stopped.set_invalid();
        let lost = LostLight::none_of(&Rays::from(vec![ray_of(1.0)?, stopped]));
        assert_eq!(lost.arrived(), LightAmount::in_beam(&ray_of(1.0)?));
        assert_eq!(lost.lost().count(), 0);
        Ok(())
    }
    /// Light lost for no ray is left out, so only causes that lost light are listed.
    #[test]
    fn a_loss_without_rays_is_left_out() -> OpmResult<()> {
        let mut lost = LostLight::default();
        lost.add_lost(LossCause::Missed, LightAmount::default());
        assert_eq!(lost.lost().count(), 0);
        lost.add_lost(LossCause::Stopped, LightAmount::in_beam(&ray_of(1.0)?));
        assert_eq!(lost.lost().count(), 1);
        Ok(())
    }
    /// Adding up keeps the arrived light and each cause apart, and lists the causes in their
    /// order, whatever order they were added in.
    #[test]
    fn adding_up_keeps_the_causes_apart_and_in_order() -> OpmResult<()> {
        let one = LightAmount::in_beam(&ray_of(1.0)?);
        let mut first = LostLight::default();
        first.add_arrived(one);
        first.add_lost(LossCause::Stopped, one);
        let mut second = LostLight::default();
        second.add_arrived(one);
        second.add_arrived(one);
        second.add_lost(LossCause::Missed, one);
        second.add_lost(LossCause::Stopped, one);
        first += second;
        let two = LightAmount {
            rays: 2,
            energy: joule!(2.0),
        };
        assert_eq!(
            first.arrived(),
            LightAmount {
                rays: 3,
                energy: joule!(3.0)
            }
        );
        assert_eq!(
            first.lost().collect::<Vec<_>>(),
            [(LossCause::Missed, one), (LossCause::Stopped, two)]
        );
        Ok(())
    }
}
