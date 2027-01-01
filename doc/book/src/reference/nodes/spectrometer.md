# Spectrometer

![Spectrometer icon](../images/icons/node_spectrometer.svg)

An ideal spectrometer: it records the spectrum of the light reaching it within its window and passes
all light on (see [What is measured?](../../concepts/measuring.md)).

## Analysis

Energy
: Records the spectrum.

Ray tracing
: Records the spectrum of the rays within the `optic shape`, built from their wavelengths and
  energies. Light outside it passes on unrecorded, and the log and the report warn about it.

Ghost focus
: As in ray tracing, from the main beam and all ghosts that arrive together.

In ray tracing and ghost focus, the spectrum has a bar for each wavelength that arrives. The bar
begins at that wavelength, and its area is the energy that arrives there. Its width depends on the
[spectral distribution](../source_distributions/spectral_distributions.md) of the source:

- **Continuous spectrum**: the bar reaches up to the next sample, so its height is the energy per
  wavelength, however many rays carry it. Only more samples (`#Points`) show more detail. Samples
  that do not arrive leave a gap.
- **Laser lines**: a line has no width of its own, so its bar is always 0.2 nm wide. Its height can
  be compared with that of other lines, but not with that of a continuous spectrum.

Where the light of several sources overlaps, it adds up.

The spectrometer tells the two apart by the wavelengths that arrive from a source. At least three at
equal steps of frequency count as a continuous spectrum, which is sampled that way (see
[How it is sampled](../source_distributions/spectral_distributions.md#how-it-is-sampled)). Two cases
therefore look different from what they are:

- Three or more laser lines of one source at exactly equal steps, such as 1050 nm, 525 nm and
  350 nm, get bars that reach up to the next line.
- If only one or two samples of a continuous spectrum arrive, they look like laser lines.

## Report

`Spectrum`
: The recorded spectrum. [Analysis](#analysis) explains its bars.

`Model`
: The `spectrometer type`.

If the `optic shape` cut the light, a note says that it limits the measurement.

## Ports

`input_1`
: The light arriving at the spectrometer.

`output_1`
: The light passed on.

## Properties

`spectrometer type`
: The kind of spectrometer, an ideal one by default, or an Ocean Optics HR2000. It only labels the
  report; both record the same.

`optic shape`
: The window the spectrometer records within, a square of 25 mm × 25 mm by default; a bore is
  refused. Set it to the size of the entrance, or to `Open` to record all light. If the optical axis
  misses the window when the model is placed, a warning says that the measurement may fail (see
  [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the spectrometer's plane (see
  [Surfaces](../nodes.md#surfaces)). By default an ideal antireflective coating and an infinite LIDT,
  so that the spectrometer passes the light on unchanged.
