# Node group

![Group icon](../images/icons/node_group.svg)

## Analysis

## Ports

The ports of this node are defined by the port mapping of the internal node within this group.

A reference to the group sits next to the group, never inside it. To pass a single component inside
the group a second time, put a reference to it inside the group and map that reference's port to the
group (see [Passing a grouped component a second time](reference_node.md#passing-a-grouped-component-a-second-time)).

## Properties

`expand view`
: A boolean value, which determines if the containing nodes are displayed in the report diagram (true) or just the collapsed group node (false). Defaults to `false`.
