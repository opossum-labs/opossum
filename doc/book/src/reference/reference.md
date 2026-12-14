# Reference

These pages state the exact rules of OPOSSUM: what each node does, which properties it has, how the
components are placed and what each analysis computes. They are meant for looking things up, so they
need not be read in order. The ideas behind the rules are explained in
[Concepts](../concepts/concepts.md), the steps in the GUI in the [Tutorial](../tutorial/tutorial.md)
and the [How-to Guides](../howto%20guides/howto%20guide.md).

* [**Application Settings**](./configuration.md) — directories, catalog synchronization and default
  physical parameters.
* [**3D View**](./scene_view.md) — what the view draws, how to navigate it and what its menu offers.
* [**Positioning**](./positioning.md) — how the components are placed in space along the optical
  axis.
* [**Nodes**](./nodes.md) — the sources, modifiers and detectors a model is built from, with their
  ports, properties and behavior in each analysis.
* [**Edges**](./edges.md) — how nodes are connected, what a connection carries and which connections
  are refused.
* [**Materials**](./materials.md) — what a material consists of and how absorption is modeled.
* [**Material catalog**](./material_catalogue.md) — how materials are stored, versioned and
  synchronized.
* [**Model analysis**](./model_analysis.md) — the [analyzers](./analyzers.md), the
  [light a source sends out](./source_distributions.md),
  [fluence estimators](./fluence_estimators.md), [pump scenarios](./pump_scenarios.md),
  [optimization](./optimization.md) and [interfacing with external code](./interfacing.md).
* [**Mathematical derivations**](./derivations.md) — the mathematics behind a result, with its
  assumptions and limits.
* [**For developers**](./developers.md) — how OPOSSUM works inside. You do not need these pages to
  build or analyze a model.
