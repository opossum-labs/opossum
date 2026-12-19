# Pulse profile

This page derives how a pulse monitor rebuilds the power of a pulse from its rays (see [Pulse profile methods](../pulse_profile_methods.md)): what the method `Coherent` sums up and how many wavelengths that takes, why the arrival times alone are enough for a strongly chirped pulse, and how far off the method `Incoherent` is when they are not.

## In short

- A ray is one frequency of a field, with the amplitude $\sqrt{E_j\,\delta\omega/2\pi}$ and the phase $\omega_j L_j/c$. The power is the square of the sum over all rays of a beamlet; with this amplitude it holds exactly their energy.
- A sum over frequencies spaced $\delta\omega$ apart repeats itself after $2\pi/\delta\omega$. The pulse has to fit into that time, which sets how many wavelengths are needed.
- For a strong chirp, each moment belongs to the one frequency that arrives then, and the power is $S(\omega)/|\mathrm{d}\tau/\mathrm{d}\omega|$. The tubes of `Incoherent` are this formula in finite steps.
- `Incoherent` misses the Fourier limit: a pulse with the stretch $s = 2\,\sigma_\tau\,\sigma_\omega$ comes out too short by the factor $1/\sqrt{1 + 1/s^2}$.

## From the spectrum to the power

Let $S(\omega)$ be the energy of the light per angular frequency and $\varphi(\omega)$ its phase. The field of the pulse, scaled so that its square is the power, is

$$E(t) = \int \sqrt{\frac{S(\omega)}{2\pi}}\;e^{\,i\varphi(\omega) - i\omega t}\,\mathrm{d}\omega , \qquad P(t) = |E(t)|^2 .$$

The factor $1/2\pi$ makes the energy come out right, by Parseval's theorem: $\int P\,\mathrm{d}t = \int S\,\mathrm{d}\omega$.

The rays of one beamlet sample this spectrum at the frequencies $\omega_j$, spaced $\delta\omega$ apart. A ray with the energy $E_j$ stands for a piece of that width, so $S(\omega_j) = E_j/\delta\omega$, and the integral becomes a sum:

$$E(t) = \sum_j \sqrt{\frac{E_j\,\delta\omega}{2\pi}}\;e^{\,i\varphi_j - i\omega_j t} .$$

Over one period $T = 2\pi/\delta\omega$, the products of different frequencies average out, and

$$\int_T |E(t)|^2\,\mathrm{d}t = T\sum_j \frac{E_j\,\delta\omega}{2\pi} = \sum_j E_j .$$

The profile holds the energy of the rays, whatever their phases.

### The phase of a ray

A ray carries its phase as optical path length $L$, with $\varphi = \omega L/c$. It contains everything that shifts the phase on the way: each medium with the refractive index at the wavelength of the ray, ideal lenses, and the phase a grating adds across its lines. The source starts each ray with the optical path length that belongs to its [spectral phase](../source_distributions/spectral_phase.md),

$$\varphi_0(\omega) = \frac{\mathrm{GDD}}{2}\,\Delta\omega^2 + \frac{\mathrm{TOD}}{6}\,\Delta\omega^3 , \qquad L_0 = \frac{c\,\varphi_0}{\omega} .$$

The derivative of $\varphi_0$ is the group delay the ray starts with.

The sum is computed as it stands, at each moment, with the phase taken as $\omega_j\,(L_j/c - t)$. At the time the pulse arrives, $L_j/c$ and $t$ nearly cancel, so the phases stay small even after a long way.

### Several beamlets

The fields are added within a beamlet only. Different beamlets are added in power,

$$P(t) = \sum_k |E_k(t)|^2 .$$

For beamlets of one source, this is the integral over the monitor: the power on a surface is the sum of the powers on its parts, and each position stands for one part. For different sources, it is the mean over their relative phase, which nobody knows.

Rays of one beamlet and one frequency that arrive over several paths are separate terms of the same sum. Two paths of the same length with half the energy each give twice the power of the whole beamlet; half a wavelength apart, they give none.

## How many wavelengths a pulse needs

The sum repeats itself with the period $T = 2\pi/\delta\omega$. If the pulse is longer, its end overlaps with the beginning of the next repetition, and the profile is wrong. This is *aliasing*.

Seen from the spectrum, the phases of two neighboring samples differ by about $\tau(\omega)\,\delta\omega$. If this difference varies by more than $2\pi$ across the spectrum, different delays can no longer be told apart.

The condition is therefore that the window the pulse takes up is shorter than $T$. The window reaches from the first to the last ray of the beamlet, and on both sides beyond them by $8 \cdot 1/(2\sigma_\omega)$, eight times the RMS duration of the Fourier limit; a Gaussian pulse keeps all but $e^{-32}$ of its energy in there. With $N$ samples over the range $\Omega = N\,\delta\omega$, the condition reads

$$N > \frac{\Omega}{2\pi}\left(\tau_\mathrm{max} - \tau_\mathrm{min} + \frac{8}{\sigma_\omega}\right) .$$

For a strong chirp, $\tau_\mathrm{max} - \tau_\mathrm{min} = |\mathrm{GDD}|\,\Omega$, so the number of samples grows with the square of the range.

The other end is a spectrum narrower than its sampling. If $\sigma_\omega$ is below a quarter of $\delta\omega$, a single sample holds more than 93 % of the energy, and the width of the spectrum, and with it the duration, is unknown. Such a beamlet is left out.

The power can vary no faster than with the frequency $\Omega$, the largest difference between two frequencies of the sum. The profile is evaluated in steps of $2\pi/(8\,\Omega)$, eight for each such period, so that a straight line between two points follows it.

## When the arrival times are enough

