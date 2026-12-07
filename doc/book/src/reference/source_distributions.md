# Source distributions

The light a ray tracing or ghost-focus analyzer sends in at a source port is built from three independent distributions: where the rays start (position), how the energy is spread across them (energy), and which wavelengths they carry (spectrum). [Describing light](../concepts/describing_light.md) explains the idea; the pages below describe each kind of distribution, the types available and their parameters. They are set in the analyzer, for each source port (see [Analyzers](./analyzers.md)).

* [Position distributions](./source_distributions/position_distributions.md) — where the rays start: random, Fibonacci, Sobol, hexagonal tiling, hexapolar and grid, and how each shows in a spot diagram.
* [Energy distributions](./source_distributions/energy_distributions.md) — how the energy is spread across the rays: uniform or generalized Gaussian.
* [Spectral distributions](./source_distributions/spectral_distributions.md) — which wavelengths the rays carry: laser lines or a Gaussian spectrum.
