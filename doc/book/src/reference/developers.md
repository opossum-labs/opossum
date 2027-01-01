# For developers

These pages describe how OPOSSUM works inside, for people who change or extend its code. You do not
need them to build or analyze a model.

* [Component geometry](./developers/component_geometry.md) — how the shape of a component turns into
  the surfaces rays are traced at.
* [Amplification in the code](./developers/amplification.md) — how a pump scenario turns into the
  gain of a ray, and where to add a gain model or a pump.
* [3D view data flow](./developers/scene_data_flow.md) — how a model reaches the 3D view, and why
  the core describes while `opossum_scene` draws.
* [Material registry](./developers/material_registry.md) — the `opossum_registry` crate behind the
  material catalog, and the rules it enforces.
