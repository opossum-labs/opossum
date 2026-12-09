# Sources and special nodes

A source generates the light at the start of a beam: it has an output but no input (see
[Three roles an element can play](../../concepts/optical_graph.md#three-roles-an-element-can-play)).
Which light it sends out is set in each analyzer (see [Describing light](../../concepts/describing_light.md)).

- [SourcePort](./Source_port.md)

The special nodes structure the model rather than act on the light themselves: a group holds a
subsystem, a reference stands for a node the light passes once more, and a dummy passes the light on
unchanged, at most limited by its `optic shape`.

- [Dummy](./dummy.md)
- [Node group](./node_group.md)
- [Reference node](./reference_node.md)
