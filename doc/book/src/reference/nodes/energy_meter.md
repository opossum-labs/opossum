# Energy meter

![Energy meter icon](../images/icons/node_energymeter.svg)

An ideal energy meter: it measures the energy of the light reaching it within its window and passes
all light on (see [What is measured?](../../concepts/measuring.md)).

## Analysis

Energy
: Measures the energy of the spectrum.

Ray tracing
: Measures the energy of the rays within the `optic shape`. Light outside it passes on unmeasured,
  and the log and the report warn about it.

Ghost focus
: As in ray tracing, adding up the main beam and all ghosts that arrive.

## Report

`Energy`
: The measured energy, or `no data` if no light arrived.

`Model`
: The `meter type`.

If the `optic shape` cut the light, a note says that it limits the measurement.

## Ports

`input_1`
: The light arriving at the meter.

`output_1`
: The light passed on.

## Properties

`meter type`
: The kind of meter, `IdealEnergyMeter` by default, or `IdealPowerMeter`. It only labels the report;
  both measure the same.

`optic shape`
: The window the meter measures within, a square of 25 mm × 25 mm by default; a bore is refused. Set
  it to the size of the sensor, or to `Open` to measure all light. If the optical axis misses the
  window when the model is placed, a warning says that the measurement may fail (see
  [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the meter's plane (see
  [Surfaces](../nodes.md#surfaces)). By default an ideal antireflective coating and an infinite LIDT,
  so that the meter passes the light on unchanged.
