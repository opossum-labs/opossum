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

## Report

`Spectrum`
: The recorded spectrum.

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
