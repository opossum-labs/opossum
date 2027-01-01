# Ideal filter

![Ideal filter icon](../images/icons/node_filter.svg)

An ideal filter: a thin plane without material that attenuates the light passing it, by a constant
factor or wavelength by wavelength. It changes only the energy of the light, not the direction of the
rays.

## Analysis

Energy
: The spectrum is attenuated by the filter. The coating of the `surface` and the `optic shape` play no
  part.

Ray tracing
: At a ray within the `optic shape`, the coating of the `surface` first splits off what it reflects;
  the filter then attenuates the transmitted part. A ray outside the `optic shape` follows the
  analyzer's missed surface strategy: with `Ignore` it passes unfiltered, with `Stop` it is lost.

Ghost focus
: As in ray tracing, but a ray outside the `optic shape` always passes unfiltered. The light arriving
  at the plane is checked against the LIDT of its `surface`, and what its coating reflects runs back
  as a ghost.

## Ports

`input_1`
: The light arriving at the filter.

`output_1`
: The light that passed it.

## Properties

`filter type builder`
: The transmission of the filter, shown in the `Node Editor` as *Filter type definition*:
  - `Constant`: one transmission between 0 (absorbs all light) and 1 (fully transparent) for all
    wavelengths, 1 by default.
  - `Spectral filter`: a transmission that depends on the wavelength: a band filter (band pass or
    notch), an edge filter (long pass or short pass), or one read from a file. It is known only from
    `Start λ` to `End λ`, by default 1000 nm to 1100 nm for a band filter and 900 nm to 1100 nm for
    an edge filter, or over the wavelengths in the file. Light outside this range stops the analysis
    with an error, so the range has to cover all light that meets the filter. In an energy analysis,
    that includes even the noise of a measured spectrum.

`optic shape`
: The extent of the filter, a circle of 12.5 mm radius by default; `Open` and a bore are refused (see
  [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the plane (see [Surfaces](../nodes.md#surfaces)). By
  default an ideal antireflective coating and an infinite LIDT, so that only the filter acts on the
  light. A `Separator` is refused.
