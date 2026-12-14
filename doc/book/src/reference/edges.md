# Edges

An edge connects an output port of one node to an input port of another. It states in which order
the light meets the two nodes and how far apart they stand. The GUI draws it as a line between the
ports, with a field for its distance. Why a model is a directed graph is explained in
[Modeling optical systems](../concepts/optical_graph.md#directed-graphs-as-the-model).

## What an edge holds

| Value | Meaning |
|---|---|
| Output port | the node and the port the light leaves |
| Input port | the node and the port the light enters |
| Distance | the length along the optical axis from where the light leaves the first node to where it enters the second |

The model file stores these values for every edge. The light on an edge is not part of the model: an
analysis computes it.

## Rules

OPOSSUM refuses a connection that breaks one of these rules:

* It leads from an output port of one node to an input port of another.
* Both nodes are in the same graph: the main graph or one group. A connection into or out of a group
  goes through a port mapped to the group (see
  [Connecting a group](../tutorial/usage.md#connecting-a-group)).
* A port holds one edge at most. To split or combine light, use a
  [beam splitter](./nodes/beam_splitter.md).
* A port is either connected within its group or mapped to the group, not both.
* No loops. A second pass through a component goes through a
  [reference node](./nodes/reference_node.md).
* The distance is finite and not negative.

The editor also refuses a connection that would leave a model, which could be placed so far, without
a placement (see
[Positioning → Multi-pass and Reference Nodes](./positioning.md#multi-pass-and-reference-nodes)).

## The distance

The distance places the node the edge leads into: the positioning follows the optical axis for that
length and puts the node there (see [Positioning](./positioning.md)). In front of a component, as
with a source whose position is automatic, it places the node the edge comes from instead (see
[Sources in Front of a Component](./positioning.md#sources-in-front-of-a-component)).

The analyses do not read the distance. Ray tracing and ghost focus trace through the components
where the positioning put them, and the result of an energy analysis does not depend on distances.

Not every distance places something. A node with an absolute position, or a reference node, usually
takes its place from elsewhere, and the editor then shows no distance field (see
[Connecting nodes](../tutorial/usage.md#connecting-nodes)).

A new edge has a distance of 0 m. The
[optimization](./optimization.md#tuned-parameters) can tune a distance.

## What travels along an edge

| Analysis | Light on the edge |
|---|---|
| Energy | a spectrum |
| Ray tracing | a bundle of rays |
| Ghost focus | rays, sorted by the number of reflections behind them |

The ghost focus analysis also follows the edges backwards, with the light the surfaces reflect (see
[What is measured?](../concepts/measuring.md)).

## Open ports

* Light leaving an output port without an edge reaches no other node.
* No light arrives at an input port without an edge.
* Every analysis skips a node without any edge and warns, unless an input of the node is mapped to a
  group.

## Editing edges

* **Connect:** drag from a port to a port of the other kind on another node.
* **Set the distance:** type it into the field on the edge. Units with prefixes, such as `mm` or
  `km`, are accepted.
* **Delete:** click the edge and press `Delete`.

Deleting a node removes its edges. Setting `Invert Node` moves or removes them (see
[Node Properties](./nodes.md#node-properties)). All of these steps can be undone.
