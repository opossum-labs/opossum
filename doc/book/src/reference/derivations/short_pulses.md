# Short pulses in an amplifier

OPOSSUM sends the colors of a pulse through an amplifier one after the other, each at its own moment. That is right for a long pulse and wrong for a very short one. This page shows why, how much of the computed shift of the spectrum is real in between, and where the limit of OPOSSUM's warning comes from. What to do about it is described in [Is this model right for my amplifier?](../../concepts/amplifier_validity.md#2-is-the-pulse-long-enough-for-its-spectrum).

## In short

- The number that decides is the **stretch** $S$: the duration of the pulse, divided by the shortest one its spectrum allows.
- OPOSSUM shifts the spectrum by the same amount for every chirped pulse, however short. Only the share $\sqrt{1 - 1/S^2}$ of it is real: 75 % at $S = 1.5$, 94 % at 3 and 99.5 % at 10.
- A medium with a narrow gain line answers slowly, so its pulses need more stretch.
- The energy is hardly affected. For a pulse of 40 nm in Ti:sapphire with $G_0 = 2$, the true energy is at most 2 % higher than OPOSSUM says, even without any chirp.
- OPOSSUM warns below a stretch of 10, and earlier if the gain line is narrow.

## When does a color have a moment?

A short click has no pitch: to tell the pitch of a tone, one has to hear it for a while. Light is the same. A color has a definite moment only if the pulse is much longer than the spectrum allows at least.

For a pulse with a Gaussian spectrum of the RMS width $\sigma_\omega$, the shortest possible RMS duration is $1/(2\sigma_\omega)$. A pulse of the RMS duration $\sigma_t$ therefore has the stretch

$$S = 2\,\sigma_t\,\sigma_\omega .$$

Take a pulse with a linear chirp, so that its frequency changes evenly over time, $\omega(t) = \omega_0 + b\,t$, with the chirp rate $b$. The width of its spectrum then has two parts:

$$\sigma_\omega^2 = (b\,\sigma_t)^2 + \frac{1}{4\sigma_t^2} .$$

The first part is the chirp: these colors arrive one after the other. The second part is there at every moment at once, as in the click. With $S$, the first part is

$$b\,\sigma_t = \sigma_\omega\sqrt{1 - \frac{1}{S^2}} .$$

At $S = 10$, 99.5 % of the width of the spectrum is spread over time. At $S = 1$ there is no chirp, and nothing is spread.

## How much of the shift is real

The front of a pulse finds more inversion than its end, so the colors in front gain more and the mean frequency moves towards them. To see by how much, take a thin medium and light that uses up only a little of the inversion. When the fluence $F(t)$ has passed, the exponent of the gain has fallen by $\ln G_0 \cdot F(t)/F_\mathrm{sat}$. The light that comes at the time $t$, with the power $P(t)$ per area, is therefore missing that share, and the mean frequency behind the medium has changed by

$$\Delta\bar\omega = -\frac{\ln G_0}{F_\mathrm{sat}}\,\frac{1}{F}\int \big(\omega(t) - \omega_0\big)\,F(t)\,P(t)\,\mathrm{d}t .$$

For a Gaussian pulse of the fluence $F$ this gives

$$\Delta\bar\omega = -\frac{\ln G_0}{2\sqrt{\pi}}\,\frac{F}{F_\mathrm{sat}}\;b\,\sigma_t .$$

The shift is proportional to $b\,\sigma_t$, the part of the spectrum that is spread over time.

**A ray has one color and one time.** Whatever the chirp, all of the spectrum of OPOSSUM's pulse is spread over time, and nothing is there at once. Its shift is therefore that of $b\,\sigma_t = \sigma_\omega$, the same for every chirp. The real shift is smaller by the factor

$$\sqrt{1 - \frac{1}{S^2}} .$$

| Stretch $S$ | 1.5 | 2 | 3 | 5 | 10 |
|---|---|---|---|---|---|
| Real share of the shift | 75 % | 87 % | 94 % | 98 % | 99.5 % |

Without any chirp, all rays arrive at once and share the inversion. OPOSSUM's shift is then zero, which is right again.

## A medium that answers slowly

So far, the medium answered the light at once. Real ions are set into motion by the light and ring on for a while, like a bell. This memory time $T_M$ is about one over the width of the gain line: 2.9 fs in Ti:sapphire, but 1 ps for a line of 1 nm at a wavelength of 1 µm.

To describe that, one needs the electric field instead of rays. Let $a$ be its amplitude, scaled so that $|a|^2$ is the number of photons per area and time. Without reabsorption,

$$\frac{\partial a}{\partial z} = \tfrac12\,p , \qquad p = \chi * (N_2\,a) , \qquad \frac{\partial N_2}{\partial t} = -\,\mathrm{Re}(a^*\,p) .$$

The ions answer with $p$, which adds to the field and takes from the excited ions $N_2$. The star is a convolution over time: the answer at one moment comes from all the light before it. In frequency, it is a product with $\chi(\omega) = \sigma_e(\omega) + i\,D(\omega)$. Here $\sigma_e$ is the emission cross section that OPOSSUM uses as well, and $D$ turns the phase of the light. $D$ follows from $\sigma_e$ (Kramers–Kronig relation), as the ions cannot answer before the light has come. For a gain line of Lorentzian shape, these are the equations of Maxwell and Bloch, the usual description of short pulses in a laser amplifier.

