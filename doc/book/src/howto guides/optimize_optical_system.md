# Optimize an optical system

This guide shows how to design a **best-form lens** in the graphical user interface. Starting from a symmetric biconvex lens with standard parameters, OPOSSUM simultaneously adjusts both surface curvatures to focus a collimated beam onto a detector 200 mm behind the lens while minimizing spherical aberration.

## 1. Build the initial model

Create a new model on the canvas with three optical nodes and one analyzer (see [Tutorial](../tutorial/usage.md) for basic editing steps):

1. Add a **Source port**, a **Lens**, and a **Spot diagram**.
2. Connect them in order: `source port` → `lens` → `spot diagram`.
3. Set the connection distances to **50 mm** between the source port and the lens, and **200 mm** between the lens and the spot diagram.
4. Keep all lens properties at their defaults (`N-BK7` glass, front radius `500 mm`, rear radius `-500 mm`, center thickness `10 mm`, radius `12.5 mm`).
5. Add a **Ray tracing** analyzer via **Node** → **Add Analyzer** → **RayTracing** and leave its default source settings unchanged (a collimated beam of `5 mm` radius with 7 hexapolar rings at `1053 nm`).

With the initial $R_1 = 500\text{ mm}$ and $R_2 = -500\text{ mm}$ radii (focal length $f \approx 485\text{ mm}$), the beam is still far out of focus at the 200 mm detector plane.

## 2. Open the optimization window

From the top menu bar, choose **Optimize** → **System Optimization...**.

![Open System Optimization from the Optimize menu](../images/Optimization_1.png)

The **System Optimization** window opens with three columns:

- **Tuned Parameters** (left) — the variables the solver may adjust.
- **Merit Operands** (center) — the targets and constraints defining the merit function $\Phi$.
- **Solver & Progress** (right) — the optimization algorithm, iteration limit, and live convergence readout.

![Empty System Optimization window layout](../images/Optimization_2.png)

## 3. Add the lens curvatures as free variables

1. In the **Tuned Parameters** panel, click **+ Variable**.
2. In the **Add Tuning Variable** dialog, expand `lens` and click **+ Add** next to `front radius of curvature (curvature)`.
3. Repeat this step for `rear radius of curvature (curvature)`.

![Selecting both lens curvatures in the Add Tuning Variable dialog](../images/Optimization_3.png)

Because OPOSSUM parameterizes spherical faces internally by curvature $c = 1/R$, the table shows the current radius (`R = 500 mm`) together with its curvature (`c = 2.000 m⁻¹`). Next, set the search bounds in radius units so the front surface stays convex and the rear surface stays concave:

- For **front radius of curvature**: enter **Min** = `25 mm` and **Max** = `1000 mm` (or `1 m`).
- For **rear radius of curvature**: enter **Min** = `-1000 mm` (or `-1 m`) and **Max** = `-25 mm`.

![Configured lens curvature variables and box bounds](../images/Optimization_4.png)

## 4. Add the spot radius merit operand

1. In the **Merit Operands** panel, click **+ Operand**.
2. On the **Observable Metrics** tab, locate the **RayTracing** channel and `spot diagram`, then click **+ Add** next to `rms beam radius`.

![Adding rms beam radius from the SpotDiagram detector](../images/Optimization_5.png)

3. In the **Merit Operands** table, keep the default comparison mode `=`, **Target/Limit** `0 m`, and **Weight** `1`.

## 5. Run Damped Least Squares optimization

1. In the **Solver & Progress** panel on the right, make sure **Optimizer Engine** is set to **Damped Least Squares (Levenberg-Marquardt)** with **Max Iterations** set to `50`.
2. Click **Run Optimization** in the top toolbar.

Within a few iterations, DLS converges to a best-form meniscus/biconvex solution ($R_1 \approx 120\text{ mm}$, $R_2 \approx -753\text{ mm}$) that places the focus at 200 mm while minimizing third-order spherical aberration.

![Completed DLS optimization run showing reduced merit value and best-form radii](../images/Optimization_6.png)

## 6. Inspect, undo, or save

- Close the **System Optimization** window and click **Simulate** in the main toolbar to inspect the resulting spot diagram in the analysis report.
- To revert the model back to the initial symmetric lens, click **Undo Optimization** in the optimization window (or press `Ctrl + Z` in the main editor).
- Closing the optimization window saves the variables, bounds, operands, and solver settings inside the `.opm` file.

## In code

The same best-form lens optimization can be run directly in Rust using the `opossum_optimization` crate:

```rust
use opossum_core::{
    micrometer,
    opm_document::optimization::{
        BoxBounds, FreeVariable, MetricOperand, ObservableAddress, OperandMode,
        OptimizationAlgorithm, ParameterAddress,
    },
};
use opossum_optimization::OpticOptimizer;

let front_c = ParameterAddress::SurfaceCurvature {
    node_id: lens_id,
    property_name: "front radius of curvature".into(),
};
let rear_c = ParameterAddress::SurfaceCurvature {
    node_id: lens_id,
    property_name: "rear radius of curvature".into(),
};
let spot_rms = ObservableAddress {
    analyzer_id,
    node_id: spot_id,
    metric_name: "rms beam radius".into(),
};

let summary = OpticOptimizer::new(&mut doc)
    .add_variable(FreeVariable::new(front_c).with_bounds(BoxBounds::new(1.0, 40.0)?)?)?
    .add_variable(FreeVariable::new(rear_c).with_bounds(BoxBounds::new(-40.0, -1.0)?)?)?
    .add_operand(MetricOperand::for_spot_radius(
        spot_rms,
        micrometer!(0.0),
        OperandMode::Equal,
        1.0,
    ))
    .with_algorithm(OptimizationAlgorithm::dls().with_max_iterations(50))
    .optimize()?;
  ```
