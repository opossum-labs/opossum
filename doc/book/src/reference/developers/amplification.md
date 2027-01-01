# Amplification in the code

This page follows the gain of a component from the settings a user enters to the energy of a ray behind the medium. It is
written for developers. The first part explains the concepts. The second part follows an amplifier through the code, and the
last part lists where to change what.

For what the models mean physically, see [Amplification](../../concepts/amplification.md). For their settings, see
[Pump scenarios](../pump_scenarios.md). The equations behind the saturation are derived in
[Saturation of an amplifier](../derivations/saturation.md). How a component gets the body its medium fills is described in
[Component geometry](./component_geometry.md).

## Part 1: Concepts

### Defined, prepared, applied

The chart shows what depends on what. Each column of the two middle bands is a gain model.

![What the gain of a medium depends on](../../images/amplification_flow.svg)

1. **Defined by the user.** The *pump scenario* gives a node a gain model and a pump. The *material* brings the absorption of
   the host and, for a laser medium, its spectroscopic properties. The *light* comes from the sources of the analyzer.
2. **Prepared before the first ray.** Every node with a volume asks its gain model to build the *inversion*, and keeps it in
   the body of its runtime geometry. It is never written to the file.
3. **Applied in every pass.** Between the entry and the exit surface, the gain model changes the energy of the rays. It does
   not move them.
4. **Result.** The light goes on to the exit surface. A `Spectral-Gain` also leaves an entry in the report and warnings.

There is no amplifier node. Any node whose geometry encloses a volume can amplify, and none of them has gain code of its own.

### How a scenario reaches a node

A node knows nothing about its gain. The scenario belongs to the document and refers to nodes by their uuid
(`PumpScenario`, a map from uuid to `PumpConfig`). It reaches a node in three steps:

1. `OpmDocument::analysis_runs` makes one run per analyzer and scenario. Each run gets a copy of the analyzer's configuration
   with the scenario in it (`set_active_pump_scenario`).
2. The configuration is handed down to every node as a `PropagationStrategy`.
3. The node asks it for its own operating point: `PropagationStrategy::pump_config(uuid)`.

Three consequences:

- **A node no scenario names is passive.** `pump_config` then returns the default, `GainModel::None` and
  `PumpSource::Unpumped`. Entries that do nothing are removed from the scenario (`PumpScenario::update`).
- **A reference needs no entry.** The light passes the target node itself (`OpticGraph::evaluate_node_or_reference`), so all
  passes share one configuration and one inversion. This is all there is to a multipass amplifier.
- **The marking "As amplifier" changes no result.** It is a list of its own (`OpmDocument::amplifier_nodes`) that tells the GUI
  which nodes to offer in the scenario editor. No analysis reads it.

### Pump and gain model

The two halves of a `PumpConfig` do not know each other:

- The **pump** (`PumpSource`) states only a shape: β from 0 to 1 at every place. It knows no material, no wavelength and no
  strength.
- The **gain model** (`GainModel`) states how strong the inversion is, on which grid the medium is resolved, and what light
  makes of it.

They meet in one place, `Extraction::build_inversion`. So any pump works with any model that reads the inversion, and the same
pump can be compared with two models.

### The questions a gain model answers

`GainModel` is an enum, as it is stored in the file. Everything a model *does* is behind the trait `Extraction`, which the
payload of each variant implements in its own file. `GainModel::as_extraction` is the one place in the core that tells the
variants apart. The trait has no default methods, so a new model has to answer every question before it compiles:

| Question | Method | Asked by |
|---|---|---|
| What is it called? | `name` | the GUI and every message |
| Does it read the inversion? | `needs_inversion` | the GUI, to offer a pump only where it has an effect |
| Does it need the path of a ray? | `needs_beam_path` | the warnings before an analysis |
| Can it amplify this wavelength? | `reason_against_wavelength` | the warnings before an analysis |
| What does the medium hold? | `build_inversion` | `OpticNode::prepare_volume`, once per run |
| What does that amount to? | `inversion_summary` | the check of an edit and the values shown in the editor |
| What becomes of the rays? | `amplify_rays` | `propagate_inside`, once per pass |
| What becomes of a spectrum? | `amplify_spectrum` | the energy analysis |
| Does the light change the medium? | `depletes` | the report of a ghost focus analysis |

