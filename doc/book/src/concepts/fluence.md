# Fluence Calculations

Fluence is the energy light deposits per area of a surface, in J/cm². It decides whether a surface is
damaged, and it is what a fluence detector and a ghost focus analysis compute. A ray trace, however,
carries the light as a finite number of rays, and a ray has no area (see
[What is measured?](./measuring.md#fluence-has-to-be-reconstructed)). The fluence therefore has to be
reconstructed from where the rays land and how much energy they carry. This chapter explains the
three ways OPOSSUM does that and how far the result can be trusted; the exact rules are in
[Fluence estimators](../reference/fluence_estimators.md).

## Why Reconstruction is Needed

The simplest way is to divide the surface into cells and add up the energy of the rays in each. The
result then depends on the cells: coarse cells average the light over large areas and flatten a
peak, while fine cells catch too few rays and turn the map into noise. Every method has to balance
resolution against noise. OPOSSUM offers three, the *fluence estimators*, which read the same rays in
different ways.

## Three Ways to Read the Rays

**Binning** spans a regular grid of points over the surface, and each ray spreads its energy over the
four points around it, the nearer one getting more. The map looks like the image of a camera: fast
and easy to read, but only as good as its grid. Too coarse a grid flattens the peak, too fine a grid
shows noise; some ten rays should fall into each cell.

**Voronoi**, the default, follows the light from where it starts. At the source, every three
neighboring rays span a triangle, a *ray tube*, and the light inside a tube stays inside it wherever
its rays go. On a surface, each ray's energy is spread over the area it stood for at the source,
grown as much as the tubes around it grew on the way. Because the map knows which rays belong
together, light cut away by a bore or an edge leaves a dark gap instead of being smeared over, light
that overlaps adds up, and light that folds over itself near a caustic is warned about. Where an edge
of the light lies is known only to half a tube.

**KDE**, kernel density estimation, treats each ray as a small, smooth bell of energy and adds all
the bells up. The map is smooth and never noisy. OPOSSUM chooses the width of the bells from the
spread and the number of the hits; with few rays they are wide and the peak comes out low, so the
peak of a KDE map is a lower bound.

![The same rays turned into a fluence map by binning, by Voronoi and by KDE](../images/fluence_estimators_same_rays.svg)

*The same 37 rays of a Gaussian beam, whose center lies between the rays. Binning, with about half a
ray per cell, shows noise and a peak 38 % too high. Voronoi runs linearly between the rays and misses
the peak between them by 4 %. KDE is smooth, but its wide kernel takes 18 % off the peak.*

## How Far a Peak Can Be Trusted

The peak fluence is often the number that matters most, and it is also the most fragile one. A map
knows the light only where rays are and fills the space between them. If the peak of the light falls
between two rays, the map cuts it off: the rays have to lie closer together than the light changes,
above all where it peaks.

![A Gaussian beam drawn from 50 and from 2000 rays](../images/fluence_peak_rays.svg)

*A Gaussian beam, drawn by the Voronoi estimator from 50 and from 2000 rays, computed by OPOSSUM.
With 50 rays the peak falls between rays and comes out 7 % low; the deviation the map estimates from
its curvature brings it to 4 % low. With 2000 rays the map is right.*

For the Voronoi estimator, a fluence detector can estimate this deviation itself (property
`error estimates`): from how strongly the fluence curves at the rays, it tells how far the peak of the
light may lie above the peak of the map. This is an estimate, not a guaranteed bound (see
[Uncertainty](../reference/fluence_estimators.md#uncertainty)). Where light folds over itself, no
estimate helps: geometric optics predicts an unbounded fluence there, and the peak of the map is set
by the number of rays rather than by the light.

## Key Takeaways

- Fluence is energy per area. A ray has no area, so the fluence is reconstructed from the rays.
- Binning is fast and reads like a camera image, but depends on its grid.
- Voronoi, the default, follows the ray tubes from the source: cut light stays dark, overlapping
  light adds up, and folds are warned about.
- KDE is smooth and never noisy; its peak is a lower bound.
- A peak is only as good as the rays around it. For Voronoi, the report can estimate how far it may
  be off.

## Further Reading

* The rules of each estimator, and how its peak behaves:
  [Fluence estimators](../reference/fluence_estimators.md).
* The settings of a fluence detector and its report:
  [Fluence detector](../reference/nodes/fluence_detector.md).
* How the uncertainty of the peak is derived:
  [Fluence uncertainty](../reference/derivations/fluence_uncertainty.md).

*Next: the [Tutorial](../tutorial/tutorial.md) puts these concepts to work: it installs OPOSSUM,
builds a first model in the GUI and analyzes it.*
