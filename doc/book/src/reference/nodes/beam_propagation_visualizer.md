# Ray propagation

![Ray propagation icon](../images/icons/node_propagation.svg)

A detector that plots the paths of the rays reaching it, from their source up to this node, projected
onto a plane. It passes all light on. Since the rays carry the way they took, the plot shows only the
light on the branch the node sits on, and only up to this node: to see a whole setup, place it at
the end.

## Analysis

Energy
: Plots nothing: the report says that a propagation plot needs rays.

Ray tracing
: Plots the paths of the arriving rays, projected onto the plane given by the `view direction`. Rays
  of different wavelengths are drawn in different colors, with a color bar when there are more than
  five wavelengths.

Ghost focus
: Plots nothing; its report stays empty. The report of the [ghost focus analyzer](../analyzers.md)
  draws the paths of all rays in a plot of its own.

## Report

`Ray plot`
: The projected paths of the rays.

## Ports

`input_1`
: The light arriving at the node.

`output_1`
: The light passed on.

## Properties

`view direction`
: The normal of the plane the paths are projected onto, (1, 0, 0) by default, so that the plot shows
  the y-z plane.

`ray transparency`
: The opacity of the drawn rays, between 0 and 1, 0.4 by default. Lower values help with dense,
  overlapping beams.

`surface`
: Coating and laser induced damage threshold of the node's plane (see
  [Surfaces](../nodes.md#surfaces)). By default an ideal antireflective coating and an infinite LIDT,
  so that the node passes the light on unchanged.
