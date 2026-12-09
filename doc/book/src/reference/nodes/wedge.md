# Wedge

![Wedge icon](../images/icons/node_wedge.svg)

A plate of [material](../materials.md) with two flat faces, the rear one tilted about the local x axis
by the wedge angle; with an angle of zero, it is a plane-parallel plate. Since it encloses a volume of
material, it can amplify: a [pump scenario](../pump_scenarios.md) may assign it a gain model (see
[Amplification](../../concepts/amplification.md)).

## Analysis

Energy
: The spectrum loses at the `front surface` and at the `rear surface` what their coatings reflect,
  wavelength by wavelength at normal incidence between the ambient medium and the wedge material. In
  between, a gain model of the operating point amplifies it; a small signal gain is refused. The
  absorption of the material is not applied, and the `optic shape` does not cut the light.

Ray tracing
: The rays are refracted at the front face, travel through the material, which absorbs according to
  its absorption model and amplifies with a gain model of the operating point, and are refracted
  again at the tilted rear face. What the coating of a face reflects is split off as a ghost. A ray
  outside the `optic shape` misses the wedge and follows the analyzer's missed surface strategy: with
  `Ignore` it passes unchanged, with `Stop` it is lost.

Ghost focus
: As in ray tracing, but a ray outside the `optic shape` always passes unchanged. The light arriving
  at each face is checked against its LIDT, and what a face reflects runs back as a ghost.

## Ports

`input_1`
: The light arriving at the front face.

`output_1`
: The light leaving the rear face.

## Properties

`center thickness`
: Thickness of the wedge on its axis, 10 mm by default. It must be positive and finite.

`material`
: The material of the wedge, N-BK7 by default. Its refractive index model sets the refraction at both
  faces, and its absorption model the loss inside (see [Materials](../materials.md)).

`wedge`
: The wedge angle, the tilt of the rear face against the front face about the local x axis, 0° by
  default; it must lie between −90° and 90°.

`optic shape`
: The extent of the wedge, a circle of 12.5 mm radius by default; `Open` and a bore are refused (see
  [Optic shape](../nodes.md#optic-shape)).

`front surface`, `rear surface`
: Coating and laser induced damage threshold of each face (see [Surfaces](../nodes.md#surfaces)). By
  default an ideal antireflective coating and an infinite LIDT. A `Separator` is refused.
