# Spectral Phase

The spectral phase of a source defines when each of its wavelengths starts. Together with the spectrum,
it sets the shape of the pulse (see
[Describing light](../../concepts/describing_light.md#when-does-the-light-start)). Collimated beams and
point sources have one, whatever their [spectral distribution](./spectral_distributions.md). Without it,
all wavelengths start at time zero.

## Group delay dispersion and third-order dispersion

The phase is given by two numbers, the group delay dispersion GDD and the third-order dispersion TOD. A
wavelength with the angular frequency $\omega$ starts at its group delay

$$\tau(\omega) = \mathrm{GDD}\cdot\Delta\omega + \frac{\mathrm{TOD}}{2}\,\Delta\omega^2 ,
\qquad \Delta\omega = \omega - \omega_0 .$$

The reference $\omega_0$ belongs to the central wavelength of the source: the mean of its wavelengths,
weighted by their shares. This wavelength starts at time zero.

| | Positive | Negative |
|---|---|---|
| GDD | long wavelengths start first | short wavelengths start first |
| TOD | both ends of the spectrum start later than without it | both ends start earlier |

On a source with a single wavelength, also a narrowband pulse, the phase does nothing.

The phase adds no rays. Each ray gets a start time, and with it the matching phase in its optical path
length, from which a pulse monitor rebuilds the field.

## How long the pulse becomes

With a GDD alone, the start times spread in proportion to the spectrum. Their RMS spread is

$$\sigma_\tau = |\mathrm{GDD}|\,\sigma_\omega ,$$

with the RMS width $\sigma_\omega$ of the spectrum. Without a phase, it is zero.

The pulse itself never gets shorter than its Fourier limit. The RMS duration of a Gaussian pulse, which a
pulse monitor reports as `rms duration`, is

$$\sigma_t = \sqrt{\sigma_\tau^2 + \left(\frac{1}{2\,\sigma_\omega}\right)^2} ,$$

and with the Fourier limit $\tau_0$ (FWHM), its FWHM is

$$\tau = \tau_0\,\sqrt{1 + \left(\frac{4\ln 2\;\mathrm{GDD}}{\tau_0^2}\right)^2} .$$

For 10 nm at 1053 nm, $\tau_0$ is 163 fs:

| GDD | Duration (FWHM) |
|---|---|
| 0 | 163 fs |
| 10 000 fs² | 236 fs |
| 50 000 fs² | 865 fs |
| 200 000 fs² | 3.4 ps |

With both a GDD and a TOD, the group delay turns around at $\Delta\omega = -\mathrm{GDD}/\mathrm{TOD}$. If
that lies within the spectrum, several wavelengths start at the same time, and the pulse gets ripples
(see [Where wavelengths arrive together](../../concepts/pulse_profile.md#where-wavelengths-arrive-together)).

## Compensating a stretcher or a compressor

To compress a pulse with a grating compressor, give the source the opposite of the GDD and the TOD of the
compressor. A compressor has a negative GDD, so the source needs a positive one. For a pair of parallel
gratings, [Group delay](../derivations/group_delay.md#a-grating-pair) gives the formula.

## Setting the phase

The GUI has no input for the spectral phase yet. It can be set in the `.opm` file: close the model, open
the file in a text editor and add `spectral_phase` to the source in the `source_map` of the analyzer,
next to its `spect_dist`:

```text
source: Collimated(
    pos_dist: ...,
    energy_dist: ...,
    spect_dist: Gaussian(...),
    spectral_phase: (
        gdd: 2.0e-25,
        tod: 0.0,
    ),
)
```

Both values are needed, in SI units: the GDD in s² and the TOD in s³.

| | in fs | in SI units |
|---|---|---|
| GDD | 1 fs² | 1e-30 s² |
| TOD | 1 fs³ | 1e-45 s³ |

The example is a GDD of 200 000 fs². The GUI keeps the phase when it opens and saves the model, also when
you change a distribution of the source. Choosing another `Rays Type` starts with a new source and drops
it.
