# Usage

The following section describes how to use the OPOSSUM suite via the graphical user interface (GUI).

## Starting the GUI

We assume that the software has already been installed using the appropriate installer for your platform.

### Windows

On Windows, both the MSI and EXE installers create an entry in the Start Menu and a desktop icon named `Opossum_GUI`.

### Linux

On Linux, the launch method depends on the installation package type. Debian and Red Hat packages (`.deb` & `.rpm`) install an icon in the system menu. Alternatively, the OPOSSUM GUI can be launched directly from the command line:

```bash
opossum_gui
```

For the AppImage package, you can execute the file directly by double-clicking it in your file manager or running it via the command line. You may need to mark the file as executable first:

```bash
cd <path to AppImage>
chmod u+x opossum_gui_<ver>_x86_64.AppImage
./opossum_gui_<ver>_x86_64.AppImage
```

> **AppImage Runtime Requirement (FUSE 2):** AppImages require FUSE 2 at runtime. On **Debian 13** (and newer Debian/Ubuntu releases), install `libfuse2t64` (note the `t64` suffix) to avoid `dlopen(): error loading libfuse.so.2`:
>
> ```bash
> sudo apt install libfuse2t64
> ```
>
> If FUSE cannot be installed (e.g., inside restricted containers), run the AppImage with `--appimage-extract-and-run` as a fallback.

Once started, the main window will appear:

![opossum_gui empty](../images/opossum_gui_empty.PNG)

## First Steps

The top menu bar contains standard file handling options, while the window controls are located on the right. We recommend maximizing the window to ensure sufficient space on the canvas for modeling your optical system.

In this tutorial, we will model a simple Kepler telescope consisting of a source and two convex lenses.

### Adding an Optical Node and Using the Canvas

<!-- TODO: the screenshots in this section still show the pre-split menu bar (File Edit Layout Help)
     without the "Node" menu added when Add Node/Add Analyzer were split out of Edit. Recapture them
     next time the tutorial images are updated. -->

Use the `Node` menu to add either an optical node or an analyzer node. Let's start by selecting an optical node: a `Source` node, which represents the starting point of our optical system.

Once selected, the source port node appears on the canvas. You can move the node by simply clicking and dragging it. Next, add two `Lens` nodes and place them on the canvas as well.

![first step](../images/opossum_gui_first_steps_1.PNG)

The canvas itself is virtually infinite. You can pan the viewport by clicking and dragging on the background, and zoom in or out using the mouse wheel.

![second step](../images/opossum_gui_first_steps_2.PNG)

### Connecting Nodes

To form an optical network, the nodes must be connected. Click on an output port (the light green square on the right side of a node) and drag a line to the input port of another node. Connect them in this order: `Sourceport -> Lens -> Lens`. Your screen should look similar to this:

![third step](../images/opossum_gui_first_steps_3.PNG)
Each node port can only be connected to exactly one other port, i.e., a single source cannot be connected to multiple inputs simultaneously.
For example, if a light source or signal needs to be split into multiple paths, a dedicated beamsplitter node must be used.

Each connection displays a numeric value representing the spatial separation between the connected nodes (the distance along the optical axis). For a detailed discussion on element placement, please refer to the [Concepts](../concepts/concepts.md) section. For this example, set the distance between the sourceport and the first lens to **10 mm**, and the distance between the two lenses to **200 mm**.

