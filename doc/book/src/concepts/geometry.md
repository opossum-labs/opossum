# Model Geometry

[Modeling optical systems](./optical_graph.md) described a setup as a graph: which component follows
which. This chapter adds where they stand. Again, OPOSSUM utilizes the concept of the optical axis.

## Why an optical axis?

Classical optical design programs place every surface by its coordinates in space. That suits a
camera lens, whose surfaces all sit on one straight line. A laser system is different: mirrors fold
its beam again and again, every fold needs a coordinate break, and the coordinates of each component
follow from all the folds before it. Move one mirror, and everything behind it has to be worked out
anew.

On the optical table, nobody thinks in coordinates. One says: 100 mm behind the source stands a
mirror, tilted by 22.5°; 80 mm further along the reflected beam stands the next one — a distance and
a tilt from optic to optic. OPOSSUM describes a setup the same way. The distance is set on the edge
that leads into a node, and the tilt is part of the node's alignment.

![The same setup described by absolute coordinates and along the optical axis](../images/geometry_axis_vs_coordinates.svg)

*The same setup, described twice. Top: by the absolute coordinates of each component. Bottom: by the
distance along the optical axis from one component to the next, and the tilt of the two mirrors.*

This covers most setups in a laser laboratory. Where it does not, a component can still be placed by
absolute coordinates (see [When absolute positions are needed](#when-absolute-positions-are-needed)).

## Build it like on the optical table

A setup is built from four moves:

1. **Place the source.** The first node, usually the source, is placed in space — by default at the
   origin, with its axis along z.
2. **Go along the axis.** The next node stands at the distance of the edge into it, along the current
   optical axis.
3. **Tilt the node.** The alignment of a node — a tilt, or a decenter of its anchor point — bends the
   axis. An untilted mirror sends it straight back; tilted by 22.5°, it turns the axis by 45° away
   from that, twice its tilt.
4. **Repeat.** Go on along the new axis: the next distance, the next node, the next tilt.

![Building a setup along the optical axis in four steps](../images/geometry_build_along_axis.svg)

*Four moves build the setup. Below each layout, the same stage as a graph: the distances belong to
the edges, the tilts to the nodes.*

Behind these moves stands a positioning run, which OPOSSUM makes before every analysis. From each
source it traces a single reference ray along the optical axis and places each node at the distance
of the edge into it. The reference ray obeys the same physics as every other ray: a mirror reflects
it, a decentered lens or a wedge refracts it, a grating diffracts it. That is why the setup follows
wherever the light goes.

The optical axis is only the scaffold the setup is built on. Once the components stand in place, the
analysis treats every ray alike, and none of them is the axis. Strictly speaking, there is no single
definition of an optical axis — for a component that is not rotationally symmetric it is a matter of
choice — but for most setups the axis traced this way is exactly the one the designer has in mind.

## Change one distance, the rest follows

Because every position follows from the ones before it, a change travels down the setup by itself.

![Changing one distance moves everything downstream along](../images/geometry_change_one_distance.svg)

*The distance from the source to the first mirror grows from 100 mm to 150 mm. Everything behind it
moves along, and all other values stay as they are. With absolute coordinates, four components would
have to be moved by hand.*

## The anchor point

A component is not a point: it has a size. The point it is placed by is its *anchor point*, usually
the center of the surface the light enters first, and a tilt or a decenter turns or shifts the
component around this point. The distance of the edge into a component ends there, and an absolute
position states where it stands. How the surfaces of a component are built around it is described in
[Component geometry](../reference/developers/component_geometry.md).

### Inverted components

Setting `Invert Node` on a component swaps its inputs and outputs: the light passes it from
`output_1` to `input_1`. A component with a volume — a lens, a cylindric lens, a wedge or a bored
mirror — is thereby turned around in the beam:

* Light enters it by its rear surface, so its anchor point is the center of the **rear** surface,
  with its z axis along the normal of that surface into the material.
* The distance of the edge into it ends at the rear surface, and an absolute position states where
  the rear surface stands.
* The alignment shifts and turns it about this point. A long rod thus tilts about the end the beam
  goes in.

On a wedge, the tilted rear surface then stands square to the optical axis, and the front surface is
the tilted one. A mirror, a grating, a detector or any other component with a single surface is the
same from both sides, so inverting it moves nothing.

The pass that places a component decides its anchor point. Usually that is the component's own
`Invert Node`. If an inverted [reference](../reference/nodes/reference_node.md) reaches the
component first, though, that reference places it, and the component gets the anchor point of an
inverted component, the center of its rear surface, although its own `Invert Node` is off. An
inverted lens reached first and a lens reached first through an inverted reference are the same
setup, so they stand alike, alignment included.

A pass after the one that placed a component reverses the way the light passes it without turning
or moving it. In a double pass — a lens, a mirror at 0°, an inverted reference to the lens — the
lens stays where the first pass placed it, with its anchor point and alignment.

## When absolute positions are needed

Not every setup follows a single axis. A second, independent source that joins the beam at a
combiner, or a component whose place is fixed in the laboratory, needs a position of its own. Such a
node is placed at absolute coordinates, and the distance of the edge into it is ignored. A source can
also be placed *automatically*, in front of the component it feeds, so that its beam meets that
component by construction.

Absolute positions add a second description of the setup, and the two can disagree: the axis may miss
an absolutely placed component, or two arms meeting at a combiner may not arrive at the same place.
OPOSSUM checks this. It warns where the two descriptions disagree, and it stops where the components
behind a lost axis can no longer be placed. The exact rules and the common pitfalls are listed in
[Positioning](../reference/positioning.md).

## Placement belongs to the model

The placement belongs to the model, not to an analysis: every analyzer examines the same setup. An analyzer only defines the light it sends in through the source ports — spectra, ray shapes, where the rays start and where they point. A beam it starts off the axis enters the setup off the axis instead of moving the setup with it. The `Ambient Material` of a ray tracing analyzer moves nothing either: it traces the rays through another medium than the one the setup was aligned in, to show what the same setup does there.

## Further reading

* How positions are set in the GUI: [Positioning nodes](../tutorial/usage.md#positioning-nodes).
* The exact rules of the positioning run: [Positioning](../reference/positioning.md).

*Next: with the model built and placed, [Describing light](./describing_light.md) turns to what
flows through it.*
