# Is this model right for my amplifier?

OPOSSUM computes how a pulse uses up the inversion of an amplifier, pass after pass
([Amplification](./amplification.md) explains how). Like every model, it leaves some physics out. In many amplifiers
that does not matter, in some it does. This page helps you find out which kind yours is, with a few numbers you know
before the first run.

## What you can trust

| Result | You can trust it if | It is then right to about |
|---|---|---|
| **Energy** | the beam hardly spreads between the passes, or you image it from pass to pass | 1 to 2 % |
| **Spectrum** | the pulse is at least ten times as long as its spectrum allows, and no two passes meet in the medium | 5 % of its shift |
| **Peak fluence** | the beam hardly spreads, and your rays form [a grid that fits the cells](../reference/amplifier_resolution.md#the-peak-fluence) | 1 % |

**Be careful with the peak fluence**, the highest energy per area in the beam. With the usual settings, OPOSSUM often gives
10 to 30 % too much. In a beam with a flat top it can also give far too *little*: such a beam forms bright rings on its way,
which rays do not show. The true peak can then be more than three times as high. Do not decide about damage by this
number alone.

## Four checks before the first run

| Question | Your number | No problem | Does OPOSSUM warn? |
|---|---|---|---|
| [1. Does the beam spread between the passes?](#1-does-the-beam-spread-between-the-passes) | the way of the light from the first to the last pass | if it lies below the line of your beam in the figure | no |
| [2. Is the pulse long enough for its spectrum?](#2-is-the-pulse-long-enough-for-its-spectrum) | its duration, divided by the shortest one its spectrum allows | 10 or more | yes |
| [3. Do two passes meet in the medium?](#3-do-two-passes-meet-in-the-medium) | the duration of the pulse, divided by the time between two passes | 0.5 or less | yes |
| [4. Is the medium neodymium or a glass?](#4-is-the-medium-neodymium-or-a-glass) | – | Ti:sapphire | no |

The first check matters most: diffraction can cause the largest error of all, and OPOSSUM does not notice it.

### 1. Does the beam spread between the passes?

**What happens.** OPOSSUM's rays run straight. A real beam spreads on its way, by diffraction. When it comes back to the
medium, it is wider and less bright in the middle than OPOSSUM says.

**How to check.** Add up the way of the light from the first to the last pass, and find your beam in the figure. As long
as the way lies below its line, the result is right to 5 %.

![The allowed way grows with the square of the beam radius; a narrow pump spot or a flat-top beam allows much less](../images/amplifier_validity_diffraction.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/amplifier_validity_diffraction.json}}
</script>

*For light of 800 nm that is collimated in the first pass, up to eight passes and a small signal gain of up to 2.5 per pass.
**Wide pump spot:** a Gaussian beam in a medium that is pumped evenly and at least twice as wide as the beam. **Narrow pump
spot:** a Gaussian beam in a medium that is pumped only where the beam runs. **Flat-top beam:** in the least favorable pump
spot. Reading example: for the energy, a Gaussian beam with a radius of 5 mm may travel 27 m in a wide pump spot, but only
11 m in a narrow one.*

At another wavelength, multiply the allowed way by 800 nm and divide it by your wavelength.

**Too much or too little?** That depends on the pump spot. In the amplifier of the
[how-to guide](../howto%20guides/ti_sapphire_multipass.md), where the light travels 12 m with a beam radius of 2 mm, OPOSSUM
would give:

| Pumped region | Energy | Peak fluence |
|---|---|---|
| the whole crystal, as in the guide | 7 % too low | 38 % too high |
| a spot as wide as the beam | 10 to 12 % too high | 23 to 145 % too high |

In a widely pumped crystal, the spreading beam reaches fresh ions, which OPOSSUM's rays leave behind. In a narrow spot, it
leaves the pumped region.

**What helps.** Image the beam from pass to pass with lenses, so that every pass gets an image of the one before. The beam
then has the same size every time, and this error vanishes, however long the way is. If you cannot do that, use a larger
beam: twice the radius allows four times the way.

### 2. Is the pulse long enough for its spectrum?

**What happens.** In a chirped pulse, the colors arrive one after the other. The first ones find more inversion than the
last ones, so [the spectrum shifts](./amplification.md#the-colors-of-a-chirped-pulse). OPOSSUM computes it this way for
every pulse. But if a pulse is very short, all its colors are in the medium at once and share the inversion. The spectrum
then shifts less than OPOSSUM says, and the energy is a little higher.

**How to check.** The shortest duration a spectrum allows is $0.44\,\lambda^2/(c\,\Delta\lambda)$, with its width
$\Delta\lambda$ (full width at half maximum). For 40 nm at 800 nm that is 24 fs. Your pulse should be at least 10 times as
long. OPOSSUM checks this in every pass and [warns](../reference/pump_scenarios.md#warnings-of-an-analysis) if it is not.

![A pulse of 24 fs does not shift to the red at all, one of 250 fs as far as OPOSSUM says](../images/amplifier_validity_short_pulses.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/amplifier_validity_short_pulses.json}}
</script>

*A pulse with a spectrum of 40 nm in eight passes through Ti:sapphire with $G_0 = 2$, red in front. "Real pulse" comes from a
program that computes the electric field of the pulse. OPOSSUM gives the same shift for every chirped
pulse, however short, and none without any chirp. Reading example: at 50 fs, the spectrum shifts by 2.2 nm, while OPOSSUM says 2.6 nm.*

A medium with a **narrow gain line** answers more slowly and needs longer pulses: 32 times the shortest duration if the line
is as wide as the spectrum, 92 times if it is half as wide. OPOSSUM's warning takes that into account.
[Short pulses in an amplifier](../reference/derivations/short_pulses.md) derives these limits.

**What helps.** Stretch the pulse, for example with a larger
[group delay dispersion](../reference/source_distributions/spectral_phase.md) of the source. The stretched pulses of a
chirped pulse amplifier are far on the safe side. Be more careful if the third or fourth order of the spectral phase
dominates: OPOSSUM then takes the pulse for longer than it is, and its warning may come too late.

### 3. Do two passes meet in the medium?

**What happens.** OPOSSUM computes one pass after the other. If a pulse is so long that its front comes back before its end
has left, two passes are in the medium at the same time and share its inversion. The spectrum then shifts *more* than OPOSSUM
says, and the energy is lower.

**How to check.** Light needs 3.3 ns for a meter. Divide the duration of the pulse by the time from one pass to the next. Up
to 0.5 there is no problem. OPOSSUM checks this as well and warns.

![Up to half the time between two passes, OPOSSUM is right; a pulse twice as long as that time has 2.5 % less energy](../images/amplifier_validity_overlap.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/amplifier_validity_overlap.json}}
</script>

*A chirped pulse of 40 nm, red in front, in four passes through the crystal of the how-to guide, always in the same direction.
"Real pulse" comes from a program in which all passes share the inversion at every moment. Reading example: a pulse as long as
the time between two passes shifts by 2.5 nm instead of 1.8 nm, but its energy is only 0.5 % lower.*

A pulse of a single wavelength suffers earlier, because two passes also interfere. If it is as long as the time between two
passes, OPOSSUM gives 3 % too much energy behind two passes with $G_0 = 2$.

**What helps.** A longer way between the passes, or a shorter pulse.

**The same light over two paths** interferes as well, for example if the two arms of an interferometer come together in front
of the medium. OPOSSUM adds up the energies of both. If they are equally strong, the true fluence lies anywhere between zero
and twice that value. OPOSSUM warns about this, too. Join the arms behind the medium, or make one of them longer. For a pulse of
40 nm, 22 µm are enough ([more about this warning](../reference/pump_scenarios.md#warnings-of-an-analysis)).

### 4. Is the medium neodymium or a glass?

**What happens.** OPOSSUM assumes two things about the ions that amplify the light: all of them are alike, and each one is
free again at once after it has amplified. In Ti:sapphire, both hold. In neodymium, an ion needs a moment until it is free
and absorbs light until then. In a glass, every ion sits in a slightly different place and amplifies slightly different
wavelengths, so a single wavelength does not reach them all.

| Medium | Light | OPOSSUM's energy |
|---|---|---|
| neodymium, crystal or glass | pulses shorter than a few nanoseconds | up to 6 % too high |
| neodymium glass | a single wavelength | up to 22 % too high |
| neodymium glass | a chirped pulse as wide as the gain line, one or two passes | right to 2 %, but not the shift of its spectrum |

**What helps.** Use a chirped pulse that covers the gain line. Otherwise, take OPOSSUM's energy as an upper limit.

## An example: the amplifier of the how-to guide

The [guide](../howto%20guides/ti_sapphire_multipass.md) sends a pulse of 5 mJ four times through a Ti:sapphire crystal. The
beam has a radius of 2 mm and is not imaged. These are its numbers:

| Check | Number | Result |
|---|---|---|
| 1. Beam | 12 m from the first to the last pass; allowed are 4.4 m for the energy and 3.5 m for the peak fluence | **too far** |
| 2. Pulse | 236 ps / 24 fs = 10 000 | fine |
| 3. Passes | 236 ps / 13.6 ns = 0.02 | fine |
| 4. Medium | Ti:sapphire | fine |

So the spectrum can be trusted, the energy only roughly, and the peak fluence not at all. A more complete calculation confirms
it: OPOSSUM's energy is 6 % too low, and its peak fluence 40 % too high. Most of this comes from diffraction, and about
5 % of the peak fluence from the settings. With a radius of 5 mm in an evenly pumped crystal, diffraction would cost only
0.2 % of the energy.

## What else is left out

These effects are smaller in most amplifiers. OPOSSUM does not warn about them.

| Left out | When it matters | What it does |
|---|---|---|
| **Nonlinear refractive index** (B-integral) | very intense light | The beam focuses itself, and the true peak fluence is higher. In the example it is 4 % higher, for a B-integral of 0.1 rad. |
| **Thermal lens** | many shots per second | The warm medium focuses the beam, and the true peak fluence is higher. With 1 W of heat in a pump spot of 5 mm diameter, it is 5 % higher after 0.7 m. If you know the focal length, put an ideal lens next to the medium. |
| **Amplified fluorescence** (ASE) | media pumped much wider than they are long, such as disks | The inversion decays faster than the fluorescence lifetime says, 3 to 4 times as fast in a disk five times as wide as long with a gain of 2 to 2.5. |
| **Polarization** | light that is not polarized as the cross sections assume | The true gain is lower. The data of Ti:sapphire hold for light polarized along the c axis. |
| **Memory of the medium** | a very short [narrowband pulse](../reference/source_distributions/spectral_distributions.md#narrowband-pulse): below 27 ps for a gain line of 1 nm at 1 µm, half of that for a line twice as wide, and below 80 fs in Ti:sapphire | The ions follow the light with a short delay. OPOSSUM's energy can then be off by more than 1 %: too low behind one strong pass, too high behind many weak ones. For many passes, give the source the spectrum of the pulse instead of a single wavelength. |
| **Saturation by ghosts** | strong ghosts in a [ghost focus analysis](./amplification.md#every-pass-through-the-medium-counts) | They take no inversion. |

The decay of the inversion between the passes is *not* left out,
[OPOSSUM computes it](./amplification.md#how-opossum-computes-it).

## Your input counts more

An uncertain input usually costs more than the model. If the pump energy is 10 % higher than you think, the energy behind
four passes changes by 5 to 37 %. Published cross sections of Ti:sapphire differ by up to 29 %. So measure the small signal
gain of your amplifier if you can, and enter it as `Axial gain G₀`.

## Where the limits come from

OPOSSUM's model was compared with programs that compute what it leaves out: the beam as a wave, the electric field of the
pulse, all passes at once, and ions that are not alike. This was done for one to eight passes, small signal gains from 1.25 to
2.5 per pass, and weak as well as strong pulses. The limits hold for the least favorable of these cases, so yours may allow
more. They hold for media that do not absorb the light they amplify, such as Ti:sapphire and neodymium, but not for ytterbium.
