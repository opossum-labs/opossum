# Visualizing the pump profile in the output fluence

This guide shows what happens when a collimated beam with a flat top passes through a medium whose
pump spot does not fill the full aperture. Because the gain is stronger where the pump is most
intense, the output fluence map at the detector follows the transversal pump profile — even though
the input beam was flat. The complete, runnable program is
`opossum_core/examples/tutorial_12_amplifier_gaussian_pump_fluence.rs`; run it with

```bash
cargo run -p opossum_core --example tutorial_12_amplifier_gaussian_pump_fluence
```

## The setup

The optical chain is minimal: a source, a single amplifier head, and a fluence detector.

```
oscillator ──[200 mm]── amplifier head ──[100 mm]── output fluence
```

The amplifier head is a plane-parallel glass slab (flat surfaces, 100 mm thick, n = 1.5). No
special node type is needed — a [`Lens`](../reference/nodes/spherical_lens.md) with infinite radii
of curvature is the active medium. Marking it as an amplifier is what makes the GUI show it in the
pump-scenario editor:

```rust
document.set_is_amplifier_node(head, true);
```

## Pump scenario

A pump scenario assigns the gain model and the pump source to the head separately.

**Gain model.** `MonochromaticSmallSignalGain` integrates the local gain coefficient along each
ray's path through the medium: `G = exp(∫ g₀·β ds)`. The peak coefficient `g₀ = 0.2 cm⁻¹` is the
gain per unit length where the pump is strongest (on axis). For a ray going straight through the
100 mm slab, the peak single-pass gain is

```text
G = exp(g₀ · L) = exp(0.2 cm⁻¹ × 10 cm) = exp(2) ≈ 7.4
```

**Pump source.** The pump carries only the spatial *shape* — how the gain coefficient is
distributed across the medium. Here it is a standard Gaussian (`SuperGaussian` of order 1) with a
standard deviation σ = 5 mm, combined with a flat longitudinal profile. A flat longitudinal profile means
the inversion is the same at the entrance face and at the exit face, so the only spatial variation
is the Gaussian fall-off across the aperture.

```rust
scenario.set_gain_model(
    head,
    GainModel::MonochromaticSmallSignalGain(
        MonochromaticSmallSignalGain::new(reciprocal_centimeter!(0.2))?
            .with_grid((64, 64, 16))?, // 64 × 64 transversal cells; 16 longitudinal
    ),
);
scenario.set_pump_source(
    head,
    PumpSource::Analytic(AnalyticPump::new(
        TransversalProfile::SuperGaussian(SuperGaussianShape::new(
            millimeter!(0.0, 0.0),  // pump centered on the optical axis
            millimeter!(5.0, 5.0),  // σ = 5 mm
            1.0,                    // order 1 = standard Gaussian
            degree!(0.0),
            false,
        )?),
        LongitudinalProfile::Flat,   // uniform inversion from entrance to exit
    )),
);
```

For an explanation of the grid and a comparison with the Lambert-Beer longitudinal
profile, see [Shaped pump profiles](./shaped_pump_profile.md).

## Source and detector

The input source uses 10 000 rays distributed on a Fibonacci grid, which tiles a circular aperture
of radius 10 mm without clustering. The energy distribution is a high-order Super-Gaussian (order 8,
σ = 5 mm), a flat top. Up to a radius of 5 mm, its fluence varies by less than 1 %, so any larger
variation at the output comes from the gain, not from the shape of the input beam. Then the beam ends:
at 7 mm the input fluence has fallen to 43 %, and beyond 8 mm there is practically no light.

The output detector is a [`FluenceDetector`](../reference/nodes/fluence_detector.md) using the
Voronoi estimator, which spreads the energy of each ray over the area it stands for at the source,
its Voronoi cell there, grown as much as the ray tubes around it grew on the way (see
[Voronoi: fluence from ray tubes](../reference/fluence_estimators.md#voronoi-fluence-from-ray-tubes)). With a Fibonacci source grid the cells
have nearly equal area, giving a low-noise estimate.

## What to look for

Open the `.opm` file in the GUI, select the `Gaussian pump` scenario in the pump-scenarios panel,
and run the analysis. The fluence map at the output detector should show:

- A bright circular spot in the center, where the pump is strongest. On the axis, the fluence is
  7.4 times that of the input beam.
- A smooth radial fall-off that follows the pump. The gain depends on the pump exponentially,
  $G(r) = \exp\bigl(2\,\mathrm{e}^{-r^2/2\sigma^2}\bigr)$. At $r = \sigma = 5$ mm, the pump has fallen
  to 61 % of its peak and the gain from 7.4 to 3.4, so the fluence is 45 % of its value on the axis.
- A steep edge between 6 and 8 mm. It is the edge of the input beam, not that of the pump, which still
  amplifies by a factor of 2 there.

A weak pump alone does not make the map dark. Where it no longer reaches, the gain is 1, and light leaves
the medium with the fluence it entered with. In a wider input beam, that would be 1/7.4 = 14 % of the
fluence on the axis.

If you switch the gain model to `Const` with a factor of 7.4 for a quick comparison, the fluence map shows
the flat top of the input beam again: the constant gain does not depend on where a ray crosses the medium.

## When to use a flat longitudinal profile

`LongitudinalProfile::Flat` is the right choice when the pump is not significantly absorbed on its
way through the medium — for example when the medium is short compared with the pump absorption
length, or when the pump is a side-pump geometry whose longitudinal variation is captured in the
transversal profile instead. For end-pumped media where the pump is partially absorbed along the
optical axis, `LongitudinalProfile::LambertBeer` models the exponential fall-off of the pump
intensity from entrance to exit. That case is covered in
[Shaped pump profiles](./shaped_pump_profile.md).

For the full list of transversal and longitudinal profile options and their parameters, see
[Pump scenarios](../reference/pump_scenarios.md).
