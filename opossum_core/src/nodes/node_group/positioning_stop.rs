//! Where a positioning run lost the optical axis.

use crate::error::OpossumError;
use uuid::Uuid;

/// A node at which a positioning run lost the optical axis, and why.
///
/// A stop that leaves nodes unplaced ends the run; one that leaves nothing unplaced, at a node
/// with nothing after it, only ends the axis there (see
/// [`OpticGraph::calc_node_positions`](super::OpticGraph::calc_node_positions)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositioningStop {
    node: Uuid,
    reason: OpossumError,
}

impl PositioningStop {
    /// Creates a stop at the node `node`, for the reason `reason`.
    #[must_use]
    pub const fn new(node: Uuid, reason: OpossumError) -> Self {
        Self { node, reason }
    }
    /// Returns the node the run was handling when it lost the axis.
    #[must_use]
    pub const fn node(&self) -> Uuid {
        self.node
    }
    /// Returns why the run lost the axis there.
    #[must_use]
    pub const fn reason(&self) -> &OpossumError {
        &self.reason
    }
}
