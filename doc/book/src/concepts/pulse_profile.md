# Pulse Profile

The temporal profile of a pulse is its power over time, in W. It shows how a stretcher, a compressor
or a filter changes a pulse, and a [pulse monitor](../reference/nodes/pulse_monitor.md) computes it in a
ray trace. A ray, however, carries
an energy and arrives at a single instant (see
[Describing light](./describing_light.md#every-ray-carries-a-time)). As with the
[fluence](./fluence.md), the profile therefore has to be reconstructed from the rays. This chapter
explains the two ways OPOSSUM does that and when to use which.

## Why Reconstruction is Needed

The simplest way is to divide the time into bins and add up the energy of the rays in each. The
result then depends on the bins: coarse bins flatten the pulse, while fine bins catch no ray at all or
only a few. As a source samples its spectrum in regular steps, the bins even draw stripes into the
profile that are not in the light.

OPOSSUM instead uses that it knows where each ray comes from. The rays of one start position are the
samples of one spectrum, in a known order, and each ray knows its place in it. How the light of these
samples adds up to a pulse is what the two *profile methods* answer differently.

## Two Ways to Read the Rays

**Incoherent** looks at the arrival times alone. Between two neighboring wavelengths, it spreads their
energy evenly over the time from one arrival to the other. Where the wavelengths arrive close together,
the power is high; where they arrive far apart, it is low. This needs few wavelengths, but it knows
nothing of the phase of the light.

**Coherent**, the default, rebuilds the field of the light. Each wavelength is a wave with an amplitude,
from the energy of the ray, and a phase, from its optical path length and its reflections. The waves add
up, and the square of their sum is the power. This is how a short pulse comes about in the first place, so
the method holds for every pulse, as long as the spectrum is sampled finely enough.

Both methods add the power, not the fields, of light from different start positions or sources. For a
[narrowband pulse](./describing_light.md#when-does-the-light-start), they do the same as long as all its
light takes one path: its single wavelength has no neighbors, and its envelope is already the profile.

## Where the Two Methods Part

A spectrum sets how short its pulse can get, its *Fourier limit*. As long as a pulse is stretched far
beyond that, both methods give the same profile. With less chirp they part: the wavelengths arrive ever
closer together, and `Incoherent` lets the pulse become arbitrarily short and its power arbitrarily
high, while `Coherent` stops at the Fourier limit.

![The profile of one pulse by both methods, for a GDD from 200 000 fs² down to 1 000 fs²](../images/pulse_profile_chirp_series.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/pulse_profile_chirp_series.json}}
</script>

*A pulse of 1 mJ at 1053 nm with a spectral width of 10 nm (FWHM), by both methods from the same 400
wavelengths, computed by OPOSSUM. The group delay dispersion, GDD, sets how strongly it is chirped. The
axes follow the pulse: both change from one GDD to the next.*

Over the GDD, the duration and the peak power show where that happens. At 50 000 fs², the pulse is
stretched to five times its Fourier limit of 163 fs, and the methods differ by 2 %. At 10 000 fs², the
peak of `Incoherent` is already 39 % too high. The report of a pulse monitor warns about `Incoherent`
below a stretch of ten.

![Duration and peak power of the pulse over its GDD, by both methods](../images/pulse_profile_chirp_limits.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/pulse_profile_chirp_limits.json}}
</script>

*The same pulse. Without chirp, `Coherent` levels off at the Fourier limit; `Incoherent` runs to no
duration and unbounded power.*

## Where Wavelengths Arrive Together

A strong stretch alone is not enough for `Incoherent`. It also needs every wavelength to arrive at a time
of its own. A phase of third order, TOD, breaks that: with a positive TOD alone, the central wavelength
arrives first, and at every later time a shorter and a longer wavelength arrive together.

![Arrival times and temporal profile of a pulse with a third-order phase only](../images/pulse_profile_third_order.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/pulse_profile_third_order.json}}
</script>

*The pulse from above with a TOD of 20 000 fs³ and no GDD. Above, when each wavelength arrives; below, the
profile by both methods.*

Two waves of different wavelengths beat against each other. `Coherent` shows this as a main pulse
followed by ever smaller ones, a real and well-known effect of third-order phase. `Incoherent` adds up
the power of both and shows only their mean. Where the arrival time turns around, at the central
wavelength, it fails altogether: there many wavelengths arrive at almost the same time, and its power
grows without bound. The report has no warning for this, so use `Coherent` wherever the arrival time may
turn around within the spectrum.

## Where Light Arrives over Several Paths

A beam splitter sends the light of one start position over two arms. Where the arms are joined again,
this light arrives twice. `Incoherent` adds up the power of both arms. `Coherent` adds up their fields, so
the arms interfere.