### What the medium holds

What a model keeps in the body depends on what it computes with (`Inversion`):

| In the body | Built by | Holds |
|---|---|---|
| nothing | no gain model, `Const` | – |
| `Inversion::Uniform` | `Small-Signal-Gain` with the pump `Unpumped` or `Const` | β as one number, 0 or 1 |
| `Inversion::Field` | `Small-Signal-Gain` with the pump `Analytic` | β in every cell |
| `Inversion::Population` | `Spectral-Gain` with any pump | the share of excited ions N₂/N_tot in every cell |

`Field` and `Population` use the same grid, the `InversionField`. But its cells hold two different quantities: the *shape* of
the pump in one case, a share of *ions* in the other. `Spectral-Gain` converts the first into the second once, when it builds
the inversion (`InversionField::rescale`).

The grid has these properties:

- **It lies in the frame of the component** and covers its bounding box. It stores no placement, so it stays valid when the
  component is moved or tilted.
- **All geometry is asked once**, in `InversionField::from_body`. For every cell, 4 × 4 × 4 points tell how much of it is medium
  (`filled_fraction`). Reading and writing a cell is then a plain index.
- **A value refers to the medium in the cell**, however little that is. Sums over the medium weight it with the filled
  fraction (`volume_integral`).
- **One walk serves both models.** `InversionField::segments_along` returns the cells a ray crosses, each with the length it
  travels there, cut to its chord through the body.

A `Population` keeps the grid twice: `pumped`, as the pump left it, and `left`, as the light so far has left it. It also
remembers the passes so far, their warnings and when the latest light arrived.

### Two ways to amplify

`propagate_inside` hands all rays of a pass to the model at once. What happens then depends on one question: does the light
change the medium?

**If not, every ray is on its own.** `scale_rays_along_chords` multiplies its energy by exp(∫ g ds + ln T), with the
transmittance T of the host along the chord. Gain and absorption may be taken together at the end, because only the energy
behind the medium counts. Passive components, `Const` and `Small-Signal-Gain` use this way and differ only in the exponent.

**If so, the rays depend on each other.** What one extracts, a later one no longer finds. `Spectral-Gain` therefore treats the
whole pass as a `Pass` (`gain/depletion.rs`):

1. Find the cells every ray crosses.
2. Sort the rays by the time they arrive, counted at a plane across the beam. The rays of one sample of the source pass
   together.
3. Let the excited ions decay until the next rays arrive.
4. Send these rays through the medium as it is now. Gain and absorption act together in every cell, as the energy a ray has
   there decides what it extracts.
5. When the most exposed cell has seen the fluence step, a *slice* is full: bring all cells up to date and start the next one.
   Rays that bring more than fits into a slice are split.

The result does not depend on the order in which the rays are given, nor on the number of threads: the rays are sorted by
what they are, and the loads of the cells are added up on one thread.

### Who depletes the medium

Two switches decide whether the light changes the medium, and they mean different things:

- The **setting of the model**, `Light depletes the medium` (`SpectralGain::depletion`), is the user's choice.
- The **role of the light**, `PropagationStrategy::depletes_inversion`, is the analysis's answer. It reaches the model as the
  argument `depletes` of `amplify_rays`.

| Light | Reads | Changes | Listed as a pass |
|---|---|---|---|
| ray tracing; main beam of a ghost focus analysis | `left` | `left` | yes |
| the same, with the setting turned off | `left`, which is still as the pump left it | nothing | yes |
| ghosts | `pumped` | nothing | no |

Ghosts read `pumped` because a ghost focus analysis computes them after the main beam, whenever they arrive. What the medium
holds at that moment is not known, and `pumped` is the most they can find where it amplifies.

### When a setting is checked

An amplifier that cannot work is caught as early as possible:

