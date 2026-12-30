# Saturation of an amplifier

This page derives how light depletes the medium of an amplifier, how the [`Spectral-Gain`](../pump_scenarios.md#gain-models) computes it, and how far its result lies off the exact solution. [Amplification](../../concepts/amplification.md#saturation) shows in words and figures what saturation does to a pulse.

## In short

- Every photon that light gains is an excited ion that the medium loses. For light of one wavelength this gives a closed solution, found by Frantz and Nodvik. It needs two numbers only: the small signal gain $G_0$ and the fluence $F$ in units of the saturation fluence $F_\mathrm{sat}$. The shape of the pulse and the shape of the pump along the beam do not matter.
- OPOSSUM lets the light pass in thin **slices**. The medium is kept as it is while a slice passes and gives off afterwards what the slice extracted. The setting `Max. fluence per step` is the thickness $\delta$ of a slice: how much light the most exposed cell sees of it, as a share of $F_\mathrm{sat}$.
- A slice changes the gain exactly as the law behind the solution says for the gain it finds. Infinitely thin slices therefore give the exact solution.
- With slices of the thickness $\delta$, the energy behind one pass is off by at most about $\delta/2$: 0.5 % for the default of 0.01. It is too high where the medium amplifies and too low where it absorbs. Over the passes of a multipass amplifier, this can add up to a little more than $\delta$ before saturation removes it again.
- The result is exact whatever the slices for a transparent medium, for light far above $F_\mathrm{sat}$, and for light so weak that it changes nothing. The number of photons is exact always.
- From one arrival to the next, the excited ions also decay with the fluorescence lifetime. The solution of Frantz and Nodvik does not contain that, OPOSSUM does.
- Not covered: passes that overlap in time, and the error of too few rays or too coarse cells across the beam.

## The law

Follow a ray along $z$ and count the time $t$ at every place from the arrival of the pulse there. At each place, $N_2$ of the $N_\mathrm{tot}$ ions per volume are excited. Light of the photon energy $h\nu$ and the intensity $I$ gains per length

$$\frac{\partial I}{\partial z} = g\,I , \qquad g = \sigma_e N_2 - \sigma_a\,(N_\mathrm{tot} - N_2) = (\sigma_e + \sigma_a)\,N_2 - \sigma_a N_\mathrm{tot} .$$

Every photon it gains comes from an excited ion, and every photon it loses excites one:

$$\frac{\partial N_2}{\partial t} = -\frac{g\,I}{h\nu} .$$

An ion counts as excited or as in its ground state, nothing in between: the lower laser level is taken to empty at once. Put the second equation into $g$, and the cross sections collect in the saturation fluence:

$$\frac{\partial g}{\partial t} = -\frac{g\,I}{F_\mathrm{sat}} , \qquad F_\mathrm{sat} = \frac{h\nu}{\sigma_e + \sigma_a} .$$

At one place, the gain per length falls as $\exp(-F/F_\mathrm{sat})$ with the fluence $F$ that has passed there. But each place sees a different fluence, because the light grows on its way. What the pulse as a whole finds is the gain of the full path, $G = \exp(\int g\,\mathrm{d}z)$. Its logarithm changes by

$$\frac{\mathrm{d}\ln G}{\mathrm{d}t} = -\frac{1}{F_\mathrm{sat}} \int g\,I\,\mathrm{d}z = -\frac{1}{F_\mathrm{sat}} \int \frac{\partial I}{\partial z}\,\mathrm{d}z = -\frac{I_\mathrm{out} - I_\mathrm{in}}{F_\mathrm{sat}} .$$

The integral over the medium has turned into the difference between its two ends, so what happens in between no longer matters. With $I_\mathrm{out} = G\,I_\mathrm{in}$ and the fluence $F$ that has entered so far, this is the law of saturation:

$$\frac{\mathrm{d}\ln G}{\mathrm{d}F} = -\frac{G - 1}{F_\mathrm{sat}} .$$

## The solution

The law says that $1 - 1/G$ falls exponentially: its derivative is $(1/G)\,\mathrm{d}\ln G/\mathrm{d}F = -(1 - 1/G)/F_\mathrm{sat}$. The gain that the light finds after the fluence $F$ has entered is therefore

$$G(F) = \frac{1}{1 - \left(1 - 1/G_0\right)\mathrm{e}^{-F/F_\mathrm{sat}}} ,$$

and the sum of $G\,\mathrm{d}F$ over the pulse is the fluence behind the medium:

$$F_\mathrm{out} = F_\mathrm{sat}\,\ln\!\left[1 + G_0\left(\mathrm{e}^{F_\mathrm{in}/F_\mathrm{sat}} - 1\right)\right] .$$

This is the solution of Frantz and Nodvik ([J. Appl. Phys. 34, 2346, 1963](https://doi.org/10.1063/1.1702744)). Three things follow from it:

- **Only $G_0$ and $F_\mathrm{in}$ count.** A medium pumped from one end and one pumped evenly amplify alike if their $G_0$ is the same, and so do a short and a long pulse of the same fluence.
- **It holds for absorption too.** With $G_0 < 1$, strong light bleaches the medium, and $G$ rises towards 1.
- **It chains over passes.** Added up over a pass, the law says $\ln G_0' = \ln G_0 - (F_\mathrm{out} - F_\mathrm{in})/F_\mathrm{sat}$. With $G_0'$ as its small signal gain, the next pass follows the same formula.

For light of several wavelengths that arrive one after the other, each finds the inversion the ones before it left, and there is no closed form in general. The balance of photons stays the same. OPOSSUM's tests compare this case with a separate numerical solution.

## How OPOSSUM computes it

### In a cell

The medium is divided into cells. In each cell the inversion has one value, and so has the gain $g$ at the wavelength of a ray. The host material may absorb as well, with the coefficient $\alpha$. A ray that enters a cell with the energy $E$ and crosses it on the length $l$ leaves with $E\,\mathrm{e}^u$, where $u = (g - \alpha)\,l$. The ions see the energy along the whole way,

$$J = \int_0^l E\,\mathrm{e}^{(g-\alpha) s}\,\mathrm{d}s = E\,l\,\frac{\mathrm{e}^u - 1}{u} .$$

They emit $g\,J/h\nu$ photons, and that is how many ions the cell loses. The part $\alpha J$ heats the host and excites nothing. A negative $g$ excites ions. For the share $b = N_2/N_\mathrm{tot}$ of excited ions in a cell with the volume $V$ of medium, the sum over all rays gives

$$b \;\to\; b\,(1 - s) + s_a , \qquad s = \sum \frac{(\sigma_e + \sigma_a)\,J}{h\nu\,V} , \quad s_a = \sum \frac{\sigma_a\,J}{h\nu\,V} .$$

$s$ is the fluence in the cell in units of $F_\mathrm{sat}$. Since $s_a \le s$, the share stays between 0 and 1 as long as $s < 1$.

### In slices

This step takes the inversion of the cell as constant, so it may only be used for a little light at a time. OPOSSUM collects light, in the order it arrives, until $s$ reaches the thickness $\delta$ in the most exposed cell. That is a slice. Then it brings all cells up to date and starts the next one. If rays that arrive together bring more than a slice can take, they are split.

A slice with the fluence $\Delta F$ takes $(F_\mathrm{out} - F_\mathrm{in})/h\nu$ photons per area from the ions on its path. Without absorption by the host, $\ln G$ therefore falls by exactly

$$\Delta \ln G = -\frac{(G - 1)\,\Delta F}{F_\mathrm{sat}} ,$$

whatever the number of cells. This is the law from above with a finite step. The slices thus solve the law step by step, with the gain at the beginning of each step (Euler's method). Two things follow: thinner slices come closer to the solution, and no photon is lost on the way.

### In the order of arrival

Rays that meet in a cell have to act on it in the right order. The time $t_i$ at which a ray enters the medium does not tell that order: through a tilted face, one side of a beam enters later than the other and still meets the same cells at the same time. OPOSSUM therefore refers the times to a plane across the beam,

$$\tau_i = t_i - \frac{n_g}{c}\,(\mathbf r_i - \bar{\mathbf r}) \cdot \bar{\mathbf d} ,$$

where $\mathbf r_i$ is the point at which the ray enters, $\bar{\mathbf r}$ and $\bar{\mathbf d}$ are the center and the direction of the beam, both weighted by energy, and $n_g$ is the [group index](./group_delay.md) in the medium. For parallel rays of one wavelength, this is the order in every cell.

All rays that a source sends out for the same moment and wavelength pass together, at their mean time. A lens delays the middle of a beam against its edge by a fraction of a picosecond. Without this rule, neighboring rays would cross the same cell one after the other, and the later one would find what the earlier one has left.

### From one arrival to the next

Excited ions also decay by spontaneous emission, $\partial N_2/\partial t = -N_2/\tau_f$, with the fluorescence lifetime $\tau_f$ of the material. Before the rays of the next arrival act on the medium, the share

$$e^{-\Delta t/\tau_f} , \qquad \Delta t = \max(0,\; \tau_i - \tau_\mathrm{latest})$$

of the excited ions is left in all cells, also beside the beam. Here $\tau_\mathrm{latest}$ is the latest arrival of all light so far, in this pass or an earlier one. The first light of an analysis finds the inversion that was entered.

Ions that have decayed absorb again, so the exponent of the gain falls towards that of the unpumped medium of the length $L$:

$$\ln G_0 \;\to\; (\ln G_0 + \sigma_a N_\mathrm{tot} L)\,e^{-\Delta t/\tau_f} - \sigma_a N_\mathrm{tot} L .$$

The ions that a slice has excited so far decay with the others. So the number of photons stays exact, whatever decays in between.

## The error of the slices

Within a slice, the gain is taken as constant although it falls. To see what that costs, measure the fluence that has entered in units of the saturation fluence, $x = F/F_\mathrm{sat}$, and compare the exact $\ln G$ with that of the slices. Let $\varepsilon$ be how much the slices are below. Two effects change it:

- A slice of the width $h$ follows the slope of $\ln G$ at its beginning. What it misses is half the curvature times $h^2$. By the law, the curvature of $\ln G$ is $G\,(G-1)$.
- An error made earlier shrinks. Where the gain is too small, the light extracts less and leaves more behind: the slope of the law changes by $-G\,\varepsilon$.

Together, $\varepsilon' = -G\,\varepsilon + \tfrac{1}{2}\,h\,G\,(G-1)$. How wide a slice is follows from the most exposed cell. In a medium that amplifies this is the last one, where the light is $G$ times as strong, so $h = \delta/G$. In a medium that absorbs it is the first one, so $h = \delta$. With $x_\mathrm{in} = F_\mathrm{in}/F_\mathrm{sat}$ for the whole pulse, the equation has the solution

$$\varepsilon = \frac{\delta}{2}\,(G_0 - 1)\,x_\mathrm{in}\,\mathrm{e}^{-F_\mathrm{out}/F_\mathrm{sat}} \quad (G_0 > 1) .$$

As no photon is lost, what the slices take too much from $\ln G$ is in the light: the fluence behind the medium is too high by $F_\mathrm{sat}\,\varepsilon$. Relative to $F_\mathrm{out}$, and with the same steps for a medium that absorbs, the error of a pass is

$$\frac{\Delta F_\mathrm{out}}{F_\mathrm{out}} = \frac{\delta}{2} \cdot
\begin{cases}
(G_0 - 1)\,\dfrac{F_\mathrm{in}}{F_\mathrm{out}}\;\mathrm{e}^{-F_\mathrm{out}/F_\mathrm{sat}} & \text{if } G_0 > 1 , \\[2ex]
-(1 - G_0)\;\mathrm{e}^{-F_\mathrm{out}/F_\mathrm{sat}} & \text{if } G_0 < 1 .
\end{cases}$$

For weak light, $F_\mathrm{in}/F_\mathrm{out}$ is $1/G_0$. The error is largest there: $\delta/2$ times $1 - 1/G_0$ where the medium amplifies, and $\delta/2$ times $1 - G_0$ where it absorbs. Both stay below $\delta/2$ as long as the cells along the axis are thin; the 16 cells of the default grid add a few percent of the error to it.

![The error over the fluence of the pulse rises to a plateau below half the step and falls to zero for strong light](../../images/saturation_slice_error.svg)

<script type="application/json" class="book-plot">
{{#include ../../plots/saturation_slice_error.json}}
</script>

*Error of the energy behind one pass against the solution of Frantz and Nodvik, for the 16 cells of the default grid along the axis. The blue curve is the same in both plots: $G_0 = 2$ with a step of 0.01.*

The figure shows the three regions:

- **Weak light, up to about one slice.** A pulse that does not fill a slice is a single step, however small it is. Its error grows in proportion to its fluence and does not depend on $\delta$. The small ripples behind the first peak come from the last slice, which is not full.
- **The plateau.** The pulse takes many slices but is still well below $F_\mathrm{sat}$. The error is close to its bound.
- **Strong light.** The medium is used up. The factor $\mathrm{e}^{-F_\mathrm{out}/F_\mathrm{sat}}$ removes the error: however the energy was extracted, in the end all of it is out.

### Over several passes

What one pass takes too much is missing for the next, but as long as the pulse is weak, this hardly matters, and each pass adds its own error. For a pulse that starts at $0.001\,F_\mathrm{sat}$ and crosses a medium with $G_0 = 2$ at the default step, the error of the energy grows like this:

| Pass | 1 | 2 | 4 | 6 | 8 | 10 | 12 | 14 | 16 |
|---|---|---|---|---|---|---|---|---|---|
| Error in % | 0.05 | 0.15 | 0.56 | 0.99 | 1.17 | 0.87 | 0.41 | 0.14 | 0.04 |

It is largest while the pulse begins to saturate the medium, and then the last passes remove it. For gains from 1.1 to 20 per pass and pulses that start at $10^{-5}\,F_\mathrm{sat}$ or more, it stays below 1.3 % at the default step and below 0.75 % at half of it.

### Settings that change the error

| Setting | Effect |
|---|---|
| `Max. fluence per step` $\delta$ | The error of a pass is proportional to $\delta$, the computing time to $1/\delta$: a pass of a medium that amplifies takes about $F_\mathrm{out}/(\delta\,F_\mathrm{sat})$ slices, counted where the beam is strongest. |
| `Cells z` | Hardly any effect on the energy. With few cells, the average over the most exposed cell is lower than the fluence at its end, so the slices get wider: 16 cells and $G_0 = 5$ add 5 % to the error, a single cell doubles it. |
| `Cells x`, `Cells y` and the rays | No effect on the error of the slices, but an error of their own, usually a larger one: see [Rays and cells of a saturating amplifier](../amplifier_resolution.md). |

A single ray may be off by more than the pulse as a whole. Within one slice, the gain falls by up to about $\delta$, and all light in the slice gets the gain of its beginning. For the shape of a pulse, the error is therefore up to $\delta$ instead of $\delta/2$.

## What is exact

[Pulses through a saturated amplifier](./saturated_pulses.md) compares whole pulses with the exact solution. OPOSSUM's tests check these cases to the accuracy of the arithmetic, the first two for media pumped evenly, pumped from one end, reabsorbing and unpumped:

- **One slice** changes $\ln G$ by $-(G-1)\,\Delta F/F_\mathrm{sat}$.
- **Strong light** of 40 $F_\mathrm{sat}$ extracts $F_\mathrm{sat} \ln G_0$, also with a step as coarse as 0.2.
- **A transparent medium**, $G_0 = 1$, stays as it is and passes the light unchanged. In the formulas above, the error has the factor $G_0 - 1$.
- **The photons**: what the light gains, the ions lose, for several wavelengths and with reabsorption.
- **The shape of a pulse** of one wavelength does not change the energy it extracts.

Two more tests approach a limit: a pulse of $10^{-9}$ J/cm² gains $G_0$ to within $10^{-8}$, and extrapolated to a step of zero, the energy is that of Frantz and Nodvik to within $10^{-6}$.

Weak light that arrives after a wait gains what [the formula for the decay](#from-one-arrival-to-the-next) says to within $10^{-12}$, in a pass of its own as well as in one with the light before it.

Two tests send a chirped Gaussian beam through the medium four times and compare the energy behind every pass with an exact solution. Along the axis, extrapolated to a step of zero, it agrees to within $10^{-5}$. In oblique passes that cross in the middle of the medium, extrapolated to cells of zero size as well, it agrees to within $5 \cdot 10^{-4}$.

## Limits

- **Passes one after the other.** A pass is computed as a whole before the next one. If a pass begins before an earlier one has left the medium, both would have to share the inversion; the analysis [warns](../pump_scenarios.md#warnings-of-an-analysis) about it.
- **Converging light.** The order of arrival is that of parallel light. In a strongly focused beam, two rays may meet in one cell in another order than in the next.
- **One wavelength at one time.** A ray carries one wavelength and one time, so a chirped pulse lets its colors act one after the other. Near the shortest possible duration of a pulse, a wavelength has no definite time any more. [Short pulses in an amplifier](./short_pulses.md) derives what that changes. The dispersion inside the medium does not change the order either: it is taken where the light enters.
- **No amplified spontaneous emission.** The light that decaying ions emit is lost. It is not amplified on its way through the medium, and it takes no inversion with it.
- **Ghosts.** In a ghost focus analysis, the ghosts find the inversion the pump left and deplete nothing (see [Pump scenarios](../pump_scenarios.md#effect-on-the-individual-analyses)).
