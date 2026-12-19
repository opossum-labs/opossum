# Optimization

OPOSSUM's optimization engine tunes optical component properties, propagation distances, and local node alignments against scalar metrics and geometric constraints across one or more analyzers. In the GUI, it is accessed from the top menu bar via **Optimize** → **System Optimization...**.

For the underlying mathematical concepts, see [Optimization](../concepts/optimization.md); for a practical example, see [Optimize an optical system](../howto%20guides/optimize_optical_system.md).

## Window layout and toolbar

The **System Optimization** modal is organized into a top action bar and three workspace panels:

`Scope selector`
: Filters and activates variables and operands by subsystem: choose **Entire Optical Setup** to optimize across the whole graph, or pick a specific [group](./nodes/node_group.md) to enable only the parameters and detectors inside that group.

`Rule Assistants`
: Batch-populates box bounds around current parameter values for all listed variables (**Add Default Box Bounds (±20%)** or **Add Wide Box Bounds (±50%)**).

`Run Optimization` / `Abort`
: Starts the solver in the background and streams iteration progress live. Clicking **Abort** stops the run after the current step and applies the best parameter vector found so far.

`Undo Optimization`
: Reverts all parameter changes applied by the last optimization run through the document's undo history.

`Pre-Flight Sanity Check`
: Validates bounds, coupling dependencies, and schema consistency whenever the configuration changes. Fatal issues (such as `Min ≥ Max`, negative distance bounds, or cyclic couplings) block starting until resolved.

Closing the window automatically persists the current optimization configuration (`OptimizationConfig`) in the `.opm` document.

## Tuned Parameters

The left panel lists all variables included in the optimization problem, grouped by their parent node group. Each row can be toggled active or inactive via its checkbox without removing it from the table.

### Controllable parameter types

| Parameter type | What it controls | Solver representation & units |
|---|---|---|
| **Surface curvature** | Spherical `front radius of curvature` or `rear radius of curvature` on lenses, cylindric lenses, or mirrors | Curvature $c = 1/R$ in $\text{m}^{-1}$ ($c = 0$ for flat surfaces). UI bounds are entered as radii $R$ in length units (`mm`, `m`). |
| **Connection distance** | Optical axis propagation distance on an edge between two ports | Length in $\text{m}$ (must be $\ge 0$). |
| **Node property** | Scalar properties such as `center thickness`, `focal length`, or `wedge` angle | SI base units (`m` for lengths, `rad` for angles; displayed in `mm` or `°` in the GUI). Read-only properties are excluded. |
| **Local alignment** | Per-node `Decenter X`, `Decenter Y`, `Decenter Z` and `Tilt Pitch`, `Tilt Yaw`, `Tilt Roll` | Translations in $\text{m}$ (displayed in `mm`), rotations in $\text{rad}$ (displayed in `°`). Available on all nodes except [reference nodes](./nodes/reference_node.md). |

### Parameter couplings (`+ Link`)

Couplings derive a dependent parameter from one or more independent free variables. A coupled row cannot be enabled as a free variable at the same time; clicking its badge removes the coupling.

| Rule | Formula | Typical use |
|---|---|---|
| **Opposite** | $\text{target} = -\text{source}$ | Equiconvex or equiconcave lenses ($R_2 = -R_1$). |
| **Identical** | $\text{target} = \text{source}$ | Symmetric air spacings or identical lenses in a 4f relay. |
| **Affine** | $\text{target} = \text{factor} \cdot \text{source} + \text{offset}$ | Scaled spacings or fixed ratio adjustments. |
| **TotalLengthLock** | $\text{target} = L_{\text{total}} - \sum d_i$ | Keeping total track length constant while shifting an intermediate lens (`API` / `.opm` configuration). |

Cascaded couplings (where one coupled parameter drives another) are resolved automatically; cyclic dependencies are rejected by the pre-flight check.

## Merit Operands

The center panel defines the weighted terms of the merit function $\Phi(\mathbf{x})$. Each row has an enable checkbox, a comparison mode button, a **Target/Limit** value, and a dimensionless **Weight** $w_i$.

### Operand categories

