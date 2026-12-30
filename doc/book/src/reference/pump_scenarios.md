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
: A gain that depends on the wavelength and saturates: the light depletes the medium. It is computed from
  the cross sections and the dopant density of the material. See
  [Amplification](../concepts/amplification.md#the-spectral-gain-model). The material needs
  [spectroscopic properties](./materials.md#spectroscopic-properties); without them the model cannot be
  selected.

    `Inversion given by`
    : `Axial gain` or `Stored energy`, the quantity that sets how strongly the medium is inverted when the
      first light arrives. Switching converts the current inversion to the other quantity, so it changes no
      result. If no ion is excited, for example in an unpumped medium, the new quantity starts at a gain of
      1 or an energy of 0.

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
      follows the shape of the pump and the edge of the medium more closely. If the light depletes the
      medium, a finer grid across the beam also needs more rays. The tooltip of the three fields says how
      many: 4022 for the default grid and a beam that fills a round aperture, fewer for a narrower beam
      in proportion to its area. How to choose both is described in
      [Rays and cells of a saturating amplifier](./amplifier_resolution.md).

    `Light depletes the medium`
    : Whether the light uses up the inversion, so that the later parts of a pulse and later passes find
      what the earlier ones left, less what [decays](../concepts/amplification.md#how-opossum-computes-it) in
      between. On by default. Turned off, nothing decays, and every pass finds the medium as the pump left
      it and gains the small signal gain, whatever its energy. What the depletion does to a pulse is shown
      in [Saturation](../concepts/amplification.md#saturation). In an `.opm` file: `depletion`.

    `Max. fluence per step (share of F_sat)`
    : How much light a cell sees before its inversion is brought up to date, as a share of the saturation
      fluence. Must lie between 0 and 1. Default: 0.01. Shown only while the light depletes the medium. In
      a medium that amplifies, the energy comes out too high. With the default grid, one pass adds at most
      about half the step: 0.5 % at the default step. Over the passes of a multipass amplifier this can add
      up to a little more than the step itself, until saturation removes it again. Half the step halves the
      error of a pass and doubles the computing time. See
      [The error of the slices](./derivations/saturation.md#the-error-of-the-slices). In an `.opm` file:
      `fluence_step`.

    `Show inversion maps in the report`
    : Whether the report of a ray tracing analysis shows where the medium is inverted, after pumping and after
      the last pass (see [The amplifier in the report](#the-amplifier-in-the-report)). Off by default. This
      changes no result. In an `.opm` file: `inversion_maps`.

### Quantities that follow from the inversion

Below the settings of a `Spectral-Gain`, the editor shows what they amount to. The values follow every
change to the model, the pump, the material and the geometry of the component. They describe the medium as
the pump leaves it, before any light depletes it. The report of a ray tracing analysis repeats them.

| Shown as | Meaning |
|---|---|
| Reference wavelength | the wavelength in use, also when the field is empty |
| Excited ions at the pump peak | share $N_{2,\mathrm{max}}/N_\mathrm{tot}$ of the dopant ions |
| Their density | $N_{2,\mathrm{max}}$ |
| Gain coefficient at the pump peak | $\sigma_e N_{2,\mathrm{max}} - \sigma_a (N_\mathrm{tot} - N_{2,\mathrm{max}})$; negative where the medium absorbs |
| Saturation fluence | $h\nu/(\sigma_e + \sigma_a)$ |
| Stored energy | $h\nu\,N_2$ summed over the medium |
| Axial gain G₀ | the small signal gain of one pass along the crystal axis; below 1 where the medium absorbs |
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
that names the material. OPOSSUM [warns](#warnings-before-an-analysis) about it before the run.

### Warnings before an analysis

Some amplifiers can be set up, but an analysis of them stops with an error. OPOSSUM says so before you start it.
The GUI writes the warning into its log as soon as the model has the problem. The command-line tool writes it before
the first analysis runs, so the simulation window shows it as well.

Every warning starts with `Analysis '…' stops with an error when the light of '…' reaches '…'`. It names the
analysis, the source port and the component. A component in a group is named with its path, e.g. `stage / rod`. Then
comes the reason:

| Reason | Why | What to do |
|---|---|---|
| the gain model … needs the path of the light through the medium, which an energy analysis does not know | `Small-Signal-Gain` and `Spectral-Gain` add up the gain along the way of every ray | use a ray tracing analysis, or the gain model `Const` |
| the cross sections of material … are known from … to …, not at … | the light contains wavelengths for which the material has no data; the message names the one farthest out | choose a spectrum within this range, or another material |

- **Dark parts of a spectrum do not count.** A ray tracing analysis drops the rays below its
  [`Minimum ray energy`](./analyzers.md#ray-tracing) at the source. So a spectrum may reach beyond the data where it
  holds hardly any light. A ghost focus analysis follows every ray that carries any energy, and warns earlier.
- **The light may not get there.** OPOSSUM follows the connections from the source port to the component. It does not
  know whether an aperture or a filter stops the rays on their way. If so, the analysis runs through in spite of the
  warning.
- **Some ways are not followed:** through an [inverted group](./nodes/node_group.md#inverting-a-group), inside a group
  that the light only passes through a [reference](./nodes/reference_node.md), and back as a ghost. There, an analysis
  can still stop without a warning before.

### The amplifier in the report

The report of a ray tracing analysis has an entry for every component with a `Spectral-Gain`, under the name
of the component. If the component is in a group, its entry stands within that of the group. It covers one run,
so every pump scenario has its own. Passes through a [reference](./nodes/reference_node.md) are listed with the
component it refers to. The report of a ghost focus analysis has no such entry.
[Simulate a multipass amplifier](../howto%20guides/ti_sapphire_multipass.md) reads such a report step by step.

`Inversion after pumping`
: The [quantities that follow from the inversion](#quantities-that-follow-from-the-inversion), as in the editor.

`Passes`
: Two tables with a row for every pass, in the order the passes were computed:
  [what each pass did](#what-each-pass-did) and [how reliable it is](#how-reliable-each-pass-is).

`Stored fluence after pumping`, `Stored fluence after the last pass`, `Excited ions after pumping`, `Excited ions after the last pass`
: The [inversion maps](#inversion-maps), if `Show inversion maps in the report` is on.

#### What each pass did

The first row, `pumped`, is the medium before the first pass. A dash stands where there is no value.

| Column | Meaning |
|---|---|
| Energy in | the energy of the light just behind the face it enters by |
| Energy out | the energy of the light just in front of the face it leaves by |
| Gain | energy out divided by energy in, with the absorption of the host material |
| Small signal gain G₀ | the gain the pass finds before it depletes the medium: along the line through the center of the light, at the reference wavelength, without the absorption of the host material |
| Extracted | the energy the light takes from the ions, also what the host material absorbs of it; negative if the ions absorb more than they emit |
| Stored energy left | the energy stored in the medium behind the pass, counted like `Stored energy` with the photon energy at the reference wavelength |

The energies are those inside the medium. What the faces reflect is not part of them, nor is light that does
not cross the medium. G₀ is missing if the line through the center of the light misses the medium, as for a
ring of light around a bore.

Some of these values do not fit together at first sight:

- **The gain may lie above G₀.** G₀ holds for the center of the light only. If earlier passes have used up the
  middle of the medium more than its surroundings, the light as a whole finds more gain than its center.
- **The gain may lie below G₀ although the light is weak.** G₀ holds at the reference wavelength, by default the
  peak of the emission. Light of other wavelengths gains less there.
- **`Extracted` is not exactly what the stored energy loses.** Excited ions also
  [decay](../concepts/amplification.md#how-opossum-computes-it) from one pass to the next. And every photon the
  light gains costs one ion, but the photon carries the energy of its own wavelength, while the stored energy
  counts every ion with that of the reference wavelength.
- **The stored energy does not change** if `Light depletes the medium` is off, although the light gains energy.
  The entry then says that the depletion is turned off.

#### How reliable each pass is

This table is missing if `Light depletes the medium` is off: every ray then finds the inversion of the pump, so
the numbers have no meaning.

| Column | Meaning |
|---|---|
| Rays per cell | how many rays share a cell; below 5, the energy comes out too low |
| Cells per beam radius | how many cells the radius of the beam covers; below 3, or 5 if an earlier pass crossed the same cells, the energy comes out too high |
| Slices | in how many parts the light passed, between which the inversion was brought up to date; half the `Max. fluence per step` gives about twice as many |
| Photon balance | the photons the light gained less the ions the medium lost, as a share of all photons and excited ions there were before |

How the first two are counted, and what to do if they are too low, is described in
[Warnings of an analysis](#warnings-of-an-analysis). The photon balance tests the program, not your settings:
only rounding may be left, less than 10⁻¹⁰. Anything larger is an error in OPOSSUM.

#### Inversion maps

| Map | Shows |
|---|---|
| Stored fluence | the energy stored per area through the whole medium, seen along the crystal axis, over x and y of the component |
| Excited ions | the share of the dopant ions that is excited, in the plane y = 0 of the component, over z and x |

- **Colors.** The two maps of a kind, after pumping and after the last pass, share one color scale. It runs from
  zero to the highest value in either, so the same color means the same value in both. Cells without medium
  stay white.
- **The edge of the medium.** A cell at the edge is only partly filled. The stored fluence counts the medium in
  it, so that the map adds up to the stored energy, and the edge looks weaker than it is pumped. The share of
  excited ions refers to the medium in the cell and does not fall there.
- **An even number of cells along y.** The plane y = 0 is then the border of two rows of cells, and the map shows
  the mean of both.
- **Speckles** after the last pass come from too few rays: some cells receive the light of their neighbors as well
  and are used up too much, the cells between them too little (see
  [Too few rays](./amplifier_resolution.md#too-few-rays)).

### Warnings of an analysis

While the light depletes the medium, an analysis may run through although its result is unreliable. The log
then names the component and the pass, e.g. `amplifier 'head' (lens): in pass 1, only 1.3 rays share a cell
of the medium`. The passes through a component are counted from 1 in every run. In the report of a ray tracing
analysis, the entry of the component repeats the warnings, each starting with `Unreliable result:`. For a ghost
focus analysis, they are in the log only.

| Message | Effect | What to do |
|---|---|---|
| in pass …, only … rays share a cell of the medium | below 5 rays per cell, the energy comes out too low | use more rays or a coarser grid |
| in pass …, only … cells of the medium cover the radius of the beam | below 3 cells, or 5 if an earlier pass crossed the same cells, the energy comes out too high | use a finer grid, which needs more rays |
| pass … begins … before pass … has left the medium | the passes are computed one after the other, so the saturation is wrong where they meet | take the result as an estimate; OPOSSUM cannot compute overlapping passes yet |
| in pass …, the same light arrives over several paths at once and interferes | OPOSSUM adds up the energies of the paths; the true fluence is higher or lower, by up to the share the message names | join the paths behind the medium, or make one of them longer |
| in pass …, a pulse lasts only … times as long as its spectrum allows at least | its colors share the inversion instead of finding it one after the other: the spectrum shifts too much, and the energy may be too low | stretch the pulse, for example with a larger [GDD](./source_distributions/spectral_phase.md) |

How many rays and cells a beam needs, and why, is described in
[Rays and cells of a saturating amplifier](./amplifier_resolution.md). The other limits of the model, also those OPOSSUM
does not warn about, are explained in [Is this model right for my amplifier?](../concepts/amplifier_validity.md).

- **Rays per cell** is an average, weighted by the energy. What counts is the number of points the rays of a
  source start at. The rays that leave one point for several wavelengths or moments of a pulse count as one.
- **The radius of the beam** is twice the standard deviation of its energy, for a Gaussian beam the radius at
  which the fluence has fallen to 1/e². It is taken where the beam enters the medium, along the x or the y
  axis of the component, whichever has fewer cells across it.
- **Two passes overlap** only if they cross the same cells. The first and the last 0.5 % of the energy of a
  pass do not count. A pulse has a duration only if its source gives it one, by a
  [spectral phase](./source_distributions/spectral_phase.md) or as a
  [narrowband pulse](./source_distributions/spectral_distributions.md#narrowband-pulse), or if the
  dispersion on the way stretches it. Otherwise all light travels as a single moment, and an overlap due to
  the length of the real pulse goes unnoticed.
- **The same light over several paths** interferes, for example if a
  [beam splitter](./nodes/beam_splitter.md) joins the two arms of an interferometer in front of the medium. Whether the
  fluence is then higher or lower than OPOSSUM says depends on the lengths of the paths, down to a fraction of a
  wavelength. The warning comes from 1 % on, and only for paths that cross the same cells.
- **How much longer one path has to be:** by three times the shortest duration the spectrum allows. For 40 nm at 800 nm,
  that is 72 fs, or 22 µm of way, even if a chirp stretches the pulse to 200 ps. A
  [narrowband pulse](./source_distributions/spectral_distributions.md#narrowband-pulse) of 5 ns needs 15 ns, or 4.5 m.
  Laser lines have no duration in OPOSSUM, so there the warning only comes if the paths are equally long. The light of a
  real laser may interfere behind a longer path as well.
- **How long a pulse has to be** depends on the medium: 10 times its shortest duration, and more if the gain line is
  not much wider than the spectrum (see [Short pulses in an amplifier](./derivations/short_pulses.md#the-limit-of-the-warning)).
  A pulse without any chirp has its shortest duration, so it is always warned about.
  Light of a single wavelength is not, and neither are three or more separate laser lines. If the third or fourth order
  of the [spectral phase](./source_distributions/spectral_phase.md) dominates, OPOSSUM takes the pulse for longer than it
  is, so the warning may come too late.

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
- **An empty list means a single passive run** — the behavior of every analyzer before scenarios
  existed. This is not an error and needs no scenario to be defined.
- Every run starts from the same model state and with a freshly pumped medium, so scenarios do not
  influence one another regardless of the order they are listed in.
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
  determine it. An Energy Analysis stops with an error when light reaches a component with one of the
  two, and OPOSSUM [warns](#warnings-before-an-analysis) about it before the run.

Ray Tracing Analysis
: The gain factor for each ray is computed by integrating the local gain coefficient along the ray's
  actual path through the medium, for `Spectral-Gain` at the wavelength of the ray. Rays that do not
  intersect the medium's volume are unaffected. If the light depletes the medium, the rays act on it in the
  order they arrive, and each finds the inversion that the light before it left, in the same pass and in
  earlier ones.

Ghost Focus Analysis
: As in ray tracing, on every pass — including reflected ghost paths. A ghost that traverses a pumped
  component picks up gain on each crossing. If the light depletes the medium, only the main beam does so.
  The ghosts leave the medium as it is and gain from the inversion the pump left, not from what the main
  beam left of it. In a medium that amplifies, their gain is therefore an upper limit, and the report
  [says so](./analyzers.md#report).
