//! The result of a positioning run on a copy of a model.

use crate::{
    core_optics::node_attr::{HasNodeAttr, Placement},
    error::{OpmResult, OpossumError},
    light::Rays,
    nodes::{ConnectionInfo, NodeGroup, PositioningStop},
    types::api_types::NodeMark,
};
use uuid::Uuid;

/// The result of one positioning run on a copy of a model's scenery, made by
/// [`OpmDocument::run_positioning`](super::OpmDocument::run_positioning).
///
/// Everything that draws a model needs the same run: where each component sits, the optical axis
/// that put it there, and which connections placed a node by their distance. Holding them together
/// lets one run answer all three.
#[derive(Debug)]
pub struct PositioningRun {
    scenery: NodeGroup,
    optical_axis: Vec<Rays>,
    stops: Vec<PositioningStop>,
    outcome: OpmResult<()>,
}

impl PositioningRun {
    /// Wraps a copy the positioning run went through, with what the run gave.
    ///
    /// # Arguments
    ///
    /// - `scenery`: the copy, placed as far as the run got, with the ray ends of its axis and the
    ///   stops of the run collected
    /// - `outcome`: what the run gave: an error if it stopped part way
    ///
    /// # Returns
    ///
    /// The result, with the ray ends taken out of the copy as its optical axis, and the stops.
    pub(super) fn new(mut scenery: NodeGroup, outcome: OpmResult<()>) -> Self {
        let optical_axis = scenery.take_ray_ends();
        let stops = scenery.take_positioning_stops();
        Self {
            scenery,
            optical_axis,
            stops,
            outcome,
        }
    }

    /// Returns the copy with every node at the position the run gave it, for what needs the whole
    /// model placed, as an analysis does.
    ///
    /// # Errors
    ///
    /// This function returns the error the run stopped with, if it stopped part way.
    pub fn positioned_scenery(&self) -> OpmResult<&NodeGroup> {
        self.outcome.clone().map(|()| &self.scenery)
    }

    /// Returns the copy the run went through, its nodes placed as far as the run got: all of them
    /// if it finished, those before the stop if it stopped part way. What draws the model shows
    /// that much.
    #[must_use]
    pub const fn scenery(&self) -> &NodeGroup {
        &self.scenery
    }

    /// Returns the optical axis as far as the run traced it: the one ray per source the run
    /// followed, as it leaves the model through every open output port and as it ends at every
    /// node the run lost it at (see [`PositioningStop`]), each ray carrying its path in global
    /// coordinates.
    ///
    /// Light that ends in a component without any output port is missing. The 3D view draws this
    /// as the axis.
    #[must_use]
    pub fn optical_axis(&self) -> &[Rays] {
        &self.optical_axis
    }

    /// Returns the connections of all groups of the model whose distance placed a node in this
    /// run (see [`NodeGroup::connections_placing_by_distance`]).
    ///
    /// A run that stopped part way still lists the distances that placed a node before it
    /// stopped.
    #[must_use]
    pub fn connections_placing_by_distance(&self) -> Vec<ConnectionInfo> {
        self.scenery.connections_placing_by_distance()
    }

    /// Returns where the run placed each node of the model, or `None` for a node it could not
    /// place (see [`NodeGroup::placements`]).
    ///
    /// A run that stopped part way gives the placements it made before it stopped. A node switched
    /// to an absolute position in the editor starts from its placement.
    #[must_use]
    pub fn placements(&self) -> Vec<(Uuid, Option<Placement>)> {
        self.scenery.placements()
    }

    /// Returns why the model describes a setup the positioning cannot place (see
    /// [`OpossumError::Unplaceable`]), whether the run stopped there or, the failing node ending a
    /// strand, went on past it. An editor operation leading to such a model is rejected.
    ///
    /// # Returns
    ///
    /// The first such error, or `None` if the run met none.
    #[must_use]
    pub fn unplaceable_reason(&self) -> Option<OpossumError> {
        self.outcome
            .as_ref()
            .err()
            .into_iter()
            .chain(self.stops.iter().map(PositioningStop::reason))
            .find(|reason| matches!(reason, OpossumError::Unplaceable(_)))
            .cloned()
    }

    /// Returns what the run left wrong: the nodes it lost the optical axis at (see
    /// [`PositioningStop`]), with the reason, the nodes it left unplaced, and every group
    /// holding one of them, the top-level group included; a node or group both would mark gets
    /// the worse. The editor highlights these nodes, so a user sees where the placement fails
    /// without opening the 3D view.
    ///
    /// # Returns
    ///
    /// One entry per marked node, the nodes of a group before it; empty if the run placed every
    /// node and lost the axis nowhere.
    #[must_use]
    pub fn marks(&self) -> Vec<NodeMark> {
        let mut marks = Vec::new();
        if let Some((mark, reason)) = self.scenery.positioning_marks(&self.stops, &mut marks) {
            marks.push(NodeMark {
                uid: self.scenery.node_attr().uuid(),
                mark,
                reason,
            });
        }
        marks
    }
}

#[cfg(test)]
mod tests {
    use super::PositioningRun;
    use crate::nodes::PositioningStop;

    impl PositioningRun {
        /// Returns where the run lost the optical axis, and why: at the node it stopped at, if it
        /// stopped part way, and at every node with nothing after it the axis did not pass. A stop
        /// inside a group comes with one at the group, if the group's failure was noted around it
        /// too. Tests check the stops themselves rather than the marks made from them.
        ///
        /// # Returns
        ///
        /// The stops of the top-level group first, followed by those of nested groups in
        /// node-index order; empty if the run lost the axis nowhere.
        pub(crate) fn stops(&self) -> &[PositioningStop] {
            &self.stops
        }
    }
}
