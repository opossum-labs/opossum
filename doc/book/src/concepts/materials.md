# Materials

Almost every interaction of light with a component depends on what the component is made of. This
chapter explains the role of the material in OPOSSUM, and why materials are kept in catalogs.

## What a material decides

A material describes what a component is made of: above all a **refractive index** and an
**absorption** model, plus optional thermal, mechanical and spectroscopic data. Every component that encloses a
volume — a lens, a cylindric lens, a wedge — refers to a material, and the material then decides much
of what happens to the light inside it:

- **How the light is bent.** The refractive index sets how strongly a lens or a wedge refracts the
  light at its surfaces. Because the index depends on the wavelength, it also sets how differently the
  wavelengths of a beam are bent: the dispersion.
- **How long the light takes.** The same dispersion decides how long each wavelength needs through the
  material, and so how much glass stretches a short pulse (see
  [Every ray carries a time](./describing_light.md#every-ray-carries-a-time)).
- **How much light is lost.** The absorption model sets how much energy the medium takes from the
  light along its path through it. This is the subject of [Absorption](./absorption.md).
- **What a gain medium starts from.** A pumped, doped medium amplifies the light, but the material it
  is made of still absorbs. How the two act together is the subject of
  [Amplification](./amplification.md).

Even the space between the components is a material: the setup stands in an ambient medium, vacuum
unless set otherwise, and the optical axis is traced through it (see
[Positioning → The reference ray](../reference/positioning.md#the-reference-ray)).

## Catalogs make materials traceable

Materials are not typed in anew for every lens. They come from catalogs:

- The **official catalog** holds curated standard materials, such as the glasses of the large
  manufacturers. It is shared by all users and synchronized from one common repository, and it is
  read-only, so the same entry means the same data for everyone.
- The **user catalog** holds your own materials, and the official ones you have changed.

Every material has an identity of its own and a version. A change never overwrites a material: it
creates a new version, or, for an official material, a new material of your own.

A model carries each material it uses inside it, together with that identity and version. The model
file therefore holds exactly the data its simulation used. Whoever recomputes it — on another machine,
years later, without the same catalog at hand — computes with exactly the same materials, and can tell
which catalog entry and version they came from. When a catalog moves on, the model does not change
behind your back: OPOSSUM compares the materials of a model with the catalogs and lets you update them
deliberately.

This is the point of the catalogs: simulations that are documented down to the last material, and
that can be repeated exactly.

## Further reading

* The properties of a material and the absorption models: [Materials](../reference/materials.md).
* Working with the catalogs — browsing, creating, editing and synchronizing materials:
  [Material catalog](../reference/material_catalogue.md).

*Next: [Absorption](./absorption.md) shows how the material of a component takes energy from the
light.*
