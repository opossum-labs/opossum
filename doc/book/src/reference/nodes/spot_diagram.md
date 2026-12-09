# Spot diagram

![Spot diagram icon](../images/icons/node_spotdiagram.svg)

A spot diagram: it shows where the rays reaching it within its window hit its plane, and passes all
light on (see [What is measured?](../../concepts/measuring.md)).

## Analysis

Energy
: Shows nothing: the report says that a spot diagram needs rays.

Ray tracing
: Records the hits of the rays within the `optic shape`, in the coordinates of its plane. Light
  outside it passes on unrecorded, and the log and the report warn about it.

Ghost focus
: Shows nothing; its report stays empty.

## Report

`Spot diagram`
: The hits in the plane of the detector, by wavelength. If none can be drawn, for example because
  all rays missed the window, a note says so.

`centroid x`, `centroid y`
: The energy-weighted center of the hits.

`geo beam radius`
: The geometric beam radius.

`rms beam radius`
: The energy-weighted rms beam radius.

If the `optic shape` cut the light, a note says that it limits the measurement.

## Ports

`input_1`
: The light arriving at the spot diagram.

`output_1`
: The light passed on.

## Properties

`plot aperture`
: Whether the plot outlines the recording window (`optic shape`, unless it is `Open`), `false` by
  default.

`optic shape`
: The window the spot diagram records within, a square of 25 mm × 25 mm by default; a bore is
  refused. Set it to the size of the camera chip, or to `Open` to record all light. If the optical
  axis misses the window when the model is placed, a warning says that the measurement may fail
  (see [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the detector's plane (see
  [Surfaces](../nodes.md#surfaces)). By default an ideal antireflective coating and an infinite LIDT,
  so that the spot diagram passes the light on unchanged.
