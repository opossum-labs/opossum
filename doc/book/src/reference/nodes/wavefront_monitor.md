# Wavefront monitor

![Wavefront monitor icon](../images/icons/node_unknown.svg)

A wavefront monitor: it measures the wavefront of the light reaching it within its window, as the
deviation from a flat wavefront across its plane, and passes all light on. What a wavefront is and
why it matters is explained in [What is measured?](../../concepts/measuring.md#the-wavefront).

## Analysis

Energy
: Measures nothing: the report says that a wavefront needs rays.

Ray tracing
: Takes the rays within the `optic shape` at one wavelength, the one closest to the center wavelength
  of the light, and compares the optical path lengths they collected on their way with that of the
  ray closest to the optical axis, in units of that wavelength. Light outside the window passes on
  unrecorded, and the log and the report warn about it.

Ghost focus
: Measures nothing; its report stays empty.

## Report

`Wavefront Map at … nm`
: The map of the wavefront, relative to the ray closest to the optical axis, in units of the
  wavelength.

`Wavefront PtV`
: The peak-to-valley value: the difference between the highest and the lowest value of the map.

`Wavefront RMS`
: The root mean square of the map.

`Estimated Strehl Ratio`
: An estimate of the Strehl ratio computed from `Wavefront RMS` using the Mahajan approximation
  $S \approx \exp\!\left(-(2\pi \cdot \sigma_{\text{RMS}})^2\right)$. This approximation is only
  reliable above `0.6`; if the estimate falls below `0.6`, the report adds a warning note that it
  should be treated as a rough estimate only.

`Note`
: With `remove tilt` switched on, that a tilt was subtracted.

`… Decomposition at … nm`
: With `decompose zernike` switched on, the decomposition of the map into Zernike polynomials.

If the wavefront cannot be computed, a `Warning` says so; this can happen with the monitor at zero
distance from a source, or with several wavelengths in a setup of paraxial surfaces only. If the
`optic shape` cut the light, a note says that it limits the measurement.

## Ports

`input_1`
: The light arriving at the monitor.

`output_1`
: The light passed on.

## Properties

`remove tilt`
: Whether a tilt is subtracted from the map, `false` by default. A beam that merely arrives at an
  angle shows a linear tilt that is no aberration; switched on, the monitor fits a plane to the map
  and subtracts it, if the map has at least three points.

`optic shape`
: The window the monitor records within, a square of 25 mm × 25 mm by default; a bore is refused. Set
  it to the size of the sensor, or to `Open` to record all light. If the optical axis misses the
  window when the model is placed, a warning says that the measurement may fail (see
  [Optic shape](../nodes.md#optic-shape)).

`decompose zernike`
: Whether the report also decomposes the map into Zernike polynomials, `false` by default.

`zernike max order`
: The highest radial order of the decomposition, 4 by default, which gives 15 modes up to spherical
  aberration.

`surface`
: Coating and laser induced damage threshold of the monitor's plane (see
  [Surfaces](../nodes.md#surfaces)). By default an ideal antireflective coating and an infinite LIDT,
  so that the monitor passes the light on unchanged.
