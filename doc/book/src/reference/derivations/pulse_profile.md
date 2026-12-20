# Pulse profile

This page derives how a pulse monitor rebuilds the power of a pulse from its rays (see [Pulse profile methods](../pulse_profile_methods.md)): what the method `Coherent` sums up and how many wavelengths that takes, why the arrival times alone are enough for a strongly chirped pulse, and how far off the method `Incoherent` is when they are not.

## In short

- A ray is one frequency of a field, with the amplitude $\sqrt{E_j\,\delta\omega/2\pi}$ and the phase $\omega_j L_j/c$, plus $\pi/2$ for each reflection. The power is the square of the sum over all rays of a beamlet; over a single path, it holds exactly their energy.
- Several paths interfere as far as their beams overlap, by the factor $\gamma$ between 0 and 1. The phases are compared at one point in the middle between the paths.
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

The profile holds the energy of the rays, whatever their phases, as long as each frequency arrives once. What changes when it arrives over several paths is derived [below](#several-paths).

### The phase of a ray

A ray carries its phase as optical path length $L$, with $\varphi = \omega L/c + \psi$. The path contains each medium with the refractive index at the wavelength of the ray, ideal lenses, and the phase a grating adds across its lines. The second term, $\psi$, is the phase of the [reflections](#the-phase-of-a-reflection), which no path length describes. The source starts each ray with the optical path length that belongs to its [spectral phase](../source_distributions/spectral_phase.md),

$$\varphi_0(\omega) = \frac{\mathrm{GDD}}{2}\,\Delta\omega^2 + \frac{\mathrm{TOD}}{6}\,\Delta\omega^3 , \qquad L_0 = \frac{c\,\varphi_0}{\omega} .$$

The derivative of $\varphi_0$ is the group delay the ray starts with.

The sum is computed as it stands, at each moment, with the phase taken as $\omega_j\,(L_j/c - t)$. At the time the pulse arrives, $L_j/c$ and $t$ nearly cancel, so the phases stay small even after a long way.

### Several beamlets

The fields are added within a beamlet only. Different beamlets are added in power,

$$P(t) = \sum_k |E_k(t)|^2 .$$

For beamlets of one source, this is the integral over the monitor: the power on a surface is the sum of the powers on its parts, and each position stands for one part. For different sources, it is the mean over their relative phase, which nobody knows.

## Several paths

If the light of a beamlet arrives over several paths, as behind an interferometer, each path $k$ has a field $E_k$ of its own. Two fields interfere only where both beams are, so their cross term counts with the part $\gamma_{kl}$ of both beams that overlaps:

$$P(t) = \sum_k |E_k|^2 + \sum_{k<l} 2\,\gamma_{kl}\,\mathrm{Re}\,(E_k\,E_l^*) .$$

With $\gamma = 1$, this is the square of the sum of all fields; with $\gamma = 0$, the sum of the powers. Let $E_{k,j}$ be the energy of the ray with the frequency $\omega_j$ on path $k$, and $\varphi_{k,j}$ its phase. Over a whole period, different frequencies average out as before, and the energy is

$$\int_T P\,\mathrm{d}t = \sum_k \sum_j E_{k,j} + \sum_{k<l} 2\,\gamma_{kl} \sum_j \sqrt{E_{k,j}\,E_{l,j}}\;\cos(\varphi_{k,j} - \varphi_{l,j}) .$$

This is the `total energy` of the report. It needs no profile, so the report shows it even if the pulse is too long for its sampling. Over several paths, the cosine may then be sampled too coarsely as well, and a note warns of it. Two paths in phase with half the energy each give twice the energy of the beamlet; half a wavelength apart, they give none. What one output of an interferometer gains, the other one loses.

### The phase of a reflection

That the energy comes out right depends on the phases a beam splitter adds. Two beams with the fields $a$ and $b$ meet at a splitter without losses, with the transmission $T$ and the reflectivity $R = 1 - T$. Its two sides turn the phase of the reflected light by $\psi_1$ and $\psi_2$ against the transmitted light. The outputs are

$$\sqrt{T}\,a + \sqrt{R}\,e^{i\psi_1}\,b \qquad\text{and}\qquad \sqrt{R}\,e^{i\psi_2}\,a + \sqrt{T}\,b .$$

Together they hold $|a|^2 + |b|^2 + 2\sqrt{TR}\;\mathrm{Re}\left[a\,b^*\left(e^{-i\psi_1} + e^{i\psi_2}\right)\right]$. The last term has to vanish for any $a$ and $b$, so

$$\psi_1 + \psi_2 = \pi .$$

OPOSSUM adds $\pi/2$ at every reflection off a coating, which fulfills this for every splitting ratio. It is one choice of many. A real coating divides the sum differently between its sides, which shifts light from one output to the other but keeps the sum of both.

A totally reflected ray gets no phase. Nothing is transmitted there, so the energy is right without one. The true phase depends on the angle and the polarization, and a ray has no polarization.

### A common point

Two waves can only be compared at one place, but the rays of a beamlet arrive at different points $\mathbf{x}$ of the monitor if an arm is tilted or offset. A ray stands for a small piece of a plane wave. At another point $\mathbf{x}_0$ near it, this wave has the phase

$$\varphi(\mathbf{x}_0) = \varphi(\mathbf{x}) + \frac{\omega}{c}\,n\,\mathbf{d}\cdot(\mathbf{x}_0 - \mathbf{x}) ,$$

with the direction $\mathbf{d}$ of the ray and the refractive index $n$. All rays of a beamlet are taken to the point in the middle between its paths. For two equal Gaussian beams that are tilted and offset against each other, the cross term is then exact.

The same holds for the wavelengths of a single path. Behind a single grating with $g$ lines per length, they leave in different directions. At a fixed point at the distance $L$ behind it, they arrive with

$$\mathrm{GDD} = -\frac{\lambda^3\,g^2\,L}{2\pi\,c^2\cos^2\theta} ,$$

$\theta$ being the angle of the diffracted ray to the normal of the grating. The arrival times of the rays do not show this, since each ray arrives at a point of its own: the front of the pulse is tilted.

### How far two beams overlap

The overlap is the integral of the product of both amplitudes over the monitor. It is computed for Gaussian beams from the center and the size of each beam. The places where the rays of a path arrive, weighted by the energy they bring, have the centroid $\mathbf{X}$ and the covariance $C$. With the offset $\boldsymbol\delta = \mathbf{X}_k - \mathbf{X}_l$ and $\bar C = (C_k + C_l)/2$,

$$\gamma = \exp\left(-\tfrac18\,\boldsymbol\delta^\mathsf{T}\,\bar C^{-1}\,\boldsymbol\delta\right)\,\sqrt{\frac{\sqrt{\det C_k\,\det C_l}}{\det\bar C}} .$$

- Two equal round beams of the radius $w$ ($1/e^2$), offset by $\delta$, have $\gamma = e^{-\delta^2/(2w^2)}$.
- Only light of the same wavelength interferes, so the covariance is taken within each wavelength and then averaged. Otherwise, wavelengths side by side would count as a wider beam.
- A single start position, or positions on a line, leave the beam without a size in some direction. Nothing is known there, and the overlap counts as complete.
- Paths with $\gamma < 0.01$ count as separate beams. Each gets a point of its own instead of a common one.

For beams that are not Gaussian, $\gamma$ is an estimate. A square beam of the width $D$ with an even intensity, offset along one side:

| Offset | $\gamma$ | True overlap |
|---|---|---|
| 0.1 $D$ | 0.99 | 0.9 |
| 0.5 $D$ | 0.69 | 0.5 |
| 1.0 $D$ | 0.22 | 0 |
| 1.5 $D$ | 0.03 | 0 |

The report says so if $\gamma$ lies between 0.01 and 0.99. It also does if the light of a start position arrives at different places over both paths, as with a telescope or an image turned over in one arm: then $\gamma$ can be 1 although different parts of the beam meet.

### Narrowband pulses

A narrowband pulse has one frequency, so its phase difference $\Delta\varphi$ between two paths is the same over the whole pulse. With the envelopes $P_k$ and $P_l$ of both paths, the cross term is

$$2\,\gamma\,\sqrt{P_k(t)\,P_l(t)}\;\cos\Delta\varphi .$$

The envelopes are steps, and so is this term. The profile stays a profile of steps, and its energy is that of the steps.

## How many wavelengths a pulse needs

The sum repeats itself with the period $T = 2\pi/\delta\omega$. If the pulse is longer, its end overlaps with the beginning of the next repetition, and the profile is wrong. This is *aliasing*.

Seen from the spectrum, the phases of two neighboring samples differ by about $\tau(\omega)\,\delta\omega$. If this difference varies by more than $2\pi$ across the spectrum, different delays can no longer be told apart.

The condition is therefore that the window the pulse takes up is shorter than $T$. The window reaches from the earliest to the latest group delay of the beamlet, over all its paths, and on both sides beyond them by $8 \cdot 1/(2\sigma_\omega)$, eight times the RMS duration of the Fourier limit; a Gaussian pulse keeps all but $e^{-32}$ of its energy in there. With $N$ samples over the range $\Omega = N\,\delta\omega$, the condition reads

$$N > \frac{\Omega}{2\pi}\left(\tau_\mathrm{max} - \tau_\mathrm{min} + \frac{8}{\sigma_\omega}\right) .$$

The group delays are taken from the phase, as its slope from one sample to the next at the [common point](#a-common-point). Behind a grating, they differ from the arrival times of the rays.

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
- 0.3 m behind a single grating of 300 lines/mm, a pulse of 163 fs lasts 1.02 ps, to 0.2 %. Sent in with the opposite GDD, it arrives at its Fourier limit, to 0.5 fs.
- The two outputs of a Mach-Zehnder interferometer share 1 J as $T^2 + R^2 - 2TR\cos\Delta\varphi$ and $2TR\,(1 + \cos\Delta\varphi)$, to $10^{-8}$ J: for splitters with $T = 0.5$ and $0.3$, and for arms that differ by nothing, half a wavelength or 3 mm. This holds for a pulse of 163 fs and, with the part of the pulse both arms share, for a narrowband one of 1 ns.
- With one arm tilted by up to 1 mrad, both outputs hold what the integral of both waves over the monitor gives, to $2 \cdot 10^{-6}$ J.
- Two Gaussian beams that are offset or of different size interfere as the integral of their amplitudes says, to $2 \cdot 10^{-6}$ J.

## Limits

- **One place.** The fields of a beamlet are added at one point, as if every wave reached all over the beam. Where the wavelengths of a beam lie side by side, as behind a single pair of gratings, the true field differs from place to place.
- **Unresolved fringes.** Two arms at the angle $\alpha$ form fringes across the monitor. The sum over start positions with the spacing $h$ stands for an integral over them. For Gaussian beams its error is about $\exp[-(2\pi/h - k\sin\alpha)^2\,w^2/8]$, with $k = 2\pi/\lambda$. It is negligible for closely spaced positions and largest where $h$ equals the spacing $\lambda/\sin\alpha$ of the fringes.
- **Envelopes on a tilted monitor.** The envelopes of a narrowband pulse keep the arrival times of their rays; only the phase is taken to the common point. Two paths that arrive 1 mm apart on a monitor at 45° are off by about 2 ps against each other.
- **Phases that are not tracked.** The phase of a real coating, which depends on the wavelength, the angle and the polarization, and that of gain media.
