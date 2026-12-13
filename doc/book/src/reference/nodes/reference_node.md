# Reference

![Reference icon](../images/icons/node_unknown.svg)

A reference stands for a node the light passes once more, as in a folded telescope or a multipass
amplifier (see
[Passing a component twice](../../concepts/optical_graph.md#passing-a-component-twice-reference-nodes)).
It is not analyzed on its own: the light passes the node it refers to, its *target*, a second time.

## Where a reference and its target may sit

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
  reference, the group it sits in and its target: creating the reference, dragging a node into or out of a group (the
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

## Analysis

Energy
: The light passes the target a second time: the reference contributes exactly what a second pass
  through the target would.

Ray tracing
: As in the energy analysis. A model cannot be placed, though, if the same component is passed twice
  in a row — a reference directly behind or in front of its target, or two references to the same
  node one after the other, with nothing between them: a ray needs something between the passes to
  turn it back. Placing the model then stops with *"… is passed twice in a row, which only an energy
  analysis can follow …"*. Insert the optics that actually fold the beam (a mirror, a return path)
  between the two passes.

Ghost focus
: As in ray tracing, including that restriction, since the model is placed the same way. The pass
  through the reference is a way of its own: a ghost the target reflects there runs back along the
  reference, apart from the ghosts of the target's own passage.

## Positioning

A reference shares the place of its target. When the light reaches the target first, the reference
takes over the target's position. When the light reaches the reference first (a *forward*
reference, as in a double pass where the beam is referenced before it returns through the
component), the reference is placed from its own incoming beam and then places the target there,
with the surface this pass enters it by turned towards the light.

A forward reference also gives the target its anchor point, about which the target's alignment
acts. Placed by an inverted reference, the target is anchored as an inverted component, at the
surface the light enters it by (see
[Inverted components](../../concepts/geometry.md#inverted-components)). A reference the light
reaches after the target is placed changes neither the target's place nor its anchor point.

An inverted reference cannot place a [group](node_group.md), as a group cannot be placed backwards
yet: the editor refuses the connection or the `Invert Node` that would let it reach the group first
(see [Positioning → Multi-pass and Reference Nodes](../positioning.md#multi-pass-and-reference-nodes)).

## Ports

The ports of a reference are those of its target. When the target gains or loses a port, for
example because a port of a group is mapped or unmapped, the reference gains or loses it as well.
What is connected to a lost port of the reference, or mapped from it to a group, is removed along
with the port. Undo brings it back.

The direction of the pass is set by the reference's own `inverted` property: it alone swaps the
inputs and outputs of the reference. Whether the target is `inverted` does not matter.

A reference to a group follows the group. If you drag a node into the group, light passing the
reference passes that node as well. Two cases matter for the ports of the reference:

- The dragged node takes over a port of the group, for example because it was connected behind the
  group and leads on to another node. The port keeps its name, so the reference stays connected, and
  the log tells that the reference now passes the dragged node as well.
- A port of the group disappears, for example because the dragged node leads on to nothing. If the
  reference is still connected at that port, or the port is mapped to a group there, the move is
  refused with an error that names what to disconnect first.

To pass a single component inside a group a second time from outside, put the reference **inside
the group, next to its target**, and map the reference's free port to the group (see
[Connecting a group](../../tutorial/usage.md#connecting-a-group)). Outside, the beam is connected to
that group port; inside, it passes the target again. The group stays self-contained: everything its
optics do happens inside it. For example, if the beam is coupled into a grouped telescope near its
focus and passes the first lens of the telescope again, the reference to that lens goes inside the
telescope group, and its input port is mapped to the group.

## Properties

A reference has no properties of its own to set: it acts with those of its target. It stores which
node it refers to (`reference id`), which is set when the reference is created.
