# Positioning

Before any analysis, OPOSSUM places every component of the model in 3D space by following the optical axis from the sources. This page lists the exact rules of that placement. The ideas behind it are explained in [Model geometry](../concepts/geometry.md); how positions are set in the GUI is shown in [Positioning nodes](../tutorial/usage.md#positioning-nodes).

## The reference ray

The reference ray of a source has the wavelength set in its source port's `alignment wavelength` property, 1054 nm by default. That wavelength matters wherever the axis depends on it — a grating diffracts it, a wedge refracts it — and each source has its own, so a pump and a signal can each be aligned at theirs. The reference ray runs through the medium the setup stands in, set as `Ambient medium` in the sidebar's `Setup` view; it is vacuum by default.

## Absolute Placement

**Behavior:**
When a component is set to `absolute`, OPOSSUM places it at the defined coordinates and skips the relative positioning calculation for that specific node.

> **Important Caveat:** When using absolute placement, the distance value specified in the connection *before* the component is **completely ignored**, and the editor does not show it.

Switching a component from `Automatic` to `Absolute` in the editor starts from where the last placement put it: its position and its anchor point (see [Inverted components](../concepts/geometry.md#inverted-components)). A component an inverted reference placed thus keeps the anchor point of an inverted component and does not move. Editing the position afterwards keeps the anchor point. Switching back to `Automatic` drops it, and the next placement gives it again. Setting `Invert Node` on the component drops it as well; the component is then anchored by its own orientation.

## Sources in Front of a Component

A `Sourceport` is placed absolutely at the origin by default. Set its `Position Strategy` to `Automatic` instead, and OPOSSUM places it in front of the component it feeds: the source's beam leaves it at the distance of the connection before that component and runs along the component's axis, the way the component sits. This needs the component to be placed by something else — another source, an absolute position or, for a reference node, the component it refers to. The source's `Alignment` then shifts and tilts it from there, so a second beam can, for example, enter a lens slightly off its axis.

The source does not have to feed that component directly. Between them may be a whole chain of components no optical axis reaches — lenses, mirrors, gratings. OPOSSUM places such a chain back to front: the last component in front of the placed one, the one before it in front of that, and the source last. Each component is placed by what it does to the optical axis: a lens passes it straight on, a tilted mirror is turned so that its reflection meets what follows it, and a grating diffracts it there at the wavelength of the source feeding the chain. The `Alignment` of such a component is part of what it does to the axis — a mirror's tilt is its alignment — and so decides where the components before it, and the source, end up. Only the source's own alignment is a deviation, as above. Once placed, the chain is traced front to back: the source's optical axis runs through it to the placed component, where the 3D view ends it.

The source stands in front of the surface its connection enters the component by, also when that pass goes against the one that placed the component. A forward reference to a lens that an inverted reference placed, for example, is fed at the lens's front face.

A source, or a chain, that cannot be placed this way is not placed at all: OPOSSUM warns in the log, and the source sends out no light. That happens if nothing the chain feeds is placed, if the component has no surface of its own where the light enters it, as a group, or if no optical axis leaves a component of the chain at the port that leads on.

A component that is placed automatically waits for the light of every source feeding it — a beam combiner, say. An automatic source, or a chain, in front of it is then held back: the combiner is placed by its other input first, and the chain is placed in front of it afterwards.

A source that an analysis defines no light for sends out none in that analysis: OPOSSUM warns, and everything else is traced and drawn as usual. What the source feeds is placed all the same, since the placement does not depend on the analysis.

## Pitfalls of Relative Positioning

While relative positioning is convenient, it can lead to geometric inconsistencies in complex setups. Below are common edge cases to watch for.

### Beam Combiners and Parallel Paths

Issues often arise when combining multiple beam paths, for example in a Mach-Zehnder interferometer setup.

![geometry5](../images/geometry_5.PNG)

**The Scenario:**

The beam splits into two arms with a 45° beam splitter. Each arm hits a mirror and should then hit a second beam splitter acting as a combiner. In this example, the lower mirror angle is set wrong on purpose to -50° instead of -45°, therefore missing the second beam splitter.

**The Conflict:**
OPOSSUM must decide where to place the Beam Combiner in 3D space. The logic is as follows:

1. **Placement:** The Beam Combiner is placed from the beam reaching its **first input** (`input_1`) — deterministically, independently of the order in which the two arms happen to be traced. Here that puts it at the end of the upper arm.
2. **Consistency check:** The axis reaching the **second input** (`input_2`) is then checked against that placement. Since the wrong mirror angle sends the lower arm off by 10°, its beam does not meet the Combiner where the upper arm placed it.

**Result:** OPOSSUM keeps the placement from `input_1` and issues a **warning**. The warning does more than flag the problem: it reports how far the second beam is off (in direction, in distance along the axis, and as a sideways miss), the connection length that would remove the along-axis error, and the exact position and direction the second arm would need at its predecessor to be consistent. Use it to correct the offending connection distance or alignment; you must verify warnings in split-path setups. As long as the second beam still passes through the combiner's `optic shape`, the axes of both arms run on through it all the same, so in the 3D view an inconsistent second arm shows as a second axis leaving the combiner beside the first. A beam that misses the combiner, as in the picture, has no axis beyond the last component it hit.

### Two Sources on One Combiner

A beam combiner can also be fed by two independent sources rather than by two arms of one split beam. Every source is placed at the global origin by default, so two sources both start at `(0, 0, 0)` — which is almost never what a real two-arm setup looks like, and the combiner's consistency check (above) will warn.

To resolve this, give the **second** source an absolute position: in the `Node Editor`, set its `Position Strategy` to `Absolute` (see [Absolute Placement](#absolute-placement)). You do not have to work out the pose by hand — the combiner's warning prints the exact start point and direction the `input_2` beam needs; enter those as the second source's absolute position and orientation. The first source stays at the origin as the anchor of the system.

Alternatively, set the second source's `Position Strategy` to `Automatic`: it is then placed in front of the combiner's `input_2`, at the distance of its connection, and its beam meets the first one by construction (see [Sources in Front of a Component](#sources-in-front-of-a-component)).

### Misaligned Absolute Components

Care must be taken when mixing absolute positioning with the optical axis logic.

![geometry6](../images/geometry_6.PNG)

**The Scenario:**

* The `Sourceport` emits along the Z-axis.
* An absolute `Lens` is placed at `(100mm, 0mm, 100mm)`—offset by 100mm in the X-direction.

**The Consequence:**
The reference ray (optical axis) travels straight from the source. Because the lens is physically located outside this path, the ray misses the lens entirely.

* The optical axis is "lost" at this point.
* The downstream components (e.g., the `Energy meter`) cannot be placed, so OPOSSUM stops the alignment with an error naming the lens. A component at the end of a path, without successors, stops nothing: the alignment goes on, and the component is framed red all the same (see [Placing While You Edit](../tutorial/usage.md#placing-while-you-edit)).
* The GUI highlights the problematic nodes: in red the node that caused the stopping of the optical axis, in amber the nodes that could not be placed anymore.

The same happens if the axis reaches a component but passes it outside its `optic shape`, e.g. a lens decentered by more than its radius or a double pass whose return path walks off. Enlarge the optic shape (see [Optic shape](./nodes.md#optic-shape)) or correct the position. If the axis misses the window of a detector, OPOSSUM only warns that the measurement may fail.

### Multi-pass and Reference Nodes

**Reference nodes** are used to represent a component that already exists elsewhere in the model (common in multi-pass amplifiers or ring cavities).

**Behavior:**

1. **Original Node:** During the positioning run, the "real" node is placed by its own input, like any other node — whatever order the nodes were added to the model in. A reference elsewhere does not move it.
2. **Reference Node:** A reference node takes the placement of the "real" node. The light reaching it passes the "real" node where that node sits; the distance of the connection into the reference is ignored, just as for an absolutely placed component, and the editor does not offer it. The editor learns which distances place something from the placement made after every change (see [Placing While You Edit](../tutorial/usage.md#placing-while-you-edit)).
3. **Forward Reference:** If the light reaches a reference node before the "real" node — the first pass of a double pass whose "real" node only comes later on the path — the reference places the "real" node, by the distance of the connection into the reference, with the surface this pass enters it by turned towards the light. That surface also becomes the node's anchor point, about which its alignment acts: an inverted reference anchors the node as an inverted component (see [Inverted components](../concepts/geometry.md#inverted-components)). The editor offers that distance, as it does for the connection from an automatic source in front of a reference (see [Sources in Front of a Component](#sources-in-front-of-a-component)). The connection into the "real" node later on the path then places nothing, and the editor does not offer its distance.

   An inverted reference cannot place a group: a group cannot be placed backwards yet. The editor refuses a connection, or an `Invert Node`, after which an inverted reference would reach a group before the group is placed, and says why. Connect the group forward first; an inverted reference behind it, as the return pass of a double pass, is fine. A model that already holds such a reference, as one loaded from a file, is not refused but stops the positioning at that reference.
4. **Twice in a Row:** A node connected directly to a reference to it, or two references to the same node connected to each other, says that the light passes the component twice in a row. That is a shorthand only an energy analysis can follow — it counts how often the light passes, as for a multi-pass amplifier. A ray needs something between the passes to turn it back, so placing such a model (ray tracing, the 3D view) says so: as an error while components after the second pass are still to be placed, as a warning when the second pass ends the setup.
5. **Groups and Hierarchy:** A reference looks for the "real" node **only in its own group and in the groups nested inside it** — it cannot see a node further out or one in a different branch. So the reference and the node it refers to must share a group, or the reference must sit in an outer group that encloses the node; a reference to a group never sits inside that group. OPOSSUM keeps to this rule: the editor refuses an edit that would break it — dragging only the reference or only its target into another group, say — and a model that breaks it can be neither saved nor analyzed. To pass a component inside a group a second time from outside, put the reference inside the group and map its port to the group; see the [Reference node](./nodes/reference_node.md) reference.
