# Model Geometry

When modeling an optical system, the precise location and alignment of optical nodes in 3D space are critical. This section illustrates how OPOSSUM handles geometry.

## General Concept

In contrast to other optical design software, OPOSSUM aims for a geometry model that is simple and covers 95% of typical situations encountered in a laser laboratory, while still making the remaining 5% possible to model.

In daily practice, the relative position of optical components to one another is often more important than their absolute global coordinates. Therefore, OPOSSUM simplifies system modeling by allowing you to define the geometric distance between components along the *optical axis*.

### The Optical Axis

Many optical design tools avoid the concept of an "optical axis" because, physically, no single ray path should be treated differently from others. OPOSSUM respects this: during the actual simulation run, all rays are treated equally.

However, before the simulation begins, OPOSSUM performs a *Component Alignment* step. It is during this layout phase that the concept of an optical axis becomes extremely useful.

Strictly speaking, there is no single, stringent definition of an optical axis—especially for non-rotationally symmetric components, where it can be a matter of definition. Nevertheless, this concept works exceptionally well for most standard setups.

### Component Placement

Although relative positioning is key, every system needs a defined starting point. By default, the `Sourceport` node is placed at the global coordinate origin `(0, 0, 0)`. All subsequent nodes are placed relative to this point.

During the component alignment run, OPOSSUM traces a reference ray along the optical axis. By default, this starts at the center of the `Sourceport` and propagates (usually along the Z-axis) by the distance specified in the connection to the next node.

The reference ray of a source has the wavelength set in its source port's `alignment wavelength` property, 1054 nm by default. That wavelength matters wherever the axis depends on it — a grating diffracts it, a wedge refracts it — and each source has its own, so a pump and a signal can each be aligned at theirs. The reference ray runs through the medium the setup stands in, set as `Ambient medium` in the sidebar's `Setup` view; it is vacuum by default.

The placement belongs to the model, not to an analysis: every analyzer examines the same setup. An analyzer only defines the light it sends in through the source ports — spectra, ray shapes, where the rays start and where they point. A beam it starts off the axis enters the setup off the axis instead of moving the setup with it. The `Ambient Material` of a ray tracing analyzer moves nothing either: it traces the rays through another medium than the one the setup was aligned in, to show what the same setup does there.

Consider the following diagram:

![geometry1](../images/geometry_1.PNG)

In this example:

* The **Source port** is placed at `(0mm, 0mm, 0mm)`.
* The **Lens** is placed at `(0mm, 0mm, 100mm)`.

Crucially, the optical axis follows physical laws regarding reflection and refraction. For example, if we place a mirror in the beamline:

![geometry2](../images/geometry_2.PNG)

The situation is as follows:

1. The **Source port** is at `(0mm, 0mm, 0mm)`.
2. The **Mirror** is placed at `(0mm, 0mm, 100mm)`.

By default, a mirror node has an alignment of 0°. This means the light (and thus the optical axis) is reflected directly back towards the source. If a lens is connected after the mirror with a distance of 100 mm, it is placed along this *reflected* optical axis. Consequently, the lens would land back at `(0mm, 0mm, 0mm)`, facing the opposite direction.

To model a 90° beam deflection, the mirror must be rotated. This is done in the `Node Editor` panel under the `Alignment` section. For a 90° turn, set the **Roll Angle** (rotation around the X-axis) to **45°**.

![geometry3](../images/geometry_3.PNG)

With this setting, the components are placed as follows:

| Component | Position            |
|-----------|---------------------|
| Source    | (0mm, 0mm, 0mm)     |
| Mirror    | (0mm, 0mm, 100mm)   |
| Lens      | (0mm, 100mm, 100mm) |

### Anchor point

We have just discussed how a component is placed at a certain position. This description is actually a bit unprecise since an optical component is not a point-like object but has a finite size. Hence we clarify here that each optical component has an *anchor point*, which is normally the center of the surface the light enters it by. The distance of the connection before the component ends at this point, and an absolute position states where it stands. In the above mentioned `Alignment` setting the component is turned around this point. Furthermore, a component can be shifted (e.g. for modeling a shifted lens) along all axes. How a component's surfaces are built around its anchor point is described in [Component geometry](./background/component_geometry.md).

### Inverted Components

Setting `Invert Node` on a component swaps its inputs and outputs: the light passes it from `output_1` to `input_1`. A component with a volume (a lens, a cylindric lens, a wedge or a bored mirror) is thereby turned around in the beam:

* Light enters it by its rear surface, so its anchor point is the center of the **rear** surface, with the z axis pointing along the normal of that surface into the material.
* The distance of the connection before it ends at the rear surface, and an absolute position states where the rear surface stands.
* The `Alignment` shifts and turns it about this point. A long rod thus tilts about the end the beam goes in.

On a wedge, the tilted rear surface then stands square to the optical axis, and the front surface is the tilted one. A mirror, a grating, a detector and any other component with a single surface is the same from both sides, so inverting it moves nothing.

