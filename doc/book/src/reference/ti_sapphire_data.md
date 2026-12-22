# Ti:sapphire data

This page says where the spectroscopic data of Ti:sapphire (Ti³⁺:Al₂O₃) in OPOSSUM come from, part by part, and how to regenerate them. The data hold for π polarization (E ∥ c), in which the crystal absorbs and amplifies most, at room temperature (300 K).

All measured curves below were digitized from figures of the cited papers, not taken from raw data. The digitized points and the fit program are part of the handbook:

| file | content |
|---|---|
| [`fit_ti_sapphire.py`](data/ti_sapphire/fit_ti_sapphire.py) | fits the emission, evaluates the absorption, writes the tables and the figures on this page |
| [`burton_2017_fig3a_300K.csv`](data/ti_sapphire/burton_2017_fig3a_300K.csv) | gain line shape at 300 K, normalized to 1 |
| [`stuart_1995_fig2.csv`](data/ti_sapphire/stuart_1995_fig2.csv) | absolute gain cross sections, π |
| [`moulton_2019_fig10_uc1a_pi.csv`](data/ti_sapphire/moulton_2019_fig10_uc1a_pi.csv) | absorption coefficient of sample UC1a, π |
| [`moulton_2019_fig11_uc1a_sigma.csv`](data/ti_sapphire/moulton_2019_fig11_uc1a_sigma.csv) | absorption coefficient of sample UC1a, σ |

