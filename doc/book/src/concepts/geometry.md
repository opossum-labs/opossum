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

The placement belongs to the model, not to an analysis: every analyzer examines the same setup. An analyzer only defines the light it sends in through the source ports — spectra, ray shapes, where the rays start and where they point. A beam it starts off the axis enters the setup off the axis instead of moving the setup with it. The `Ambient Material` of a ray tracing analyzer moves nothing either: it traces the rays through another medium than the one the setup was aligned in, to show what the same setup does there.

### Anchor point

We have just discussed how a component is placed at a certain position. This description is actually a bit unprecise since an optical component is not a point-like object but has a finite size. Hence we clarify here that each optical component has an *anchor point* which is normally the center of the incoming surface. This is described in the [reference](../reference/reference.md) section for each particular node type. A component turned by its `Alignment` is turned around this point. Furthermore, a component can be shifted (e.g. for modeling a shifted lens) along all axes. How a component's surfaces are built around its anchor point is described in [Component geometry](../reference/developers/component_geometry.md).

### Absolute Placement

While OPOSSUM primarily uses relative positioning, certain scenarios require placing a component at a specific coordinate in the global system. This is achieved using the `Position` property of an optical node.

The rules for such a component are listed under [Absolute Placement](../reference/positioning.md#absolute-placement), and how to set an absolute position in the GUI is shown under [Absolute positions](../tutorial/usage.md#absolute-positions).

## Further details

How positions are set in the GUI is shown in [Positioning nodes](../tutorial/usage.md#positioning-nodes). The exact rules — the wavelength and medium of the reference ray, sources placed in front of a component, and the pitfalls of relative positioning in setups with parallel paths, several sources or several passes through one component — are listed in [Positioning](../reference/positioning.md).
