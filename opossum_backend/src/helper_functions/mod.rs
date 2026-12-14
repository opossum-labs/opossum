//! Free-function support code shared across the `opossum_backend` HTTP handlers - graph lookups,
//! connection/port-map bookkeeping around node relocation, and a couple of handler-plumbing/HTTP
//! utilities that don't belong to any one resource module.
mod connection_classification;
mod content_negotiation;
mod graph_lookup;
mod handler_support;

pub use connection_classification::split_sort_connections;
pub use content_negotiation::{Ron, ron_or_json_response};
// `CollectedNode` is never named directly - callers field-access `collect_nodes`'s
// results - but it still needs a crate-wide-reachable path, same as `PreservedConnections` above.
#[allow(unused_imports)]
pub use graph_lookup::CollectedNode;
pub use graph_lookup::{
    collect_group_connections, collect_node_refs_and_pos, collect_nodes, connect_infos,
    create_new_group_node_info, lowest_common_ancestor_group, resolve_reference_chain,
};
pub use handler_support::{
    analyzer_mut_or_404, apply_and_encode_delta, encode_delta, pump_scenario_mut_or_404,
    rollback_if_unplaceable,
};
#[allow(unused_imports)]
pub use opossum_core::opm_document::relocation::{
    PreservedConnections, build_connect_info, is_reference_target, map_port, reconnect_all,
    relocate_nodes_in_document, relocate_nodes_severing_external_links, remove_port_map_cascade,
    remove_relocated_nodes, sever_external_links, split_cascades_for_response,
};