A Mach-Zehnder interferometer has two beam splitters: one divides the light, the other joins both arms
and has two outputs. With 1 J at 1054 nm and splitters that reflect half of the light, the two outputs
show:

| Pulse | Arms differ by | `Incoherent` | `Coherent` |
|---|---|---|---|
| any | nothing | 0.5 J and 0.5 J | 0 J and 1 J |
| any | half a wavelength | 0.5 J and 0.5 J | 1 J and 0 J |
| 163 fs | 3 mm | 0.5 J and 0.5 J | 0.5 J and 0.5 J |
| narrowband, 1 ns | 3 mm | 0.5 J and 0.5 J | 0.65 J and 0.35 J |

Both methods keep the energy, but only `Coherent` knows where it goes. The last two rows show that light
interferes only while both arms arrive. Over 3 mm, one arm falls behind by 10 ps. The short pulse has long
passed by then, so each output shows two pulses of 0.25 J. The long one still overlaps with itself almost
completely.

The beams also have to meet in space. Two beams side by side on the monitor add up in power, whatever
their phase. Where they overlap in part, `Coherent` lets them interfere in part. It estimates how much from
the position and the size of both beams, and the report says where it had to.

## A Compressor Needs Both

A grating compressor shows both sides. The pulse enters it stretched to a hundred times its Fourier
limit. There, `Incoherent` is right and needs few wavelengths. Behind the compressor, all wavelengths
arrive almost at once, and only `Coherent` gives the profile.

![A pulse before and behind a grating compressor](../images/pulse_profile_compressor.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/pulse_profile_compressor.json}}
</script>

*A pulse of 1 J at 1054 nm with a spectral width of 4 nm, sent through four gratings with 1740 lines/mm,
the two of each pair 100 mm apart. The source gives it the opposite GDD and TOD of the compressor. It enters with a
duration of 41 ps and leaves with 0.419 ps, close to its Fourier limit of 0.414 ps.*

## Which Method When

`Coherent` is right for every pulse but needs more wavelengths the longer the pulse is. `Incoherent` gets
by with a few tens of wavelengths at any length, but needs a strong and steady chirp:

| Pulse | Method |
|---|---|
| near its Fourier limit, as behind a compressor | `Coherent` |
| with a strong phase of third or higher order | `Coherent` |
| light of one source that arrives over several paths at the same time | `Coherent`; `Incoherent` leaves out the interference |
| strongly and steadily chirped, as behind a stretcher | either; `Incoherent` needs far fewer rays |
| narrowband, over one path | either, they do the same |

Separate laser lines form no pulse, so neither method suits them (see
[Describing light](./describing_light.md#when-does-the-light-start)).

With too few wavelengths, `Coherent` shows no profile but names the number it needs. The pulse of the first
figure needs about 300 at a GDD of 200 000 fs², `Incoherent` about 40 for an error below 2 %.

## What the Profile Does Not Know

- **The place in the beam.** The profile adds up all light within the window of the monitor. Behind a single
  pair of gratings, the wavelengths of a beam lie side by side and overlap only in part. `Coherent` adds them
  up as if they overlapped completely, so the duration it shows is only an estimate. The report says so.
- **The true phase of a coating.** `Coherent` turns the phase by a quarter of a wave at every reflection off
  a coating. This is what an interferometer needs to keep its energy. A real coating may turn it
  differently, so the energy of both outputs together is right, but in reality the other output may be the
  bright one.
- **The phase of gain media.** An amplifier changes the energy of the light but not its phase.

## Key Takeaways

- Power is energy per time. A ray arrives at an instant, so the profile is reconstructed from the rays.
- `Coherent`, the default, adds up the waves of all wavelengths. It is right down to the Fourier limit but
  needs a finely sampled spectrum.
- `Incoherent` spreads the energy between the arrival times. It is cheap and right for a strong, steady
  chirp, and too short and too high near the Fourier limit.
- Where several wavelengths, or the arms of an interferometer, arrive together, their waves interfere. Only
  `Coherent` shows that.

## Further Reading

* The rules of both methods, the samples they need and what their notes mean:
  [Pulse profile methods](../reference/pulse_profile_methods.md).
* The settings of a pulse monitor and its report: [Pulse monitor](../reference/nodes/pulse_monitor.md).
* The spectrum and the phase of a source:
  [Describing light](./describing_light.md#when-does-the-light-start).
* Why both methods work, and where they stop:
  [Pulse profile, derived](../reference/derivations/pulse_profile.md).
* Where the arrival times come from:
  [Group delay](../reference/derivations/group_delay.md).

*Next: the [Tutorial](../tutorial/tutorial.md) puts these concepts to work: it installs OPOSSUM,
builds a first model in the GUI and analyzes it.*
