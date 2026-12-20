# Spectral Distribution

The spectral distribution defines which wavelengths a source sends out, and how the energy is shared
among them. It gives relative shares only; the absolute energy comes from the energy distribution.
Every ray position of the source sends out one ray for each wavelength, so the number of rays is the
number of positions times the number of wavelengths.

The following spectral distributions are available, chosen under `Rays Spectral Distribution`:

- `Continuous spectrum`: a broad spectrum, sampled at many wavelengths, with a spectral phase
- `Laser Lines`: separate wavelengths
- `Narrowband pulse`: one wavelength with an envelope in time

Only the first and the last describe a pulse.
[Describing light](../../concepts/describing_light.md#when-does-the-light-start) explains why a continuous
spectrum has a phase and a narrowband pulse an envelope.

## Continuous spectrum

A spectrum whose wavelengths belong together, as those of a short pulse. It has a shape, chosen under
`Spectral shape`, and a [spectral phase](./spectral_phase.md), which sets when each wavelength starts. The
only shape so far is `Gaussian`.

### Gaussian

A Gaussian or super-Gaussian spectrum, sampled at a number of wavelengths within a range.

`Center λ`
: The wavelength of the peak, by default the `Default Wavelength` of the
  [Application Settings](../configuration.md#physics--model-settings).

`FWHM`
: The full width at half maximum of the spectrum in wavelength, 10 nm by default.

`Power`
: The shape: 1, the default, for a Gaussian; larger values give a super-Gaussian with a flatter top and
  steeper edges. The FWHM stays the same.

`Start λ`, `End λ`
: The range that is sampled, by default 50 nm to either side of the default wavelength. Light outside it
  is cut off, and the shares of the rest are scaled to add up to 1.

`#Points`
: The number of wavelengths in the range, 50 by default.

### How it is sampled

The samples lie at equal steps of the **frequency**, not of the wavelength, with the first and the last
one on the ends of the range. The steps in wavelength are therefore a little wider at the long end. A
field can only be rebuilt from its samples on such a regular frequency grid, which a pulse monitor
relies on (see [Coherent](../pulse_profile_methods.md#coherent)).

The spectrum, with its center and its FWHM, is an energy per wavelength. Each sample stands for a piece
of equal width in frequency, which is wider in wavelength the longer the wavelength is. Its share is
therefore the value of the Gaussian $S$ times the square of its wavelength:

$$w_j \propto S(\lambda_j)\,\lambda_j^2 .$$

### Choosing the range and the number of points

The default range is wide compared to the default FWHM: of its 50 samples, only about five lie within the
FWHM. That is enough to see the colors of a spectrum, but not its pulse.

- Keep the range close to the spectrum. At twice the FWHM to either side of the center, a Gaussian has
  dropped to 0.002 % of its peak.
- A pulse profile needs more samples the longer the pulse and the wider the range is. With a strong
  chirp, half the range needs only a quarter of the samples for the method `Coherent`. If there are too
  few, the report of the pulse monitor names the number needed (see
  [How many wavelengths](../pulse_profile_methods.md#how-many-wavelengths)).

## Laser Lines

One or more separate wavelengths, each with a relative intensity. The intensities need not add up to 1;
OPOSSUM divides them by their sum. No two lines may have the same wavelength. All lines start at time zero.

Laser lines form no pulse: between them there is no light, and a single line has no bandwidth. Measuring
their duration with a [pulse monitor](../nodes/pulse_monitor.md) therefore makes no sense, whichever profile
method it uses. The GUI warns about it in its log before an analysis runs. For a pulse, use a
[continuous spectrum](#continuous-spectrum) or, for a single wavelength, a
[narrowband pulse](#narrowband-pulse).

What a pulse monitor does show for laser lines is when each of them arrives, in the plot `Pulse samples`.
That tells, for example, how far glass or a grating delays one line against another.

## Narrowband pulse

A pulse of one wavelength whose bandwidth is too narrow to sample, such as a nanosecond pulse of a
single laser line. Its duration cannot follow from a sampled spectrum, so it is given directly, as an
envelope in time. A source with any other spectrum has no such setting.

`λ`
: The wavelength, by default the `Default Wavelength` of the
  [Application Settings](../configuration.md#physics--model-settings).

`Temporal envelope`
: The power over time, centered at time zero: `Gaussian`, the default, or `Flat top`.

For the envelope `Gaussian`:

`FWHM`
: The full width at half maximum in time, 1 ns by default.

`Power`
: 1, the default, for a Gaussian; larger values give a super-Gaussian of the same FWHM with a flatter top.

`#Points in time`
: The number of samples, 21 by default. They lie in the middle of equal steps, from twice the FWHM before
  the center to twice the FWHM behind it.

For the envelope `Flat top`:

`Duration`
: How long the power stays constant, 1 ns by default.

`#Points in time`
: The number of samples, 20 by default, in the middle of equal steps over the duration. Each carries the
  same energy.

Every ray position sends out one ray for each of these samples, all of the same wavelength but with
different start times. The number of rays is the number of positions times `#Points in time`.