| When | What is checked | If it fails |
|---|---|---|
| on every edit (`OpmDocument::apply_delta`) | whether the inversion can be built in every amplifier the edit touches (`check_amplifiers`) | the edit is taken back, with an error |
| before an analysis (`OpmDocument::warnings_before_analysis`) | whether the light of every source suits the amplifiers it reaches | a warning; the analysis can still be started |
| when the medium is prepared (`OpticNode::prepare_volume`) | the same as on an edit, as a file may have been changed by hand | the analysis stops, naming the node and the model |
| in every pass (`Extraction::amplify_rays`) | the wavelength of every ray; how far the result can be trusted | an error, or a `PassWarning` |

An undo is not checked, and neither is applying the result of an optimization.

The warnings before an analysis do not only ask the gain models. Every component the light reaches tells whether it stops this
kind of analysis (`OpticNode::reason_against_analysis`, as a bored mirror does) and whether it needs light that forms a pulse
(`OpticNode::shows_pulse_profile`, as a pulse monitor does).

## Part 2: In the code

All paths are relative to `opossum_core/src` unless stated otherwise.

### The files

| File in `gain/` | Types | Role |
|---|---|---|
| `scenario.rs` | `PumpScenario`, `PumpConfig` | a named operating point: a gain model and a pump for each node it names |
| | `ActiveScenario` | the scenario of the current run, in the configuration of an analyzer; not written to the file |
| `mod.rs` | `GainModel`, `ConstGain` | the enum of the models, and the simplest of them |
| `extraction.rs` | `Extraction` | the questions every model answers |
| `monochromatic_small_signal.rs` | `MonochromaticSmallSignalGain` | `Small-Signal-Gain` |
| `spectral.rs` | `SpectralGain`, `InversionLevel` | `Spectral-Gain`, and how strong its inversion is: an axial gain or a stored energy |
| `medium_grid.rs` | `MediumGrid` | the number of cells, a setting of both models that use a grid |
| `pump_source.rs` | `PumpSource`, `AnalyticPump` | the shape of the pump, and how it is written into a field (`deposit_shape`) |
| `inversion_field.rs` | `Inversion`, `InversionField` | what the medium holds; the grid, the walk of a ray through it, and integrals along a line and over the medium |
| `population.rs` | `Population`, `Decay` | the excited ions of a medium, their decay, the passes so far; writes the entry in the report |
| `depletion.rs` | `Pass` | the rays of one pass and how they share the excited ions |
| `arms.rs` | `Arms` | the light of a pass by the source and the path it came over: whether it interferes, and whether its pulses are long enough |
| `pass_warning.rs` | `PassWarning` | what makes a pass unreliable, with the limits it is measured against |
| `inversion_summary.rs` | `InversionSummary` | the quantities that follow from the inversion, for the editor and the report |
| `pass_summary.rs` | `PassSummary`, `AmplifierPasses` | what each pass did, for the report |
| `inversion_map.rs` | `InversionMap` | the maps of the inversion, for the report |

Two files next to it belong to the picture:

- `material/spectroscopic.rs` holds the laser data of a material (`SpectroscopicProperties`, `CrossSection`). Its type
  `CrossSections`, both cross sections at one wavelength, is the one place where `Spectral-Gain` computes a gain from the share
  of excited ions.
- `geometry/body/mod.rs` holds the body, which keeps the inversion and passes the rays on to the model (`propagate_inside`,
  `scale_rays_along_chords`).

Outside the core:

| What | Where |
|---|---|
| The endpoints for scenarios, gain models, pumps and the summary | `opossum_backend/src/pump_scenarios.rs` |
| The editor of a scenario | `opossum_gui/src/components/node_editor/`: `pump_scenario_editor.rs`, `spectral_gain_editor.rs`, `gain_model_fields.rs`, `pump_source_editor.rs` |
| The tables of the report | `opossum_reporter/src/html_report/mod.rs` |
| The maps of the report | `opossum_reporter/src/plotting/impls/inversion.rs` |

### Example 1: a crystal passed four times

The example is `tutorial_14_ti_sapphire_multipass`: a Ti:sapphire crystal of 10 mm × 10 mm × 20 mm, modeled as a lens with flat
faces, and three references to it. [Simulate a multipass amplifier](../../howto%20guides/ti_sapphire_multipass.md) shows its
setup and its report. Its scenario `With saturation` says:

