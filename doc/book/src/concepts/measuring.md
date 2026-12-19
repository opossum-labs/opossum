# What is Measured?

The previous chapters described the model and the light that flows through it. This chapter is about
what comes back out: what an analysis computes, and where in the model it can be read off.

## The analysis decides what there is to measure

Each analyzer sends its own kind of light along the edges (see [Describing light](./describing_light.md)),
and that light decides which questions a result can answer:

| Analysis | Light on the edges | Answers |
|---|---|---|
| Energy | a spectrum: energy per wavelength | how much energy reaches each node, at which wavelengths |
| Ray tracing | a bundle of rays: positions, directions, wavelengths, energies | where the light goes, how large the beam is, what its wavefront and its energy per area look like |
| Ghost focus | rays, sorted by the number of reflections behind them | where light reflected by accident arrives, and whether it damages a surface |

The ghost focus analysis is a repeated ray trace. The first pass runs forward like an ordinary ray
trace; the light the surfaces reflect then runs back, the light reflected once more runs forward
again, and so on, up to the number of reflections the analyzer is given (`Max bounces`).

![The same graph in three analyses: a spectrum, a bundle of rays, or rays sorted by their reflections flows along the edges](../images/measuring_light_on_edges.svg)

## Detectors read the light off

A detector measures the light that reaches it and passes it on unchanged. It changes nothing for the
components behind it, so a detector can be placed anywhere in the chain, and several can follow each
other. Like a real sensor, a detector sees only the light within its window, its `optic shape` (see
[Optic shape](../reference/nodes.md#optic-shape)); light outside passes on unrecorded, and the report
warns about it.

What a detector can show depends on the light it receives. Energy and spectrum exist in every
analysis — a ray trace sums them up from its rays —, while anything about the shape of the beam needs
rays:

| Detector | Measures | Needs |
|---|---|---|
| [Energy meter](../reference/nodes/energy_meter.md) | the energy that arrives | any analysis |
| [Spectrometer](../reference/nodes/spectrometer.md) | the spectrum that arrives | any analysis |
| [Spot diagram](../reference/nodes/spot_diagram.md) | where the rays hit, their centroid and the beam radius | ray tracing |
| [Wavefront monitor](../reference/nodes/wavefront_monitor.md) | the wavefront and its deviation from a flat one | ray tracing |
| [Fluence detector](../reference/nodes/fluence_detector.md) | the energy per area — the fluence map — and its peak | rays |
| [Pulse monitor](../reference/nodes/pulse_monitor.md) | when the light arrives: the power of a pulse over time, and the arrival time of each wavelength | ray tracing |
| [Ray propagation](../reference/nodes/beam_propagation_visualizer.md) | the paths of the rays up to it, projected onto a plane | ray tracing |

## Ghost focus measures every surface

In a high-power laser system, the most important measurement is often not taken by a detector at all.
A small share of a kilojoule pulse, reflected where it should not be and brought to a focus, can
destroy a component. What decides that is the fluence the light brings to a surface, weighed against
the surface's laser induced damage threshold, its *LIDT*.

The ghost focus analysis therefore measures on the components themselves. On every surface with a
LIDT, it computes the fluence of each bundle of rays as the light arrives — the main beam and every
ghost on its own —, and reports each place where the peak exceeds the LIDT as a *critical fluence*,
together with the path that led there: the source and each reflection on the way. A mirror is judged
by the light it receives, whatever share of it its coating reflects. The LIDT of a surface is
infinite unless it is set, so a surface is checked only once its LIDT is known (see
[Surfaces](../reference/nodes.md#surfaces)). With no reflections allowed (`Max bounces` = 0), the same
check covers the main beam on every surface.

![A ghost focuses onto a window: its fluence, taken on its own, rises above the LIDT of the window, the main beam stays below](../images/measuring_critical_fluence.svg)

## The wavefront

A wavefront is a surface of constant optical phase; the rays run perpendicular to it. A collimated
beam has a flat wavefront, and an ideal lens turns it into a sphere that converges to the focus. A
point source, or any diverging beam, has a spherical wavefront that grows from its center. Real
components bend the wavefront away from such an ideal shape, through the design of their surfaces as
well as through manufacturing tolerances and alignment errors. These deviations, the aberrations, keep
a beam from focusing to the smallest possible spot; in a laser system they decide how tightly the
beam can be focused at the end of the chain.

OPOSSUM reads the wavefront from the rays. Each ray collects an optical path length on its way: the
distance it travels, times the refractive index of the medium it travels in. A wavefront monitor
compares these path lengths across its surface with that of the ray closest to the optical axis, in
units of the wavelength. A beam that merely arrives at an angle shows a tilt that is no aberration;
the monitor can remove it before it evaluates the rest.

## Fluence has to be reconstructed

Two of these measurements — the fluence on a fluence detector and the fluence on every surface in a
ghost focus analysis — share a difficulty. Fluence is energy per area, but a ray has no area: where
it hits, it is a point carrying a share of the energy. Counting the energy of the rays within some
area gives a fluence that depends on how large that area is chosen and on how many rays happen to
fall into it.

![Rays hit a surface as points: counting their energy in a square gives a fluence that depends on the square](../images/measuring_fluence_needs_area.svg)

The fluence therefore has to be reconstructed from where the rays land and what they carry. How OPOSSUM does that, and how far the result can be trusted, is the subject of
[Fluence calculations](./fluence.md). The power of a pulse over time shares the same difficulty, as a
ray arrives at a single instant; [Pulse profile](./pulse_profile.md) explains how it is rebuilt.

## Further reading

* The analyzers, their settings and their reports: [Analyzers](../reference/analyzers.md).
* Coatings and the LIDT of a surface: [Surfaces](../reference/nodes.md#surfaces).

*Next: [Fluence calculations](./fluence.md) shows how OPOSSUM reconstructs the fluence from rays, and
how far it can be trusted.*
