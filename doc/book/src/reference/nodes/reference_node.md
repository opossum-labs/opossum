# Reference node

![Reference node icon](../images/icons/node_unknown.svg)

## Key Usage Considerations

### Where a reference and its target may sit

A reference finds the node it refers to by searching **only its own group and the groups nested
within it** — downward, never up into a group further out and never sideways into another branch of
the hierarchy. So a reference sits **in the group of its target, or in a group that encloses the
target**:

| Where the target sits, seen from the group holding the reference | Allowed |
|---|---|
| in the same group | yes |
| in a group nested inside it, at any depth | yes |
| in a group beside it (a sibling), or in another branch | no |
| in a group enclosing it (a parent or further out) | no |
| the target is that group itself, or encloses it (the reference would sit inside its target) | no |

A reference to a whole group therefore belongs next to that group, in its parent group — never
inside it.

OPOSSUM keeps to this rule at every step, so a model whose references cannot all reach their targets
is never created:

- **The editor** refuses an edit that would leave a reference unable to reach its target, naming the
  reference and both places: creating the reference, dragging a node into or out of a group (the
  reference or its target alike), cutting, pasting, and converting a selection to a group. To put a
  reference and its target into another group, move them **together**, in one selection.
- **Saving** refuses a model with such a reference, so no `.opm` file is written that no analysis
  could run on. This also holds for a model built in Rust and written with
  `OpmDocument::save_to_file`.
- **Every analysis** refuses such a model before it is placed, with an error that lists each such
  reference: *"the model contains references that cannot reach the node they refer to"*.

A file written before these checks existed may still hold such a reference. It opens as usual and
can be edited, as long as an edit does not leave a further reference unable to reach its target, but
it can be neither saved nor analyzed until the reference is moved to its target (or the target to
the reference).

### Passing a grouped component a second time

Grouping a subsystem — a telescope, an amplifier stage — does not stop you from passing one of its
components a second time from outside. Rather than reaching into the group from the side, put the
reference **inside the group, next to the node it refers to**, and make its free port available at
the group's boundary with [Map Port to Group](../../tutorial/usage.md#connecting-a-group). Outside,
the beam is connected to that group port; inside, it passes the referenced component again. The
group stays self-contained: everything its optics do happens inside it, and the rest of the model
sees only its ports.

For example, if the beam is coupled into a grouped telescope near its focus and passes the first lens
of the telescope again, the reference to that lens goes inside the telescope group, and its input
port is mapped to the group.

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

In a ghost focus analysis, the pass through the reference is a way of its own: a ghost the node
reflects there runs back along the reference, apart from the ghosts of the node's own passage.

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

For the direction of the pass, whether the referenced node is `inverted` does not matter. Light passes the referenced
node in the direction the reference's own `inverted` property sets, so only that property swaps the inputs and outputs
of the reference.

Inverting a reference does not change the anchor point of the referenced node, about which its alignment acts: that
follows the node's own `inverted` property (see [Inverted components](../../concepts/geometry.md#inverted-components)).
Only where the light reaches the reference first does its pass decide which way a node placed automatically faces: the
surface the pass enters it by is turned towards the light.

## Properties

This node type has no specific properties itself. All properties of this node correspond to the original node it refers to.
