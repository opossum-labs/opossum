# Pulse Profile

A ray carries an energy and arrives at one time, but the power of a pulse is energy per time. As with
the [fluence](./fluence.md), the temporal profile of a pulse therefore has to be reconstructed from
the rays. A pulse monitor offers two methods, `Coherent` and `Incoherent`.

## Where the two methods part

`Incoherent` knows only when each wavelength arrives and spreads its energy over the time to its
neighbors. `Coherent` adds up the fields of the wavelengths with their phases. As long as a pulse is
stretched far beyond its shortest possible duration, its Fourier limit, both give the same profile.
With less chirp they part: the wavelengths arrive closer and closer together, and `Incoherent` lets the
pulse become arbitrarily short and its power arbitrarily high, while `Coherent` stops at the Fourier
limit.

![The profile of one pulse by both methods, for a GDD from 200 000 fs² down to 1 000 fs²](../images/pulse_profile_chirp_series.svg)

<script type="application/json" class="book-plot">
{{#include ../plots/pulse_profile_chirp_series.json}}
</script>

*A pulse of 1 mJ at 1053 nm with a spectral width of 10 nm (FWHM), by both methods from the same 400
spectral samples, computed by OPOSSUM. The group delay dispersion, GDD, sets how strongly it is
chirped. Without chirp it lasts 163 fs. The axes follow the pulse: both change from one GDD to the
next.*
