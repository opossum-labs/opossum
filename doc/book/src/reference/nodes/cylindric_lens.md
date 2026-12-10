# Cylindric lens

![Cylindric lens icon](../images/icons/node_cylindric_lens.svg)

A lens with cylindrical (or flat) front and rear faces, made of a [material](../materials.md): it
focuses only across its cylinder axes. The cylinder axes run along the local y axis; to orient them
otherwise, turn the lens about its z axis (`Roll` in the `Alignment` section). Since the lens encloses
a volume of material, it can amplify: a [pump scenario](../pump_scenarios.md) may assign it a gain
model (see [Amplification](../../concepts/amplification.md)).

## Analysis

Energy
: The spectrum loses at the `front surface` and at the `rear surface` what their coatings reflect,
  wavelength by wavelength at normal incidence between the ambient medium and the lens material. In
  between, a gain model of the operating point amplifies it; a small signal gain is refused. The
  absorption of the material is not applied, and the `optic shape` does not cut the light.

Ray tracing
: The rays are refracted at the front face, travel through the material, which absorbs according to
  its absorption model and amplifies with a gain model of the operating point, and are refracted
  again at the rear face. What the coating of a face reflects is split off as a ghost. A ray outside
  the `optic shape` misses the lens and follows the analyzer's missed surface strategy: with `Ignore`
  it passes unchanged, with `Stop` it is lost.

Ghost focus
: As in ray tracing, but a ray outside the `optic shape` always passes unchanged. The light arriving
  at each face is checked against its LIDT, and what a face reflects runs back as a ghost.

## Ports

`input_1`
: The light arriving at the front face.

`output_1`
: The light leaving the rear face.

## Properties

`front radius of curvature`
: Radius of curvature of the front face, 500 mm by default: positive for a convex (focusing) face,
  negative for a concave (defocusing) one, `+infinity` or `-infinity` for a flat face. It must not be
  zero.

`rear radius of curvature`
: Radius of curvature of the rear face, −500 mm by default: negative for a convex (focusing) face,
  positive for a concave (defocusing) one, `+infinity` or `-infinity` for a flat face. It must not be
  zero.

`center thickness`
: Thickness of the lens on its axis, 10 mm by default. It must be positive and finite.

`material`
: The material of the lens, N-BK7 by default. Its refractive index model — a constant value or a
  dispersion formula such as Sellmeier or Schott — sets the refraction at both faces, and its
  absorption model the loss inside (see [Materials](../materials.md)).

`optic shape`
: The extent of the lens, by default a rectangle 20 mm across the cylinder axes (x) and 30 mm along
  them (y); `Open` and a bore are refused. Both radii of curvature must be at least as large as the
  distance of the farthest point of its edge from the axis, about 18 mm for the default (see
  [Optic shape](../nodes.md#optic-shape)).

`front surface`, `rear surface`
: Coating and laser induced damage threshold of each face (see [Surfaces](../nodes.md#surfaces)). By
  default an ideal antireflective coating and an infinite LIDT. A `Separator` is refused.
