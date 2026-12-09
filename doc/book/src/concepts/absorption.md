# Absorption

Light does not cross a real medium unchanged: some of it is absorbed on the way through. How much is
set by the absorption model of the [material](./materials.md) a component is made of. This section
explains how OPOSSUM represents that loss and why it is bound to the material rather than to the
analysis. For the individual models and their parameters see [Materials](../reference/materials.md).

## Absorption belongs to the material

Absorption happens inside a component that encloses a volume of material — currently a lens, a wedge
or a cylindric lens — because that is where light spends a path length inside a medium that can take
energy from it.

How strongly a medium absorbs is a fixed property of what it is made of: a slab of glass absorbs the
same whether the system is run at full or at half power. Absorption therefore lives on the
component's **material** and travels with the model, exactly like the refractive index does. There is
nothing to switch on in an analysis — a material simply carries an absorption model, or it does not.

The consequence is that absorption is **automatic and opt-in through the material**: whenever a
component's material defines an absorption model, rays crossing that component are attenuated
accordingly. A material with no absorption model is perfectly transparent, which is the default, so
adding absorption to OPOSSUM changed no existing model's result.

## Along the real path through the medium

Absorption is applied over the ray's actual geometric path length through the body. An off-axis or
angled ray travels a longer way through the medium and is attenuated more, without any on-axis
approximation. Most models follow the Beer–Lambert law T(λ, L) = exp(−α(λ)·L), where α is the
material's absorption coefficient at the ray's wavelength and L is the chord through the medium. The
transmittance depends on the ray's own wavelength, so a polychromatic beam is attenuated line by line.

The loss applies **once per traversal of the medium**, not once per analysis. A multipass geometry,
or a stray reflection running back through the same component in a
[ghost focus analysis](../reference/analyzers.md), is attenuated on every pass.

## Where absorption does not yet apply

Absorption is currently evaluated during **ray tracing**, where every ray carries a wavelength and a
path length. An [energy flow analysis](../reference/analyzers.md) carries neither, so a
path-length-dependent absorption cannot be evaluated there yet. That step is left for a later stage,
once a nominal path length is defined for the energy analysis.

*Next: [Amplification](./amplification.md) turns to media that add energy to the light instead.*
