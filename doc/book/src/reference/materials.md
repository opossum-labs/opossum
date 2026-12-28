# Materials

A material describes what an optical component is made of. It bundles an **asset header** (UUID, version number, name, optional manufacturer, and description) with a set of **optical properties** — a refractive index model and an absorption model — as well as optional thermal, mechanical, and [spectroscopic](#spectroscopic-properties) data. Materials are stored independently of any node so the same definition can be reused across components and models. A component that encloses a volume (a lens, a wedge, or a cylindric lens) refers to a material for both its refraction and, when defined, its absorption.

For details on catalog management, Git synchronization, and conflict resolution workflows, see [Material Catalog & Asset Management](./material_catalogue.md). Why materials are kept in catalogs is explained in [Materials](../concepts/materials.md). How absorption acts along a ray is explained in [Absorption](../concepts/absorption.md), how it combines with gain in [Amplification → Absorption and gain together](../concepts/amplification.md#absorption-and-gain-together).

## Catalog Storage, Identity, and Versioning

OPOSSUM organizes materials across a **dual-catalog registry** split into two independent repositories on disk:

* **Official Catalog (`official/`):** Contains curated standard optical materials synchronized from the upstream Git repository (`origin/main`). Official materials are strictly read-only — they cannot be overwritten or deleted in place.  
* **User Catalog (`user/`):** Stores custom materials, forked official materials, and materials imported from `.opm` documents, tracked locally on its own `main` branch.

### UUID and Version Rules

* **Unique Identity (`UUID`):** Every material is identified by a version-4 UUID. An entry in the `user` catalog is never permitted to share a UUID with an entry in the `official` catalog.  
* **Forking Official Materials:** Editing an `Official` material creates a copy in the `user` catalog with a **new UUID** and resets the working draft to `v0`, publishing as `v1` in `user/` while leaving the `Official` entry untouched.  
* **Incremental User Versioning:** Editing an existing `User` material preserves its **existing UUID** and publishes the changes as the next sequential version (`v2`, `v3`, …) without overwriting earlier versions on disk.  
* **Deletion:** Only versions in the `user` catalog can be deleted; deletion removes the latest version (`vN`) and reverts the active catalog entry to `vN-1` (or removes the material completely if `v1` was deleted).

### Storage in Optical Models (`.opm`) and Synchronization

Inside an `.opm` document, volume components embed their assigned material inline (`AssetRef::Inline`) together with its catalog UUID and version number (`v0` for local uncataloged ad-hoc drafts, v \>= 1 for cataloged versions). This keeps .opm files self-contained across systems while enabling **Asset Catalog Synchronization (`Sync with Model`)** to compare model materials against both `official/` and user/ indices, update outdated model nodes, import unlisted materials into user/, or resolve user catalog conflicts (`Overwrite`, `Save as New`, or `Cancel`).

## Absorption models

A material's optical properties carry one absorption model. It is applied during ray tracing over the geometric path length L a ray travels through the component's medium, at the ray's own wavelength λ, and yields a transmittance T ∈ \[0, 1\] that scales the ray's energy. The default is None (perfectly transparent), so a material with no absorption defined leaves rays unchanged.

| Model | Parameter(s) | Transmittance T(λ, L) |
| :---- | :---- | :---- |
| **None** | — | `1` (transparent; the default) |
| **Constant attenuation** | a flat factor `f ∈ [0, 1]` | `f`, independent of wavelength and path length |
| **Lambert–Beer, constant** | absorption coefficient `α` (in 1/m) | `exp(−α·L)` |
| **Lambert–Beer, spectrum** | `α(λ)` as a spectrum (values in 1/m) | `exp(−α(λ)·L)` |
| **Catalog transmittance** | tabulated internal transmittance `τ(λ)` at a reference thickness `d_ref` | `τ(λ)^(L / d_ref)` |
| **Extinction coefficient** | `k`, the imaginary part of the complex index `n + ik` | `exp(−α·L)` with `α = 4π·k / λ` |

Notes on the individual models:

* **Constant attenuation** is a path-length-independent factor — a flat fraction of energy removed on transit. It is a bookkeeping model, not a bulk absorption, and does not scale with how far the ray travels through the medium.  
* **Lambert–Beer, constant / spectrum** are the physical bulk-absorption models. The constant form uses one coefficient for all wavelengths; the spectrum form looks the coefficient up per wavelength, so different lines of a polychromatic beam are attenuated differently.  
* **Catalog transmittance** takes an internal transmittance quoted by a glass catalog at a reference thickness and scales it to the ray's actual path length by the power law above.  
* **Extinction coefficient** derives the Beer–Lambert coefficient from the imaginary part of the complex refractive index, `α = 4π·k / λ`.

A wavelength or path length outside a model's valid range (for instance a wavelength not covered by a spectrum) is reported as an error rather than silently extrapolated.

## Spectroscopic properties

A laser medium needs more than a refractive index and an absorption model: how strongly its active ions emit and absorb light of each wavelength, and how many of them there are. These spectroscopic properties are an optional section of a material. A material without them, such as a glass, stays as it is. The `Spectral-Gain` model computes its gain from them (see [Amplification → The spectral gain model](../concepts/amplification.md#the-spectral-gain-model)); no other model or analysis reads them.

They are set under **Spectroscopic properties** in the Material Editor:

`Emission cross section (CSV)`, `Absorption cross section (CSV)`
: The cross sections $\sigma_e(\lambda)$ and $\sigma_a(\lambda)$, each a table over the wavelength read from a CSV file (see [The CSV format](#the-csv-format)). Between two points the value is interpolated linearly; a wavelength outside a table is an error, not an extrapolation. The two tables may cover different ranges. A medium that does not reabsorb at its laser wavelengths has an absorption cross section of zero there.

`Dopant density`
: The density $N_\mathrm{tot}$ of the active ions, in cm⁻³ (see [Dopant density and absorption](#dopant-density-and-absorption)).

`Fluorescence lifetime (shown only)`
: The lifetime $\tau_f$ of the upper laser level. It is stored and shown, but no model reads it: the inversion is taken not to decay during a pulse or between two passes, which holds while $\tau_f$ is far longer than both. For Ti:sapphire it is 3.15 µs.

The section is saved once both tables are loaded and both values are set; until then, the entries stay in the editor only. **Remove spectroscopic properties** takes the section off the material. Below the inputs, the editor shows the peak of the emission cross section, its wavelength, and the saturation fluence there.

### From cross sections to gain

With $N_2$ of the $N_\mathrm{tot}$ ions per volume excited, light of the wavelength $\lambda$ gains per length

$$g(\lambda) = \sigma_e(\lambda)\,N_2 - \sigma_a(\lambda)\,(N_\mathrm{tot} - N_2) .$$

The first term is the stimulated emission of the excited ions, the second the absorption by those in the ground state. The medium is transparent where both cancel, at $N_2/N_\mathrm{tot} = \sigma_a/(\sigma_e + \sigma_a)$.

A pulse that passes through the medium uses up the inversion it is amplified by. After the fluence $F$ has passed a point, the inversion there is closer to transparency: its distance from it has fallen by the factor $\exp(-F/F_\mathrm{sat})$, with the **saturation fluence**

$$F_\mathrm{sat}(\lambda) = \frac{h\nu}{\sigma_e(\lambda) + \sigma_a(\lambda)} = \frac{hc}{\lambda\,\bigl(\sigma_e(\lambda) + \sigma_a(\lambda)\bigr)} .$$

A pulse much weaker than $F_\mathrm{sat}$ leaves the inversion almost unchanged; one of several $F_\mathrm{sat}$ extracts nearly all it can. For Ti:sapphire, with $\sigma_e = 2.33 \cdot 10^{-19}$ cm² at the peak of 794 nm and practically no reabsorption there, $F_\mathrm{sat}$ is 1.07 J/cm². At 1053 nm, where $\sigma_e$ has fallen to $2.6 \cdot 10^{-20}$ cm², it is 7.25 J/cm²: to use up the same share of the inversion, a pulse there needs nearly seven times the fluence.

![Absorption and emission cross sections of Ti:sapphire for π polarization](../images/ti_sapphire_cross_sections.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/ti_sapphire_cross_sections.json}}
</script>

*Cross sections of Ti:sapphire for π polarization at room temperature, as OPOSSUM's tables hold them from 475 to 1100 nm. The emission is fitted to the gain measurements of Stuart et al. (1995) and the line shape of Burton et al. (2017), the absorption follows Moulton et al. (2019) on the scale of Aggarwal et al. (1986); [Ti:sapphire data](ti_sapphire_data.md) gives the sources part by part. The dopant density on this scale is 3.33·10¹⁹ cm⁻³ for 0.1 wt% Ti₂O₃.*

### Dopant density and absorption

What can be measured on a crystal is its absorption coefficient $\alpha_p$ at a pump wavelength $\lambda_p$. With the absorption cross section of the same table, the dopant density follows as

$$N_\mathrm{tot} = \frac{\alpha_p}{\sigma_a(\lambda_p)} .$$

Cross section and density must come from the same calibration, because only their product is measured directly. For Ti:sapphire, Moulton (J. Opt. Soc. Am. B 3, 125, 1986) determined the density of his samples by x-ray fluorescence, which counts all titanium ions, also those that do not absorb; he therefore called his absorption cross section of 6.5·10⁻²⁰ cm² at 490 nm a lower bound. Aggarwal et al. (Appl. Phys. Lett. 48, 1345, 1986) counted only the Ti³⁺ ions and found 9.3·10⁻²⁰ cm². OPOSSUM's Ti:sapphire data use Aggarwal's value, so their dopant density counts Ti³⁺ ions: an absorption coefficient $\alpha$ at 490 nm (π) means $N_\mathrm{tot} = \alpha / 9.3 \cdot 10^{-20}$ cm². Either pair describes the same crystal; the cross sections of one with the density of the other describe a crystal that absorbs differently from the one measured. As percentages of doping are quoted in several incompatible ways, specify a crystal by its measured absorption coefficient and enter it as a material of its own.

### One polarization

Rays carry no polarization, so a material holds one set of cross sections. In a birefringent crystal they depend on the polarization: in Ti:sapphire, light polarized along the optical axis c (π, E ∥ c) is absorbed and amplified far more strongly than light polarized across it (σ, E ⊥ c); the σ absorption of the pump band is 0.424 times the π absorption (Moulton et al., Opt. Mater. Express 9, 2216, 2019). Enter the cross sections of the polarization the light has in the crystal: those for π if it is polarized along c. OPOSSUM's Ti:sapphire data hold π only. The same applies to the refractive index: for π, the extraordinary index $n_e$ of sapphire (see [Ti:sapphire data](ti_sapphire_data.md#refractive-index)).

### The CSV format

A cross section file holds two columns: the wavelength in nm and the cross section in cm², the units tables in the literature use. The columns may be separated by commas, semicolons, tabs, or spaces. Empty lines and lines starting with `#`, such as a note on the source of the data, are skipped. A table needs at least two lines, its wavelengths must rise strictly, and no cross section may be negative:

```text
# Ti:sapphire, emission, pi polarization, 300 K
700, 1.014e-19
750, 2.042e-19
794, 2.333e-19
```

A file that breaks one of these rules is not loaded; the log says why.
