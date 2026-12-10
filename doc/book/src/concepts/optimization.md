# Optimization

Building an optical model and analyzing it answers how a given setup behaves. **Optimization** turns that question around: given a desired performance — a minimal focal spot, a flat wavefront, or a target beam size within a fixed track length — OPOSSUM adjusts selected parameters of the model automatically until the system meets those goals as closely as possible.

This chapter explains how OPOSSUM formulates an optimization problem and how its solvers work. For a step-by-step walkthrough in the graphical user interface, see [Optimize an optical system](../howto%20guides/optimize_optical_system.md); for all parameter types, operands, and solver settings, see [Optimization](../reference/optimization.md).

## Optimization configuration and model stay separate

Just like [analyzers](./optical_graph.md#analyzing-the-model) and [pump scenarios](./amplification.md#hardware-and-operating-point), the optimization setup does not replace the optical model. An `.opm` document stores its optimization configuration alongside the graph, leaving every component and analyzer intact until a run updates the tuned values.

This separation has two practical consequences:

- **One model, many goals.** You can optimize a lens system for minimal spot size under one analyzer while simultaneously constraining its wavefront error under a second analyzer — for example, a collimated beam and a point source evaluated in the same run.
- **Subsystem scoping.** In a hierarchical model built from [groups](./optical_graph.md#node-types-and-groups), you can restrict an optimization run to a single group (such as a telescope or relay stage) without touching the rest of the facility.

## Degrees of freedom, parameter couplings, and curvatures

An optimization problem starts by choosing which quantities the solver may vary (**free variables**) and within which physical limits (**box bounds**).

### Parameter couplings

Real optical assemblies rarely vary every parameter independently. An equiconvex lens keeps both radii equal in magnitude and opposite in sign ($R_2 = -R_1$); a relay stage may have to fit into a fixed optical table footprint ($d_1 + d_2 + d_3 = L_{\text{total}}$).

**Couplings** express these deterministic rules directly between parameters:

- A coupled parameter is removed from the solver's independent search dimensions and computed algebraically from its driving variable(s) at every evaluation step.
- Fewer independent variables mean faster convergence, lower sensitivity to local minima, and designs that remain symmetric or mechanically valid by construction.

### Why spherical surfaces use curvature instead of radius

In a lens or mirror node, a spherical face is entered by its **radius of curvature** $R$, where a flat surface has $R = \pm\infty$. Varying $R$ directly across a flat shape would require jumping across infinity and flipping sign.

Internally, OPOSSUM therefore parameterizes spherical faces by their **curvature** $c = 1 / R$ (in $\text{m}^{-1}$):

- A flat surface is simply $c = 0$.
- Positive and negative curvatures pass smoothly through zero without a singularity.

In the GUI, bounds are still entered in familiar radius units (such as millimeters), and OPOSSUM converts them to curvature bounds automatically.

## The merit function

To compare candidate designs, the optimizer collapses all design goals and constraints into a single scalar **merit value** $\Phi(\mathbf{x}) \ge 0$, where $\Phi(\mathbf{x}) = 0$ means every target and constraint is satisfied:

$$\Phi(\mathbf{x}) = \sum_{i} w_i \left(\frac{v_i(\mathbf{x}) - t_i}{s_i}\right)^2$$

Each entry in this sum is an **operand** built from four parts:

1. **Evaluated value $v_i(\mathbf{x})$** — a scalar metric read from a detector after running the model's analyzers (such as `rms beam radius` or `Wavefront PtV`), a geometric property (such as lens edge thickness or total track length), or a model parameter.
2. **Target or limit $t_i$ and mode** — either an exact target ($v_i = t_i$) or a one-sided inequality ($v_i \le t_i$ or $v_i \ge t_i$), which contributes zero cost whenever the condition is met.
3. **Normalization scale $s_i$** — brings quantities of different physical units onto a comparable dimensionless scale (for example, $1\ \mu\text{m}$ for spot radii, $100\ \text{nm}$ for wavefront errors, and $1\ \text{mm}$ for macroscopic lengths) so a millimeter spacing error does not drown out a micrometer spot target.
4. **Weight $w_i$** — sets the relative priority of the operand when goals compete.

If a candidate parameter step causes a ray-tracing failure (for instance, the optical axis missing an optic or a surface radius becoming smaller than the aperture), the evaluation does not abort; instead, it returns a large penalty cost so the solver steers back into valid physical space.

## Choosing a solver

OPOSSUM provides three numerical solvers tailored to different stages of optical design:

| Solver | Type | Best suited for |
|---|---|---|
| **Damped Least Squares (DLS)** | Local, gradient-based (Levenberg–Marquardt) | Fast refinement when starting reasonably close to a solution, especially when minimizing spot sizes or wavefront errors across many rays. |
| **Nelder–Mead** | Local, derivative-free (Simplex) | Non-smooth merit landscapes, discrete ray-clipping thresholds, or low-dimensional problems where finite-difference gradients become noisy. |
| **Simulated Annealing** | Global, stochastic | Escaping local minima or exploring wide parameter ranges before polishing the result with DLS. |

For ray-based equality targets aimed at zero (such as `rms beam radius = 0` or `Wavefront RMS = 0`), **Damped Least Squares** decomposes the merit value into individual per-ray residuals rather than a single scalar sum. Seeing how each ray moves across the detector gives the Jacobian directional information about aberrations (such as defocus versus spherical aberration) and typically converges in far fewer iterations than a purely scalar search.