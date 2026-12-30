# Simulate a multipass amplifier

This guide sends a chirped pulse four times through a Ti:sapphire crystal. The pulse gets strong enough to use up
a part of the inversion, so every pass finds less gain than the one before. The guide shows how such a model is
set up, how to read the report, and how far to trust the result.

It follows the example `tutorial_14_ti_sapphire_multipass.opm`, which comes with OPOSSUM. All numbers on this page
are from its report. If you work with the source code, this writes the file to `opossum_core/playground`:

```bash
cargo run -p opossum_core --example tutorial_14_ti_sapphire_multipass
```

Open the file and follow the steps to find each setting, or build the model yourself. How to mark a component as an
amplifier and how to work with scenarios is shown in [Model an amplifier](./model_an_amplifier.md).

## The setup

Six flat mirrors send the light back past the crystal and into it again, always from the same side. This
arrangement is called a bow-tie:

![Six mirrors send the beam four times through the crystal, at 0, 2, 4 and 6 degrees](../images/ti_sapphire_multipass_setup.svg)

*Solid lines are the passes through the crystal, dashed lines the ways back.*

| Part | Values |
|---|---|
| Crystal | Ti:sapphire, 10 mm × 10 mm × 20 mm, evenly pumped to a small signal gain of 2 at 794 nm |
| Pulse | 5 mJ, 40 nm (FWHM) around 800 nm, stretched to 236 ps with the red in front |
| Beam | Gaussian, 1/e² radius of 2 mm |
| Mirrors | flat, 1 m in front of and behind the crystal, each tilted by 0.5° |

## Building the model

**1. The crystal.** Add a [lens](../reference/nodes/spherical_lens.md). Uncheck **Curved** for both radii of curvature, set
the **Center thickness** to 20 mm and the **Optic shape** to a rectangle of 10 mm × 10 mm. Mark it with **As amplifier**.

