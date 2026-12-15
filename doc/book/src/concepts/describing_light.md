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

## Three questions describe a source

To describe the light a source sends out, OPOSSUM asks three independent questions:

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

*The three answers, and the rays they make together. The same ray positions can carry a flat or a
Gaussian energy profile, and a single laser line or a broad spectrum: each answer changes on its
own.*

An energy analysis needs only the spectrum and the energy of a source; it has no positions or
directions to place. A ray trace, and with it the ghost-focus analysis, needs all three answers and
the ray type.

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
time a pulse needs, not the time its wave crests need. The rays a source generates start at zero.
Every stretch of the way adds the optical path length over the speed of light, in glass $n$ times
the geometric length.

A grating is the exception. It adds a phase to the light that depends on where the grating is hit,
and that phase is part of the optical path length of the ray but not of its time. What a grating
does to the time comes from the geometry alone: it sends each wavelength along a path of its own
length.

![A grating pair sends each wavelength along a path of its own length](../images/group_delay_grating_pair.svg)

*A grating pair: the red light is diffracted more strongly, crosses on a longer path and arrives
later than the blue light.*

This is how a grating stretcher or compressor works, and OPOSSUM gets its dispersion from the
layout of the gratings without being told. Inside glass, OPOSSUM still uses the refractive index
where the group index belongs, which delays all light in the glass by about the same small amount
too little. No analysis shows the time yet.
[Group delay](../reference/derivations/group_delay.md) derives all of this.

## Further reading

* The distributions, their types and parameters:
  [position](../reference/source_distributions/position_distributions.md) — including how each pattern
  shows in a spot diagram —, [energy](../reference/source_distributions/energy_distributions.md) and
  [spectral distributions](../reference/source_distributions/spectral_distributions.md).
* Setting the light of an analyzer: [Analyzers](../reference/analyzers.md).

*Next: [Materials](./materials.md) explains what the components the light passes are made of, and
why that decides much of what happens to it.*
