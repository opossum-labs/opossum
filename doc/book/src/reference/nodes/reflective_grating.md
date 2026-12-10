# Reflective grating

![Reflective grating icon](../images/icons/node_grating.svg)

A thin reflective grating, without a substrate. Its lines run along the local y axis, so it diffracts
the light within the local x-z plane, into one diffraction order. The coating of its `surface` is the
diffraction efficiency: the order gets the share of the energy the coating reflects.

## Analysis

Energy
: The spectrum leaves with the share the coating of the `surface` reflects, wavelength by wavelength
  at normal incidence. The `optic shape` does not cut the light.

Ray tracing
: Each ray within the `optic shape` is diffracted by the grating equation into the order and keeps
  the share of its energy the coating reflects. A ray whose order does not propagate at the
  grating's tilt (it is evanescent) is lost at the grating. A ray outside the `optic shape` is lost,
  whatever the analyzer's missed surface strategy, since the grating has no output for it.

Ghost focus
: As in ray tracing. The light arriving at the grating is checked against the LIDT of its `surface`,
  whatever share of it the coating reflects.

## Positioning

The optical axis is diffracted like a ray, at the alignment wavelength of its source (see
[Source port](Source_port.md)); the nodes behind the grating are placed along the diffracted axis. If
the order does not propagate at that wavelength with the grating's tilt, the axis ends at the grating,
and placing the model stops with an error that names the Littrow angle to tilt the grating by, where
one exists.

## Ports

`input_1`
: The light arriving at the grating.

`output_1`
: The light it diffracts into the order.

## Properties

`line density`
: The number of lines per millimeter, 1740 by default. It must be positive and finite.

`diffraction order`
: The order the grating diffracts into, −1 by default.

`optic shape`
: The extent of the grating, a square of 25 mm × 25 mm by default. `Open` and a bore are refused (see
  [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the grating (see [Surfaces](../nodes.md#surfaces)):
  a fully reflecting coating (`ConstantR` of 100 %) and an infinite LIDT by default. Its coating sets
  the share of the energy that goes into the order; a coating that reflects nothing, such as an ideal
  antireflective one, lets no light out. A `Separator` is refused.
