# Source port

![Source port icon](../images/icons/node_source.svg)

A source port marks where light enters the model. Which light enters there is not set at the source
port but in each analyzer, so the same model can be analyzed with different light (see
[Describing light](../../concepts/describing_light.md)). Where the setup stands, on the other hand,
follows from the source ports: the components are placed along the optical axis that starts there
(see [Model geometry](../../concepts/geometry.md)). A source port is no optical component.

## Analysis

Energy
: Sends out the spectrum the analyzer defines for this source. If the analyzer defines no light for
  it, the source sends out none, and the log says so.

Ray tracing
: Sends out the rays the analyzer defines for this source, starting at the source port. If the
  analyzer defines no light for it, the source sends out none, and the log says so.

Ghost focus
: Sends out the rays of the analyzer in the first pass. Light running back to the source ends on its
  plane, so the plots show its way up to the source. The source port sends back no ghosts and is not
  checked against a damage threshold.

## Positioning

A source port is placed absolutely, at the origin, by default (`Position Strategy` `Absolute`). With
`Automatic`, it stands in front of the component it feeds (see
[Positioning → Sources in Front of a Component](../positioning.md#sources-in-front-of-a-component)).
A beam that an analyzer starts off the axis enters the setup off the axis; it does not move the setup.

## Ports

`output_1`
: The light the analyzer defines for this source.

## Properties

`alignment wavelength`
: The wavelength of the optical axis this source places the setup with, 1054 nm by default; it must
  be positive and finite. It decides where a grating or a wedge sends the axis, and with it where the
  components after them stand. Each source has its own, so a pump and a signal can each be aligned at
  theirs. Changing it moves the setup; the light an analysis sends in is not changed by it (see
  [Positioning → The reference ray](../positioning.md#the-reference-ray)).

`surface`
: Present as on every node with a surface, but without effect: the source port neither reflects nor
  is checked against a damage threshold.

The light itself — ray type, position, energy and spectral distribution — is set in each analyzer
(see [Analyzers](../analyzers.md) and [Source distributions](../source_distributions.md)).
