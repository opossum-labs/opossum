# Analyzers

An analyzer runs one kind of analysis on the model. It follows the edges of the graph from the
source ports on, hands each node the light arriving at its inputs and passes on what the node sends
out (see [Modeling optical systems](../concepts/optical_graph.md) and
[What is measured?](../concepts/measuring.md)). There are three analyzers: **Energy**,
**Ray tracing** and **Ghost focus**. A model may hold several, of the same kind or of different kinds.

## Common to every analyzer

`Analyzer Name`
: An optional name, to tell several analyzers apart on the canvas and in the reports. Without one,
  the canvas shows the analyzer's type.

`Pump Scenarios`
: The operating points the analyzer runs the model in (see [Pump scenarios](pump_scenarios.md)). It
  produces one report per scenario; with none, it runs once on the passive model. A scenario the
  model does not hold stops the analysis before anything is computed.

`Sources Definitions`
: The light the analyzer sends in at each source port, one entry per source port, named after it
  (see [Describing light](../concepts/describing_light.md)). A source port the analyzer defines no
  light for sends out none, and the log says so.

Before a ray tracing or a ghost focus analysis, the model is placed along its optical axis (see
[Positioning](positioning.md)). This placement belongs to the model: the light and the
`Ambient Material` of an analyzer play no part in it, and it always loses a ray that misses a
surface.

## Energy

The energy analysis passes a spectrum, the energy per wavelength, from node to node. It knows no
positions, directions or angles, so it is fast, but tells only how much light of which wavelength
arrives where:

- A filter attenuates the spectrum, and a beam splitter divides it between its outputs by its
  coating.
- A mirror, a parabolic mirror or a grating passes on the share its coating reflects, wavelength by
  wavelength at normal incidence.
- A lens, a cylindric lens or a wedge loses at each face what its coating reflects, at normal
  incidence between the ambient medium and its material, and a gain model of the operating point
  amplifies the spectrum in between. The absorption of the material is not applied.
- Every other node passes the spectrum on unchanged. No `optic shape` cuts the light.
- A model with a [bored mirror](nodes/bored_mirror.md) or with a gain model other than `Const` is
  refused, since these need to know where the light runs. OPOSSUM warns about both in the log before the
  analysis runs (see [Warnings before an analysis](pump_scenarios.md#warnings-before-an-analysis) for the
  gain models).

The energy analysis has no settings besides those common to every analyzer. Its source definition:

`Energy Type`
: `Laser lines`: one or more lines, each with a `Wavelength` and an `Energy` (`Add laser line`), and
  the spectral `Resolution` of the spectrum built from them. `From file`: a spectrum read from a file.
  A new analyzer starts with a single line of 1 J at the `Default Wavelength` of the
  [Application Settings](configuration.md#physics--model-settings).

## Ray tracing

The ray tracing analysis passes bundles of rays from node to node, each ray with a position, a
direction, a wavelength and an energy. Each node acts on the rays as its own page describes. Where
light is lost on the way, the log names the node. For an amplifier with the gain model `Spectral-Gain`, the
report lists every pass (see [The amplifier in the report](pump_scenarios.md#the-amplifier-in-the-report)).

`Minimum ray energy`
: Rays whose energy falls below this value are dropped, 1 pJ by default. It must not be negative.

`Missed-Surface Strategy`
: What happens to a ray that misses a surface, including one that reaches it outside the
  `optic shape` of its component (see [Optic shape](nodes.md#optic-shape)): `Stop`, the default,
  loses it; `Ignore` lets it pass unchanged.

`Ambient Material`
: The medium the rays travel through between the components, vacuum by default. It moves nothing:
  the setup stays where it was placed, so a different medium shows what the same setup does in it.

Its source definition sets the `Rays Type` — `Collimated`, `Point` or `Image` — and the position,
energy and spectral distribution of the rays (see [Source distributions](source_distributions.md)).
A new analyzer gives every source a collimated beam with a single laser line at the
`Default Wavelength` of the [Application Settings](configuration.md#physics--model-settings).

## Ghost focus

The ghost focus analysis follows the light that the surfaces reflect where it should not go (see
[What is measured?](../concepts/measuring.md#ghost-focus-measures-every-surface)). It is a repeated
ray trace: the first pass runs forward like an ordinary one, the light the surfaces reflect runs
back, the light reflected once more runs forward again, and so on, up to `Max Bounces` reflections.

- A ray that misses a surface, also outside its `optic shape`, always passes it unchanged.
- A reflection without energy, such as that of an ideal antireflective coating, is not followed.
- A ghost runs back the way its light came. A component that the light passes twice, once more
  through a [reference](nodes/reference_node.md), keeps the ghosts of both passages apart: each runs
  back along its own way.
- In an amplifier whose gain saturates, only the main beam depletes the medium. The ghosts gain as if it had
  not (see [Pump scenarios](pump_scenarios.md#effect-on-the-individual-analyses)).

`Max Bounces`
: The largest number of reflections followed, 1 by default. With 0, only the main beam is traced,
  which still checks its fluence on every surface.

`Fluence Estimator`
: How the fluence on the surfaces is reconstructed: `Voronoi`, the default, `KDE` or `Binning` (see
  [Fluence estimators](fluence_estimators.md)). A fluence detector keeps its own `fluence estimator`.

`Ambient Material`
: As for ray tracing.

Its source definition is the same as for ray tracing.

### Critical fluences

On every surface with a finite LIDT (see [Surfaces](nodes.md#surfaces)), the analysis computes the
fluence of each bundle of rays as the light arrives — the main beam and every ghost on its own — and
reports each place where the peak of that fluence exceeds the LIDT as a *critical fluence*. A mirror
or a grating is judged by the light it receives, whatever share of it its coating reflects.

### Report

The report shows the paths of all rays in a ray propagation plot of its own, seen from above (the x-z
plane), with one series per number of reflections. If ghosts are followed and the light depletes an amplifier
of the scenario, a line `Gain of the ghosts` next to the plot says that they gain as if the main beam had not
depleted the medium, an upper limit where the medium amplifies. For each critical fluence the report gives:

- a title counting the critical fluences and naming the surface and the node, e.g. *1st critical
  fluence on surface 'front surface' of node 'lens'*; a component inside a group is named by its path through the groups, e.g.
  `Amps / Amp 3 / disk A`, so that components of the same name in different groups are told apart;
- the peak fluence together with the LIDT of the surface;
- its origin: the source and every reflection on the way, e.g.
  `source 'laser', bounce 1 at node 'Amp 3 / disk A'`;
- a plot of the paths that lead to it.
