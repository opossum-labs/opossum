# Mirror

![Mirror icon](../images/icons/node_mirror.svg)

A thin mirror, flat or spherically curved: only the mirror surface, without a substrate. It has one
input and one output; the light its coating does not reflect leaves no output.

## Analysis

Energy
: The spectrum leaves with the share the coating of the `surface` reflects, wavelength by wavelength
  at normal incidence. The `optic shape` does not cut the light.

Ray tracing
: Rays within the `optic shape` are reflected according to the law of reflection and keep the share
  of their energy the coating reflects. An untilted mirror reflects the light straight back; turned
  by 45° about its y axis (`Yaw` in the `Alignment` section), it deflects the reflected light by 90°.
  A ray outside the
  `optic shape` is lost, whatever the analyzer's missed surface strategy, since the mirror has no
  output for it.

Ghost focus
: As in ray tracing. The light arriving at the mirror is checked against the LIDT of its `surface`,
  whatever share of it the coating reflects.

## Ports

`input_1`
: The light arriving at the mirror.

`output_1`
: The light it reflects.

## Properties

`radius of curvature`
: The radius of curvature of the mirror surface: negative for a concave (focusing) mirror, positive
  for a convex (defocusing) one, `+infinity` or `-infinity` for a flat mirror, the default. It must
  not be zero, and the surface must reach the edge of the `optic shape`: for a radius below 12.5 mm,
  reduce the optic shape first.

`optic shape`
: The extent of the mirror, a circle of 12.5 mm radius by default; `Open` and a bore are refused (see
  [Optic shape](../nodes.md#optic-shape)). A mirror with a hole for part of the beam to pass is a
  [bored mirror](bored_mirror.md).

`surface`
: Coating and laser induced damage threshold of the mirror (see [Surfaces](../nodes.md#surfaces)): a
  fully reflecting coating (`ConstantR` of 100 %) and an infinite LIDT by default. A `Separator` is
  refused.