`Observable Metrics`
: Any scalar metric exposed by a detector for a configured [analyzer](./analyzers.md) (e.g., `rms beam radius`, `geo beam radius`, `centroid x/y`, `Wavefront PtV`, `Wavefront RMS`, `Peak Fluence`, `Energy`). Multiple analyzers can be combined in the same merit function.

`Min Edge Thickness`
: Enforces a minimum mechanical rim thickness $t_{\text{edge}} \ge t_{\min}$ on thick lenses (`Lens`, `CylindricLens`) to prevent self-intersecting surfaces. Default target: `1.0 mm`, default weight: `5.0`.

`Overall Track Length`
: Penalizes the sum of all connection distances in the model when it exceeds a maximum length limit $L_{\max}$. Default limit: `0.5 m`, default weight: `1.0`.

`Transmission & Loss`
: Penalizes ray clipping or vignetting at a detector when the number of arriving rays falls below `expected_rays`:
  $$C = w \left(\frac{N_{\text{expected}} - N_{\text{valid}}}{N_{\text{expected}}}\right)^2$$

### Comparison modes and normalization scales

For **Observable Metrics**, clicking the operator button cycles through three evaluation modes:

- **`=` (Equal):** penalizes any deviation $(v - t)^2$.
- **`≤` (Upper limit):** penalizes only excess values $\max(0, v - t)^2$.
- **`≥` (Lower limit):** penalizes only shortfalls $\max(0, t - v)^2$.

Each metric is divided by a physical normalization scale $s_i$ before squaring so terms with different units combine cleanly:

| Metric category | Default normalization scale $s_i$ |
|---|---|
| Wavefront metrics (`wavefront`, `ptv`, `p-v`) | `100 nm` ($10^{-7}\ \text{m}$) |
| Beam size metrics (`spot`, `radius`, `waist`) | `1 µm` ($10^{-6}\ \text{m}$) |
| Macroscopic lengths & thicknesses | `1 mm` ($10^{-3}\ \text{m}$) |
| Angles & energies | `1 mrad` / `1 mJ` ($10^{-3}$) |
| Fluence | `1 J/cm²` ($10^{4}\ \text{J/m}^2$) |
| Times | `1 ps` ($10^{-12}\ \text{s}$) |
| Dimensionless quantities | `1.0` |

## Solver & Progress

The right panel selects the numerical solver, configures its hyperparameters, and displays live diagnostics (`Step`, current `Merit Φ`, `Stagnant Steps`, and relative `Improvement`).

### Damped Least Squares (Levenberg–Marquardt)

A local trust-region solver using parallel central finite differences for the Jacobian matrix and Marquardt–Nielsen adaptive damping:

- **Default `Max Iterations`:** `50` (internal `initial_damping` = $10^{-3}$, `gradient_tolerance` = $10^{-7}$).
- Columns of the Jacobian are normalized by each variable's bound span so parameters with different units (such as curvatures in $\text{m}^{-1}$ and distances in $\text{m}$) are scaled evenly.
- When an equality operand targets `0` on a per-ray detector metric (such as `rms beam radius` or `wavefront rms`), DLS automatically expands the operand into individual ray residuals rather than a single scalar residual.

### Nelder–Mead (Simplex)

A derivative-free downhill simplex search operating on an $(N + 1)$-vertex simplex constructed from the initial parameter vector and box bounds:

- **Default `Max Iterations`:** `100` (internal standard-deviation convergence tolerance `sd_tolerance` = $10^{-6}$).
- Evaluates only scalar merit values $\Phi(\mathbf{x})$, making it resilient when finite differences are noisy or when rays clip discretely at apertures.

### Simulated Annealing

A stochastic global optimizer implementing Adaptive Simulated Annealing (Corana 1/5th acceptance rule) with per-parameter step-size adaptation:

- **Default `Max Iterations`:** `10000`
- **`Initial Temp (T₀)`:** `100.0` — initial Metropolis acceptance temperature; higher values allow larger uphill moves early in the search.
- **`Cooling Rate (α)`:** `0.995` — geometric cooling factor $T_{k+1} = \alpha \, T_k$ applied at each step (clamped to `[0.5, 0.999]` in the GUI).
- Every 20 proposals per variable, individual step sizes expand if the acceptance ratio exceeds $40\,\%$ and contract if it drops below $20\,\%$.
