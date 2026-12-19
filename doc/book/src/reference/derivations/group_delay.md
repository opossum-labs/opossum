# Group delay

This page explains what the time a ray carries is (see [Describing light](../../concepts/describing_light.md#every-ray-carries-a-time)), why it is not simply the optical path length over the speed of light, and how it gives a grating pair the dispersion of a compressor.

## In short

- A ray carries its **group delay**: the time its share of a pulse needs from the source to where the ray is. It starts with the delay the source gives the ray, zero without a [spectral phase](../source_distributions/spectral_phase.md).
- In a medium without dispersion, the group delay is the optical path length over the speed of light, $t = \sum n\,s/c$.
- A grating adds a phase that depends on where it is hit. The optical path length of a ray includes it; the group delay does not. At the hit point the ray actually takes, that phase does not change the group delay.
- That is why a grating pair delays the wavelengths by different times without anything else being modeled: the dispersion of a stretcher or compressor follows from the geometry.
- Limit: inside glass, OPOSSUM uses the refractive index $n$ where the group index $n_g$ belongs. All light in a piece of glass is then delayed by about the same small amount too little — for N-BK7 at 800 nm ($n = 1.511$, $n_g = 1.527$) about one percent of the time spent in the glass.

## Phase and group delay

Write a pulse as a sum of frequencies $\omega$, each with the phase $\varphi(\omega)$ it has picked up on its way. Over a path of optical length $P$, that phase is

$$\varphi(\omega) = \frac{\omega}{c}\,P(\omega) .$$

The phase alone tells how far the crests of one frequency have moved; it is the **phase delay** $\varphi/\omega = P/c$. A pulse, however, is where its frequencies add up in phase. That is where the phase does not change from one frequency to the next, so the pulse, its envelope, arrives at the **group delay**

$$\tau(\omega) = \frac{\mathrm{d}\varphi}{\mathrm{d}\omega} .$$

How strongly the group delay changes with the frequency is the **group delay dispersion**, $\mathrm{GDD} = \mathrm{d}\tau/\mathrm{d}\omega$. A stretcher has a positive GDD, a compressor a negative one.

In a medium with refractive index $n$, $P = n\,s$ over a distance $s$. If $n$ does not depend on the frequency, $\tau = n\,s/c$, the same as the phase delay. If it does, the derivative brings in the group index:

$$\tau = \frac{s}{c}\left(n + \omega\frac{\mathrm{d}n}{\mathrm{d}\omega}\right) = \frac{s}{c}\left(n - \lambda\frac{\mathrm{d}n}{\mathrm{d}\lambda}\right) = \frac{n_g\,s}{c} .$$

OPOSSUM uses $n$ in place of $n_g$ for now. For a pulse that crosses a piece of glass, the delay is too small by $(n_g - n)\,s/c$, nearly the same for all its light. The small differences between the wavelengths are what the glass contributes to the dispersion, and the times get them wrong. The optical path length gets them right: it uses the $n$ of each wavelength, and the phase $\omega P/c$ is all that the dispersion follows from.

An ideal lens (see [Paraxial surface](../nodes/paraxial_surface.md)) has no dispersion, so it changes the phase and the group delay alike. A ray that crosses it at the distance $r$ from the axis loses $\sqrt{r^2 + f^2} - |f|$ of path, exactly what a ray from the focal point gains by running to that height instead of along the axis. Rays from the focal point therefore arrive at a plane behind the lens all at the same time.

## Why the grating phase is left out

A grating with period $d$ turns a ray into the diffraction order $m$. It does so by adding to the phase of the ray the phase of its lines at the hit point $x$, measured across the lines:

$$\varphi = \frac{\omega}{c}\,P_\mathrm{geo} + 2\pi m\,\frac{x}{d} .$$

The optical path length of a ray includes this term (it decides, for example, the wavefront behind a grating). The group delay does not. Two steps show why:

1. At a fixed hit point, the term does not depend on the frequency, so its derivative is zero.
2. The hit point does depend on the frequency, but the path a ray takes is the one where the phase is stationary against moving the hit point: that is exactly what the grating equation says. Moving $x$ a little changes $\varphi$ only to second order, so it adds nothing to $\mathrm{d}\varphi/\mathrm{d}\omega$ either.

So the group delay is the geometric path over the speed of light, $\tau = P_\mathrm{geo}/c$, summed with the refractive index on the way. This is what a ray in OPOSSUM adds up. Taken as a delay, the optical path length would give a wrong dispersion: a test in the code checks that it misses the result below.

## A grating pair

![A grating pair sends each wavelength along a path of its own length](../../images/group_delay_grating_pair.svg)

*One incoming ray carries two wavelengths. The red one is diffracted more strongly, crosses on a longer path and arrives later.*

Take two parallel gratings at the distance $G$, light arriving at the first one at the angle $\gamma$ to its normal. The first grating sends it into order $m$ at the angle $\theta$,

$$\sin\theta = \sin\gamma + m\,\frac{\lambda}{d} ,$$

the second one into order $-m$, back parallel to the incoming light. Up to a plane normal to the outgoing beam, the geometric path is, apart from a constant,

$$c\,\tau = G\;\frac{1 - \sin\gamma\,\sin\theta}{\cos\theta} .$$

Its derivative with respect to the angle is $c\,\mathrm{d}\tau/\mathrm{d}\theta = G\,(\sin\theta - \sin\gamma)/\cos^2\theta = G\,m\lambda/(d\cos^2\theta)$. The grating equation gives $\cos\theta\;\mathrm{d}\theta = (m/d)\,\mathrm{d}\lambda$, and $\mathrm{d}\lambda/\mathrm{d}\omega = -\lambda^2/(2\pi c)$. Together:

$$\mathrm{GDD} = \frac{\mathrm{d}\tau}{\mathrm{d}\omega} = -\,\frac{m^2\,\lambda^3\,G}{2\pi\,c^2\,d^2\,\cos^3\theta} .$$

This is the dispersion of a grating compressor (Treacy, 1969), here for one pass through the pair. It is negative: the longer wavelengths take the longer path and arrive later. A test in the code sends rays of neighboring wavelengths through two parallel gratings and finds this GDD from their times to within $10^{-6}$.

## Limits

- **Group index.** Inside glass, $n$ stands in for $n_g$ in the times, see above.
- **One time per ray.** A ray carries one wavelength and one time. A pulse is many rays, whose wavelengths and times together describe it. The times alone do not tell the shape of a pulse near its shortest possible duration. That needs the phase, which a ray carries in its optical path length; [Pulse profile](./pulse_profile.md) shows how the field of the pulse is rebuilt from it.
- **No phase from coatings and gain media.** A reflection, a beam splitter and an amplifier add nothing to the optical path length or to the time.
