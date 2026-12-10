use actix_web::web::{self};
use opossum_core::{
    nodes::ConnectionInfo,
    opm_document::relocation::{ConnectionSplit, split_sort_connections_from_document},
};
use uuid::Uuid;

use crate::app_state::AppState;

/// Split and classify connections relative to a set of nodes, locking `data.document`.
#[allow(clippy::significant_drop_tightening)]
pub fn split_sort_connections(
    data: &web::Data<AppState>,
    connections: &[ConnectionInfo],
    nodes: &[Uuid],
) -> ConnectionSplit {
    let document = data.document.lock();
    split_sort_connections_from_document(&document, connections, nodes)
}