A connection shows its distance only where the distance places something: where the node it leads into is placed by it, or where that node is not placed yet, as behind a point where the placement stops. A connection into a node placed otherwise shows none, as a distance would change nothing there: into a reference node, which usually takes the placement of the node it refers to; into a node an earlier pass placed, as the "real" node of a double pass whose reference the light reaches first; or into a node with an absolute position. A connection into a reference does show its distance when the light reaches the reference before the node it refers to, or when a source with an automatic position stands in front of it (see [Positioning → Multi-pass and Reference Nodes](../reference/positioning.md#multi-pass-and-reference-nodes)). Whether a distance places something depends on the whole model, so the editor takes the answer from the placement OPOSSUM makes after every change, with or without a 3D view (see [Placing While You Edit](#placing-while-you-edit)). The fields follow a moment after an edit; until the model you loaded has been placed, every connection shows its distance.

While you connect nodes, the graph also shows where the placement goes wrong: the node where it stops is framed red, the nodes it does not place amber, and so are the groups and tabs holding them. A node not yet connected to a source is framed amber too, until it is.

Numeric values can be entered manually, with units, and unit prefixes are supported. For example, distances can be specified from millimeters (mm) to kilometers (km), including metric system prefixes from quecto (q) to quetta (Q). The system automatically reads these prefixes and converts the values into a standard internal unit.

Setting `Invert Node` on a connected node keeps it connected if it has one input and one output, such as a lens or a mirror: the connections move to its swapped ports, each with its distance, and a port mapped to a group keeps its group port. A node with more than one input or output, such as a beam splitter, loses its connections, and the log lists them; if one of its ports is mapped to a group, remove that mapping first. The node stays selected with its `General` panel open. Undo restores the node and its connections in one step (see [Nodes → Node Properties](../reference/nodes.md#node-properties)). Inverting a reference is refused if the reference would then reach a group before the group is placed (see [Positioning → Multi-pass and Reference Nodes](../reference/positioning.md#multi-pass-and-reference-nodes)).

You can easily delete a node by selecting it and pressing the 'Delete' key on the keyboard if it was created by mistake or is no longer needed.

You can also tidy up the node arrangement using the auto-layout function: Select `Auto Layout` from the `Layout` menu or press `Ctrl + Shift + A`. The result should look like this:

![fourth step](../images/opossum_gui_first_steps_4.PNG)

Auto Layout places the analyzers at the top, unconnected nodes below them, and the connected setup at the bottom, from left to right along the light. A setup too long for the editor is broken into several lines: of all line lengths, Auto Layout takes the one that shows the whole setup at the largest zoom, then zooms to fit. A narrower or taller editor pane therefore gives more and shorter lines, and the same pane size always gives the same result. A connection that continues on the next line leaves its node to the right, runs back through the gap below its line and enters the next node from the left. The gap grows as needed, so that the connection and its distance field stay clear of the nodes. Where parallel branches, such as the two arms behind a beam splitter, are broken at the same place, their connections can share a short piece of their way.

### Configuring Nodes

Now that the optical system structure is set, we need to define the parameters for each component. For this tutorial, we will configure only the essential parameters.

Start with the first lens. Click on the node to highlight it. Its properties are displayed in the `Node Editor` panel on the left. Focus on the `Properties` section, which shows the center thickness and the radii of curvature.
Set the **Center Thickness** to **3 mm**, the **Front Radius** to **60 mm**, and check the box for a **Plane Back Surface**. Leave the refractive index at **1.5**. This configures the component as a convex-plano lens.

![fifth step](../images/opossum_gui_first_steps_5.PNG)

Repeat this step for the second lens: Set the **Center Thickness** to **3 mm**, the **Front Surface** to **Flat** (Plane), and the **Back Surface** to **-40 mm**.

### Adding an Analyzer

Although the optical setup is complete, we must define the analysis method. Select `Add Analyzer` from the `Node` menu and choose **RayTracing**. As implied, this node performs the ray tracing calculations. We will keep the default settings for this tutorial.

The analyzer also defines the light the source sends in (see [Describing light](../concepts/describing_light.md)). Select the analyzer and look at `Sources Definitions`: it holds one entry for each source port, named after it. A new analyzer gives every source a collimated beam with a single laser line at the **Default Wavelength** of the [Application Settings](../reference/configuration.md#physics--model-settings), 1053 nm unless you changed it — a monochromatic source, just what this tutorial needs. To send a broad spectrum instead, you would open `Spectral Distribution` in the source's entry and choose `Gaussian` under `Rays Spectral Distribution`.

![sixth step](../images/opossum_gui_first_steps_6.PNG)

### Adding Detector Nodes

Technically, we could start the simulation now, but we would see almost no output because we haven't specified any *Detector Nodes*.

We want to visualize the spot diagram at the end of the system and see the beam propagation path. Add the **Spot Diagram** and **Ray Propagation** detector nodes. Connect them to the end of the lens system.

Detector nodes are typically "transparent"—they have no thickness and do not alter the light passing through them. This allows you to chain multiple detectors with zero distance between them to monitor different aspects of the beam at the same location.
For now, connect the detectors and set a distance of **50 mm** between the last lens and the spot diagram, so we can see the light propagate slightly beyond the second lens.

![seventh step](../images/opossum_gui_first_steps_7.PNG)

# Positioning nodes

OPOSSUM places every node in 3D space by following the optical axis from the source: the distance of each connection says how far along the axis the next node stands. [Model geometry](../concepts/geometry.md) explains the idea, and [Positioning](../reference/positioning.md) lists the exact rules. This section shows how positions look and how they are set in the GUI.

## Along the optical axis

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

To deflect the reflected beam by 90°, the mirror must be turned by 45°. This is done in the `Node Editor` panel under the `Alignment` section: set **Pitch** (the rotation about the x axis) to **45°**, and the reflected beam runs along +y. **Yaw** (the rotation about the y axis) would send it sideways along x instead; **Roll** turns the mirror about the beam and does not deflect it.

![geometry3](../images/geometry_3.PNG)

With this setting, the components are placed as follows:

| Component | Position            |
|-----------|---------------------|
| Source    | (0mm, 0mm, 0mm)     |
| Mirror    | (0mm, 0mm, 100mm)   |
| Lens      | (0mm, 100mm, 100mm) |

## Absolute positions

Consider the following example:

![geometry4](../images/geometry_4.PNG)

In this model:

1. The `Sourceport` is at the origin `(0, 0, 0)` by default.
2. The `Lens` has the `Position Strategy` of its `Position` section set to `Absolute`, with explicit coordinates `(0mm, 0mm, 200mm)`.

The rules for such a component are listed under [Absolute Placement](../reference/positioning.md#absolute-placement).

Switching a component's `Position Strategy` to `Absolute` in the `Node Editor` starts it where the positioning placed it, so it stays where it stands and its coordinates can be edited from there. A component the positioning did not place starts at the absolute position it last had.

## Placing While You Edit

The GUI places the model again after every change, whether a 3D view is open or not, and the editor works with that placement: it decides which connection distances are offered (see [Connecting Nodes](#connecting-nodes)), and a component switched to an absolute position starts from it (see [Absolute positions](#absolute-positions)).

Where the placement goes wrong, the graph shows it:

* A node where the optical axis is lost — it misses the node, say, or a grating cannot pass it on (see [Misaligned Absolute Components](../reference/positioning.md#misaligned-absolute-components)) — gets a red frame. If nodes come after it, the positioning stops there. If nothing does, the axis just ends there and the rest of the model is placed all the same.
* The nodes it does not place — those after a stop, and any strand no source feeds — get an amber frame.
* A group holding such a node is framed as well, red if it holds a node where the axis is lost. So is the tab of every graph holding one, with a dot after its name.

Hovering a frame or a dot tells what it means; on a red one it also gives the reason. Why the positioning stops is noted in the log as well, once each time the reason changes, and so are its warnings, such as why a source with an automatic position could not be placed, once each time they change. A group changes none of this: a setup is framed, and the positioning stops, exactly as it would without the group. A model without a source port cannot be placed at all and shows no frames: it is still being built.

# Positioning nodes

OPOSSUM places every node in 3D space by following the optical axis from the source: the distance of each connection says how far along the axis the next node stands. [Model geometry](../concepts/geometry.md) explains the idea, and [Positioning](../reference/positioning.md) lists the exact rules. This section shows how positions look and how they are set in the GUI.

## Along the optical axis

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

To deflect the reflected beam by 90°, the mirror must be turned by 45°. This is done in the `Node Editor` panel under the `Alignment` section: set **Pitch** (the rotation about the x axis) to **45°**, and the reflected beam runs along +y. **Yaw** (the rotation about the y axis) would send it sideways along x instead; **Roll** turns the mirror about the beam and does not deflect it.

![geometry3](../images/geometry_3.PNG)

With this setting, the components are placed as follows:

| Component | Position            |
|-----------|---------------------|
| Source    | (0mm, 0mm, 0mm)     |
| Mirror    | (0mm, 0mm, 100mm)   |
| Lens      | (0mm, 100mm, 100mm) |

## Absolute positions

Consider the following example:

![geometry4](../images/geometry_4.PNG)

In this model:

1. The `Sourceport` is at the origin `(0, 0, 0)` by default.
2. The `Lens` has the `Position Strategy` of its `Position` section set to `Absolute`, with explicit coordinates `(0mm, 0mm, 200mm)`.

The rules for such a component are listed under [Absolute Placement](../reference/positioning.md#absolute-placement).

Switching a component's `Position Strategy` to `Absolute` in the `Node Editor` starts it where the positioning placed it, so it stays where it stands and its coordinates can be edited from there. A component the positioning did not place starts at the absolute position it last had.

## Placing While You Edit

The GUI places the model again after every change, whether a 3D view is open or not, and the editor works with that placement: it decides which connection distances are offered (see [Connecting Nodes](#connecting-nodes)), and a component switched to an absolute position starts from it (see [Absolute positions](#absolute-positions)).

Where the placement goes wrong, the graph shows it:

* A node where the optical axis is lost — it misses the node, say, or a grating cannot pass it on (see [Misaligned Absolute Components](../reference/positioning.md#misaligned-absolute-components)) — gets a red frame. If nodes come after it, the positioning stops there. If nothing does, the axis just ends there and the rest of the model is placed all the same.
* The nodes it does not place — those after a stop, and any strand no source feeds — get an amber frame.
* A group holding such a node is framed as well, red if it holds a node where the axis is lost. So is the tab of every graph holding one, with a dot after its name.

Hovering a frame or a dot tells what it means; on a red one it also gives the reason. Why the positioning stops is noted in the log as well, once each time the reason changes, and so are its warnings, such as why a source with an automatic position could not be placed, once each time they change. A group changes none of this: a setup is framed, and the positioning stops, exactly as it would without the group. A model without a source port cannot be placed at all and shows no frames: it is still being built.

### Undo and Redo

Almost every editing action in the GUI can be undone and redone:

- Press `Ctrl + Z` to undo and `Ctrl + Y` to redo, or use the corresponding entries in the `Edit` menu. The menu entries are grayed out while there is nothing to undo or redo.
- All model edits are covered: adding, deleting, moving, renaming and reconfiguring nodes and analyzers, connecting and disconnecting ports, changing connection distances, cut/copy/paste, group operations (creating groups, converting a selection to a group, dragging nodes into a group) and port mappings.
- Composite actions count as a single step: pasting several nodes, cutting a selection, or dragging a multi-node selection is reverted by one undo.
- Camera movements (panning, zooming, centering, zoom-to-fit) are undo steps of their own, so undoing a model edit never moves the camera and undoing a camera move never changes the model. A continuous scroll-zoom burst or consecutive, sperate scroll-zooms are combined into a single step.
- The history holds the last 100 steps and is cleared when a file is loaded or a new document is created. Undo and redo count as modifications, so the document is marked as unsaved afterwards.
- The reflective grating's Littrow alignment aids (reference wavelength, incident/diffracted mode) are entry helpers, not stored with the model, so they are not undoable — only the resulting alignment is.
- The RayTrace analyzer's spectral-distribution laser-line list and the Energy analyzer's laser-line list work the same way: the wavelength/intensity (or wavelength/energy) fields for the line currently being entered are not sent to the backend until "Add laser line" is pressed, so only adding or deleting a line is undoable, not the individual field edits leading up to it.
- The bore of a bored mirror's `optic shape` is edited like its edge: each field of the bore (shape, offset, rotation, tilt) is sent to the backend as soon as it is applied, on Enter or when it loses focus, and each is its own undo step. Choosing another kind of edge starts a fresh edge of that kind and keeps the bore; one undo brings back the previous edge. An edit of the edge or the bore that OPOSSUM refuses, such as a polygon that crosses itself while its corners are being entered or a bore moved beyond the edge, stays in the editor but is not sent to the backend; it is saved once it is valid again.

### Groups

Groups allow multiple nodes in an optical system to be combined into a single grouped element. The grouped nodes remain accessible individually when the group is opened, while the main system view displays the group as a simplified structure.

Groups can also contain other groups, allowing complex systems to be organized hierarchically.

#### Creating a Group

A group can be created in different ways:

`Group option from nodes`
: Select the required nodes and use the **Group** option to create a new group.

`Convert selection to group`
: Select multiple nodes by dragging the cursor over them. After the selection is made, choose **Convert to Group** to create a group from the selected nodes.

`Drag and drop`
: Additional nodes can be added to an existing group using drag and drop.

#### Connecting a Group

A group can be connected to the main optical system using input and output ports.

`Map Port to Group`
: Right-click a node inside the group and select Map Port to Group. This maps the selected input or output port to the group, making it available at the group level.

A group can have one input port and one output port. When using a beam splitter, two ports can be mapped and connected to the main optical system.

#### Working with Groups

When a group is opened, the individual nodes inside the group remain accessible and can be edited independently. In the main system view, the group is displayed as a single simplified element.

### Performing a Simulation

We are now ready to run the simulation. First, save your model by selecting `File -> Save` (saved as an `.opm` file).

Start the simulation by clicking the green **Simulate** button at the top. On the first run, you will be asked to select a report directory where the output files will be stored.

**Note:** Use a dedicated directory that does not contain other important files (like your model file), as the contents may be overwritten or deleted between simulation runs.

After selecting the directory, the simulation will start in a separate window.

![eighth step](../images/opossum_gui_first_steps_8.PNG)

Once the simulation finishes, you can close the simulation window.

### Viewing the Report

The analysis data has been written to your selected report directory. OPOSSUM generates an HTML report (e.g., `<report dir>/report_0.html`) which you can open in any web browser. It should look similar to this:

![ninth step](../images/opossum_gui_first_steps_9.png)

## Further Reading

You have now built a simple (albeit not perfectly collimated) Kepler telescope.

- Check the [Reference](../reference/reference.md) documentation for details on all available optical components, detectors, and analyzers.
- Specific tasks are described in the [How-to Guides](../howto%20guides/howto%20guide.md).
- For general background information, consult the [Concepts](../concepts/concepts.md) section.
