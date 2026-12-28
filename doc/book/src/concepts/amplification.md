# Amplification

Laser systems do not only transport light, they make more of it. Where
[absorption](./absorption.md) takes energy *out* of the beam, an amplifier adds energy to it. This
section explains how an amplifying component is represented in OPOSSUM and why it is split across
two places instead of one. For the settings themselves see
[Pump scenarios](../reference/pump_scenarios.md); for the steps to set one up, see
[Model an amplifier](../howto%20guides/model_an_amplifier.md).

## There is no amplifier node

An amplifier is not a node type of its own. Amplification happens inside a component that encloses
a volume of material — currently only within a lens, a wedge or a cylindric lens — because that is where light spends a
path length inside a medium that can hand energy to it.

This follows from what an amplifier head physically is. The same slab of doped glass is a passive
window when it is not pumped and an amplifier when it is; nothing about the component changes
between the two. Giving amplification its own node type would mean the user has to decide which one
a component is *while drawing the model*, and would force a different model for every operating
condition of the same hardware.

## Hardware and operating point

The two halves of an amplifier are therefore kept apart:

**The hardware** — the geometry of the component and the [material](./materials.md) it is made of —
belongs to the node, is drawn on the canvas and travels with the model.

**The operating point** — how hard a component is driven during one particular analysis — belongs
to a *pump scenario*, which is a property of the document rather than of any node. A scenario is
named (e.g., "full power", "half power", "cold alignment") and states, for every amplifying component,
which gain model applies to it.

The gain is what an analysis is *run at*, not what a component *is*.

The practical consequence is that one model can be analyzed at several operating points without
being edited in between. An analyzer is given a list of scenarios and produces one report per
scenario, so the same chain at full and at half pump power is a single run and two reports that can
be compared directly. A component no scenario mentions behaves exactly like the passive optic it is,
which is why adding amplification to OPOSSUM changed no existing model's result.

![One model analyzed at three pump scenarios, with one report each](../images/amplification_operating_points.svg)

## Gain models

The gain model a scenario assigns to a component decides what the gain may depend on. Three models are
available today:

| | Constant gain | Monochromatic small signal gain | Spectral gain |
|---|---|---|---|
| Depends on the path through the medium | no | yes | yes |
| Depends on where a ray crosses the pumped region | no | yes | yes |
| Depends on the wavelength | no | no | yes |
| Needs spectroscopic data of the material | no | no | yes |
| Saturates | no | no | yes, unless turned off |
| Usable in an energy flow analysis | yes | no, refused | no, refused |

### The "ideal" amplifier

The simplest gain model available today is a constant one: it multiplies the energy passing through
the medium by a fixed factor. That factor is independent of wavelength, independent of the path
length the light actually takes through the medium, and independent of how much energy has already
been extracted — the medium has no state that a pass could deplete.

This is deliberately a bookkeeping model, not a description of an amplifier. It is the right tool
for laying out a chain and seeing where the energy of a system ends up, and the wrong tool for
designing a single amplifier head. Saturation, in particular, is absent: an ideal amplifier will
happily turn a joule into a kilojoule if the factor says so.

### The monochromatic small signal gain model

The constant gain model is deliberately unphysical — it is a bookkeeping tool. The monochromatic
small signal gain model is the first step towards a physical description of a laser amplifier.

**Inversion field.** A pumped medium has more atoms in the upper laser level than the lower one.
That population inversion is what a passing photon can stimulate: the local gain per unit path
length is g(r) = g₀ × β(r), where g₀ is the peak gain coefficient the model carries and
β(r) ∈ [0, 1] is the normalized pump shape — how strongly pumped that point is relative to the
peak. For a spatially non-uniform pump, OPOSSUM discretizes β onto a three-dimensional grid so
that two parallel rays at different radial positions pick up different gain.

**Two phases.** Before any ray is traced, OPOSSUM builds the inversion shape from the pump
source. During ray tracing, each ray accumulates a gain factor exp(∫ g₀ × β ds) along its actual
path through the medium — a voxel-exact integration. The path is the ray's real geometric path,
not an on-axis approximation, so off-axis and angled rays see the correct medium thickness
automatically.

![Constant gain gives every ray the same factor; small signal gain depends on where and along which path a ray crosses the pump shape](../images/amplification_gain_models.svg)

**Pump profiles.** The pump source defines only the *shape* β — the peak gain coefficient g₀ is
stated once on the model. A constant pump is the shapeless case: β = 1 throughout the medium, no
grid needed, and the model integrates over the exact chord each ray travels. An analytic pump
composes a transversal profile (flat or super-Gaussian across the aperture) with a longitudinal
profile (flat or Lambert-Beer along the propagation axis, for end-pumped or side-pumped
geometries). The model samples that shape on a grid of its own.

