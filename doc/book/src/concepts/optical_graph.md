# Modeling Optical Systems

Before OPOSSUM can analyze a setup, it needs a model of it. This chapter describes
how an optical system — a few lenses on a bench, or an entire laser facility —
becomes something OPOSSUM can compute on, and it introduces the vocabulary used
throughout the rest of this handbook.

## Three roles an element can play

No matter how large a laser system is, every element in it plays one of three
roles:

- **Light sources** generate a light distribution — the starting point of every
  beam. A source has light coming out but none going in.
- **Modifiers** change that light field: its energy, direction, polarization,
  spectrum, wavefront, and so on. These are the optical components — lenses,
  mirrors, filters, gratings, Faraday isolators — or whole subsystems built from
  them.
- **Detectors** measure some parameter of the light that reaches them. A detector
  may act as a light sink, or it may read off its data and pass the light on
  unchanged.

Everything else in OPOSSUM is a refinement of these three roles.

## Following the optical axis

Look at how an optical setup in a laser facility is actually laid out, and a
pattern appears: the beam follows a defined **optical axis**, and the intended
interactions happen one after another along it. The axis is not a straight line —
every mirror bends it — but it is a single, ordered path that threads through the
system in 3D space.

OPOSSUM builds a setup the same way. You follow the optical axis the system itself
defines and place components and detectors at their positions along it. Each
element bends, splits, or reshapes the beam and hands it on to the next.

### The design idea, not just a pile of objects

You could imagine describing a setup purely physically: drop the mechanical model
of each component into 3D space with a position and an orientation, and let the
light find its own way, with no intended order at all. Such a non-sequential view
is useful for straylight analyses — e.g. following light that is emitted from a
flash lamp, scatters off a rough surface, or bounces somewhere no one designed it to
go.

What OPOSSUM captures today is the **design idea**, and a purely physical layout
would lose it. Place a source and two lenses in a room and a physical model sees
three objects; it does not know that the two lenses are *meant* to form a
telescope, or that the light is *intended* to pass through the first and then the
second. That intent — what connects to what, and in which order — is exactly what
makes an optical system a *system*, and it is what the directed graph records.

## Directed graphs as the model

To capture that intent, OPOSSUM represents a setup as a
[directed graph](https://en.wikipedia.org/wiki/Directed_graph): a structure of
**nodes** joined by **edges** that point from one node to the next.

- **Nodes** are the elements — a source, a modifier, or a detector.
- **Edges** are the light handed from one node to the next along the optical axis,
  and they set the distance the light travels between the two. What an edge
  carries depends on the analysis: a spectrum for the energy analysis, a bundle of
  rays for ray tracing.

Because the edges are directed, the graph records not just *which* elements are
present but the *order* in which the light is meant to meet them — the design idea
made explicit.

![An optical system as a directed graph of nodes and edges](../images/optical_graph_nodes_edges.svg)

*A small system as a graph: a source feeds a two-lens telescope, an energy meter
reads the beam and passes it on, and a beam splitter divides it between a spot
diagram and a fluence detector. The small squares are the ports at which edges
attach to a node.*

### Node types and groups

Each node type stands for a particular kind of element and carries the attributes
that describe it: a center thickness for a glass plate, a focal length for an ideal
lens, radii of curvature for a real lens, and so on. The full catalog is in the
[node reference](../reference/nodes.md), and the [edge reference](../reference/edges.md)
covers what the connections carry.

A **group node** bundles a whole subgraph of nodes into a single node. Which ports
of the nodes inside become the ports of the group is your choice: you *map* them to
the group (see [Connecting a group](../tutorial/usage.md#connecting-a-group)), and
the rest of the model connects only to these. Groups can be nested without limit,
which is how a facility-sized model stays manageable: a frontend, a pre-amplifier,
and a main amplifier can each be a group, assembled into a larger graph that reads
at a glance.

![A group node and the subgraph inside it](../images/optical_graph_group.svg)

*A group node (double frame) and its inside. The input port of Lens 1 and the
output port of Lens 2 are mapped to the group, so the beam enters and leaves the
group through them.*

## Passing a component twice: reference nodes

In many laser systems the beam passes the same component more than once. A folded
telescope is a typical case: a lens focuses the beam onto a fold mirror in its
Fourier plane — the focal plane of the lens — and the mirror sends the light back
through the same lens, which collimates it again. One lens, two passes.

OPOSSUM refuses a connection that would close a loop in the graph, so the light
cannot simply be led back into the lens node. Instead, the second pass gets a node
of its own, a **reference node**. A reference node holds nothing but a reference to
another node: every analysis treats it exactly like the node it refers to, and it
shares that node's place in space — it *is* the same lens, met a second time. On
the way back the light crosses the lens in the opposite direction, so the reference
is marked *inverted*: the light enters it at the lens's output port and leaves at
its input port.

![A folded telescope as graph and as 2D view](../images/optical_graph_folded_telescope.svg)

*A folded telescope. Top: the graph — the second pass through Lens 1 is an inverted
reference to it. Bottom: the same system in 2D. The beam passes Lens 1 below its
center, focuses onto the fold mirror in the Fourier plane, and returns through the
upper half of the same lens, collimated again and displaced from the incoming beam.*

> **Note:** A reference can only reach a node in its own group or in a group nested
> inside it, and a reference to a group must not sit inside that group. Keep a
> reference and its target in the same group, or place the reference in an outer
> group that encloses the target. OPOSSUM rejects any edit that would break this
> rule, and a model that breaks it can be neither saved nor analyzed. See the
> [reference node](../reference/nodes/reference_node.md) reference for the exact
> rules, and for passing a component inside a group a second time through a mapped
> port.

## Analyzing the model

Building the graph describes the system; it does not yet tell you anything about
it. That is the job of the **analyzers** — and keeping the two apart is a
deliberate design choice. The model holds the design idea; an analyzer decides what
question to ask of it. Because they are separate, the same model can answer many
different questions without being rebuilt.

An analyzer can feed its own input into the sources and read a particular kind of
output back out. Among them:

- an **energy-flow** analysis that tracks how much light reaches each node (see
  [Amplification](./amplification.md) and [Absorption](./absorption.md) for what
  adds and removes energy along the way);
- **ray tracing**, which propagates rays through the system to produce wavefront
  measurements, spot diagrams, and [fluence maps](./fluence.md);
- a **ghost-focus** analysis that follows unintentionally reflected rays to find
  the harmful foci they can form on optical surfaces.

The [model geometry](./geometry.md) chapter describes how the nodes are placed in
3D space so that the ray-based analyzers have something to trace through, and the
[analyzer reference](../reference/analyzers.md) documents each analyzer in full.