### The energy

For a pulse whose spectrum is much narrower than the gain line, the equations can be solved for what is left of the excited ions. With $\Phi = |a|^2$,

$$\ln\frac{N_2(\text{after})}{N_2(\text{before})} = -\,\sigma_e\!\int\!\Phi\,\mathrm{d}t \;-\; \sigma_e^2\,T_M\!\int\!\Phi^2\,\mathrm{d}t .$$

The first term is the solution of [Frantz and Nodvik](./saturation.md#the-solution), which OPOSSUM uses. The second one says that a short pulse takes a little more, because the light still profits from the inversion a time $T_M$ earlier. It falls as one over the duration of the pulse and does not matter for stretched pulses.

### A narrow gain line

If the gain line is only about as wide as the spectrum, the medium remembers the light for about as long as the shortest possible pulse lasts. It then mixes up colors that follow each other closely, and the shift needs more stretch. For a line that is $r$ times as wide as the spectrum, the share that is missing is about

$$\frac{1}{2S^2}\left(1 + \frac{1}{r^2}\right)\left(1 + \frac{4}{r^2}\right) .$$

For a wide line, this is the $1/(2S^2)$ of above. The two brackets are fitted to the numerical solution of the equations, for one pass of weak light and a large $S$. They are not derived.

![In Ti:sapphire, the formula and the field agree. If the gain line is only as wide as the spectrum, much more stretch is needed, most of all in eight passes](../../images/short_pulses_share.svg)

<script type="application/json" class="book-plot">
{{#include ../../plots/short_pulses_share.json}}
</script>

*A pulse of 40 nm around 800 nm, weak light, $G_0 = 2$ per pass. "Field" is the numerical solution of the equations above, "formula" is $\sqrt{1 - 1/S^2}$ on top and the one with $r = 1$ below, which holds for a large $S$ only. Reading example: with a stretch of 5, 98 % of OPOSSUM's shift are real in Ti:sapphire. If the gain line were only as wide as the spectrum, just 54 % of it would be real behind eight passes.*

Several passes through a narrow line need even more stretch. Each of them narrows the spectrum, and with the same chirp a narrower spectrum is stretched less.

## The limit of the warning

OPOSSUM [warns](../pump_scenarios.md#warnings-of-an-analysis) about a pulse if

$$S < 10\,\sqrt{\left(1 + \frac{1}{r^2}\right)\left(1 + \frac{4}{r^2}\right)} .$$

By the formula above, the shift then misses as much as at $S = 10$ in a wide line, which is 0.5 % for one pass of weak light. With strong light or many passes, about 5 % may be missing at this limit.

**The stretch** follows from the rays. With the spread $\sigma_\tau$ of their arrival times, it is $S = \sqrt{1 + (2\,\sigma_\tau\,\sigma_\omega)^2}$. The 1 is what rays do not know: the shortest duration, which even a pulse without chirp has. **The width of the gain line** is that of the emission cross section at half of its maximum.

**Higher orders of the spectral phase.** With a strong third or fourth order, many colors arrive at nearly the same moment while a few come much later. The spread $\sigma_\tau$ then makes the pulse look longer than most of its light is, and the warning can come too late.

## OPOSSUM compared with the field

OPOSSUM analyzed five pulses of 40 nm around 800 nm with 0.05 J/cm² in four passes through 2 cm of Ti:sapphire, with $G_0 = 2$ per pass and the red in front. The shift of the mean wavelength is counted from that of the pulse without chirp.

| Pulse | Stretch | Shift, OPOSSUM | Shift, field | Energy, OPOSSUM against field |
|---|---|---|---|---|
| no chirp | 1 | 0 | 0 | 1.8 % too low |
| chirped at the source | 1.5 | 1.62 nm | 1.18 nm | 1.3 % too low |
| 10 mm of glass (N-BK7) on its way | 2.5 | 1.62 nm | 1.49 nm | 0.8 % too low |
| chirped at the source | 3 | 1.62 nm | 1.54 nm | 0.6 % too low |
| chirped at the source | 10 | 1.62 nm | 1.63 nm | 0.1 % too low |

A few millimeters of glass in front of the amplifier are enough for OPOSSUM to give the full shift. The [decay of the inversion](./saturation.md#from-one-arrival-to-the-next) is left out here on both sides.

## How the field solution was checked

- **Against a second program** that follows the ions in time and knows no cross sections. The fields behind two passes agree to $2\cdot10^{-7}$ in 18 cases, from the shortest pulse to a stretch of 10.
- **Against the known limits.** Weak light gains what the cross section says at every wavelength, and a medium with a flat cross section follows Frantz and Nodvik for any duration.

Further reading on the equations: A. Icsevgi, W. E. Lamb, *Propagation of Light Pulses in a Laser Amplifier*, Phys. Rev. **185**, 517 (1969), [10.1103/PhysRev.185.517](https://doi.org/10.1103/PhysRev.185.517).
