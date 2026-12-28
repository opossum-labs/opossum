# Concepts

These chapters explain the ideas behind OPOSSUM. Each builds on the one before, so they read best in
order. The exact rules are in the [Reference](../reference/reference.md), the steps in the GUI in the
[Tutorial](../tutorial/tutorial.md).

* [**Modeling optical systems**](./optical_graph.md) — how a setup becomes a directed graph of
  sources, modifiers and detectors, and why the graph records the design idea.
* [**Model geometry**](./geometry.md) — how the components are placed along an optical axis, as they
  are on an optical table.
* [**Describing light**](./describing_light.md) — how an analyzer describes the light of a source:
  where the rays start, how the energy is spread, which wavelengths they carry and when they start.
* [**Materials**](./materials.md) — why what a component is made of decides much of what happens to
  the light, and how catalogs make every material traceable.
* [**Absorption**](./absorption.md) — how the material of a component takes energy from the light on
  its way through.
* [**Amplification**](./amplification.md) — how a pumped medium adds energy to the light, how a strong
  pulse uses up its inversion, and why the hardware and the operating point are kept apart.
* [**What is measured?**](./measuring.md) — what each analysis carries along the edges, what the
  detectors read off, and how a ghost focus analysis checks every surface.
* [**Fluence calculations**](./fluence.md) — how OPOSSUM reconstructs the energy per area from rays,
  and how far its peak can be trusted.
* [**Pulse profile**](./pulse_profile.md) — how OPOSSUM reconstructs the power of a pulse over time, and
  which of its two methods suits which pulse.
