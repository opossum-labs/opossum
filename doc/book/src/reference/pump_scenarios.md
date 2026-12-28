# Pump scenarios

A pump scenario is a named operating point of a model: it states, for every amplifying component,
how strongly that component amplifies during one analysis. Scenarios belong to the document, not to
any node, and are stored in the `.opm` file. For the reasoning behind that split see
[Amplification](../concepts/amplification.md); for the steps to set one up, see
[Model an amplifier](../howto%20guides/model_an_amplifier.md).

A scenario consists of a name and, per node, a gain model and a pump. A node no scenario mentions is analyzed
exactly like the passive component it is.

## Managing scenarios

Scenarios are created by typing a name in the "New scenario name" field at the top of the pump
scenario panel and pressing **Add** (or Enter). An existing scenario can be **duplicated** — button
with the copy icon (⧉) next to the delete button on the scenario card, or via **right-click →
Duplicate** on the card — which creates a copy of the scenario, including all its node
configurations, with " (copy)" appended to the name. Both the original and the copy can then be
edited independently. Duplicating is undoable.

## Gain models

`None`
: No amplification. The default, and what every node not named by the scenario falls back to. A node
  set to `None` behaves like the passive optic it is.

`Const`
: A constant energy gain. The energy of the light passing the medium is multiplied by the gain
  factor, once per traversal of the medium.

    `gain factor`
    : The factor the energy is multiplied by. Must be finite and non-negative; `1.0` is neutral, so
      selecting `Const` does not change a result until the factor is set. The factor does not depend
      on wavelength, on the path length through the medium, or on how much energy was already
      extracted — see [Amplification](../concepts/amplification.md) for what this model is and is not
      good for.

