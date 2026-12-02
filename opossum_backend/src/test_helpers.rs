//! Models and checks shared by the handler tests.

use opossum_core::{
    core_optics::PortType,
    nodes::{Dummy, NodeGroup, NodeReference},
    opm_document::OpmDocument,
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
