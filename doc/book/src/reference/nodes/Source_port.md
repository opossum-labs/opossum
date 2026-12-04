# Source_port

![Source_port logo](../images/icons/node_source.svg)

## Analysis

The Source Port marks where light enters the optical system. What light enters there is not defined by the Source Port itself but by each Analyzer; where the setup stands is defined by the Source Port alone.

The Source Port is no optical component. In a ghost focus analysis, light running back to it ends on its plane, so the plot shows its way up to the source; the Source Port sends back no ghosts and is not checked against a damage threshold.

## Ports

`input_1`
: Input port. This port is not used by the Source Port.

`output_1`
: Light output. This port delivers the light data defined by the associated Analyzer.


## Properties

`alignment wavelength`
: The wavelength of the optical axis this source places the setup with, 1054 nm by default. It decides where a grating or a wedge sends the axis, and with it where the components after them stand. Each source has its own, so a pump and a signal can each be aligned at theirs. Changing it moves the setup; the light an analysis sends in is not changed by it. See [Geometry → Component Placement](../../concepts/geometry.md#component-placement).

Like every node, the Source Port has a `Position`: absolute at the origin by default, or automatic, in front of the component it feeds (see [Geometry → Sources in Front of a Component](../../concepts/geometry.md#sources-in-front-of-a-component)).

The following source parameters are configured in the associated Analyzer:

`ray type`
: Ray type, which can be Collimated, Point, or Image.

`ray tracing`
: Ray tracing properties, including position, spectral, and energy distributions.

`ghost focus analyzer`
: A similar set of source configuration options are available in the Ghost Focus Analyzer, providing a consistent workflow across analyzers.


If multiple Source Ports are used in the same optical setup, each Source Port can be assigned a unique name, allowing different Analyzers to reference different source definitions.

The Source Port separates the source definition from the optical model by storing all source configuration in the associated Analyzer. This allows the same optical system to be evaluated with different source configurations without modifying the optical model. Every Analyzer examines the same setup: the light it defines does not move any component.

For example, the same optical setup can be used with:

* A Ray Tracing Analyzer using one set of source parameters.
* An Energy Analyzer using a different source configuration.
* Multiple Source Ports to evaluate different source images or optical paths simultaneously.
* A Wavefront Analyzer using the same optical configuration without modifying the model.

Because the source definition is managed by the Analyzer, the optical system only needs to be created once. Different Analyzers can apply their own source configurations to the same optical setup without duplicating or rebuilding the optical model.
