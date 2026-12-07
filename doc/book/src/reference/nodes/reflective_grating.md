# Reflective grating

![Grating icon](../images/icons/node_grating.svg)

## Analysis

The grating sends the light into one diffraction order, with the share of the energy the coating of its `surface`
reflects: the coating is the diffraction efficiency. For ray tracing, each ray is diffracted by the grating equation; a
ray whose order does not propagate at the grating's tilt (evanescent) is stopped at the grating. For energy analysis,
the spectrum is reflected by the coating, wavelength by wavelength at normal incidence. In a ghost focus analysis, the
fluence of the light arriving at the grating is weighed against the LIDT of its `surface`, as on every other surface.

## Ports

`input_1`
: Input port.

`output_1`
: Light ouput. This port represents the light which has being reflected on the grating.

## Properties

`line density`
: The density (lines per length) of the regular structure on the grating.

`diffraction order`
: The diffraction order delivered a output port `output_1`.

`optic shape`
: Transversal extent of the grating. It decides which rays are diffracted: a ray outside of it is lost in every analysis (see [Optic shape](../nodes.md#optic-shape)). Defaults to a square of 25 mm × 25 mm. `Open` is refused.

`surface`
: Coating and laser induced damage threshold of the grating (see [Surfaces](../nodes.md#surfaces)). Its coating sets the share of the energy that goes into the diffraction order; a fully reflecting coating (`ConstantR` of 100 %) by default. A grating saved before this default may carry an ideal antireflective coating (`IdealAR`) and then lets no light out: give it a reflecting coating.