**Monochromatic.** The gain coefficient g₀ is wavelength-independent — all wavelengths in a
polychromatic beam receive the same gain. The [spectral gain model](#the-spectral-gain-model) lifts this.

**Why energy analysis is excluded.** The gain a ray accumulates depends on the path it takes —
an off-axis ray through the edge of a Gaussian gain profile picks up less than an on-axis ray.
An energy flow analysis carries no spatial or geometric information about rays; it cannot determine
this, and silently averaging over it would give the wrong answer. Energy flow analysis therefore
refuses a model that includes a small signal gain component, rather than silently returning an
incorrect result.

**Still ideal.** This model is called *small signal* because it assumes the signal is too weak to
change the inversion. The gain field is built from the pump alone and is not modified as rays pass
through. That overstates the gain for strong pulses, where the first pass depletes the medium for
subsequent ones. The spectral gain model lifts this as well.

### The spectral gain model

The spectral gain model computes the gain from what the medium is made of. It reads the emission and
absorption cross sections $\sigma_e(\lambda)$ and $\sigma_a(\lambda)$ and the dopant density
$N_\mathrm{tot}$ from the [spectroscopic properties](../reference/materials.md#spectroscopic-properties)
of the material. Where $N_2$ of the ions per volume are excited, a ray of the wavelength $\lambda$ gains
per length

$$g(\lambda) = \sigma_e(\lambda)\,N_2 - \sigma_a(\lambda)\,(N_\mathrm{tot} - N_2) .$$

The pump source again gives only the shape β. The model adds the scale: $N_2 = N_{2,\mathrm{max}}\,\beta$,
where $N_{2,\mathrm{max}}$ is the density of excited ions at the peak of the pump. A ray gains
$\exp(\int g\,\mathrm{d}s)$ along its path, as in the small signal model, but with the inversion it finds
there when it arrives.

**One number sets the inversion.** $N_{2,\mathrm{max}}$ is rarely known. What is known of an amplifier is
usually its small signal gain or its stored energy, so the model takes one of these two:

![An axial gain refers to one pass along the crystal axis, a stored energy to all excited ions of the medium](../images/amplification_inversion_level.svg)

- The **axial gain** $G_0$ is the small signal gain of one pass along the crystal axis: through the
  middle of the aperture, along the local z axis of the component, over the length $L$ it runs in the
  medium. At a reference wavelength it fixes the density by
  $$\ln G_0 = (\sigma_e + \sigma_a)\,N_{2,\mathrm{max}} \int \beta\,\mathrm{d}s - \sigma_a\,N_\mathrm{tot}\,L .$$
- The **stored energy** is the photon energy at the reference wavelength times the number of excited
  ions in the whole medium:
  $$E_\mathrm{sto} = h\nu\,N_{2,\mathrm{max}} \int \beta\,\mathrm{d}V .$$

The reference wavelength is the peak of the emission cross section unless another one is set.

**What follows from it.** With $N_{2,\mathrm{max}}$ known, all other quantities follow, and the user
interface shows them below the settings. They tell whether an operating point is plausible. Take a
Ti:sapphire crystal, 2 cm long and 1 cm in diameter, with $3.33 \cdot 10^{19}$ ions per cm³, pumped
uniformly to $G_0 = 5$. At the emission peak of 794 nm, $\sigma_e$ is $2.33 \cdot 10^{-19}$ cm² and
reabsorption is negligible:

| Quantity | Relation | Value |
|---|---|---|
| Gain coefficient | $g_0 = \ln G_0 / L$ | 0.805 cm⁻¹ |
| Density of excited ions | $N_{2,\mathrm{max}} = g_0/\sigma_e$ | 3.45 · 10¹⁸ cm⁻³ |
| Share of excited ions | $N_{2,\mathrm{max}}/N_\mathrm{tot}$ | 10.4 % |
| Saturation fluence | $F_\mathrm{sat} = h\nu/(\sigma_e+\sigma_a)$ | 1.07 J/cm² |
| Stored fluence on the axis | $h\nu\,N_{2,\mathrm{max}}\,L = F_\mathrm{sat} \ln G_0$ | 1.73 J/cm² |
| Stored energy | stored fluence × cross section | 1.36 J |

**There are only so many ions.** No more than all of them can be excited, so
$N_{2,\mathrm{max}} \le N_\mathrm{tot}$. A gain or an energy beyond that is refused when it is entered, and
the message states the largest value possible. The same holds for a change to the component: thinning a
crystal until it can no longer reach the gain set for it is refused as well.

**Gain narrowing.** The gain enters the exponent, so the wavelengths at the peak of the cross section
gain far more than those beside it, and a broad spectrum becomes narrower the more it is amplified. For a
Gaussian spectrum of the width $s_\mathrm{in}$ (standard deviation in frequency) centered on the peak,
and a cross section that falls off there as $\sigma_e \approx \sigma_0\,(1 - \Delta\nu^2/2\Gamma^2)$, the
width behind the gain $G$ is

$$\frac{1}{s_\mathrm{out}^2} = \frac{1}{s_\mathrm{in}^2} + \frac{\ln G}{\Gamma^2} .$$

A narrower spectrum also limits how short the pulse can be compressed afterwards.

![A Gaussian spectrum of 100 nm width narrows to 53 nm behind a gain of a million in Ti:sapphire](../images/amplification_gain_narrowing.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/amplification_gain_narrowing.json}}
</script>

*A Gaussian spectrum of 100 nm full width at half maximum around 800 nm, behind different small signal
gains $G$ at the emission peak of Ti:sapphire. Each curve is scaled to its own maximum; the legend gives
its full width at half maximum. Computed as $G^{\sigma_e(\lambda)/\sigma_e(794\,\mathrm{nm})}$ from
[OPOSSUM's Ti:sapphire data](../reference/ti_sapphire_data.md), without reabsorption.*

**An unpumped medium absorbs.** With no ion excited, the second term of $g(\lambda)$ remains, and the
medium attenuates light its ions absorb. This differs from a component without a gain model: there the
ions are not modeled at all, and only the absorption model of the material acts.

**The light depletes the medium.** The inversion that a part of a pulse has used up is missing for the light
behind it. The front of a strong pulse therefore gains more than its tail, and a later pass less than an
earlier one. OPOSSUM lets the rays act on the medium in the order they arrive and brings the inversion up to
date on the way. For light of one wavelength, the gain then follows the solution of Frantz and Nodvik: it
depends not only on the inversion the pump left, but also on the fluence that has already passed. The
depletion can be turned off. Every pass then gains the small signal gain, which is right as long as the
fluence stays far below $F_\mathrm{sat}$.

An energy flow analysis refuses this model for the same reason as the small signal model.

## Every pass through the medium counts

Whichever model applies, the gain acts once per traversal of the medium, not once per analysis: the
constant factor, or the factor exp(∫ g ds) along the path of that pass. Sending light through
the same head several times — a multipass amplifier, modeled with
[reference nodes](../reference/nodes/reference_node.md) — applies it once per pass. With the constant
and the small signal model, a later pass sees the same medium as the first: a ray that crosses the head
three times along the same path picks up the single-pass gain three times. With the spectral gain model, a
later pass finds only the inversion the earlier ones left, and gains less.

The same is true in a [ghost focus analysis](../reference/analyzers.md). A stray reflection that
runs back through a pumped head picks up the gain on that pass just like the main beam. This matters
more than it may sound: a ghost is dangerous because of the fluence it carries onto a surface, and a
ghost that has crossed an amplifier more often than the main beam carries correspondingly more of
it. Counting those passes as unamplified would understate exactly the hazard the analysis exists to
find. With the spectral gain model, only the main beam depletes the medium. A ghost gains from the inversion
the pump left, so in a medium that amplifies its gain is an upper limit.

The figure shows the gain without depletion:

![A multipass amplifier and a ghost both pick up the gain on every pass through the head](../images/amplification_every_pass.svg)

## Absorption and gain together

A doped gain medium is the case where both effects act at once, and they come from different places:
the **gain** comes from the dopant and is set by the [pump scenario](../reference/pump_scenarios.md),
while the [**absorption**](./absorption.md) is a property of the surrounding **host material**. In a
real amplifier head the doped glass still absorbs at the signal wavelength; representing that
faithfully means letting the two coexist.

OPOSSUM applies them together on a single traversal of the medium. As long as the light does not deplete
the medium, both act multiplicatively on the ray energy and commute, so the net factor over one pass is
simply their product — the gain exp(∫ g ds) from the dopant times the transmittance T(λ, L) of the host
material. With depletion, what a ray extracts at a place depends on the energy it still has there. Gain and
absorption then act together in every cell along the path.

A component may carry either effect, both, or neither. With neither it is the passive optic it always
was; with only a host-material absorption it attenuates but does not amplify; with a gain model named
by the scenario *and* an absorbing host material it does both at once.

With the spectral gain model, the absorption by the dopant itself is part of the gain, through $\sigma_a$.
The absorption model of the material must then hold the losses of the host only; a measured absorption
spectrum of the doped crystal would count the absorption of the dopant twice.

*Next: with the model, the light and what the components do to it in place,
[What is measured?](./measuring.md) turns to what an analysis gives back.*
