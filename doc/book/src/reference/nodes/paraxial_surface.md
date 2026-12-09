# Paraxial surface

![Paraxial surface icon](../images/icons/node_paraxial.svg)

An ideal thin lens: a flat surface that deflects each ray as a lens of the given focal length would,
free of aberrations and achromatic. A collimated beam is focused to a single point.

## Analysis

Energy
: Passes the spectrum on unchanged.

Ray tracing
: At a ray within the `optic shape`, the coating of the `surface` first splits off what it reflects;
  the transmitted part is then deflected as by an ideal lens. A ray outside the `optic shape`
  follows the analyzer's missed surface strategy: with `Ignore` it passes undeflected, with `Stop` it
  is lost.

Ghost focus
: As in ray tracing, but a ray outside the `optic shape` always passes undeflected. The light arriving
  at the surface is checked against its LIDT, and what its coating reflects runs back as a ghost.

## Ports

`input_1`
: The light arriving at the surface.

`output_1`
: The light that passed it.

## Properties

`focal length`
: The focal length of the ideal lens, 10 mm by default: positive for a focusing lens, negative for a
  defocusing one. It must be finite and not zero.

`optic shape`
: The extent of the lens, a circle of 12.5 mm radius by default; a bore is refused. As an
  idealization, the paraxial surface may also be unbounded (`Open`): it then deflects every ray,
  however far off the axis (see [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the surface (see [Surfaces](../nodes.md#surfaces)). By
  default an ideal antireflective coating and an infinite LIDT. A `Separator` is refused.
