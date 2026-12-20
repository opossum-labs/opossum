# Pulse monitor

![Pulse monitor icon](../images/icons/node_pulse_monitor.svg)

A pulse monitor: it records when the light reaching it within its window arrives, shows the power of the
pulse over time, and passes all light on. How the profile is rebuilt from the rays is explained in
[Pulse profile](../../concepts/pulse_profile.md), the two methods in detail in
[Pulse profile methods](../pulse_profile_methods.md).

## Analysis

Energy
: Shows nothing: the report says that a pulse needs a ray tracing analysis.

Ray tracing
: Records the arrival time, the wavelength and the energy of the rays within the `optic shape`, and rebuilds
  the temporal profile from them. Light outside it passes on unrecorded, and the log and the report warn about
  it.

Ghost focus
: Shows nothing: as in an energy analysis, the report says so.

A ray starts with the delay its source gives it, by the
[spectral phase](../source_distributions/spectral_phase.md) of a continuous spectrum or the envelope of a
[narrowband pulse](../source_distributions/spectral_distributions.md#narrowband-pulse). It adds the time it is
under way, in glass with the group index (see [Group delay](../derivations/group_delay.md)). Laser lines form no
pulse: for them, only the arrival times in `Pulse samples` are of use (see
[Laser Lines](../source_distributions/spectral_distributions.md#laser-lines)).

## Report

`profile method`
: The method used, also if it gives no profile.

`Time profile`
: The power over time. The time counts from the arrival of the first ray; as the profile begins a little before
  that, its first times are negative.

`fwhm duration`
: The full width at half maximum of the profile, as the `profile display` shows it. If the profile has several
  pulses, it reaches from the first to the last time the power crosses half the maximum.

`rms duration`
: The RMS duration of the profile: how far its power spreads around its center in time. It does not depend on the
  `profile display`. Weak tails count strongly (see [Limits](../pulse_profile_methods.md#limits)).

`time centroid`
: When the pulse arrives, counted from time zero at the source: the center in time of the profile with
  `Coherent`, the energy-weighted mean arrival time of the rays with `Incoherent`.

`total energy`
: The energy of the recorded light: the sum over all rays with `Incoherent`; with `Coherent`, also what the
  interference of several paths adds or takes away (see
  [Light over several paths](../pulse_profile_methods.md#light-over-several-paths)).

`Pulse samples`
: The arrival time of every ray over its wavelength, counted from the first arrival. It shows the chirp: a
  slope for a GDD, a curve for a TOD. It is the same with both methods and shows the rays before any
  interference, so at a dark output of an interferometer it still shows light.

All other values follow the `profile method`. Without a profile, there is no `fwhm duration` and no
`rms duration`. The `time centroid` then comes from the rays; with `Coherent`, it is missing if several paths
interfere.

Notes tell which light a method could not use, and where a result is only estimated (see
[Notes in the report](../pulse_profile_methods.md#notes-in-the-report)). If the `optic shape` cut the light, a
note says that it limits the measurement.

In a ray tracing analysis, `time centroid`, `rms duration`, `fwhm duration` and `total energy` can be used as
targets of an [optimization](../optimization.md#merit-operands).

## Ports

`input_1`
: The light arriving at the pulse monitor.

`output_1`
: The light passed on.

## Properties

`profile method`
: How the profile is built from the rays (see [Pulse profile methods](../pulse_profile_methods.md)):
  - `Coherent`, the default, adds up the waves of all wavelengths and paths with their phases.
  - `Incoherent` spreads the energy of the rays between their arrival times, without any interference.

`profile display`
: How a profile made of steps is shown, and its FWHM measured: `Midpoints`, the default, joins the middles of the
  steps; `Exact` shows the steps as they are (see
  [Steps or midpoints](../pulse_profile_methods.md#steps-or-midpoints)).

`optic shape`
: The window the pulse monitor records within, a square of 25 mm × 25 mm by default; a bore is refused. Set
  it to `Open` to record all light. If the optical axis misses the window when the model is placed, a warning says
  that the measurement may fail (see [Optic shape](../nodes.md#optic-shape)).

`surface`
: Coating and laser induced damage threshold of the monitor's plane (see
  [Surfaces](../nodes.md#surfaces)). By default an ideal antireflective coating and an infinite LIDT, so that
  the pulse monitor passes the light on unchanged.
