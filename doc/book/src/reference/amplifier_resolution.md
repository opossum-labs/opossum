# Rays and cells of a saturating amplifier

How many rays a beam and how many cells a medium need, so that a [`Spectral-Gain`](./pump_scenarios.md#gain-models)
gives the right energy. This matters as long as `Light depletes the medium` is on. With the depletion turned off,
every ray finds the inversion of the pump: the number of rays has no effect on its gain, and the grid only has to
follow the shape of the pump.

## Rules of thumb

For an energy within 1 %:

| | One pass | Several passes along the same path |
|---|---|---|
| Cells per beam radius | at least 3 | at least 5 |
| Rays per cell | at least 5 | at least 5 |

The beam radius $w$ is the one at which the fluence has fallen to 1/e². The error of `Max. fluence per step` comes on
top: up to 0.5 % in one pass and 1.3 % over several at the default of 0.01 (see
[The error of the slices](./derivations/saturation.md#the-error-of-the-slices)).

The two errors have opposite signs. Too few rays give too little energy, too coarse cells too much. A result can
therefore look right by accident. To check it, halve the width of the cells and use four times the rays: the energy
should hardly change.

## Choosing the settings

**1. The cells.** The grid spans the whole medium, not the beam. For a medium of the width $D$, `Cells x` and
`Cells y` are at least $3\,D/w$ for one pass and $5\,D/w$ for several. For a medium 10 mm wide:

| Beam radius $w$ | Cells for one pass | Cells for several passes |
|---|---|---|
| 4 mm | 8 | 13 |
| 2 mm | 15 | 25 |
| 1 mm | 30 | 50 |
| 0.5 mm | 60 | 100 |

The default of 32 × 32 suits a beam whose diameter $2w$ is a third of the width or more. `Cells z` hardly changes the energy, so
the default of 16 can stay; more cells are needed only to follow a pump that is absorbed along the way.

**2. The rays.** If the rays of the source start within a circle of the radius $R$, and a cell measures
$\Delta x \times \Delta y$, the source needs at least

$$N = 5\;\frac{\pi R^2}{\Delta x\,\Delta y}$$

rays. This holds if the beam is as large in the medium as at the source; otherwise $R$ is the radius of the light in
the medium. With $w = 2$ mm, $R = 4$ mm and 16 cells over 10 mm, that is 640 rays, with 25 cells 1570, with the
default of 32 cells 2570. Finer cells than necessary cost rays: twice the cells along x and y need four times the
rays.

What counts is the number of points the rays start at. The rays that leave one point for several wavelengths or
moments of a pulse count as one.

**3. The report.** An analysis measures both numbers in every pass. The report of a ray tracing analysis lists them in
the table [How reliable each pass is](./pump_scenarios.md#how-reliable-each-pass-is). Below 5 rays per cell, below 3
cells per beam radius in the first pass, and below 5 cells per radius in every later pass through the same cells, the
analysis [warns](./pump_scenarios.md#warnings-of-an-analysis) in the log, and a ray tracing analysis also in the report.

## Too few rays

A ray stands for a part of the beam, but it uses up only the cells it crosses. If there are fewer rays than cells,
some cells receive the light of a larger area and saturate too much, while the cells between them keep their
inversion. The energy comes out too low.

![Over the rays per cell, the errors of all grids fall onto one curve, which enters the band of 1 % at about two rays per cell](../images/amplifier_resolution_rays.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/amplifier_resolution_rays.json}}
</script>

*Error of the energy behind one pass, for a Gaussian beam of 2 mm radius in a medium 10 mm wide with $G_0 = 2$. The
peak fluence is half the saturation fluence. The gray band is ±1 %.*

How many rays are enough depends on the grid, as the upper plot shows. Counted per cell, as in the lower plot, it is
the same for every grid. Two rays per cell are enough here. The rule asks for five, which leaves room for a higher
gain and for several passes.

More rays do not bring the error to zero. Each curve levels off at the error of its own grid: +1 % for 8 × 8 cells,
+0.3 % for 16 × 16. That part comes from the width of the cells, and only a finer grid reduces it (see
[Too coarse cells](#too-coarse-cells)). With few rays, the 8 × 8 cells look better than they are, because the two
errors cancel.

The rays of these plots start in a Fibonacci pattern. A hexapolar pattern gives nearly the same result.

## Too coarse cells

All light in a cell finds the same inversion, that which the mean fluence in the cell leaves. In an amplifier, the energy
then always comes out too high: the medium saturates, so the fluence behind it grows less and less with that in front. On
such a curve, a mean fluence gives more than the bright and the dark side of the cell give on average.

![The error of the energy falls with the square of the number of cells per beam radius, that of a single ray in proportion to it](../images/amplifier_resolution_cells.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/amplifier_resolution_cells.json}}
</script>

*The same beam with 20 000 rays, so that only the cells matter. The eight passes run along the same path and start at
a twentieth of the saturation fluence. The gray band is an error below 1 %.*

With $n$ cells per beam radius, the error of the energy is about

| | Error | Below 1 % from |
|---|---|---|
| one pass, $G_0 = 2$ | $2.6\,\%/n^2$ | $n = 1.6$ |
| one pass, $G_0 = 5$ | $6.7\,\%/n^2$ | $n = 2.6$ |
| eight passes, $G_0 = 2$ | $22\,\%/n^2$ | $n = 4.7$ |

Several passes along the same path need more cells, because every pass finds the wrong inversion of the ones before
and adds its own. This does not depend much on how the gain is spread over the passes: chains of 4 to 16 passes with
$G_0$ from 1.5 to 5 all stayed within 1.0 % at 5 cells per radius, but reached 2.5 % at 3.2.

## The fluence behind the amplifier

The energy is a sum over all rays, in which the errors of the single rays largely cancel. A
[fluence map](./fluence_estimators.md) behind the amplifier shows them. The lower plot above gives the error of the
gain of a single ray: it falls only about in proportion to $1/n$, and it is much larger than that of the energy. At five
cells per radius it is 1 % behind one pass with $G_0 = 2$, 3 % with $G_0 = 5$ and 12 % behind eight passes. It comes
from the flanks of the beam, where the gain changes most across a cell.

## The peak fluence

The highest fluence of a beam is that of a single ray, so it needs much more than the energy. With five cells per beam
radius and five rays per cell, it is often 10 to 30 % too high. Finer cells do not help if each of them still gets five
rays, and more rays alone help only slowly.

What helps is a **grid of rays with one ray in the middle of every cell**. Every ray then stands for exactly the light of
its own cell:

1. Take an odd number of cells across the medium, at least five per beam radius. One ray then runs through the middle of
   the beam.
2. Choose `Grid` as the position distribution of the source, and set **#Points X** and **#Points Y** to the number of
   cells.
3. Set **Length X** and **Length Y** to the width of the medium less one cell. The rays are then one cell apart. For a
   small beam, fewer points are enough, as long as they stay one cell apart and their number stays odd.

This is the peak fluence behind the amplifier of the [how-to guide](../howto%20guides/ti_sapphire_multipass.md):

| Rays | Cells | Peak fluence |
|---|---|---|
| 2600, `Fibonacci, elliptical`, as in the guide | 32 × 32 | 5.5 % too high |
| 41 600, the same pattern | 32 × 32 | 1.5 % too high |
| **1089, `Grid`, one in the middle of every cell** | 33 × 33 | 0.6 % too high |

Its crystal is 10 mm wide, so the grid has 33 × 33 points on a length of 9.697 mm. OPOSSUM then warns that too few rays
share a cell. You can ignore that here: it counts the rays, but does not see how evenly they are spread.

The grid fits only as long as the beam has the same size at the source and in the medium. If lenses change its size in
between, divide the length of the grid by their magnification.

## Weak and strong light

The weaker the light, the less it matters how it is sampled. These are errors of the energy behind one pass with
$G_0 = 2$:

| Peak fluence in units of $F_\mathrm{sat}$ | Too few rays (2 per cell) | Too coarse cells (1.6 per beam radius) |
|---|---|---|
| 0.01 | −0.02 % | +0.05 % |
| 0.1 | −0.3 % | +0.3 % |
| 0.5 | −0.8 % | +1.0 % |
| 2 | −1.1 % | +1.8 % |

## Limits of these numbers

They were measured with OPOSSUM for a collimated Gaussian beam of one wavelength in an evenly pumped medium, against
the exact solution at every point of the beam. A beam with steeper edges, a pump spot smaller than the beam or passes
at different angles may need more. The check at the top of this page works for them too.