The field at a moment $t$ is a sum of many waves. Where the phase $\varphi(\omega) - \omega t$ changes quickly with $\omega$, neighboring waves cancel. What remains comes from the frequencies at which it does not change, the points of *stationary phase*:

$$\frac{\mathrm{d}\varphi}{\mathrm{d}\omega} = \tau(\omega) = t .$$

These are the frequencies that arrive at the time $t$. If there is one of them, and the spectrum is smooth, the integral around it gives

$$|E(t)| \approx \sqrt{\frac{S(\omega)}{2\pi}}\,\sqrt{\frac{2\pi}{|\varphi''(\omega)|}} ,\qquad P(t) \approx \frac{S(\omega)}{|\mathrm{d}\tau/\mathrm{d}\omega|} .$$

The phase is gone from the power. All that counts is how much energy arrives, and how quickly one frequency follows the other.

### Tubes

The method `Incoherent` is this formula between two neighboring rays. Their tube holds half the energy of each, and lasts as long as their arrivals are apart:

$$P = \frac{\tfrac12\,(E_j + E_{j+1})}{|\tau_{j+1} - \tau_j|} \;\xrightarrow{\;\delta\omega \to 0\;}\; \frac{S(\omega)}{|\mathrm{d}\tau/\mathrm{d}\omega|} .$$

The outer halves at the ends of the beamlet go over half a tube beyond them, so the tubes hold the energy of all rays.

For a narrowband pulse the tubes lie between the steps of its envelope instead. They show the envelope itself, with no approximation beyond the size of the steps.

### Folds

If the arrival time turns around within the spectrum, several frequencies arrive at once. Each adds a field with its own phase, so the fields interfere: for two frequencies $\omega_1$ and $\omega_2$, the power oscillates with the period $2\pi/|\omega_1 - \omega_2|$. The tubes add the powers and give the mean.

At the turning point itself, $\mathrm{d}\tau/\mathrm{d}\omega = 0$ and the formula diverges. The energy stays finite, but the height of the spike is set by the sampling: the tube next to the turning point lasts about $\tfrac12|\tau''|\,\delta\omega^2$ and holds the energy $S\,\delta\omega$, so its power grows as $1/\delta\omega$, with the number of samples. The field has no such spike.

## Near the Fourier limit

How far `Incoherent` is off follows from the RMS duration of the true pulse. For any spectrum and any phase,

$$\sigma_t^2 = \sigma_\tau^2 + \int \left(\frac{\mathrm{d}A}{\mathrm{d}\omega}\right)^2 \mathrm{d}\omega , \qquad A = \sqrt{S(\omega)/\textstyle\int S\,\mathrm{d}\omega} .$$

The first term is the spread of the arrival times, weighted by energy, and all that `Incoherent` knows. The second is the duration of the Fourier limit and depends on the spectrum alone. For a Gaussian spectrum it is $1/(2\sigma_\omega)^2$, the smallest value it can have.

The `rms duration` of the report is the RMS duration of the profile, so with `Coherent` it holds both terms. The second one needs a spectrum that ends smoothly. Where it is cut off at some power, $A$ jumps, and the integral has no finite value: the power of the pulse then falls off only as $1/t^2$, and its RMS duration grows with the window it is taken over. For a Gaussian spectrum without a phase, cut where its power is $10^{-4}$ of the peak, this adds 0.02 % to the RMS duration; cut at $10^{-2}$, it adds 2 %.

With the *stretch* $s = 2\,\sigma_\tau\,\sigma_\omega$, a Gaussian spectrum gives

$$\sigma_t = \sigma_\tau\,\sqrt{1 + \frac{1}{s^2}} .$$

With a GDD alone, the pulse stays Gaussian, and its FWHM and its peak power are off by the same factor:

| Stretch $s$ | Peak power of `Incoherent` |
|---|---|
| 10 | 0.5 % too high |
| 5 | 2 % too high |
| 2 | 12 % too high |
| 1 | 41 % too high |
| 0.1 | 10 times too high |

The report warns below a stretch of 10. A large stretch does not rule out folds, though: a TOD alone can give any stretch.

## How it is checked

Tests in the code compare the profile with results that are known exactly:

- A Gaussian spectrum without a phase gives a pulse with the time-bandwidth product $2\ln 2/\pi = 0.441$, to 0.5 fs.
- With a GDD, it lasts $\tau_0\sqrt{1 + (4\ln 2\;\mathrm{GDD}/\tau_0^2)^2}$, to 0.2 %.
- Both hold the energy of the rays to $10^{-6}$.
- The RMS duration of a Gaussian spectrum is $\sqrt{(\mathrm{GDD}\,\sigma_\omega)^2 + 1/(2\sigma_\omega)^2}$, to 0.15 %, without a GDD and with one that makes both terms about equal.
- Behind a four-grating compressor, the center of $|E(t)|^2$ lies at the mean arrival time of the rays, to 1 fs. This ties the phase, with the part a grating adds, to the group delay, which leaves it out.
- The same holds for 163 fs behind 20 mm and 50 mm of N-BK7, and the profile holds all the energy. This ties the phase, which follows from $n$, to the group delay, which follows from $n_g$.
- Behind 2 m of N-BK7 at 800 nm, a pulse of 10 nm lasts 2.63 ps by both methods, to 0.2 %.

## Limits

- **One place.** The fields of a beamlet are added as if all its rays arrived at the same point. Where its wavelengths lie side by side, as behind a single pair of gratings, or its paths cross at an angle, the true field differs from place to place.
- **Phases that are not tracked.** Coatings, beam splitters and gain media add no phase. The two outputs of an interferometer differ by just that phase.
