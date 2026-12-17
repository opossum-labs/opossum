use opossum_core::types::api_types::ConnectInfo;
use std::ops::Deref;

/// GUI wrapper for [`ConnectInfo`] carrying a persistent, monotonic edge index for E2E testing
/// (playwright) and a reset generation counter to force input remounts on rejected edits.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeElement {
    info: ConnectInfo,
    edge_index: usize,
    /// Monotonic counter incremented when a backend edit for this edge is rejected,
    /// allowing the UI input to remount and restore the last valid value.
    reset_gen: usize,
}

impl EdgeElement {
    /// Creates a new [`EdgeElement`] with the given connection info and unique index.
    pub const fn new(info: ConnectInfo, edge_index: usize) -> Self {
        Self {
            info,
            edge_index,
            reset_gen: 0,
        }
    }

    /// Returns the monotonic session edge index.
    pub const fn edge_index(&self) -> usize {
        self.edge_index
    }

    /// Returns a reference to the inner [`ConnectInfo`] struct.
    pub const fn info(&self) -> &ConnectInfo {
        &self.info
    }

    /// Replaces the inner [`ConnectInfo`] in place while preserving `edge_index` and `reset_gen`.
    pub fn set_info(&mut self, info: ConnectInfo) {
        self.info = info;
    }

    /// Returns the current input reset generation counter.
    pub const fn reset_gen(&self) -> usize {
        self.reset_gen
    }

    /// Increments the reset generation counter to trigger a remount of the edge's input field.
    pub const fn bump_reset_gen(&mut self) {
        self.reset_gen = self.reset_gen.wrapping_add(1);
    }
}

/// Allows transparent access to inner [`ConnectInfo`] fields and methods.
impl Deref for EdgeElement {
    type Target = ConnectInfo;

    fn deref(&self) -> &Self::Target {
        &self.info
    }
}