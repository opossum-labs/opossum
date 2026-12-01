# Reference node

![Reference node icon](../images/icons/node_unknown.svg)

## Key Usage Considerations

- **Placement restriction**: A reference to a group node must not be placed inside that same group, or inside any group nested within it, at any depth. Doing so would make the group depend on its own reference, which is rejected when creating, moving, cutting, or pasting a reference node. hence, this operation is prohibited.

## Analysis

## Ports

The ports of a reference node correspond to the ports of the node it refers to. When that node gains or loses a
port, for example because a port of a group is mapped or unmapped, the reference gains or loses it as well.

Whether the referenced node is `inverted` does not matter. Light passes the referenced node in the direction the
reference's own `inverted` property sets, so only that property swaps the inputs and outputs of the reference.

## Properties

This node type has no specific properties itself. All properties of this node correspond to the original node it refers to.