- gain model: `Spectral-Gain` with an axial gain of 2 at 794 nm, a grid of 32 × 32 × 16 cells and a fluence step of 0.01,
- pump: `Const`.

**Step 1: prepare the medium.** `RayTracingAnalyzer::trace_positioned` calls `reset_data`, which clears the inversion of an
earlier run, and then `prepare_volume` (`core_optics/optic_node.rs`), which recurses into groups. For the crystal, this
installs the geometry anew, asks for the operating point and calls `SpectralGain::build_inversion`. This does four things, the
first three of them in `SpectralGain::populate`:

1. It lays the grid over the crystal; a cell measures 0.3125 mm × 0.3125 mm × 1.25 mm. A `Const` pump counts as an
   `AnalyticPump` that is flat both ways, so every cell gets β = 1.
2. `SpectralGain::peak_density` turns the axial gain into a density. It integrates β along the crystal axis
   (`InversionField::along_axis`), here 20 mm, and gets 1.49 · 10¹⁸ excited ions per cm³ where β is 1. A density below zero or
   above that of all ions is an error.
3. `Reference::summarize` computes what follows from it, the `InversionSummary`. The `Reference` is the material at 794 nm, the
   wavelength the gain refers to. 4.46 % of the ions are excited.
4. The field is rescaled by that share and becomes a `Population`, with `pumped` and `left` still the same.

**Step 2: the first pass.** `OpticNodeExt::pass_through_volume_generic` (`core_optics/optic_node_ext.rs`) refracts the rays at
the entry surface, calls `propagate_inside` on the body and refracts them at the exit surface. In a positioning run it skips the
middle part, as no medium is prepared then. `propagate_inside` passes on to `SpectralGain::amplify_rays`:

1. It reads the population. As this is the main beam, it uses `left`.
2. `Pass::new` walks every ray through the grid and looks up the cross sections at its wavelength. It gets the absorption of the
   host as a coefficient that gives the transmittance of the whole path. Invalid rays, and rays that miss the medium, take no
   part. `order_by_arrival` sorts the others.
3. `Pass::resolution` and `Pass::warnings` judge the pass before it runs: too few rays, too coarse cells, overlap with an
   earlier pass, light that interferes, a pulse that is too short. `Arms` answers the last two.
4. `Pass::small_signal_gain` takes the gain along the center of the beam, for the report.
5. `Pass::run` computes the pass in slices and sets the new energy of every ray (`Ray::scale_energy_along`).
6. `Population::add_pass` writes the cells back into `left` and adds a `PassSummary`.

The warnings go back to the node, which logs them under its name. The population keeps them as well, for the report.

**Step 3: the next passes.** The light reaches the first reference. Since that is traced through the crystal itself, the same
`Population` is waiting there. 14 ns have gone by, so `Decay::until` leaves 99.6 % of the excited ions, also in cells no light
has crossed. The pass finds a small-signal gain of 1.871 instead of 2.

**Step 4: the report.** After the trace, the default of `OpticNode::node_report` asks the body for a population.
`Population::node_report` turns it into the properties `Inversion after pumping`, `Passes` and, on request, four maps. The summary,
the passes and a map each have a `Proptype` of their own, which `opossum_reporter` renders. Then `OpmDocument::analyze` calls `reset_data`, and the next scenario
starts with a freshly pumped medium.

**Variations.**

- *Depletion turned off.* `Pass::run` gets no fluence step: all rays pass the medium as it is, without decay and without slices.
  The passes are still listed, without the numbers that tell how reliable they are.
- *Ghost focus analysis.* The first bounce pass runs as above. In the later ones, `amplify_rays` uses `pumped`, adds no pass and
  returns no warning. The report of this analysis does not ask the nodes, so the warnings are only in the log.
- *Edit in the GUI.* `OpmDocument::inversion_summary` (`opm_document/inversion.rs`) runs steps 1 to 3 of the preparation without
  an analysis. It keeps the last grid and the last summary of every amplifier, as laying the grid takes most of the time.

### Example 2: the same crystal with `Small-Signal-Gain`

