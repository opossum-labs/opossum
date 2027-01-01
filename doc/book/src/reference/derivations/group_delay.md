# Group delay

This page explains what the time a ray carries is (see [Describing light](../../concepts/describing_light.md#every-ray-carries-a-time)), why it is not simply the optical path length over the speed of light, and how it gives a piece of glass and a grating pair their dispersion.

## In short

- A ray carries its **group delay**: the time its share of a pulse needs from the source to where the ray is. It starts with the delay the source gives the ray, by a [spectral phase](../source_distributions/spectral_phase.md) or the envelope of a [narrowband pulse](../source_distributions/spectral_distributions.md#narrowband-pulse); without either, it starts at zero.
- In a medium, the group delay grows with the **group index** $n_g$, not with the refractive index $n$: $t = \sum n_g\,s/c$. The optical path length grows with $n$. Without dispersion, both are the same.
- The group index differs from one wavelength to the next, so glass stretches a pulse: 20 mm of N-BK7 turn a pulse of 30 fs at 800 nm into one of 88 fs.
- A grating adds a phase that depends on where it is hit. The optical path length of a ray includes it; the group delay does not. At the hit point the ray actually takes, that phase does not change the group delay.
- That is why a grating pair delays the wavelengths by different times without anything else being modeled: the dispersion of a stretcher or compressor follows from the geometry.

## Phase and group delay

Write a pulse as a sum of frequencies $\omega$, each with the phase $\varphi(\omega)$ it has picked up on its way. Over a path of optical length $P$, that phase is

$$\varphi(\omega) = \frac{\omega}{c}\,P(\omega) .$$

The phase alone tells how far the crests of one frequency have moved; it is the **phase delay** $\varphi/\omega = P/c$. A pulse, however, is where its frequencies add up in phase. That is where the phase does not change from one frequency to the next, so the pulse, its envelope, arrives at the **group delay**

$$\tau(\omega) = \frac{\mathrm{d}\varphi}{\mathrm{d}\omega} .$$

How strongly the group delay changes with the frequency is the **group delay dispersion**, $\mathrm{GDD} = \mathrm{d}\tau/\mathrm{d}\omega$. A stretcher has a positive GDD, a compressor a negative one.

In a medium with refractive index $n$, $P = n\,s$ over a distance $s$. If $n$ does not depend on the frequency, $\tau = n\,s/c$, the same as the phase delay. If it does, the derivative brings in the group index:

$$\tau = \frac{s}{c}\left(n + \omega\frac{\mathrm{d}n}{\mathrm{d}\omega}\right) = \frac{s}{c}\left(n - \lambda\frac{\mathrm{d}n}{\mathrm{d}\lambda}\right) = \frac{n_g\,s}{c} .$$

A ray takes both from the refractive index model of the medium, at its own wavelength: its optical path length grows by $n\,s$, its time by $n_g\,s/c$. The derivative $\mathrm{d}n/\mathrm{d}\lambda$ is not a difference between neighboring rays but the exact derivative of the formula of the model.

An ideal lens (see [Paraxial surface](../nodes/paraxial_surface.md)) has no dispersion, so it changes the phase and the group delay alike. A ray that crosses a focusing lens at the distance $r$ from the axis loses $\sqrt{r^2 + f^2} - |f|$ of path, exactly what a ray from the focal point gains by running to that height instead of along the axis. Rays from the focal point therefore arrive at a plane behind the lens all at the same time. In a defocusing lens, which is thicker at its edge, the ray gains this path instead: light that runs towards the focal point behind the lens reaches it earlier at that height than on the axis, by just as much. A telescope of two ideal lenses, focusing or not, therefore keeps a plane wave plane.

## The dispersion of glass

The group index itself depends on the wavelength, so glass delays the wavelengths of a pulse by different times. Per length, this is the **group velocity dispersion**,

$$\mathrm{GVD} = \frac{1}{c}\,\frac{\mathrm{d}n_g}{\mathrm{d}\omega} = \frac{\lambda^3}{2\pi c^2}\,\frac{\mathrm{d}^2 n}{\mathrm{d}\lambda^2} , \qquad \mathrm{GDD} = \mathrm{GVD}\cdot s .$$

The second form follows from $\mathrm{d}n_g/\mathrm{d}\lambda = -\lambda\,\mathrm{d}^2n/\mathrm{d}\lambda^2$ and $\mathrm{d}\lambda/\mathrm{d}\omega = -\lambda^2/(2\pi c)$. For N-BK7:

| Wavelength | $n$ | $n_g$ | $(n_g - n)/c$ | GVD |
|---|---|---|---|---|
| 800 nm | 1.51078 | 1.52665 | 53 fs/mm | 44.65 fs²/mm |
| 1053 nm | 1.50678 | 1.52077 | 47 fs/mm | 23.26 fs²/mm |

The fourth column is how far the pulse falls behind its wave crests. It shifts the pulse as a whole; the GVD changes its shape. In the visible and near infrared, up to about 1.3 µm, glass has a positive GVD: the long wavelengths run ahead.

A pulse with the Fourier limit $\tau_0$ (FWHM) leaves the glass with $\tau_0\sqrt{1 + (4\ln 2\;\mathrm{GDD}/\tau_0^2)^2}$. The shorter it is, the more it suffers: 20 mm of N-BK7 stretch 30 fs at 800 nm to 88 fs but leave 163 fs at 1053 nm as they are, to 0.2 fs. Tests in the code find the GVD at 800 nm from the times of rays of neighboring wavelengths behind a block of N-BK7, to the four digits given here.

## Why the grating phase is left out

A grating with period $d$ turns a ray into the diffraction order $m$. It does so by adding to the phase of the ray the phase of its lines at the hit point $x$, measured across the lines:

$$\varphi = \frac{\omega}{c}\,P_\mathrm{geo} + 2\pi m\,\frac{x}{d} .$$

The optical path length of a ray includes this term (it decides, for example, the wavefront behind a grating). The group delay does not. Two steps show why:

1. At a fixed hit point, the term does not depend on the frequency, so its derivative is zero.
2. The hit point does depend on the frequency, but the path a ray takes is the one where the phase is stationary against moving the hit point: that is exactly what the grating equation says. Moving $x$ a little changes $\varphi$ only to second order, so it adds nothing to $\mathrm{d}\varphi/\mathrm{d}\omega$ either.

So in empty space, the group delay is the geometric path over the speed of light, $\tau = P_\mathrm{geo}/c$; a stretch in a medium counts $n_g$ times. This is what a ray in OPOSSUM adds up. Taken as a delay, the optical path length would give a wrong dispersion: a test in the code checks that it misses the result below.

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

- **The group index is as good as the index model.** It follows from the slope of $n(\lambda)$, and a formula fitted to $n$ can miss the slope. The default values of the Conrady model, for example, give the $n$ of fused silica to 0.0003 but its $n_g$ only to 0.003. A material with a constant refractive index has no dispersion at all.
- **One time per ray.** A ray carries one wavelength and one time. A pulse is many rays, whose wavelengths and times together describe it. The times alone do not tell the shape of a pulse near its shortest possible duration. That needs the phase, which a ray carries in its optical path length; [Pulse profile](./pulse_profile.md) shows how the field of the pulse is rebuilt from it.
- **No delay from coatings and gain media.** A reflection, a beam splitter and an amplifier add nothing to the optical path length or to the time. A reflection off a coating does turn the phase by a quarter of a wave, which a ray carries separately (see [The phase of a reflection](./pulse_profile.md#the-phase-of-a-reflection)). It is the same for all wavelengths and therefore delays nothing. A chirped mirror, whose phase depends on the wavelength, has no dispersion in OPOSSUM.
