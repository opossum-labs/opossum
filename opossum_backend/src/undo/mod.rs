//! GUI-facing change description and jump-target projection for [`DocumentDelta`].

mod describe;

pub use describe::{describe_delta, jump_target_for_delta};
