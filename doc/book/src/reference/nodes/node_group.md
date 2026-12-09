# Group

![Group icon](../images/icons/node_group.svg)

A group holds a subsystem — a telescope, an amplifier stage — as a graph of nodes of its own, which
may contain further groups. From outside, it is one node with the ports its inner nodes map to it
(see [Node types and groups](../../concepts/optical_graph.md#node-types-and-groups)).

## Analysis

The group itself does nothing to the light, in any analysis: light entering a mapped input port runs
through the nodes inside, and what reaches a mapped output port leaves the group there.

## Report

The report of a group holds the reports of the nodes inside it, each under the name of its node. A
group with no reporting node inside does not appear in the report.

## Ports

The ports of a group are the ports of its inner nodes mapped to it (see
[Connecting a group](../../tutorial/usage.md#connecting-a-group)).

A reference to the group sits next to the group, never inside it. To pass a single component inside
the group a second time, put a reference to it inside the group and map that reference's port to the
group (see [Reference → Ports](reference_node.md#ports)).

## Properties

`expand view`
: Whether the diagram of the model in the report shows the nodes inside the group (`true`) or the
  group as a single node (`false`, the default).