Only the component's own `Invert Node` changes its anchor point. An inverted [reference](../reference/nodes/reference_node.md) or [group](../reference/nodes/node_group.md) reverses the way the light passes a component that is already placed, without turning or moving it. In a double pass — a lens, a mirror at 0°, an inverted reference to the lens — the lens stays where the first pass placed it, with its anchor point and alignment.

### Absolute Placement

While OPOSSUM primarily uses relative positioning, certain scenarios require placing a component at a specific coordinate in the global system. This is achieved using the `Position` property of an optical node.

Consider the following example:

![geometry4](../images/geometry_4.PNG)

In this model:

1. The `Sourceport` is at the origin `(0, 0, 0)` by default.
2. The `Lens` has its `Position` property set to `absolute` with explicit coordinates `(0mm, 0mm, 200mm)`.

**Behavior:**
When a component is set to `absolute`, OPOSSUM places it at the defined coordinates and skips the relative positioning calculation for that specific node.

> **Important Caveat:** When using absolute placement, the distance value specified in the connection *before* the component is **completely ignored**.

Switching a component's `Position` to `absolute` in the `Node Editor` starts it where the positioning placed it, so it stays where it stands and its coordinates can be edited from there. A component the positioning did not place starts at the absolute position it last had.

### Sources in Front of a Component

A `Sourceport` is placed absolutely at the origin by default. Set its `Position` property to `automatic` instead, and OPOSSUM places it in front of the component it feeds: the source's beam leaves it at the distance of the connection before that component and runs along the component's axis, the way the component sits. This needs the component to be placed by something else — another source, an absolute position or, for a reference node, the component it refers to. The source's `Alignment` then shifts and tilts it from there, so a second beam can, for example, enter a lens slightly off its axis.

The source does not have to feed that component directly. Between them may be a whole chain of components no optical axis reaches — lenses, mirrors, gratings. OPOSSUM places such a chain back to front: the last component in front of the placed one, the one before it in front of that, and the source last. Each component is placed by what it does to the optical axis: a lens passes it straight on, a tilted mirror is turned so that its reflection meets what follows it, and a grating diffracts it there at the wavelength of the source feeding the chain. The `Alignment` of such a component is part of what it does to the axis — a mirror's tilt is its alignment — and so decides where the components before it, and the source, end up. Only the source's own alignment is a deviation, as above. Once placed, the chain is traced front to back: the source's optical axis runs through it to the placed component, where the 3D view ends it.

A source, or a chain, that cannot be placed this way is not placed at all: OPOSSUM warns, and the source sends out no light. That happens if nothing the chain feeds is placed, if the light would pass the component against the way it is placed (an inverted reference to a component that is not inverted, or the other way around), if the component has no surface of its own where the light enters it, as a group, or if no optical axis leaves a component of the chain at the port that leads on.

A component that is placed automatically waits for the light of every source feeding it — a beam combiner, say. An automatic source, or a chain, in front of it is then held back: the combiner is placed by its other input first, and the chain is placed in front of it afterwards.

A source that an analysis defines no light for sends out none in that analysis: OPOSSUM warns, and everything else is traced and drawn as usual. What the source feeds is placed all the same, since the placement does not depend on the analysis.

### Placing While You Edit

