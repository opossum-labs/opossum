# Fluence detector

![Fluence detector icon](../images/icons/node_fluence.svg)

A fluence detector: it computes the fluence, the energy per area, of the light reaching it within its
window, and passes all light on. How the map is reconstructed from rays is explained in
[Fluence calculations](../../concepts/fluence.md), the estimators in detail in
[Fluence estimators](../fluence_estimators.md).

## Analysis

Energy
: Computes nothing: the report says that a fluence map needs rays.

Ray tracing
: Computes a map of 101 × 101 points from the hits of the rays within the `optic shape`, with its
  `fluence estimator`. Light outside it passes on unrecorded, and the log and the report warn about
  it. If the light folds over itself on the detector, as near a caustic, the log warns that the
  fluence near the fold is unreliable.

Ghost focus
: As in ray tracing, from all the light that arrives within the window.

## Report

`Fluence`
: The fluence map.

`Peak Fluence`
: The highest value of the map.

`Total energy`
: The energy of the light that hit the detector, whatever the estimator.

`Estimator`
: The `fluence estimator` used.

With `error estimates` switched on, a `Voronoi` map adds:

- `Energy in edge margins`: the share of the energy in the margins at the edges of the light, whose
  place is known only to half a ray tube.
- `Peak fluence uncertainty`: how far the peak of the fluence may lie above the peak of the map,
  estimated from the curvature of the fluence at the rays. The peak of the map never lies above that
  of the fluence, so the uncertainty points one way only. It is an estimate, not a bound (see
  [Uncertainty](../fluence_estimators.md#uncertainty), derived in
  [Fluence uncertainty](../derivations/fluence_uncertainty.md)).
- `Fluence uncertainty`: a map of the estimated size of the deviation of the fluence from the map at
  each point.
- `Energy deviation of the map`: the share by which the energy the map holds misses the energy that
  hit the detector (see [Energy](../fluence_estimators.md#energy)).

If the map cannot be computed, a `Warning` names the reason, for example rays that span no ray tubes
on a `Voronoi` detector. If the `optic shape` cut the light, a note says that it limits the
measurement.

## Ports

`input_1`
: The light arriving at the detector.

`output_1`
: The light passed on.

## Properties

`fluence estimator`
: How the map is reconstructed from the rays (see [Fluence estimators](../fluence_estimators.md)):
  - `Voronoi`, the default, follows the ray tubes the source spans.
  - `KDE` spreads the energy of each ray with a smooth kernel.
  - `Binning` spreads the energy of each ray over the four points of a grid around it.

`error estimates`
: Whether the report also tells how far the fluence may lie from a `Voronoi` map: the entries listed
  under [Report](#report), off by default. Estimating the curvature fits a surface at every ray, so
  with the switch off the detector does not compute it at all.

`optic shape`
: The window the detector records within, a square of 25 mm × 25 mm by default; a bore is refused.
  Set it to the size of the camera chip, or to `Open` to record all light. If the optical axis misses
  the window when the model is placed, a warning says that the measurement may fail (see
  [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the detector's plane (see
  [Surfaces](../nodes.md#surfaces)). By default an ideal antireflective coating and an infinite LIDT,
  so that the detector passes the light on unchanged.
