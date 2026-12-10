use std::sync::{Arc, atomic::AtomicBool};

use actix_web::dev::ServerHandle;
use opossum_core::{
    core_optics::OpticRef, opm_document::optimization::OptimizationProgressEvent,
    types::api_types::AnalyzerItemDto,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::{drawn_light::DrawnLight, live_document::LiveDocument};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum OptimizationStatus {
    Idle,
    Running,
    Finished,
    Aborted,
    Failed,
}
#[derive(Clone)]
pub struct OptimizationManager {
    pub cancel_flag: Arc<AtomicBool>,
    pub event_sender: broadcast::Sender<OptimizationProgressEvent>,
    pub status: Arc<parking_lot::RwLock<OptimizationStatus>>,
}
impl Default for OptimizationManager {
    fn default() -> Self {
        Self::new()
    }
}

impl OptimizationManager {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(100);
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
            event_sender: tx,
            status: Arc::new(parking_lot::RwLock::new(OptimizationStatus::Idle)),
        }
    }
}

#[derive(Default)]
pub struct AppState {
    /// The live document, see [`LiveDocument`].
    pub document: LiveDocument,
    pub server_handle: Mutex<Option<ServerHandle>>,
    pub node_copy_cache: Mutex<Vec<NodeCacheItem>>,
    pub optimization: OptimizationManager,
    /// The light files the last `/scene/manifest` built, see [`DrawnLight`].
    pub last_drawn_light: Mutex<DrawnLight>,
}
impl AppState {
    /// Sets the server handle to stop.
    pub fn register_server_handle(&self, handle: ServerHandle) {
        *self.server_handle.lock() = Some(handle);
    }
}
impl Clone for AppState {
    fn clone(&self) -> Self {
        Self {
            document: self.document.clone(),
            server_handle: Mutex::new(self.server_handle.lock().clone()),
            node_copy_cache: Mutex::new(Vec::new()),
            optimization: self.optimization.clone(),
            last_drawn_light: Mutex::new(self.last_drawn_light.lock().clone()),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum NodeCacheItem {
    Optical(OpticRef),
    Analyzer(Box<AnalyzerItemDto>),
}
#[cfg(test)]
mod tests {
    use super::*;
    use opossum_core::core_optics::node_attr::HasNodeAttr;

    #[test]
    fn test_app_state_clone_semantics() {
        let state = AppState::default();

        let cloned = state.clone();

        // Transient copy cache must be clean in the cloned instance
        assert!(cloned.node_copy_cache.lock().is_empty());

        // The document itself should be cloned identically
        assert_eq!(
            state.document.lock().scenery().node_attr().name(),
            cloned.document.lock().scenery().node_attr().name()
        );
    }
}
