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

Each ray brings its energy, the time it arrives and its optical path length. Where it hits the monitor plays
no role.

## Coherent

The method `Coherent`, the default, rebuilds the field of each beamlet. Each wavelength is a wave; its
amplitude follows from the energy of the ray, and its phase from the optical path length. The waves are added
up, and the square of the sum is the power.

- Rays of one beamlet and one wavelength that arrive over several paths add up with their phases too: they
  interfere.
- The profile holds the energy of the rays.
- The profile covers the time from the first to the last ray of a beamlet, and some Fourier limits more on
  both sides. Its time step follows from the range of the spectrum. Neither can be set.
- A narrowband pulse has only one wavelength and nothing to add up. Its envelope is the profile, rebuilt from
  its steps in time as in `Incoherent`.

The sum needs all wavelengths of a beamlet on one regular frequency grid. A
[Gaussian](./source_distributions/spectral_distributions.md#how-it-is-sampled) spectrum has one, several laser
lines do not.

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

The result is a profile in steps, one for each tube.

The method knows no phase. It is right where the pulse is stretched far beyond its Fourier limit and each
wavelength arrives at a time of its own. Near the Fourier limit the tubes become too short and their power too
high; without any chirp, all rays arrive at one instant and there is no profile. Where the arrival times turn
around, the power has a spike whose height depends on the number of wavelengths, not on the light. The peak
and the FWHM of such a profile mean nothing, and the report does not warn about it.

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

The samples of a coherent field are no steps, so the display changes nothing for them. The area under the
midpoints can differ from the energy of the pulse, most where the arrival times turn around; the `total energy` in the report always comes from
the rays.

## Notes in the report

If a method cannot show a part of the light, it leaves that part out and the report says why.

With either method:

| Note | What to do |
|---|---|
| *… rays do not know their place in a source, as raw rays do …* | Use a collimated beam or a point source instead of raw rays or an image. |
| *All light arrives at single instants, so the pulse has no profile.* | With `Incoherent`, the light has no chirp: use `Coherent`. With a single laser line, use a narrowband pulse. |
| *… % of the energy arrives at single instants …* | Single wavelengths are left over between gaps, for example behind a filter. Use more wavelengths. |

With `Coherent`:

| Note | What to do |
|---|---|
| *… beamlets are not sampled on one equidistant frequency grid …* | Use a Gaussian spectrum instead of laser lines, or `Incoherent`. |
| *… beamlets carry nearly all their energy in one spectral sample …* | The spectrum is narrower than the distance of its wavelengths, for example behind a narrow filter. Use more wavelengths or a smaller range. |
| *… beamlets are chirped too strongly for their spectral sampling …* | Use at least as many wavelengths as the note names, or `Incoherent`. |
| *… narrowband beamlets reach the monitor over more than one path …* | Place the monitor where only one path arrives. |

With `Incoherent`:

| Note | What to do |
|---|---|
| *Light of one source reaches the monitor over more than one path …* | Use `Coherent`, unless the pulse is narrowband. |
| *In … of … beamlets the pulse is stretched less than 10 times its Fourier limit …* | The profile is shown, but too short and too high. Use `Coherent`. |

The stretch in the last note is $2\,\sigma_t\,\sigma_\omega$, from the RMS widths of the arrival times and of
the spectrum. At a stretch of ten, the FWHM of a chirped Gaussian pulse is off by 0.5 %.

Some sources can never give a profile. The GUI says so in its log before an analysis runs: raw rays, images and a
single laser line with either method, and several laser lines with `Coherent`.

## Limits

- **Wavelengths side by side.** Behind a single pair of gratings, the wavelengths hit the monitor at different
  places. `Coherent` adds them up as if they overlapped, and shows a pulse that is too short.
- **Wavelengths on different ways.** If some wavelengths of a beamlet take another way than the rest, for example
  through the bore of a mirror, and both arrive at the monitor, `Incoherent` spans a tube between the two parts
  and shows light at times when there is none.
- **Coatings and gain media** change the energy of the light but not its phase. This includes the beam splitter:
  where split light is joined again, `Coherent` shows the interference, but the energy may be divided wrongly
  between the two outputs.
- **Glass.** The arrival times use the refractive index in place of the group index (see
  [Group delay](./derivations/group_delay.md)). `Incoherent` and the arrival times in the report are affected.
  `Coherent` takes the shape of the pulse from the phase, which is right, but looks for it around the arrival
  times. Behind thick glass it can miss a short pulse: one of 163 fs loses 8 % of its energy behind 10 mm of N-BK7
  and is gone behind 20 mm. The report does not warn about it; a peak power far too low for the `total energy` gives
  it away.
