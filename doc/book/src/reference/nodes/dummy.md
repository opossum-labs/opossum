# Dummy

![Dummy icon](../images/icons/node_unknown.svg)

A dummy is a single flat plane without optical function. It marks a place in the beam, for example
the entrance of a group that stands for an instrument, so that the group can be placed, and it is
useful for testing a model.

## Analysis

Energy
: Passes the spectrum on unchanged, whatever its `surface` and `optic shape`.

Ray tracing
: The rays pass the plane. With the default `surface` they pass unchanged; a coating that reflects
  takes its share from them. A ray outside the `optic shape` misses the plane and follows the
  analyzer's missed surface strategy: with `Stop`, the default, it is lost; with `Ignore`, it passes
  unchanged.

Ghost focus
: As in ray tracing, but a ray outside the `optic shape` always passes unchanged. The light arriving
  at the plane is checked against the LIDT of its `surface`, and what its coating reflects runs back
  as a ghost.

## Ports

`input_1`
: The light arriving at the plane.

`output_1`
: The light that passed it.

## Properties

`optic shape`
: The extent of the plane, unbounded (`Open`) by default. Any shape with an edge can be set instead;
  a bore is refused. It only decides which rays hit the plane (see [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the plane (see [Surfaces](../nodes.md#surfaces)). By
  default an ideal antireflective coating and an infinite LIDT, so that the plane neither changes the
  light nor is at risk.