The GUI places the model again after every change, whether a 3D view is open or not, and the editor works with that placement: it decides which connection distances are offered (see [Connecting Nodes](../tutorial/usage.md#connecting-nodes)), and a component switched to an absolute position starts from it (see [Absolute Placement](#absolute-placement)).

Where the placement goes wrong, the graph shows it:

* A node where the optical axis is lost — it misses the node, say, or a grating cannot pass it on (see [Misaligned Absolute Components](#misaligned-absolute-components)) — gets a red frame. If nodes come after it, the positioning stops there. If nothing does, the axis just ends there and the rest of the model is placed all the same.
* The nodes it does not place — those after a stop, and any strand no source feeds — get an amber frame.
* A group holding such a node is framed as well, red if it holds a node where the axis is lost. So is the tab of every graph holding one, with a dot after its name.

Hovering a frame or a dot tells what it means; on a red one it also gives the reason. Why the positioning stops is noted in the log as well, once each time the reason changes. A group changes none of this: a setup is framed, and the positioning stops, exactly as it would without the group. A model without a source port cannot be placed at all and shows no frames: it is still being built.

## Pitfalls of Relative Positioning

While relative positioning is convenient, it can lead to geometric inconsistencies in complex setups. Below are common edge cases to watch for.

### Beam Combiners and Parallel Paths

Issues often arise when combining parallel beam paths of unequal lengths, such as in a Mach-Zehnder interferometer setup.

![geometry5](../images/geometry_5.PNG)

**The Scenario:**

* The beam splits into two arms.
* **Arm 1 (Straight):** Total distance to the combiner is **100 mm**.
* **Arm 2 (Lower):** Due to the additional component, the total distance is **200 mm**.

**The Conflict:**
OPOSSUM must decide where to place the Beam Combiner in 3D space. The logic is as follows:

1. **Placement:** The Beam Combiner is placed from the beam reaching its **first input** (`input_1`) — deterministically, independently of the order in which the two arms happen to be traced. Here that puts it at the end of the 100 mm Arm 1.
2. **Consistency check:** The axis reaching the **second input** (`input_2`) is then checked against that placement. Since Arm 2 is 200 mm long, its beam does not meet the Combiner where Arm 1 placed it.

**Result:** OPOSSUM keeps the placement from `input_1` and issues a **warning**. The warning does more than flag the problem: it reports how far the second beam is off (in direction, in distance along the axis, and as a sideways miss), the connection length that would remove the along-axis error, and the exact position and direction the second arm would need at its predecessor to be consistent. Use it to correct the offending connection distance or alignment; you must verify warnings in split-path setups. The axes of both arms run on through the combiner all the same, so in the 3D view an inconsistent second arm shows as a second axis leaving the combiner beside the first.

### Two Sources on One Combiner

A beam combiner can also be fed by two independent sources rather than by two arms of one split beam. Every source is placed at the global origin by default, so two sources both start at `(0, 0, 0)` — which is almost never what a real two-arm setup looks like, and the combiner's consistency check (above) will warn.

To resolve this, give the **second** source an absolute position: in the `Node Editor`, set its `Position` property to `absolute` (see [Absolute Placement](#absolute-placement)). You do not have to work out the pose by hand — the combiner's warning prints the exact start point and direction the `input_2` beam needs; enter those as the second source's absolute position and orientation. The first source stays at the origin as the anchor of the system.

Alternatively, set the second source's `Position` to `automatic`: it is then placed in front of the combiner's `input_2`, at the distance of its connection, and its beam meets the first one by construction (see [Sources in Front of a Component](#sources-in-front-of-a-component)).

### Misaligned Absolute Components

Care must be taken when mixing absolute positioning with the optical axis logic.

![geometry6](../images/geometry_6.PNG)

**The Scenario:**

* The `Sourceport` emits along the Z-axis.
* An absolute `Lens` is placed at `(0mm, 100mm, 100mm)`—offset by 100mm in the Y-direction.

**The Consequence:**
The reference ray (optical axis) travels straight from the source. Because the lens is physically located outside this path, the ray misses the lens entirely.

* The optical axis is "lost" at this point.
* The downstream components (e.g., the `Energy meter`) cannot be placed, so OPOSSUM stops the alignment with an error naming the lens. A component at the end of a path, without successors, stops nothing: the alignment goes on, and the component is framed red all the same (see [Placing While You Edit](#placing-while-you-edit)).

The same happens if the axis reaches a component but passes it outside its `optic shape`, e.g. a lens decentered by more than its radius or a double pass whose return path walks off. Enlarge the optic shape (see [Optic shape](../reference/nodes.md#optic-shape)) or correct the position. If the axis misses the window of a detector, OPOSSUM only warns that the measurement may fail.

### Multi-pass and Reference Nodes

**Reference nodes** are used to represent a component that already exists elsewhere in the model (common in multi-pass amplifiers or ring cavities).

**Behavior:**

1. **Original Node:** During the positioning run, the "real" node is placed by its own input, like any other node — whatever order the nodes were added to the model in. A reference elsewhere does not move it.
2. **Reference Node:** A reference node takes the placement of the "real" node. The light reaching it passes the "real" node where that node sits; the distance of the connection into the reference is ignored, just as for an absolutely placed component, and the editor does not offer it. The editor learns which distances place something from the placement made after every change (see [Placing While You Edit](#placing-while-you-edit)).
3. **Forward Reference:** If the light reaches a reference node before the "real" node — the first pass of a double pass whose "real" node only comes later on the path — the reference places the "real" node, by the distance of the connection into the reference, with the surface this pass enters it by turned towards the light. The editor offers that distance, as it does for the connection from an automatic source in front of a reference (see [Sources in Front of a Component](#sources-in-front-of-a-component)).
4. **Twice in a Row:** A node connected directly to a reference to it, or two references to the same node connected to each other, says that the light passes the component twice in a row. That is a shorthand only an energy analysis can follow — it counts how often the light passes, as for a multi-pass amplifier. A ray needs something between the passes to turn it back, so placing such a model (ray tracing, the 3D view) says so: as an error while components after the second pass are still to be placed, as a warning when the second pass ends the setup.
5. **Groups and Hierarchy:** A reference looks for the "real" node **only in its own group and in the groups nested inside it** — it cannot see a node further out or one in a different branch. So the reference and the node it refers to must share a group, or the reference must sit in an outer group that encloses the node; a reference to a group never sits inside that group. OPOSSUM keeps to this rule: the editor refuses an edit that would break it — dragging only the reference or only its target into another group, say — and a model that breaks it can be neither saved nor analyzed. To pass a component inside a group a second time from outside, put the reference inside the group and map its port to the group; see the [Reference node](../reference/nodes/reference_node.md) reference.
