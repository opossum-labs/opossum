# Pulses through a saturated amplifier

This page sends whole pulses through an amplifier in OPOSSUM and compares what comes out with the exact solution: a square pulse, a super-Gaussian one with soft edges and a chirped one, with and without depletion, behind one pass and behind eight. [Saturation of an amplifier](./saturation.md) derives the solution and the error to expect.

## In short

- OPOSSUM gives the shapes of the exact solution. In the figures, its curves run through the exact points.
- Without depletion, the result is exact.
- With depletion at the default `Max. fluence per step` of 0.01, the energy is at most 0.5 % too high behind any of the eight passes, and a single sample of a pulse is off by at most 1.1 %.
- With a step of 0.001, both errors are about ten times smaller.

## What is compared

**OPOSSUM** analyzes a model as a user would build it: a source, the Ti:sapphire crystal of [Amplification](../../concepts/amplification.md#the-spectral-gain-model), plane mirrors that send the light back, and a [reference](../nodes/reference_node.md) to the crystal for each further pass. The crystal is 2 cm long, 10 mm × 10 mm across and pumped evenly to $G_0 = 2$ at 794 nm. A [pulse monitor](../nodes/pulse_monitor.md) stands in front of it and behind each pass. The curves are the profiles these monitors report with the method `Incoherent`, so that each sample keeps its own energy.

The crystal has a single cell across the beam. All light then shares its 1 cm², and an energy of 1 J is a fluence of 1 J/cm². This leaves out the error of the rays and cells across a beam, which [Rays and cells of a saturating amplifier](../amplifier_resolution.md) is about.

**The exact solution** comes from a separate program, written in another language. It gets nothing from OPOSSUM but the samples the source sends out: their times, wavelengths and energies. It lets them pass one after the other and applies the solution of Frantz and Nodvik to each, which is exact for light of one wavelength.

## One pass

A pulse of 1 ns with 1 J/cm² at 794 nm, close to the saturation fluence of 1.07 J/cm²:

![Square and super-Gaussian pulse behind one pass, OPOSSUM on the exact points](../../images/saturated_pulse_one_pass.svg)

<script type="application/json" class="book-plot">
{{#include ../../plots/saturated_pulse_one_pass.json}}
</script>

*Lines: OPOSSUM. Circles: the exact solution. Both pulses are sent out as a [narrowband pulse](../source_distributions/spectral_distributions.md#narrowband-pulse): the upper one with the envelope `Flat top` in 200 samples, the lower one with the envelope `Gaussian` of the `Power` 8 in 400.*

A flat input shows the depletion directly, as it is the same at every moment. The front of the square pulse gains the full $G_0 = 2$, its tail only 1.25. Without depletion it stays square and is twice as strong. The super-Gaussian pulse does the same between its soft edges. Both leave with the same energy, 1.51 J/cm² instead of 2: for one wavelength, only the fluence counts, not the shape.

## Several passes

The same pulses, now with 0.05 J/cm², cross the crystal eight times. In between, they travel 1 m to a mirror and back, so that a pulse has left the crystal before it returns:

![Square and super-Gaussian pulse behind one, four and eight passes, OPOSSUM on the exact points](../../images/saturated_pulse_passes.svg)

<script type="application/json" class="book-plot">
{{#include ../../plots/saturated_pulse_passes.json}}
</script>

*Lines: OPOSSUM. Circles: the exact solution. Every curve is scaled to the same energy, so that only the shape differs.*

Behind the first pass the pulse is still weak and keeps its shape. Then the front takes more and more of the inversion: behind eight passes, the front of the square pulse is almost twice as strong as its tail. The super-Gaussian pulse gets a peak at its front, and its middle is tilted alike. Without depletion, neither shape would change, however many passes there are.

## A chirped pulse

A super-Gaussian spectrum of the `Power` 8, 40 nm wide (FWHM) around 800 nm, stretched by a GDD of ±2 · 10⁶ fs² to some 235 ps. A strong linear chirp maps the spectrum onto time, so the pulse is nearly square too:

![A chirped pulse over time behind one pass, and its spectrum behind eight, OPOSSUM on the exact points](../../images/saturated_pulse_chirped.svg)

<script type="application/json" class="book-plot">
{{#include ../../plots/saturated_pulse_chirped.json}}
</script>

*Lines: OPOSSUM. Circles: the exact solution. Above, the pulse with a positive GDD and 1 J/cm² behind one pass. Below, the spectra of pulses with 0.05 J/cm² behind eight passes, each scaled to its own maximum. The source sends out 400 wavelengths.*

Over time, the chirped pulse loses gain from its front to its tail like the others. Its input is already a little higher in front, because at the red end of the spectrum a nanometer takes less time than at the blue end. As every moment has its own color, the spectrum changes with the shape: the flat top tilts towards the colors in front. The mean wavelength goes from 800 nm to 802.0 nm with the red in front and to 797.7 nm with the blue, in OPOSSUM and in the exact solution.

## How large the differences are

| Pulse | Passes | Energy in J, OPOSSUM | Energy in J, exact | Difference | Largest difference of a sample |
|---|---|---|---|---|---|
| square, 1 J | 1 | 1.5095 | 1.5083 | +0.08 % | 0.25 % |
| square, 0.05 J | 8 | 0.7622 | 0.7615 | +0.10 % | 0.70 % |
| super-Gaussian, 1 J | 1 | 1.5095 | 1.5083 | +0.08 % | 0.32 % |
| super-Gaussian, 0.05 J | 8 | 0.7622 | 0.7615 | +0.10 % | 0.92 % |
| chirped, red in front, 1 J | 1 | 1.5021 | 1.5009 | +0.08 % | 0.32 % |
| chirped, red in front, 0.05 J | 8 | 0.7538 | 0.7530 | +0.10 % | 0.89 % |
| chirped, blue in front, 0.05 J | 8 | 0.7580 | 0.7573 | +0.10 % | 0.92 % |

The last two columns are taken behind the last pass, and the largest difference counts the samples with at least 1 % of the energy of the strongest one. A sample is off by more than the whole pulse, because all light of a slice gets the gain of its beginning (see [The error of the slices](./saturation.md#the-error-of-the-slices)).

Behind the passes in between, the differences are larger. Behind the eight passes of the square pulse, the energy is too high by 0.24, 0.42, 0.51, 0.50, 0.40, 0.27, 0.17 and 0.10 %: the errors of the passes add up while the pulse is weak, and saturation removes them again. With a step of 0.001, the energy behind the eighth pass is 0.01 % too high, and the largest difference of a sample is 0.09 %.

## What this does not show

The comparison tests how OPOSSUM solves the equations, not the equations themselves. Both sides share the assumptions listed under [Limits](./saturation.md#limits): one time for each wavelength, and no light that passes the medium in two directions at once. The [decay of the inversion](./saturation.md#from-one-arrival-to-the-next) is left out on both sides, as in a medium with a very long fluorescence lifetime.
