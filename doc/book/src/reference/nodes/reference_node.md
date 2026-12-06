# Reference node

![Reference node icon](../images/icons/node_unknown.svg)

## Key Usage Considerations

### Where a reference and its target may sit

A reference finds the node it refers to by searching **only its own group and the groups nested
within it** — never a group further out, nor a group in a different branch of the hierarchy. Two
rules follow from this.

- **The reference must not sit inside its target** (checked by the editor). A reference to a group
  node must not be placed inside that same group, or inside any group nested within it, at any
  depth. Doing so would make the group depend on its own reference. This is rejected when you
  create, move, cut, or paste the reference node.

- **The reference and its target must share a group, or the reference must enclose the target**
  (not checked — a mismatch only surfaces during the simulation). The safe arrangement is to keep
  the reference in the same group as the node it refers to. The reference may also sit in an outer
  group, as long as that group contains the target somewhere inside it — for example a top-level
  reference pointing into a group that holds the front-end optics. A reference **cannot** reach a
  target that lives in a parent group, in a sibling group at the same level, or in any other branch
  that the reference's own group does not contain. The editor accepts such a reference, but every
  analysis then stops with an error that the referenced node *"is neither in this group nor in a
  group nested in it"*. This most often happens after a node is dragged into a group, or a group is
  drawn around only the reference or only the target, so that the two end up in separate branches —
  move them back into a shared group to fix it.

### Ray tracing a reference next to its target

A ray trace cannot follow a component that is passed twice in a row — a reference placed directly
behind (or directly in front of) the node it refers to, with nothing between them. A ray needs an
element between the two passes to turn it back, so the analysis stops with *"… is passed twice in a
row …"*. Insert the optics that actually fold the beam (a mirror, a return path) between the node
and its reference. An energy-flow analysis has no such restriction.

## Analysis

A reference is not analyzed on its own. Every analysis — energy flow, ray tracing, and ghost-focus
— delegates to the node it refers to, so the reference contributes exactly what a second pass
through that node would. It also shares that node's place in space: when the light reaches the
target first, the reference adopts the target's position; when the light reaches the reference first
(a *forward* reference, as in a double pass where the beam is referenced before it returns through
the component), the reference is positioned from its own incoming beam and then places the target
there. The reference's own `inverted` property decides the direction of the pass (see [Ports](#ports)).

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