The crystal needs a material with [spectroscopic properties](../reference/materials.md#spectroscopic-properties).
Ti:sapphire is not in the official material catalog yet, but the example brings its own. To use that in other models,
open the example, open the **Material Catalog**, press **Sync with Model** and choose **Add to User Catalog**.

**2. The further passes.** A component stands in the model once, however often the light passes it. Right-click the
crystal and choose **Create reference**, once for every further pass. Each [reference](../reference/nodes/reference_node.md)
stands for the same crystal, so all passes share one inversion. Between two passes, connect the two mirrors that turn
the light back:

`crystal` → `mirror 1a` → `mirror 1b` → reference → `mirror 2a` → `mirror 2b` → reference → …

**3. The angles.** Under **Alignment**, give every mirror a **Yaw rotation** of 0.5°. A mirror tilted by θ turns the
beam by 2θ, so a round trip over two mirrors adds 4θ. The passes run at 0°, 2°, 4° and 6°.

**4. The distances.** Place each mirror `a` 1000 mm behind the crystal. The distance from mirror `a` to mirror `b`
decides where the beam meets the crystal again. The passes cross in the middle of the crystal if it is

$$d_k = 2\,(L + t) - \frac{t}{n} + 2\,(k-1)\,t\left(1 - \frac{1}{n}\right)$$

for the round trip $k = 1, 2, 3$, with the distance $L$ from the crystal to mirror `a`, the thickness $t$ of the
crystal and its refractive index $n$. The formula holds for small angles. Here it gives 2028.6, 2045.8 and 2062.9 mm.
The example uses 2028.3, 2045.5 and 2062.7 mm, calculated for the exact angles. An error of 1 mm moves the next pass by
17 µm only. The distance from mirror `b` to the reference has no effect, as the crystal already stands.

**5. The pulse.** Set the **alignment wavelength** of the source port to 800 nm. In a ray tracing analyzer, define its
light as **Collimated**:

| Section | Setting | Value |
|---|---|---|
| Rays Position Distribution | `Fibonacci, elliptical` | **Major axis** and **Minor axis** 4 mm, **#Points** 2600 |
| Rays Energy Distribution | `Generalized Gaussian` | **Energy** 5 mJ, **Sigma X** and **Sigma Y** 1 mm, **Power** 1 |
| Rays Spectral Distribution | `Continuous spectrum` | **Center λ** 800 nm, **FWHM** 40 nm, **Start λ** 748 nm, **End λ** 852 nm, **#Points** 50 |
| | **Group delay dispersion (GDD)** | 2 000 000 fs² |

The 1/e² radius of a Gaussian beam is twice its σ, here 2 mm. The rays start within twice that radius. A positive
[GDD](../reference/source_distributions/spectral_phase.md) puts the red in front. Without it, all colors would arrive at
once and none would find more inversion than another.

**6. The operating points.** Add two pump scenarios, `With saturation` and `Without saturation`. In both, give the
crystal the gain model `Spectral-Gain` with an **Axial gain G₀** of 2 at a **Reference wavelength** of 794 nm, and the
pump `Const`. They differ in two settings:

| Setting | `With saturation` | `Without saturation` |
|---|---|---|
| **Light depletes the medium** | on | off |
| **Show inversion maps in the report** | on | off |

The default grid of 32 × 32 × 16 cells fits this beam: 6.4 cells cover its radius, and the 2600 points put five rays into
each cell. [Rays and cells of a saturating amplifier](../reference/amplifier_resolution.md) tells how to choose both.

**7. The detectors.** Behind the last pass stand an energy meter, a spectrometer and a pulse monitor; a spectrometer and
a pulse monitor also stand in front of the crystal. The energy meter sees the whole beam. The others have an **Optic
shape** of 1 mm × 1 mm, so that they look at the middle of the beam, where the saturation is strongest. Set the
`profile method` of the pulse monitors to `Incoherent`, which is right for a pulse stretched this much and needs few
wavelengths.

**8. Run it.** Tick both scenarios in the analyzer and press **Simulate**. You get one report for each.

## Reading the report

Open the entry `crystal` in the report `With saturation`. The columns are explained in
[The amplifier in the report](../reference/pump_scenarios.md#the-amplifier-in-the-report).

| Pass | Energy in | Energy out | Gain | Small signal gain G₀ | Extracted | Stored energy left |
|---|---|---|---|---|---|---|
| pumped | – | – | – | – | – | 743.172 mJ |
| 1 | 5.000 mJ | 9.727 mJ | 1.945 | 2.000 | 4.727 mJ | 738.264 mJ |
| 2 | 9.727 mJ | 18.027 mJ | 1.853 | 1.871 | 8.300 mJ | 726.720 mJ |
| 3 | 18.027 mJ | 31.169 mJ | 1.729 | 1.700 | 13.142 mJ | 710.310 mJ |
| 4 | 31.169 mJ | 49.556 mJ | 1.590 | 1.494 | 18.386 mJ | 688.644 mJ |

- **The gain falls from pass to pass**, from 1.95 to 1.59. The crystal still holds 93 % of its energy after the last
  pass, but most of that lies outside the beam. In the middle of the beam, G₀ has fallen from 2 to 1.5 before the last
  pass.
- **In the third and fourth pass, the gain is higher than G₀.** This is not an error. G₀ holds for the middle of the beam,
  which the earlier passes have used up most. The edge of the beam finds more gain, and the gain counts the whole beam.
- **The stored energy falls by more than what is extracted**, from the first to the second pass by 11.544 instead of
  8.300 mJ. This has two reasons:
  - Between two passes, [excited ions decay](../concepts/amplification.md#how-opossum-computes-it). The 14 ns of a round
    trip take 0.4 % of them, here 3.2 mJ. That happens in the whole crystal, also where no light passes.
  - Every photon costs one ion, but a photon at 800 nm carries less energy than one at 794 nm, with which the stored
    energy is counted. This makes 0.07 mJ.

The map `Excited ions after the last pass` shows where the light took its energy:

![The inversion is used up along the beam, most at the rear end, where the passes have fanned out to one side](../images/ti_sapphire_multipass_excited_ions.png)

*Share of excited ions in the crystal, seen from above. The light enters on the left. The pump excited 4.46 % of the ions, and 4.40 % are left where no light has passed.*

The light gets stronger on its way, so it uses up more at the rear. There the passes have also fanned out to one side,
as they cross in the middle of the crystal at different angles.

The second table tells whether the result can be trusted. All passes have more than five rays per cell and more than
five cells per beam radius, so there is no warning.

The entries of the spectrometers and pulse monitors carry the note *An optic shape limits this measurement*. That is
intended here: they look at the middle of the beam only.

## What the saturation changes

| | With saturation | Without saturation |
|---|---|---|
| Energy behind the last pass | 49.6 mJ | 76.9 mJ |
| Gain from the first to the last pass | 1.95 to 1.59 | 1.98 in every pass |
| Mean wavelength, middle of the beam | 801.7 nm | 799.7 nm |
| Arrival of the pulse (`time centroid`), middle of the beam | 50.546 ns | 50.558 ns |
| Duration (`fwhm duration`), middle of the beam | 229 ps | 228 ps |

- **A third of the energy is missing.** Calculated without saturation, this amplifier would look much better than it is.
  Without saturation nothing decays either. Of the missing 27.3 mJ, the decay takes 0.6 mJ, the rest is saturation.
- **The spectrum lies 2 nm further to the red.** The red arrives first and finds more inversion than the blue (see
  [The colors of a chirped pulse](../concepts/amplification.md#the-colors-of-a-chirped-pulse)).
- **The pulse arrives 12 ps earlier**, for the same reason: its front gains more than its tail. Its duration hardly changes.

## How exact is the result?

For this setup, an independent program can compute the exact solution from the same cross sections and the same
lifetime, without rays and cells. Behind the last pass it gives 49.430 mJ. The 49.556 mJ of the example are 0.25 % too
high. This error has three parts:

| Source | Error | Why |
|---|---|---|
| `Max. fluence per step` of 0.01 | +0.23 % | the inversion is brought up to date in steps, so light at the end of a step gets a little too much gain |
| 32 × 32 cells | +0.20 % | a cell has one inversion only, so the brightest spot saturates too little |
| 2600 points, five rays per cell | −0.18 % | the rays are spread unevenly over the cells |

The errors have different signs. More rays alone therefore make the result worse, not better: with 10 400 points it is
0.46 % too high. To check a model of your own, refine everything at once: twice the cells along x and y, four times the
points and half the step. With all three refined further and further, OPOSSUM approaches the exact solution.

This is the error of the calculation only. The model itself leaves some physics out. In this amplifier that costs more: a
beam with a radius of 2 mm spreads by diffraction on the 12 m from the first to the last pass, and OPOSSUM's rays do not. A
real pulse would come out with about 6 % more energy and a peak fluence that is almost 30 % lower.
[Is this model right for my amplifier?](../concepts/amplifier_validity.md) shows how to check that for an amplifier of your
own, and what helps.

## Changing the example

- **Another energy or gain.** Change the energy of the source or the axial gain, and watch the second table in the report.
  OPOSSUM refuses a gain the crystal cannot provide.
- **A narrower beam** needs more cells along x and y, and a wider one more points. If one is missing, the report warns.
- **Another angle.** The distances between the mirrors stay the same, as long as the angles are small. On its way back,
  the beam passes the middle of the crystal at a distance of about $2\theta L$, with θ in radians, here 18 mm. This has to
  be more than half the width of the crystal plus the radius of the beam. OPOSSUM does not check it: the light meets only
  the components it is connected to, so it would pass through the crystal or a mirror in its way unnoticed.
- **More passes.** Add two mirrors and a reference for each.
- **A longer pulse.** A round trip takes about 14 ns. A pulse that is still in the crystal when its front comes back is warned
  about, as OPOSSUM cannot compute overlapping passes.
- **Losses.** The mirrors and the faces of the crystal have no losses here. Give them a coating to change that.
