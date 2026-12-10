//! Models and checks shared by the handler tests.

use actix_http::Request;
use actix_web::test;
use opossum_core::{
    core_optics::PortType,
    meter,
    nodes::{Dummy, NodeGroup, NodeReference},
    opm_document::{OpmDocument, delta::DeltaDirection},
    types::api_types::{ApplyDeltaRequest, DocumentChange, EncodedDocumentDelta},
};
use uuid::Uuid;

/// Adds a group `G` and a reference `R` to it to the scenery root of `document`: `G` holds the
/// dummies `A` and `B`, with `A.output_1` mapped as `out_1` and `B.output_1` as `out_2`.
///
/// # Returns
///
/// The uuids of `G`, `A`, `B` and `R`, in this order.
pub fn add_group_with_reference(document: &mut OpmDocument) -> [Uuid; 4] {
    let scenery = document.scenery_mut();
    let mut group = NodeGroup::new("G");
    let a = group.add_node(Dummy::default()).unwrap();
    let b = group.add_node(Dummy::default()).unwrap();
    group.map_output_port(a, "output_1", "out_1").unwrap();
    group.map_output_port(b, "output_1", "out_2").unwrap();
    let g = scenery.add_node(group).unwrap();
    let reference = NodeReference::from_node(&scenery.node(g).unwrap()).unwrap();
    let r = scenery.add_node(reference).unwrap();
    [g, a, b, r]
}

/// Adds a group `H` to the scenery root of `document` that holds only a reference to `target`.
///
/// # Returns
///
/// The uuid of `H`.
pub fn add_group_holding_reference_to(document: &mut OpmDocument, target: Uuid) -> Uuid {
    let scenery = document.scenery_mut();
    let mut holder = NodeGroup::new("H");
    holder
        .add_node(NodeReference::from_node(&scenery.node(target).unwrap()).unwrap())
        .unwrap();
    scenery.add_node(holder).unwrap()
}

/// Connects the output `port` of the node `id` in the scenery root of `document` to a new dummy there.
///
/// # Returns
///
/// The uuid of the dummy.
pub fn connect_to_new_dummy(document: &mut OpmDocument, id: Uuid, port: &str) -> Uuid {
    let scenery = document.scenery_mut();
    let dummy = scenery.add_node(Dummy::default()).unwrap();
    scenery
        .connect_nodes(id, port, dummy, "input_1", meter!(0.1))
        .unwrap();
    dummy
}

/// Returns the graphs whose tabs `changes` tell the GUI to refresh.
pub fn refreshed_graph_ids(changes: &[DocumentChange]) -> Vec<Uuid> {
    changes
        .iter()
        .filter_map(|c| match c {
            DocumentChange::GraphNeedsRefresh { graph_id, .. } => Some(*graph_id),
            _ => None,
        })
        .collect()
}

/// Returns the names of the ports of type `port_type` of the node `id` in `document`, sorted.
pub fn port_names(document: &OpmDocument, id: Uuid, port_type: PortType) -> Vec<String> {
    let mut names = document
        .scenery()
        .node_recursive(id)
        .unwrap()
        .0
        .ports()
        .names(&port_type);
    names.sort();
    names
}

/// Builds a `POST /delta` test request for the stateless delta endpoint.
pub fn apply_delta_request(delta: EncodedDocumentDelta, direction: DeltaDirection) -> Request {
    test::TestRequest::post()
        .uri("/delta")
        .set_json(&ApplyDeltaRequest { delta, direction })
        .to_request()
}
