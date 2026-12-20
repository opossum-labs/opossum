# Describing Light

The previous chapters built the model: which component follows which, and where each one stands.
This chapter turns to what flows through it — the light.

## Light is what the analysis needs

In OPOSSUM, light is data handed from node to node along the edges, and what that data is depends on
the analysis (see [Modeling optical systems](./optical_graph.md)). An energy analysis carries a
**spectrum**: how much energy there is at each wavelength, with no notion of where in the beam it is
or where it is heading. A ray trace carries a **bundle of rays**, each with a position, a direction,
a wavelength, an energy and a time.

The light is not part of the model but of the analyzer: each analyzer defines the light it sends in
at every source port (see [Placement belongs to the model](./geometry.md#placement-belongs-to-the-model)).
The same model can therefore be analyzed with different light, without changing a single component.

## Four questions describe a source

To describe the light a source sends out, OPOSSUM asks four questions. The first three are
independent of each other:

- **Where?** The *position distribution* decides where across the beam the rays start.
- **How much, where?** The *energy distribution* decides how the energy is spread across the beam
  profile — evenly, say, or peaked in the center like a Gaussian beam.
- **Which wavelengths?** The *spectral distribution* decides which wavelengths the light carries: a
  few discrete laser lines, or a continuous spectrum. It gives only the relative share of each
  wavelength; the absolute energy comes from the source.

On top of these, the *ray type* decides in which direction the rays leave: a collimated beam whose
rays run parallel, a point source whose rays spread from one point into a cone, or an image whose
rays start from the pixels of a picture.

![A source described by where the rays start, how the energy is spread and which wavelengths they carry](../images/describing_light_source.svg)

*The first three answers, and the rays they make together. The same ray positions can carry a flat or
a Gaussian energy profile, and a single laser line or a broad spectrum: each answer changes on its
own.*

The fourth question, **when?**, is different: its answer is tied to the spectrum.

An energy analysis needs only the spectrum and the energy of a source; it has no positions,
directions or times. A ray trace, and with it the ghost-focus analysis, needs all four answers and
the ray type.

## When does the light start?

A source does not ask for the shape of a pulse. A pulse is the sum of its wavelengths, so its shape
follows from two things: the spectrum, and the *spectral phase*, which tells when each wavelength
starts. If the pulse shape could be chosen freely as well, it could contradict them: a spectrum of
0.1 nm, for example, cannot make a pulse of 100 fs at 1 µm.

Without a spectral phase, all wavelengths start at once, at time zero. This is the shortest pulse the
spectrum can make, its *Fourier limit*. The phase is given by two numbers, around the central
wavelength of the spectrum:

- The **group delay dispersion**, GDD, delays each wavelength in proportion to its distance in
  frequency from the center. The pulse becomes longer and changes its color as it passes: it is
  *chirped*. With a positive GDD, the long wavelengths come first. A strongly chirped pulse lasts about
  $|\mathrm{GDD}| \cdot \Delta\omega$, with the width $\Delta\omega$ of the spectrum: a spectrum of
  10 nm at 1053 nm and a GDD of 200 000 fs² give 3.4 ps.
- The **third-order dispersion**, TOD, adds a delay that grows with the square of that distance. It
  acts on both sides of the center alike and makes the pulse asymmetric.

One kind of pulse has no such spectrum: a nanosecond pulse of a single laser line, whose bandwidth is
far too narrow to sample. For this *narrowband pulse*, the source takes one wavelength and an
*envelope in time*, and sends out a ray for each step of the envelope.

![When each wavelength starts, for a spectrum without a phase, a spectrum with a GDD and a narrowband pulse](../images/describing_light_when.svg)

*Wavelength over time at the source: each dot is a ray, its size the energy. At the right of each the
spectrum, below it the pulse. The phase changes the pulse but not the spectrum.*

Only a continuous spectrum has a spectral phase, as only its wavelengths belong together. Laser lines are
separate wavelengths: they all start at time zero and form no pulse, so measuring a duration makes no
sense for them. To describe a pulse, use a continuous spectrum or a narrowband pulse. The rays of an
image also all start at time zero, and raw rays keep the times they were given.

## Few rays for a continuous beam

A real beam is continuous; a ray trace samples it with a finite number of rays. The position
distribution decides how: at random, quasi-randomly — filling the beam evenly without a visible
structure — or on a regular pattern such as a grid, a hexagonal tiling or the rings of a hexapolar
pattern.

Every result inherits this sampling. With few rays, a spot diagram shows clusters, gaps or the
pattern itself, and none of these are effects of the optics. More rays make the results smoother and
more reliable, at the cost of computing time. How OPOSSUM turns a finite set of rays back into a
continuous quantity such as the energy per area is the subject of
[Fluence calculations](./fluence.md).

## Every ray carries a time

A ray also carries the time its share of the light has been under way: its **group delay**, the
time a pulse needs, not the time its wave crests need. It starts with the delay the source gave the
ray (see [When does the light start?](#when-does-the-light-start)). Every stretch of the way adds its length over the speed of light. In a medium, that counts $n_g$ times,
with the *group index* $n_g$ of the medium at the wavelength of the ray. It is a little larger than the
refractive index $n$, which sets the optical path length: for N-BK7 at 800 nm, 1.527 against 1.511.

The group index also differs from one wavelength to the next. That is how glass stretches a pulse: the
longer wavelengths usually run ahead of the shorter ones.

A grating is different. It adds a phase to the light that depends on where the grating is hit,
and that phase is part of the optical path length of the ray but not of its time. What a grating
does to the time comes from the geometry alone: it sends each wavelength along a path of its own
length.

![A grating pair sends each wavelength along a path of its own length](../images/group_delay_grating_pair.svg)

*A grating pair: the red light is diffracted more strongly, crosses on a longer path and arrives
later than the blue light.*

This is how a grating stretcher or compressor works, and OPOSSUM gets its dispersion from the
layout of the gratings without being told. [Group delay](../reference/derivations/group_delay.md)
derives all of this.

A [pulse monitor](../reference/nodes/pulse_monitor.md) reads these times off in a ray trace and rebuilds the pulse from its rays; how that
works is the subject of [Pulse profile](./pulse_profile.md).

## Further reading

* The distributions, their types and parameters:
  [position](../reference/source_distributions/position_distributions.md) — including how each pattern
  shows in a spot diagram —, [energy](../reference/source_distributions/energy_distributions.md) and
  [spectral distributions](../reference/source_distributions/spectral_distributions.md).
* The formula for the start times, and how to set GDD and TOD:
  [Spectral phase](../reference/source_distributions/spectral_phase.md).
* Setting the light of an analyzer: [Analyzers](../reference/analyzers.md).

*Next: [Materials](./materials.md) explains what the components the light passes are made of, and
why that decides much of what happens to it.*
