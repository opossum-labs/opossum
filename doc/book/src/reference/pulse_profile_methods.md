# Pulse profile methods

How a [pulse monitor](./nodes/pulse_monitor.md) turns rays into the power of a pulse over time, and how far
the result can be trusted. Why the profile has to be reconstructed at all, and which method suits which
pulse, is explained in [Pulse profile](../concepts/pulse_profile.md); the mathematics behind both is derived in
[Pulse profile](./derivations/pulse_profile.md).

## What both methods share

A source sends out a set of rays from each of its positions: one for every wavelength of its spectrum, or
for every step in time of a [narrowband pulse](./source_distributions/spectral_distributions.md#narrowband-pulse).
Such a set is a *beamlet*. Each ray knows its beamlet and its place in it, wherever it goes.

Both methods build the profile of each beamlet on its own and add up the power of all beamlets. Light from
different positions, and from different sources, never interferes.

The rays of a beamlet may arrive over several *paths*. A path is what happened to a ray at each surface: the
surface let it through, reflected it, or did not meet it at all, as at the bore of a mirror. The two arms of an
interferometer are two paths. Both methods keep the paths apart and differ in how they add them up (see
[Light over several paths](#light-over-several-paths)).

## Coherent

The method `Coherent`, the default, rebuilds the field of each beamlet. Each wavelength is a wave; its
amplitude follows from the energy of the ray, and its phase from the optical path length and the reflections.
The waves are added up, and the square of the sum is the power.

- Over a single path, the profile holds the energy of the rays. Several paths interfere, which adds energy or
  takes it away.
- The profile covers the time from the earliest to the latest group delay of a beamlet, and some Fourier
  limits more on both sides. Its time step follows from the range of the spectrum. Neither can be set.
- A narrowband pulse has only one wavelength. Over a single path, its envelope is the profile, rebuilt from
  its steps in time as in `Incoherent`.

The sum needs all wavelengths of a beamlet on one regular frequency grid. A
[continuous spectrum](./source_distributions/spectral_distributions.md#how-it-is-sampled) is sampled on one;
laser lines in general are not.

The spacing $\delta\omega$ of that grid limits how long a pulse can be. A sum of waves at regular
frequencies repeats itself after the time $2\pi/\delta\omega$. A pulse longer than that would overlap with
its own repetition, so the method shows no profile for it and says how many wavelengths it needs.

## Incoherent

The method `Incoherent` uses the arrival times and the energies alone. It orders the rays of a beamlet by
their wavelength at the source, or by their step in time, and spans a *tube* from each ray to the next:

- Each ray gives half its energy to the tube on either side. The energy of a tube is spread evenly over the
  time between the arrivals of its two rays, so a short tube has a high power.
- At both ends of the beamlet, the outer half of the last ray is spread over half a tube beyond it.
- Where tubes overlap in time, because the arrival times turn around, their powers add up.
- If a ray in between was lost, for example in a filter or at an edge, no tube spans the gap. Each side of
  the gap ends with half a tube, and between them the profile is dark.
- A tube joins only rays that took the same path. If some wavelengths go through the bore of a mirror and the
  rest are reflected, no tube spans the time between the two parts.

The result is a profile in steps, one for each tube.

The method knows no phase. It is right where the pulse is stretched far beyond its Fourier limit and each
wavelength arrives at a time of its own. Near the Fourier limit the tubes become too short and their power too
high; without any chirp, all rays arrive at one instant and there is no profile. Where the arrival times turn
around, the power has a spike whose height depends on the number of wavelengths, not on the light. The peak
and the FWHM of such a profile mean nothing, and the report does not warn about it.

The method also takes neighboring wavelengths for samples of one spectrum.
[Laser lines](./source_distributions/spectral_distributions.md#laser-lines) are not. Behind glass or a grating,
they arrive at different times, and the tubes spread their energy over the time in between, where there is no
light. `Incoherent` then shows a profile, but it is an artifact, and the report does not always warn about it.

## Light over several paths

`Incoherent` builds the tubes of each path on its own and adds up their powers. Where the paths arrive at the
same time and place, their interference is missing, and the report says so.

`Coherent` builds the field of each path and lets the paths interfere:

- **When.** Paths interfere while they arrive together. A narrowband pulse interferes over the whole time both
  envelopes share; a short pulse only if its arms are equally long to within its length.
- **Where.** Paths interfere as far as their beams overlap on the monitor. The *overlap* is estimated from the
  center and the size of each beam, as for Gaussian beams: 1 for beams that lie on each other, 0.61 for two
  equal beams offset by their radius $w$. Below 0.01, the beams count as separate and add up in power. The size
  of a beam follows from where its rays hit and how much energy they bring, so it needs several start positions.
- **With which phase.** The phase follows from the optical path length. All paths are compared at one point in the
  middle between them, so a tilted arm is taken into account. Every reflection off a coating adds a quarter of a
  wave. Total reflection and gratings add none; the phase of the grating lines is part of the optical path length.

The `total energy` in the report includes the interference, so it can be higher or lower than the energy of the
rays. Over all outputs of an interferometer, the energy adds up to what the source sent out, apart from losses.

## How many wavelengths

![Error of the duration over the number of wavelengths, and the number needed over the GDD](../images/pulse_profile_samples.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/pulse_profile_samples.json}}
</script>

*A pulse at 1053 nm with a spectral width of 10 nm, sampled between 1025 and 1081 nm, computed by OPOSSUM. Left:
how far its FWHM is off at a GDD of 200 000 fs². Right: the smallest number of wavelengths for which it is
within 2 %.*

`Coherent` shows nothing up to a number of wavelengths and the right profile from there on. With the spectrum
sampled over a range $\Omega$ of angular frequency, and a pulse that spans the time $T$ over that range, it
needs about

$$N \approx \frac{\Omega\,T}{2\pi} .$$

The longer the pulse, the more. Both $\Omega$ and, with a chirp, $T$ grow with the sampled range, not with the
FWHM of the spectrum. Cutting the range to what the pulse needs is therefore the best way to save rays.

`Incoherent` shows a chirped pulse with any number of wavelengths and gets better with more of them. It has to
follow the shape of the spectrum only: some seven wavelengths within its FWHM, here 39 in all, are enough for
2 %. Below about 50 000 fs², no number is enough: there the method itself is off by more than that.

## Steps or midpoints

The property `profile display` sets how the steps are shown:

- `Midpoints`, the default, joins the middles of the steps by straight lines. This comes closer to a smooth
  pulse. A sharp edge, as of a flat top, spreads over about one step.
- `Exact` shows the steps as they are.

![The same coarsely sampled pulse as steps and with the middles of the steps joined](../images/pulse_profile_display.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/pulse_profile_display.json}}
</script>

*A pulse with a GDD of 200 000 fs² from only 15 wavelengths, and the same pulse sampled finely.*

The FWHM in the report follows what is shown: 4.08 ps with `Exact` and 3.96 ps with `Midpoints`, where the
pulse has 3.40 ps. The display smooths the steps, but it does not replace missing wavelengths.

The beamlets of a beam often arrive slightly apart, for example where the wavefront on the monitor is curved.
`Midpoints` therefore joins the middles for each beamlet and each of its paths on their own, and then adds up
the curves. Only paths that interfere share one curve. A delay much shorter than a step does not show in the sum.
`Exact` shows the steps of all beamlets added up, in which such delays split every edge into several small ones.

The samples of a coherent field are no steps, so the display changes nothing for them. The area under the
midpoints can differ from the energy of the pulse, most where the arrival times turn around; the `total energy`
in the report always comes from the rays, with `Coherent` including their interference.

## Notes in the report

If a method cannot show a part of the light, it leaves that part out and the report says why. The report also
says where a result is only estimated. A note on a part of the light comes once that part holds more than 1 % of
the energy. Weak rays at the edge of a beam therefore cause none.

Laser lines can cause several of these notes. As they form no pulse, neither more lines nor the other method
helps: use a [continuous spectrum](./source_distributions/spectral_distributions.md#continuous-spectrum) or a
[narrowband pulse](./source_distributions/spectral_distributions.md#narrowband-pulse) instead.

With either method:

| Note | What to do |
|---|---|
| *… rays do not know their place in a source, as raw rays do …* | Use a collimated beam or a point source instead of raw rays or an image. |
| *All light arrives at single instants, so the pulse has no profile.* | With `Incoherent`, the light has no chirp: use `Coherent`. |
| *… % of the energy arrives at single instants …* | Single wavelengths are left over between gaps, for example behind a filter. Use more wavelengths. |

With `Coherent`:

| Note | What to do |
|---|---|
| *… % of the energy is not sampled on one equidistant frequency grid …* | The source has laser lines: use a continuous spectrum or a narrowband pulse instead. |
| *… % of the energy belongs to pulses with nearly all their light in one spectral sample …* | The spectrum is narrower than the distance of its wavelengths, for example behind a narrow filter. Use more wavelengths or a smaller range. |
| *… % of the energy is chirped too strongly for its spectral sampling …* | Use at least as many wavelengths as the note names, or `Incoherent`. Over several paths, the `total energy` may be wrong until then. |
| *… % of the energy arrives with its wavelengths side by side …* | The profile is shown, but its duration is only an estimate. Place the monitor where all wavelengths meet again, for example behind the second pair of gratings. |
| *The beams of several paths overlap only in part … How far they interfere is only estimated …* | The interference holds for Gaussian beams. For a square beam offset by half its width, the overlap comes out as 0.69 instead of 0.5. Let the arms meet on each other, and with the same orientation and size. |
| *The beams of several paths arrive offset in a direction in which the start points of the source have no extent …* | The size of the beam is unknown there, and the paths interfere completely. Use more start positions, in two directions. |
| *The light that arrives over several paths cancels …* | Nothing: this output is dark. |

With `Incoherent`:

| Note | What to do |
|---|---|
| *Light of one beamlet arrives over several paths at the same time …* | Use `Coherent`. |
| *… % of the energy belongs to pulses stretched less than 10 times their Fourier limit …* | The profile is shown, but too short and too high. Use `Coherent`. |

The stretch in the last note is $2\,\sigma_t\,\sigma_\omega$, from the RMS widths of the arrival times and of
the spectrum. At a stretch of ten, the FWHM of a chirped Gaussian pulse is off by 0.5 %.

Some sources can never give a meaningful profile, whichever the method: raw rays, images and laser lines. If the
light of one can reach a pulse monitor in a ray tracing analysis, OPOSSUM says so in the log before the analysis
runs.

## Limits

- **Wavelengths side by side.** Behind a single pair of gratings, the wavelengths hit the monitor at different
  places. `Coherent` adds them up as if they overlapped. At any one place, only a part of the spectrum arrives,
  so a pulse near its Fourier limit is longer there than shown.
- **Tilted arms need closely spaced start positions.** Two arms that meet at the angle $\theta$ form fringes with
  the spacing $\lambda/\theta$ across the monitor: 1 mm for 1 mrad at 1053 nm. Each start position stands for one
  place in this pattern. If their spacing on the monitor is close to that of the fringes, or to a multiple of it, all
  of them may hit bright fringes, and the energy of the output is wrong. There is no note for this. Keep the spacing
  of the start positions below half that of the fringes, $\lambda/(2\theta)$, or change the number of positions
  and check that the result stays the same.
- **Only this monitor adds up fields.** An [energy meter](./nodes/energy_meter.md), a
  [fluence detector](./nodes/fluence_detector.md) and a [spectrometer](./nodes/spectrometer.md) add up energies.
  Behind an interferometer, they show other values than `Coherent`, and the true peak fluence at a bright output
  may be twice as high as the fluence detector shows.
- **Real coatings** turn the phase differently than by a quarter of a wave, and differently for each wavelength. Which
  output of an interferometer is the bright one may therefore differ in reality, and a chirped mirror has no
  dispersion.
- **Gain media** change the energy of the light but not its phase.
- **The RMS duration of a cut spectrum.** If the range of the source cuts the spectrum off where it still has power,
  the pulse gets weak but long tails. The `rms duration` weighs them strongly and then depends on how much time
  the profile covers. Use the `fwhm duration`, or a wider range.
