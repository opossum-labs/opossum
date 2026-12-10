# Node group

![Group icon](../images/icons/node_group.svg)

## Analysis

## Ports

The ports of this node are defined by the port mapping of the internal node within this group.

A reference to the group sits next to the group, never inside it. To pass a single component inside
the group a second time, put a reference to it inside the group and map that reference's port to the
group (see [Passing a grouped component a second time](reference_node.md#passing-a-grouped-component-a-second-time)).

## Inverting a group

A group with `Invert Node` set is passed backwards: the light enters at its output ports, runs through its nodes in
reverse order, each from its outputs to its inputs, and leaves at its input ports. Inverting a group turns no
component: each keeps the anchor point and alignment its own `inverted` property gives it (see
[Inverted components](../../concepts/geometry.md#inverted-components)).

The positioning does not walk an inverted group backwards yet, so it does not place the components inside one. To pass
a group a second time backwards, invert a [reference](reference_node.md) to it instead.

## Properties

`expand view`
: A boolean value, which determines if the containing nodes are displayed in the report diagram (true) or just the collapsed group node (false). Defaults to `false`.