A peak gain g₀ of 0.347 cm⁻¹ gives the same gain of 2 over 20 mm.

- **Prepare.** With the pump `Const`, `build_inversion` returns `Inversion::Uniform(1.0)` and lays no grid. With `Analytic`, it lays
  a grid, and `deposit_shape` fills it.
- **Pass.** `amplify_rays` calls `scale_rays_along_chords` with `path_exponent`: g₀ times β times the chord for `Uniform`, and the sum
  over the cells for `Field`. The material's cross sections, the time and the other rays play no part.
- **After the pass** the body is as before. Every pass gains 2, and the node has no entry in the report.

### The energy analysis

`AnalysisEnergy::pass_spectrum_through_volume` (`analyzers/energy.rs`) knows no rays. It calls `Extraction::amplify_spectrum` between
the two surfaces. `Const` scales the spectrum by its factor. The other two models return an error, as their gain depends on the
path. The absorption of the host is not applied either, for the same reason. In an absorbing material, `Const` therefore gives
more energy here than in a ray trace.

## Part 3: Where to change what

- **A new gain model.**
  - Write its payload in a file of its own in `gain/`, with validated parameters, and implement `Extraction`. If it leaves the
    medium as it is, `amplify_rays` only needs `scale_rays_along_chords` and an exponent.
  - Add a variant to `GainModel`. The compiler then points at `as_extraction`. Nothing in the nodes, the analyzers or the body
    changes.
  - In the GUI, the model appears in the selection by itself. Its settings do not: add an arm in `ScenarioAmplifierRow`
    (`pump_scenario_editor.rs`). The `match` there has a wildcard, so the compiler does not remind you.
  - The tests in `gain/mod.rs` go through all variants. `a_model_refuses_a_spectrum_if_it_needs_a_beam_path` lists by name which
    ones need a path.
- **Another inversion.** If none of the variants of `Inversion` fits what the model computes with, add one. A model has to refuse the
  variants it does not read, as `Small-Signal-Gain` does with a `Population`.
- **A new shape of the pump.** Add a variant to `TransversalProfile` or `LongitudinalProfile` (`gain/pump_source.rs`) and give its value
  at a position. Both are normalized to a peak of 1. Neither gain model changes. The fields in the GUI go into
  `pump_source_editor.rs`.
- **A new kind of pump**, for instance one computed from a pump beam. Add a variant to `PumpSource` that writes β into an
  `InversionField`. Besides its name, the compiler asks for it in the two places that read the pump:
  `MonochromaticSmallSignalGain::build_inversion` and `SpectralGain::populate`. Its settings in the GUI need an arm in
  `PumpSourceEditor`, which has a wildcard as well.
- **A new warning about a pass.** Add a variant to `PassWarning` with its text and raise it in `Pass::warnings`. Log and report show it
  without further changes.
- **A new number for each pass.** Add it to `PassSummary`, fill it in `Population::add_pass`, and give it a column in
  `opossum_reporter/src/html_report/mod.rs`.
- **Another way to spread a ray over the cells.** In `Pass`, a ray is a list of cells and lengths, which `Pass::new` gets from
  `InversionField::segments_along`. Slices, decay and the balance of photons build on that list and not on how it came about.
- **A new component that can amplify.** Nothing to do here: a node whose geometry encloses a volume has a medium (see
  [Component geometry](./component_geometry.md#part-3-where-to-change-what)).
- **A setting of a model or a pump.** These types are part of the `.opm` file. Generate the schema anew with
  `UPDATE_SCHEMA=1 cargo test -p opossum_core --test opm_schema_drift`. If files that are in use change their meaning, add a migration
  in `opm_document/io.rs`.

**Where the tests are.** Each model is tested in its own file. `gain/depletion_tests.rs` compares `Spectral-Gain` with exact solutions: single
passes, several passes, chirped pulses and oblique beams. `core_optics/medium_tests.rs` tests the way from the scenario through a node, and
`opm_document/inversion.rs` the check of an edit. What is compared, and how closely it has to agree, is listed in
[What is exact](../derivations/saturation.md#what-is-exact). The limits of the method are listed
[there](../derivations/saturation.md#limits) as well.
