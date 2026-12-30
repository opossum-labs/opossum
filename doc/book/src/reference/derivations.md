# Mathematical derivations

The chapters on concepts describe what OPOSSUM computes in words. Where a result rests on mathematics, it is derived here step by step: where it comes from, what it assumes, and where it stops holding.

- [Fluence uncertainty](./derivations/fluence_uncertainty.md): how a fluence detector estimates the deviation of a Voronoi map from the fluence between the rays, and the uncertainty of its peak.
- [Group delay](./derivations/group_delay.md): the time a ray carries, why it grows with the group index in glass, why a grating's phase is not part of it, and the dispersion of glass and of a grating pair.
- [Pulse profile](./derivations/pulse_profile.md): how the power of a pulse follows from the spectrum and its phase, how many wavelengths that needs, and when the arrival times alone are enough.
- [Saturation of an amplifier](./derivations/saturation.md): how light depletes the medium that amplifies it, the solution of Frantz and Nodvik, and how close the slices of OPOSSUM come to it.
- [Pulses through a saturated amplifier](./derivations/saturated_pulses.md): square, super-Gaussian and chirped pulses computed by OPOSSUM, against the exact solution.
- [Short pulses in an amplifier](./derivations/short_pulses.md): why a color needs a long pulse to have a moment of its own, how much of the computed shift of the spectrum is real, and where the limit of OPOSSUM's warning comes from.
