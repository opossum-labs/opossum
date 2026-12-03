# Reference node

![Reference node icon](../images/icons/node_unknown.svg)

## Key Usage Considerations

- **Placement restriction**: A reference to a group node must not be placed inside that same group, or inside any group nested within it, at any depth. Doing so would make the group depend on its own reference, which is rejected when creating, moving, cutting, or pasting a reference node. hence, this operation is prohibited.

## Analysis

The light that reaches a reference passes the referenced node. In a ghost focus analysis this passage is a way of its
own: a ghost the node reflects there runs back along the reference, apart from the ghosts of the node's own passage.

## Ports

The ports of a reference node correspond to the ports of the node it refers to. When that node gains or loses a
port, for example because a port of a group is mapped or unmapped, the reference gains or loses it as well. What is
connected to a lost port of the reference, or mapped from it to a group, is removed along with the port. Undo brings it
back.

A reference to a group follows the group. If you drag a node into the group, light passing the reference passes that
node as well. Two cases matter for the ports of the reference:

- The dragged node takes over a port of the group, for example because it was connected behind the group and leads on to
  another node. The port keeps its name, so the reference stays connected, and the log tells that the reference now
  passes the dragged node as well.
- A port of the group disappears, for example because the dragged node leads on to nothing. If the reference is still
  connected at that port, or the port is mapped to a group there, the node is not moved and the log names what to
  disconnect first.

Whether the referenced node is `inverted` does not matter. Light passes the referenced node in the direction the
reference's own `inverted` property sets, so only that property swaps the inputs and outputs of the reference.

## Properties

This node type has no specific properties itself. All properties of this node correspond to the original node it refers to.
