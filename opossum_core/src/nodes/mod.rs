#![warn(missing_docs)]
//! # Optical nodes (e.g. lenses. filters, source, etc.)
//!
//! This module defines the core types and logic for optical nodes in the system.
//! Nodes represent optical elements, references to optical elements, or groups, and are organized
//! hierarchically. This modules provides creation, manipulation, and serialization of nodes.
//! Nodes can have input/output ports and are identified by UUIDs.
//!
//! To simplify the creation of new (custom) node types, the `OpmNode` derive macro is provided.
//! This macro automatically implements the `Analyzable`, `Alignable` and `LIDT` traits for the annotated struct.
//! Furthermore it allows to specify the color of the node in the `dot` file by using the `opm_node` attribute.
//!
//! # Example
//!
//! ```ignore
//! use opm_macros_lib::OpmNode;
//! use opossum_core::nodes::NodeAttr;
//!  
//! #[derive(OpmNode)]
//! #[opm_node("red")]
//! pub struct MyOpticNode {
//!    node_attr: NodeAttr
//! }
//! ```
mod beam_splitter;
mod bored_mirror;
mod cylindric_lens;
mod dummy;
mod energy_meter;
pub mod fluence_detector;
pub mod ideal_filter;
mod lens;
pub mod node_group;
mod parabolic_mirror;
mod paraxial_surface;
pub mod ray_propagation_visualizer;
mod reference;
pub mod reflective_grating;
mod source_helper;
mod source_port;
mod spectrometer;
mod splitter;
mod spot_diagram;
pub(crate) mod test_helper;
mod thin_mirror;
mod wavefront;
mod wedge;
pub use beam_splitter::BeamSplitter;
pub use bored_mirror::BoredMirror;
pub use cylindric_lens::CylindricLens;
pub use dummy::Dummy;
pub use energy_meter::{EnergyMeter, Metertype};
pub use fluence_detector::FluenceDetector;
pub use ideal_filter::IdealFilter;
pub use lens::Lens;
pub use node_group::optic_graph::delta::{GraphDeletionDelta, GraphDelta, RemovedPortMapping};
pub use node_group::{ConnectionInfo, NodeGroup, OpticGraph, PositioningStop};
pub use parabolic_mirror::ParabolicMirror;
pub use paraxial_surface::ParaxialSurface;
pub use ray_propagation_visualizer::RayPropagationVisualizer;
pub use reference::NodeReference;
pub use reflective_grating::ReflectiveGrating;
pub use source_helper::{
    collimated_line_ray_builder, point_ray_builder, round_collimated_ray_builder,
};
pub use source_port::{ALIGNMENT_WAVELENGTH, SourcePort};
pub use spectrometer::{Spectrometer, SpectrometerType};
pub use spot_diagram::{SpotDiagram, SpotDiagramData, SpotHit};
pub use thin_mirror::ThinMirror;
use uom::si::f64::Length;
pub use wavefront::WaveFront;
pub use wavefront::wavefront_data::{WaveFrontData, WaveFrontMap};
pub use wavefront::zernike::WavefrontDecomposition;
pub use wedge::Wedge;

use crate::{
    analyzers::Analyzable,
    core_optics::{OpticNodeExt, OpticRef},
    error::{OpmResult, OpossumError},
};
use std::{collections::HashSet, sync::LazyLock};

/// Struct to hold all info about a node type
pub struct NodeRegistration {
    name: &'static str,
    description: &'static str,
    constructor: fn() -> OpticRef,
}

impl NodeRegistration {
    /// Create a new node registration
    #[must_use]
    pub const fn new<T>(name: &'static str, description: &'static str) -> Self
    where
        T: Analyzable + Default + 'static,
    {
        Self {
            name,
            description,
            constructor: Self::build_node_wrapper::<T>,
        }
    }
    fn build_node_wrapper<T: Analyzable + Default + 'static>() -> OpticRef {
        OpticRef::new(Box::new(T::default()))
    }
}

inventory::collect!(NodeRegistration);

/// Factory function creating a new reference of an optical node of the given type.
///
/// If a uuid is given, the optical node is created using this id. Otherwise a new (random) id is generated. This
/// function is used internally during deserialization of an `OpticGraph`.
///
/// # Errors
///
/// This function will return an [`OpossumError`] if there is no node with the given type.
pub fn create_node_ref(node_type: &str) -> OpmResult<OpticRef> {
    // Iterate through the inventory and look up the matching node name.
    inventory::iter::<NodeRegistration>
        .into_iter()
        .find(|info| info.name == node_type)
        .map(|info| (info.constructor)())
        .ok_or_else(|| OpossumError::Other(format!("cannot create node type <{node_type}>")))
}
/// Return a list of all available node types.
///
/// Returns a vector of tuples containing the name and the description of all
/// available nodes in OPOSSUM.
/// **Note**: This function does not return he node type `reference` since there is a
/// separate endpoint for adding reference nodes.
#[must_use]
pub fn node_types() -> Vec<(&'static str, &'static str)> {
    inventory::iter::<NodeRegistration>
        .into_iter()
        .filter(|info| info.name != "reference")
        .map(|info| (info.name, info.description))
        .collect()
}
/// The node types that enclose a volume of material, derived from the node registry.
///
/// Every registered type is instantiated once and asked whether its geometry encloses a volume (see
/// [`OpticNodeExt::encloses_volume`]). Doing that once is worth a `LazyLock`: it builds one node of
/// every type in the program, while the answer cannot change at runtime.
static VOLUME_NODE_TYPES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    node_types()
        .into_iter()
        .filter(|(node_type, _)| {
            create_node_ref(node_type)
                .is_ok_and(|optic_ref| optic_ref.encloses_volume().unwrap_or(false))
        })
        .map(|(node_type, _)| node_type)
        .collect()
});

/// Return whether nodes of the given type enclose a volume of material.
///
/// This is the question [`OpticNodeExt::encloses_volume`] answers, for a caller that has only a type
/// name and no node: a user interface deciding whether to offer amplification for a component, for
/// instance. It is derived from the very same geometry, so the two cannot drift apart.
///
/// # Arguments
///
/// * `node_type` - the node type name as it appears in the registry and in an `.opm` file.
///
/// # Returns
///
/// `true` if nodes of that type have a volume, `false` for any other type and for a name that is
/// not registered at all.
#[must_use]
pub fn is_volume_node_type(node_type: &str) -> bool {
    VOLUME_NODE_TYPES.contains(node_type)
}
/// Trait for dealing with nodes providing an edge thickness (`Lens` & `CylindricLens`)
///
/// This trait is necessary for implementing optimization operands such as "mininum edge thickness" etc.
pub trait EdgeThickness: Send + Sync {
    /// Computes the minimal edge thickness of the component at its clear rim.
    ///
    /// # Errors
    ///
    /// This function returns an error if the undelying concrete implementation returns an error.
    fn min_edge_thickness(&self) -> OpmResult<Length>;
}

#[cfg(test)]
mod tests;
