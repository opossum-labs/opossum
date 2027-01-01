# Beam splitter

![Beam splitter icon](../images/icons/node_beamsplitter.svg)

An ideal beam splitter: a thin splitting surface in the plane of the node, without thickness or
material. It splits the light of each of its two inputs onto its two outputs, and so can also combine
two beams. The coating of its `surface` sets the split.

## Analysis

Energy
: The spectrum arriving at each input is split by the `Separator` of the `surface`: the transmitted
  part leaves through the output of the same number (`input_1` → `out1_trans1_refl2`), the reflected
  part through the other one (`input_1` → `out2_trans2_refl1`). The `optic shape` does not cut the
  light.

Ray tracing
: Rays within the `optic shape` are split at the surface: the transmitted part keeps its direction,
  the reflected part is mirrored about the surface. An untilted beam splitter therefore reflects the
  light straight back; turned by 45° about its y axis (`Yaw` in the `Alignment` section), it deflects
  the reflected light by 90°. A ray outside the `optic shape` follows the analyzer's missed surface
  strategy: with `Ignore` it passes on as transmitted light, with `Stop` it is lost.

Ghost focus
: As in ray tracing, but a ray outside the `optic shape` always passes on as transmitted light. The
  light arriving at the surface is checked against its LIDT.

## Positioning

The beam splitter is placed by the optical axis arriving at `input_1`, or at `input_2` if only that
input carries one. The axis of each input is split onto both outputs, so that the nodes behind both
outputs are placed, whatever the coating: even an output the coating sends no light to gets the axis.

The axis arriving at `input_2` has to come from the direction in which its transmitted light leaves
`out2_trans2_refl1`: the mirror image, on the splitting surface, of the axis of `input_1`. For an
untilted beam splitter, it arrives from the opposite side, against the axis of `input_1`.

If both inputs carry an axis, the beam splitter is placed by `input_1`, and the axis of `input_2` is
checked against that placement. Where the two disagree, a warning names `input_2` and the position
and direction its source would need. Both axes are passed on, that of `input_1` first, which places
the nodes behind the outputs, and that of `input_2` after it, so that its arm is drawn on in the 3D
view (see [Positioning → Beam Combiners and Parallel Paths](../positioning.md#beam-combiners-and-parallel-paths)).

## Ports

`input_1`
: First input. What the surface transmits of it leaves `out1_trans1_refl2`, what it reflects leaves
  `out2_trans2_refl1`.

`input_2`
: Second input. What the surface transmits of it leaves `out2_trans2_refl1`, what it reflects leaves
  `out1_trans1_refl2`.

`out1_trans1_refl2`
: The light `input_1` transmits and `input_2` reflects.

`out2_trans2_refl1`
: The light `input_2` transmits and `input_1` reflects.

## Properties

`optic shape`
: The extent of the splitting surface, a circle of 12.5 mm radius by default; `Open` and a bore are
  refused. Only rays within it are split (see [Optic shape](../nodes.md#optic-shape)). A mirror with
  a hole for part of the beam to pass is a [bored mirror](bored_mirror.md).

`surface`
: Coating and laser induced damage threshold of the splitting surface (see
  [Surfaces](../nodes.md#surfaces)), with an infinite LIDT by default. A splitting surface takes only
  a `Separator`, by default a `Fixed Ratio` that transmits 50 %. A `Separator` transmits by its
  setting and reflects the rest, whatever the angle of incidence:
  - `Fixed Ratio`: one transmission between 0 and 1 for all wavelengths. With 1, both inputs are
    fully transmitted (`input_1` → `out1_trans1_refl2`, `input_2` → `out2_trans2_refl1`); with 0,
    both are fully reflected.
  - `Spectral filter`: a transmission that depends on the wavelength: a band filter (band pass or
    notch), an edge filter (long pass or short pass), or one read from a file. Its range has to cover
    all light that is split, or the analysis stops with an error (see
    [Ideal filter](ideal_filter.md#filter-type-builder)).
