//! Port-indexed light payloads flowing into and out of [`OpticPorts`](crate::core_optics::OpticPorts)
//! during an analysis run.

use crate::light::{Rays, Spectrum};
use std::collections::HashMap;

/// Mapping from optical port names to the light payload arriving at or leaving a node.
pub type PortData<T> = HashMap<String, T>;
/// Spectra arriving at or leaving the ports of a node during an energy analysis.
pub type LightSpectra = PortData<Spectrum>;
/// Ray bundles arriving at or leaving the ports of a node during a ray-tracing analysis.
pub type LightRays = PortData<Rays>;
/// Collections of ray bundles arriving at or leaving the ports of a node during a ghost-focus
/// analysis.
pub type LightRayBundles = PortData<Vec<Rays>>;
