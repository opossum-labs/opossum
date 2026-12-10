# Parabolic mirror

![Parabolic mirror icon](../images/icons/node_parabola.svg)

A thin parabolic mirror, on-axis or off-axis: only the mirror surface, without a substrate. It
focuses a collimated beam, or collimates the light from its focus. It has one input and one output;
the light its coating does not reflect leaves no output.

## Analysis

Energy
: The spectrum leaves with the share the coating of the `surface` reflects, wavelength by wavelength
  at normal incidence. The `optic shape` does not cut the light.

Ray tracing
: Rays within the `optic shape` are reflected at the parabola and keep the share of their energy the
  coating reflects. A ray outside the `optic shape` is lost, whatever the analyzer's missed surface
  strategy, since the mirror has no output for it.

Ghost focus
: As in ray tracing. The light arriving at the mirror is checked against the LIDT of its `surface`,
  whatever share of it the coating reflects.

## Ports

`input_1`
: The light arriving at the mirror.

`output_1`
: The light it reflects.

## Properties

`focal length`
: The focal length of the mirror, from the point where the chief ray hits it to its focus, 1 m by
  default: positive for a focusing parabola, negative for a defocusing one. It must be finite and
  not zero. For an off-axis mirror, the focal length of the parent parabola follows from it and the
  `off-axis angle`.

`off-axis angle`
: The full angle between the incoming and the reflected beam, 0° (on-axis) by default; it must lie
  between −180° and 180°. The mirror is then cut from its parent parabola off its axis, so that the
  chief ray is turned by this angle.

`collimating`
: Whether the mirror collimates the light coming from its focus (`true`) or focuses a collimated beam
  (`false`, the default).

`off-axis direction`
: The direction of the reflected beam, projected onto the local x-y plane, (1, 0) by default. It
  must be finite and not zero.

`optic shape`
: The extent of the mirror, measured across the axis of the parent parabola, around the point where
  the chief ray hits it; a circle of 12.5 mm radius by default. `Open` and a bore are refused (see
  [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the mirror (see [Surfaces](../nodes.md#surfaces)): a
  fully reflecting coating (`ConstantR` of 100 %) and an infinite LIDT by default. A `Separator` is
  refused.