The program writes the two tables `ti_sapphire_emission.csv` and `ti_sapphire_absorption.csv` in `opossum_core/files_for_testing/spectroscopy/`: wavelength in nm and cross section in cm², from 475 to 1100 nm in steps of 1 nm, the format the material editor loads (see [Spectroscopic properties](materials.md#spectroscopic-properties)).

## Emission cross section

The emission (gain) cross section is the sum of two Gaussian bands in wavenumber $\nu = 1/\lambda$,

$$\sigma_e(\nu) = \sum_{i=1}^{2} A_i \exp\left(-4 \ln 2 \, \frac{(\nu - \nu_i)^2}{w_i^2}\right),$$

with amplitude $A_i$, center $\nu_i$ and full width at half maximum $w_i$. The two bands are a parametrization of the measured curve, not two transitions. They are fitted to two data sets at once:

- **Shape, 640–900 nm:** the gain line shape at 300 K of Burton et al., which they calculated from measured fluorescence spectra (H. Burton, C. Debardelaben, W. Amir, T. A. Planchon, Opt. Express 25, 6954 (2017), [doi:10.1364/OE.25.006954](https://doi.org/10.1364/OE.25.006954), Fig. 3(a)). The paper does not state the polarization. Its scale is a free parameter of the fit. The digitized points have a width at half maximum of 225.5 nm; the paper's own formula for the width gives 225.1 nm at 300 K.
- **Scale and long wavelengths:** the absolute gain cross sections that Stuart et al. measured in π polarization at 805, 830 and 999–1100 nm (B. C. Stuart, S. Herman, M. D. Perry, IEEE J. Quantum Electron. 31, 528 (1995), [doi:10.1109/3.364410](https://doi.org/10.1109/3.364410), Fig. 2). They state an absolute error of 15 % and a relative error between wavelengths below 5 %.

The fit weights each Burton point with 0.7 % of the maximum, counted as twelve points in all, and each Stuart point with 5 % of its value. It gives

| band | $A_i$ | $\nu_i$ | $w_i$ |
|---|---|---|---|
| 1 | 19.517·10⁻²⁰ cm² | 12098.50 cm⁻¹ | 3051.39 cm⁻¹ |
| 2 | 8.110·10⁻²⁰ cm² | 13463.19 cm⁻¹ | 2167.64 cm⁻¹ |

The fit deviates from the Burton shape by 0.80 % of the maximum (rms) and from the Stuart points by 5.4 % (rms): 7 % below the point at 805 nm and 9–10 % above those at 1000–1010 nm.

![Joint fit of the Ti:sapphire emission cross section to Burton 2017 and Stuart 1995, and its deviation from the data](../images/ti_sapphire_fit_emission.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/ti_sapphire_fit_emission.json}}
</script>

*Left: the fit, its two bands, the Burton shape at the fitted scale and the Stuart points with their 5 % relative error. Right: fit minus data, for Burton in % of the maximum, for Stuart in % of each point.*

The maximum is 2.33·10⁻¹⁹ cm² at 794 nm. Between 900 and 999 nm no data constrain the fit; there the table only connects the two data sets. Below 640 nm it holds the tail of the bands, which falls to 0.25 % of the maximum at 600 nm.

## Absorption cross section

The absorption cross section of the Ti³⁺ pump band is not fitted here. Its shape is the two-Gaussian fit of Moulton et al. to the π absorption of their sample UC1a, chosen because it absorbs least at short wavelengths and its infrared absorption was too low to measure, so that it comes closest to isolated Ti³⁺ ions (P. F. Moulton, J. G. Cederberg, K. T. Stevens, G. Foundos, M. Koselja, J. Preclikova, Opt. Mater. Express 9, 2216 (2019), [doi:10.1364/OME.9.002216](https://doi.org/10.1364/OME.9.002216), Fig. 10 and Table 3):

| band | relative strength | $\nu_i$ | $w_i$ |
|---|---|---|---|
| high | 1 | 20461 cm⁻¹ (488.75 nm) | 3068 cm⁻¹ |
| low | 0.499 | 17962 cm⁻¹ (556.73 nm) | 2262 cm⁻¹ |

The relative strengths are ratios of amplitudes. Moulton et al. fitted from 475 to 650 nm and report a deviation of ±0.2 % from 480 to 700 nm. The same bands, scaled by 0.424, describe their σ-polarized data (Fig. 11).

The scale is the π cross section at 490 nm that Aggarwal et al. found by comparing the absorption with the Ti³⁺ concentration from magnetic measurements, $(9.3 \pm 1.0) \cdot 10^{-20}$ cm² (R. L. Aggarwal, A. Sanchez, R. E. Fahey, A. J. Strauss, Appl. Phys. Lett. 48, 1345 (1986)). The table scales the sum of both bands to this value at 490 nm, as Aggarwal et al. measured it. Moulton et al. assign the value to the peak of the high band instead (their Table 9); the two readings differ by 2 %, well inside the error of the scale.

![The absorption bands of Moulton 2019 against their data of sample UC1a, and the deviation](../images/ti_sapphire_fit_absorption.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/ti_sapphire_fit_absorption.json}}
</script>

*Left: the absorption of sample UC1a, converted to a cross section with its absorption coefficient of 0.86 cm⁻¹ at 490 nm, and the bands of Moulton et al. for π and, scaled by 0.424, for σ. Right: data minus bands in % of the π maximum.*

Below 475 nm crystals absorb more than the bands. Moulton et al. find that this absorption, around 400–450 nm, grows with the square of the Ti³⁺ doping and attribute it to pairs of Ti³⁺ ions. It is a property of the crystal, not of a single ion, and cannot be written as a cross section times a density. The table therefore starts at 475 nm, and a pump below it is rejected rather than computed with too little absorption.

## Dopant density

On Aggarwal's scale the dopant density counts the Ti³⁺ ions, $N_\mathrm{tot} = \alpha_{490}/\sigma_a(490\,\mathrm{nm})$: a peak absorption coefficient of the high band of 1 cm⁻¹ (π) means 1.1·10¹⁹ ions per cm³ (Moulton et al. 2019). For a doping of 0.1 wt% Ti₂O₃, Moulton et al. (2019) convert with an Al³⁺ density of 4.7·10²² cm⁻³ and a factor of 1.41 between wt% Ti₂O₃ and mol% Ti³⁺; this gives 3.33·10¹⁹ cm⁻³ and $\alpha_{490}$ = 3.09 cm⁻¹. Moulton et al. recommend specifying a crystal by its measured π absorption at 490 nm, as percentages of doping are quoted in several incompatible ways.

Older tables use 6.5·10⁻²⁰ cm² at 490 nm (P. F. Moulton, J. Opt. Soc. Am. B 3, 125 (1986)), which counts all titanium ions. Cross sections and dopant density must come from the same scale.

## Fluorescence lifetime

The fluorescence lifetime at room temperature is (3.15 ± 0.05) µs (Moulton 1986).

## Refractive index

No dispersion formula measured on Ti:sapphire itself is known; the literature, including Moulton et al. in P. F. Moulton, A. R. Fry, P. Fendel, "Ti:sapphire: Material, Lasers and Amplifiers", in C. Guo, S. C. Singh (eds.), *Handbook of Laser Technology and Applications*, Vol. 2, CRC Press (2021), [doi:10.1201/9781003127130-6](https://doi.org/10.1201/9781003127130-6), uses that of undoped sapphire. At 0.1 % doping the contribution of the titanium is neglected. The Sellmeier coefficients are those of M. J. Dodge (*Handbook of Laser Science and Technology*, Vol. IV, CRC Press (1986), p. 30), based on measurements by Malitson and Dodge at 20 °C, valid from 0.2 to 5 µm:

$$n^2 - 1 = \sum_{i=1}^{3} \frac{B_i \lambda^2}{\lambda^2 - C_i^2}, \quad \lambda \text{ in µm}.$$

| | $B_1$ | $C_1$ / µm | $B_2$ | $C_2$ / µm | $B_3$ | $C_3$ / µm |
|---|---|---|---|---|---|---|
| $n_e$ (π, E ∥ c) | 1.5039759 | 0.0740288 | 0.55069141 | 0.1216529 | 6.5927379 | 20.072248 |
| $n_o$ (σ, E ⊥ c) | 1.4313493 | 0.0726631 | 0.65054713 | 0.1193242 | 5.3414021 | 18.028251 |

The Sellmeier model of OPOSSUM takes $L_i = C_i^2$ in µm². For π polarization, $n_e$ applies: 1.75220 at 800 nm and 1.74682 at 1053 nm; $n_o$ is larger by about 0.008. Harris et al. found sapphire of a recent growth method to agree with these formulas within ±0.0002 (D. C. Harris et al., Opt. Eng. 56, 077103 (2017), [doi:10.1117/1.OE.56.7.077103](https://doi.org/10.1117/1.OE.56.7.077103)).

## Limits

- Room temperature only; the data say nothing about cryogenically cooled crystals.
- π polarization only. The σ absorption is 0.424 times the π absorption, but no σ emission is part of the data.
- The emission carries the 15 % absolute error of Stuart et al.; between 900 and 999 nm it is not measured.
- The parasitic infrared absorption of real crystals (around 800 nm and beyond, depending on growth and annealing) is not included.

## Considered and rejected

- The Poisson line shape that Burton et al. fit to their data (their Table 1, 300 K), at the scale of the fit above, gives 4.0·10⁻²⁰ cm² at 1053 nm, 1.5 times what Stuart et al. measured. Stuart et al. likewise found their values above 1000 nm to be only half of earlier Poisson fits. A shape fitted to fluorescence alone therefore does not fix the long-wavelength tail; the absolute gain measurements do.
- An earlier version of these data used Moulton's measurement of 1986 on its own scale (peak emission 3.9·10⁻¹⁹ cm², saturation fluence 0.64 J/cm²). Moulton et al. (2021) themselves have since moved to the scales of Aggarwal and of several gain measurements (2.5·10⁻¹⁹ cm² at 800 nm, 1.0 J/cm²), which the data above follow.

## Regenerating the data

From the repository root, with Python and the packages numpy, scipy and matplotlib:

```text
python doc/book/src/reference/data/ti_sapphire/fit_ti_sapphire.py
```

The program writes the two tables, the figures on this page and prints the fitted bands and the saturation fluences, among them 1.07 J/cm² at the peak and 7.25 J/cm² at 1053 nm (Stuart et al. give 7.3 J/cm²). Its output is identical on every run.
