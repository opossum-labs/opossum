# Sources and special nodes

A source generates the light at the start of a beam: it has an output but no input (see
[Three roles an element can play](../../concepts/optical_graph.md#three-roles-an-element-can-play)).
Which light it sends out is set in each analyzer (see [Describing light](../../concepts/describing_light.md)).

- [Source port](./Source_port.md)

The special nodes structure the model rather than act on the light themselves: a group holds a
subsystem, a reference stands for a node the light passes once more, and a dummy is a plane without
optical function that marks a place in the beam.

- [Dummy](./dummy.md)
- [Group](./node_group.md)
- [Reference](./reference_node.md)
