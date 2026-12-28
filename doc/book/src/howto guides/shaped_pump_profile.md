# Small-signal gain with a shaped pump profile

This guide shows how to move beyond a constant gain factor and model an amplifier head where the
pump beam itself is shaped: it has a transversal intensity profile across the aperture and it is
partially absorbed along the optical axis. The [`tutorial_11_amplifier_const_gain.rs`](model_an_amplifier.md)
example covers the simpler `Const` model; here the gain field depends on position inside the
medium, so two parallel rays through the same slab leave with different gain factors.

## When to use `Small-Signal-Gain` instead of `Const`

`Const` assigns one factor to the whole ray bundle regardless of where a ray enters the medium or
how long its chord through it is. That is appropriate for chain layout and first estimates. Use
`Small-Signal-Gain` when any of the following matters:

- The pump spot does not cover the full aperture — rays near the edge are less pumped than axial
  ones.
- The pump is end-pumped and partially absorbed — the near face of the medium is more strongly
  inverted than the far face.
- Oblique rays travel longer chords and therefore accumulate more gain than on-axis ones.
- The analysis needs to be run in ray tracing or ghost focus mode (energy flow cannot use
  `Small-Signal-Gain` because it carries no per-ray geometry).

`Small-Signal-Gain` is an *unsaturated* model: extracting energy does not draw the
inversion down. It holds as long as the extracted fluence is small compared with the stored
fluence in the medium. For a saturating amplifier use `Spectral-Gain`, whose medium the light depletes.
It takes the same pump profiles but needs a material with
[spectroscopic properties](../reference/materials.md#spectroscopic-properties); see
[Pump scenarios](../reference/pump_scenarios.md#gain-models).

## Setting it up in code

The complete, runnable program that shows these concepts with a fluence detector is
`opossum_core/examples/tutorial_12_amplifier_gaussian_pump_fluence.rs`; run it with

```bash
cargo run -p opossum_core --example tutorial_12_amplifier_gaussian_pump_fluence
```

That example uses a flat longitudinal profile to isolate the transversal effect. The code
below focuses on the gain and pump source configuration for a Lambert-Beer longitudinal
profile; the rest of the setup follows the same pattern.

The hardware is a plane-parallel glass slab — a [`Lens`](../reference/nodes/spherical_lens.md)
with infinite radii of curvature. The slab is 40 mm thick and refractive index 1.5, exactly as any
passive lens would be. Nothing about the node says "amplifier":

```rust
use opossum_core::{
    gain::{
        AnalyticPump, LambertBeerProfile, GainModel, LongitudinalProfile, MonochromaticSmallSignalGain,
        PumpDirection, PumpSource, TransversalProfile,
    },
    prelude::*,
    reciprocal_centimeter,
    utils::super_gaussian::SuperGaussianShape,
};

let head = scenery.add_node(Lens::new(
    "amplifier head",
    millimeter!(f64::INFINITY),  // flat input surface
    millimeter!(f64::INFINITY),  // flat output surface
    millimeter!(40.0),
    RefrIndexConst::new(1.5)?,
)?)?;
```

A pump scenario assigns the gain model and the pump source to that node separately. The gain model
carries the *magnitude* — the peak gain coefficient g₀ where the pump is strongest; the pump
source carries only the *shape* — the spatial profile β ∈ [0, 1] that says how strongly each
point of the medium is pumped relative to that peak:

```rust
// Gain model: unsaturated path-integral gain.
// g₀ is the peak small-signal gain coefficient at the strongest point of the pump profile.
scenario.set_gain_model(
    head,
    GainModel::MonochromaticSmallSignalGain(
        // peak g₀ where the pump is strongest (axis, near face)
        MonochromaticSmallSignalGain::new(reciprocal_centimeter!(0.3))?
            .with_grid((64, 64, 32))?, // 64 × 64 transversal, 32 longitudinal cells
    ),
);

// Pump source: Super-Gaussian spot × Lambert-Beer longitudinal decay.
// The pump carries only the shape — neither an amplitude nor a grid.
scenario.set_pump_source(
    head,
    PumpSource::Analytic(AnalyticPump::new(
        TransversalProfile::SuperGaussian(SuperGaussianShape::new(
            millimeter!(0.0, 0.0),  // pump centered on the optical axis
            millimeter!(5.0, 5.0),  // σ = 5 mm along x and y
            2.0,                    // order 2: flatter top, steeper edges than a Gaussian
            degree!(0.0),
            false,
        )?),
        LongitudinalProfile::LambertBeer(LambertBeerProfile::new(
            reciprocal_centimeter!(0.5), // pump absorption coefficient in the medium
            PumpDirection::Forward,      // pump enters from the input surface
        )?),
    )),
);
```

### Choosing the grid

The grid belongs to the gain model: `with_grid((64, 64, 32))` sets the resolution at which the model
samples the pump shape β over the medium. Without it, the grid is 32 × 32 × 16. Each cell holds one β value. A ray traverses the
cells exactly (Amanatides–Woo algorithm), so there is no step-size error — only the
discretization of the pump profile onto the grid introduces approximation. Rules of thumb:

- Make `cells_z` fine enough to resolve the longitudinal profile: for Lambert-Beer with
  α = 0.5 cm⁻¹ over 40 mm, roughly 16–32 slices are sufficient for < 1 % error.
- Make `cells_x` and `cells_y` fine enough to resolve the transversal profile: a Super-Gaussian
  with σ = 5 mm over a 20 mm aperture needs around 32–64 cells to be well-sampled.
- Finer grids cost proportionally more memory, and each ray takes longer, as it crosses more cells.

With a constant pump (`PumpSource::Const`) there is no shape to resolve, so the grid has no effect:
the model integrates over the exact chord the ray travels through the body.

## Running the analysis

`Small-Signal-Gain` requires a ray-tracing or ghost-focus analysis; an energy-flow
analysis is refused because it carries no per-ray geometry and cannot integrate g₀ along a path. Configuring
one is the same as for any other model:

```rust
let mut config = RayTraceConfig::default();
config.map_source(
    source,
    round_collimated_ray_builder(millimeter!(9.0), joule!(1.0), 5)?,
);
let analyzer_id = document.add_analyzer(AnalyzerType::RayTrace(config));

// Tell the analyzer which scenarios to run — without this the model is analyzed passively.
let scenario_ids = document.pump_scenarios().keys().copied().collect();
document
    .analyzer_mut(analyzer_id)
    .expect("the analyzer just added must be there")
    .set_pump_scenarios(scenario_ids);
```

`round_collimated_ray_builder` produces five concentric rings of collimated rays up to a radius of
9 mm. With the pump spot at σ = 5 mm, the inner rings (r ≈ 0–2 mm) sit near the peak of the
profile; the outer rings (r ≈ 7–9 mm) sit on the tail where the profile has fallen to a small
fraction of its peak.

## What to look for in the result

Open the `tutorial_12_amplifier_gaussian_pump_fluence.opm` file in the GUI, run the analysis in the
`Gaussian pump` scenario, and open the fluence detector report. The fluence map shows:

- A bright central spot where the Gaussian pump profile is strongest and gain is highest.
- A smooth radial fall-off that follows the pump: at r = σ = 5 mm, the fluence is 45 % of its value on the
  axis.
- A steep edge between 6 and 8 mm, where the input beam ends.

[Pump profile in output fluence](./small_signal_gain_fluence.md#what-to-look-for) explains these values.

To see the effect of the Lambert-Beer profile, configure the pump source as shown above
(Super-Gaussian × Lambert-Beer) and compare the fluence map with that of a flat longitudinal profile. The
inversion decays along the slab, so every ray gains less. On the axis, the length L = 4 cm counts only as
(1 − exp(−αL))/α = 1.73 cm: the gain is exp(0.3 × 1.73) = 1.7 instead of exp(0.3 × 4) = 3.3.

For parameter definitions and the full list of transversal and longitudinal profile options see
[Pump scenarios](../reference/pump_scenarios.md).