`Small-Signal-Gain`
: An unsaturated gain with one coefficient for all wavelengths. Each ray accumulates the gain
  exp(∫ g₀ β ds) along its path through the medium, where β is the shape the [pump](#pump) gives. See
  [Amplification](../concepts/amplification.md#the-monochromatic-small-signal-gain-model).

    `Peak gain g₀`
    : The gain coefficient where the pump is strongest, e.g. in `1/m` or `1/cm`. Must be finite; a
      negative value describes an absorbing medium. Default: 0, which changes no result.

    `Cells x`, `Cells y`, `Cells z`
    : The grid the shape of the pump is resolved on. Default: 32 × 32 × 16. A finer grid follows an
      `Analytic` pump more closely; with a `Const` pump the grid has no effect.

`Spectral-Gain`
: An unsaturated gain that depends on the wavelength, computed from the cross sections and the dopant
  density of the material. See
  [Amplification](../concepts/amplification.md#the-spectral-gain-model). The material needs
  [spectroscopic properties](./materials.md#spectroscopic-properties); without them the model cannot be
  selected.

    `Inversion given by`
    : `Axial gain` or `Stored energy`, the quantity that sets how strongly the medium is inverted.
      Switching converts the current inversion to the other quantity, so it changes no result. If no ion
      is excited, for example in an unpumped medium, the new quantity starts at a gain of 1 or an energy
      of 0.

    `Axial gain G₀`
    : The small signal energy gain of one pass along the crystal axis at the reference wavelength.
      Must be positive. Default: 1.

    `Stored energy`
    : The energy stored in all excited ions of the medium, counted with the photon energy at the
      reference wavelength. Must not be negative.

    `Reference wavelength`
    : The wavelength the axial gain or the stored energy refers to. Empty means the peak of the emission
      cross section. It must lie within both cross section tables of the material.

    `Cells x`, `Cells y`, `Cells z`
    : The grid the medium is resolved on, whatever the pump. Default: 32 × 32 × 16. A finer grid
      follows the shape of the pump and the edge of the medium more closely.

### Quantities that follow from the inversion

Below the settings of a `Spectral-Gain`, the editor shows what they amount to. The values follow every
change to the model, the pump, the material and the geometry of the component.

| Shown as | Meaning |
|---|---|
| Reference wavelength | the wavelength in use, also when the field is empty |
| Excited ions at the pump peak | share $N_{2,\mathrm{max}}/N_\mathrm{tot}$ of the dopant ions |
| Their density | $N_{2,\mathrm{max}}$ |
| Gain coefficient at the pump peak | $\sigma_e N_{2,\mathrm{max}} - \sigma_a (N_\mathrm{tot} - N_{2,\mathrm{max}})$; negative where the medium absorbs |
| Saturation fluence | $h\nu/(\sigma_e + \sigma_a)$ |
| Stored energy | $h\nu\,N_2$ summed over the medium |
| Axial gain G₀ | the gain of one pass along the crystal axis; below 1 where the medium absorbs |
| Stored fluence on the axis | $h\nu \int N_2\,\mathrm{d}s$ along the crystal axis |

If the crystal axis misses the medium, as in a component with a central bore, the last two do not exist.
The inversion can then only be given as a stored energy.

### Refused settings

A `Spectral-Gain` that the medium cannot provide is refused when it is set, and so is a change to the
pump, the material or the geometry that makes it impossible. The model keeps its previous state, and the
log names the component and the reason:

| Message | What to do |
|---|---|
| material … has no spectroscopic properties | choose a laser material, or add the data in the Material Editor |
| the cross section is tabulated from … to …, not at … | choose a reference wavelength within both tables |
| both cross sections of material … are zero at … | choose a reference wavelength at which the ions emit or absorb |
| an axial gain of … needs … % of the dopant ions … excited | stay below the gain the message names, or use a longer or more highly doped medium |
| a stored energy of … needs … % of the dopant ions … excited | stay below the energy the message names, or use a larger or more highly doped medium |
| an axial gain of … is less than the unpumped medium transmits | choose a gain above the transmission the message names |
| the pump does not reach the crystal axis | give the stored energy instead |

In an analysis, a ray whose wavelength lies outside a cross section table stops the run with an error
that names the material.

## Pump

`Small-Signal-Gain` and `Spectral-Gain` read how the medium is pumped. For them the editor offers the
setting **Pump**, which states only the *shape* of the inversion, β between 0 and 1. How strong the
inversion is, and the grid it is resolved on, belong to the gain model.

`Unpumped`
: No inversion. With `Small-Signal-Gain` the component does not amplify; with `Spectral-Gain` it absorbs
  as its ions do. This is the default, so a pump has to be chosen before a component amplifies.

`Const`
: The medium is inverted uniformly, β = 1.

`Analytic`
: β is the product of a transversal and a longitudinal profile, each with a maximum of 1.

    `Transversal profile`
    : Across the aperture. `Flat` is uniform. `SuperGaussian` is a spot
      $\exp\bigl(-(r^2/2\sigma^2)^p\bigr)$, elliptical where σx and σy differ:

        `σx`, `σy`
        : The standard deviations of the spot for an order of 1. Must be positive.

        `Center x`, `Center y`
        : The center of the spot relative to the axis of the component.

        `Order (1 = Gaussian)`
        : The exponent $p$. Larger values give a flatter top with steeper edges. Must be positive.

        `Rotation`
        : The angle the spot is turned by.

        `Rectangular flanks`
        : Makes the spot the product of a profile along x and one along y, for rectangular pump beams.

    `Longitudinal profile`
    : Along the axis of the component. `Flat` is uniform. `LambertBeer` decays as $\exp(-\alpha z)$ from
      the end the pump enters through:

        `Absorption α`
        : The absorption coefficient of the medium for the pump light. Must be finite and not negative.

        `Pumped from`
        : `Forward`: the pump enters at the front of the component. `Backward`: it enters at the rear.

## Which components can amplify

Only nodes that enclose a volume of material can carry a gain model:

- [Spherical lens](./nodes/spherical_lens.md)
- [Wedge](./nodes/wedge.md)
- [Cylindric lens](./nodes/cylindric_lens.md)

This follows from the node type itself, not from a list maintained in the user interface, so a node
type gaining a volume in the future becomes usable as an amplifier without anything else being
changed. Other node types do not offer the setting.

**Amplifier candidate.** Marking a node as an amplifier is bookkeeping for the user interface: it
determines which nodes the scenario editor offers a row for and what the canvas shows on the node.
It is not what makes a component amplify. The analysis reads the gain model in the scenario and
nothing else — worth knowing when a model is built in code, where the marking is optional.

## Running an analysis in a scenario

Each analyzer carries a list of the scenarios it is run in, alongside its own configuration (see
[Analyzers](./analyzers.md)). The list behaves as follows:

- **One report per scenario**, produced in the order the scenarios are listed. The report's analysis
  type is extended by the scenario's name, e.g. `Energy Analysis - full power`, so the reports of one
  model at different operating points are told apart by their title.
- **An empty list means a single passive run** — the behaviour of every analyzer before scenarios
  existed. This is not an error and needs no scenario to be defined.
- Every run starts from the same model state, so scenarios do not influence one another regardless of
  the order they are listed in.
- Deleting a scenario removes it from the selection of every analyzer that referred to it. An
  analyzer pointing at a scenario that does not exist is reported as an error before the analysis
  starts, rather than silently running passively.

## Effect on the individual analyses

`Const` is evaluated in all three analyses:

Energy Analysis
: The spectrum passing the component is scaled by the gain factor.

Ray Tracing Analysis
: Every ray of the bundle inside the medium is scaled by the gain factor, between the entrance and
  the exit surface of the component.

Ghost Focus Analysis
: As in ray tracing, and applied on every pass — including the reflected paths. A ghost that crosses
  a pumped medium twice more than the main beam is amplified twice more.

`Small-Signal-Gain` and `Spectral-Gain` are evaluated in ray tracing and ghost focus analysis only:

Energy Analysis
: **Not supported.** The gain depends on the path each ray takes through the medium; an energy
  flow analysis carries no spatial or geometric information about individual rays and cannot
  determine it. A model that assigns one of the two to a component returns an error when an
  Energy Analysis is run on it.

Ray Tracing Analysis
: The gain factor for each ray is computed by integrating the local gain coefficient along the ray's
  actual path through the medium, for `Spectral-Gain` at the wavelength of the ray. Rays that do not intersect the medium's volume are unaffected.

Ghost Focus Analysis
: As in ray tracing, computed independently on every pass — including reflected ghost paths. A
  ghost that traverses a pumped component picks up gain on each crossing.
