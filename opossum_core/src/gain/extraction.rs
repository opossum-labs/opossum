#![warn(missing_docs)]
//! What every gain model has to answer, and what it is given to answer it with.
//!
//! [`Extraction`] is the per-model contract. It exists so that the code specific to one gain model
//! lives with that model rather than accumulating as `match` arms in the volume machinery every
//! component shares: a node passing light through a medium asks the operating point for an
//! [`Extraction`] and hands it the prepared body and inversion, without knowing or caring which
//! model it got.
//!
//! **The trait deliberately has no default methods.** The matches it replaces were exhaustive on
//! purpose — a model that cannot be evaluated from "the beam was in here" alone has to *state* what
//! it does instead, and a default would silently answer for it. Every question below is therefore
//! one a new stage of the gain modelling must consciously answer before it compiles.

use super::scenario::PumpConfig;
use crate::{
    absorption::absorption_model::AbsorptionModel,
    error::OpmResult,
    gain::{
        inversion_field::{CellIndex, Inversion, InversionField},
        inversion_summary::InversionSummary,
        pass_warning::PassWarning,
    },
    geometry::body::Body,
    light::{Rays, Spectrum},
};
use uom::si::f64::Length;

/// How one gain model draws energy out of an active medium.
///
/// Implemented by the payload of each [`GainModel`](super::GainModel) variant, which is what keeps
/// a model's code in the model's own module. See the [module documentation](self) for why none of
/// these methods has a default.
pub trait Extraction {
    /// The name this model is shown and selected under.
    ///
    /// It names the *variant*, not the parameters - it is what
    /// [`Display`](std::fmt::Display) for [`GainModel`](super::GainModel) prints and what
    /// [`DefaultFromName`](crate::utils::default_from_name::DefaultFromName) recreates the variant
    /// from, so it has to stay stable across releases: an `.opm` file names it.
    fn name(&self) -> &'static str;
    /// Whether this model draws on the inversion stored in the medium.
    ///
    /// A model working from its own parameters alone - a fixed factor, say - does not care how the
    /// medium was pumped, or whether it was pumped at all, so offering pump settings for it would
    /// be offering a setting without an effect. This is the *static* question, asked by a user
    /// interface that has no component in front of it; [`Extraction::build_inversion`] is where the
    /// field is actually built.
    fn needs_inversion(&self) -> bool;
    /// Whether the gain of this model depends on the path of a beam through the medium.
    ///
    /// An energy flow analysis knows no such path, so [`Extraction::amplify_spectrum`] refuses a
    /// model that needs one. This is the question to ask before that analysis runs.
    fn needs_beam_path(&self) -> bool;
    /// State why this model cannot amplify light of the given wavelength in the given body.
    ///
    /// [`Extraction::amplify_rays`] fails at such a wavelength; this is the question to ask before an
    /// analysis runs. The wavelengths a model can amplify form a single range, so the shortest and the
    /// longest wavelength of a spectrum answer for all between them.
    ///
    /// # Arguments
    ///
    /// * `body` - the volume of the medium; no inversion has to be prepared in it.
    /// * `wavelength` - the wavelength of the light.
    ///
    /// # Returns
    ///
    /// The reason with the range this model has data for, or `None` if it can amplify the light. It
    /// is also `None` for a medium the model has no data for at all: its inversion cannot be built,
    /// whatever the light.
    fn reason_against_wavelength(&self, body: &dyn Body, wavelength: Length) -> Option<String>;
    /// Prepare the inversion of the given body, ready for this model to extract from.
    ///
    /// A model states here what it needs deposited in the medium and how finely to resolve it. A model
    /// that reads the normalized shape of the pump gets an [`Inversion::Field`] for a shaped pump and
    /// an [`Inversion::Uniform`] with no grid at all for a uniform one or none. A model that computes
    /// with absolute populations gets an [`Inversion::Population`] on a grid, whatever the pump: in an
    /// unpumped medium it reads absorption. Answering `None` means the model reads no inversion at
    /// all and no grid is laid out for it.
    ///
    /// # Arguments
    ///
    /// * `body` - the volume of the medium.
    /// * `config` - the operating point of the node, whose
    ///   [`PumpSource`](super::PumpSource) shapes the inversion.
    ///
    /// # Returns
    ///
    /// The prepared inversion, or `None` if this model does not read one.
    ///
    /// # Errors
    ///
    /// This function errors if the grid cannot be laid over the body or the medium cannot be
    /// pumped.
    fn build_inversion(&self, body: &dyn Body, config: &PumpConfig)
    -> OpmResult<Option<Inversion>>;
    /// State what the inversion of the given body amounts to in absolute terms.
    ///
    /// It is for showing the operating point beside its settings; an analysis does not read it.
    ///
    /// # Arguments
    ///
    /// * `body` - the volume of the medium; no inversion has to be prepared in it.
    /// * `config` - the operating point of the node, as for [`Extraction::build_inversion`].
    /// * `lay_grid` - lays an unpumped grid of the given size over the body. A model that needs a
    ///   grid gets it from here, so that the caller can keep one: laying it takes long, and it
    ///   depends on neither the model nor the pump.
    ///
    /// # Returns
    ///
    /// The summary, or `None` if this model knows no absolute population to derive it from.
    ///
    /// # Errors
    ///
    /// This function errors if the inversion cannot be built, or if a quantity is not defined in
    /// this medium.
    fn inversion_summary(
        &self,
        body: &dyn Body,
        config: &PumpConfig,
        lay_grid: &dyn Fn(CellIndex) -> OpmResult<InversionField>,
    ) -> OpmResult<Option<InversionSummary>>;
    /// Amplify the rays of one pass through the medium, and absorb in its host material on the way.
    ///
    /// The medium's `propagate_inside` (see [`Body`]) calls this once per pass. A model gets all
    /// rays of the pass at once, because rays share the medium: what one extracts, a later one no
    /// longer finds. It gets the absorption as well, because what a ray extracts at a place depends
    /// on the energy it still has there. A model that leaves the medium unchanged can treat
    /// each ray on its own (`scale_rays_along_chords` of the [`Body`]).
    ///
    /// Rays that are not valid or do not pass through the body are to be left untouched.
    ///
    /// # Arguments
    ///
    /// * `body` - the volume the rays travel through, with the inversion prepared by
    ///   [`Extraction::build_inversion`]. It is mutable so that a saturating model can deplete that
    ///   inversion (see [`Body::inversion_mut`]).
    /// * `absorption` - the absorption of the host material, [`AbsorptionModel::None`] if it absorbs
    ///   nothing.
    /// * `rays_bundle` - all ray bundles of the pass, starting where they enter the body. Their
    ///   energies are modified in place.
    /// * `depletes` - whether these rays may deplete the inversion. If not, they find the one the
    ///   pump left, and the model leaves the body as it is.
    ///
    /// # Returns
    ///
    /// What makes the result of this pass unreliable, for the node to warn about under its name.
    ///
    /// # Errors
    ///
    /// This function errors if the gain or the absorption cannot be evaluated for one of the rays,
    /// for instance because the medium holds no data for its wavelength, or if the energy of a ray
    /// would not stay finite.
    fn amplify_rays(
        &self,
        body: &mut dyn Body,
        absorption: &AbsorptionModel,
        rays_bundle: &mut [Rays],
        depletes: bool,
    ) -> OpmResult<Vec<PassWarning>>;
    /// Whether the light depletes the medium with this model, as it is set.
    ///
    /// If so, the gain of a pass depends on the passes before it. A ghost focus analysis gives the
    /// ghosts the gain the pump left, which is an upper limit where the medium amplifies.
    fn depletes(&self) -> bool;
    /// Amplify the spectral energy passing through the medium.
    ///
    /// An energy flow analysis knows no rays and no path lengths, so a model depending on them has
    /// to decide here what it does instead - state a nominal path, or refuse. It cannot stay silent:
    /// amplifying by nothing would report a pumped chain as passive.
    ///
    /// # Arguments
    ///
    /// * `body` - the volume the light passes through, with the inversion the node was prepared
    ///   with, if this model built one.
    /// * `spectrum` - the spectral energy arriving at the node, modified in place.
    ///
    /// # Errors
    ///
    /// This function errors if the spectrum cannot be scaled, or if this model cannot be evaluated
    /// without a beam path at all.
    fn amplify_spectrum(&self, body: &dyn Body, spectrum: &mut Spectrum) -> OpmResult<()>;
}
