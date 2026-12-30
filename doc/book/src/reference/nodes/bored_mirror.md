# Bored mirror

![Bored mirror icon](../images/icons/node_bored_mirror.svg)

A mirror with a bore through it, such as a scraper mirror: a glass plate whose front face is
mirrored, with one bore through the plate. The mirror reflects the light on its front face, while the
light in the bore passes the plate untouched. It therefore splits a beam in two, as a
[beam splitter](beam_splitter.md) does. It is the only component that takes a bore (see
[Optic shape](../nodes.md#optic-shape)).

## Analysis

Energy
: An energy analysis knows no geometry, so it cannot tell the light in the bore from the light on the
  mirror: it stops with an error naming the node when light reaches a bored mirror. OPOSSUM warns about
  it in the log before the analysis runs. Use a ray tracing analysis instead.

Ray tracing
: A ray arriving at `mirror` meets the mirrored front face:
  - **On the mirror** it is reflected according to the coating of the `front surface`, fully by
    default, and leaves through `in_front`. The part the coating lets through enters the glass. Light
    inside the glass is not traced yet: it is lost, and the log warns about it.
  - **In the bore** it passes the plate untouched and leaves through `behind`. It has to leave the
    bore at the rear face as well: a ray that runs into the wall of the bore on its way, for example
    because the bore is tilted against it, is lost, and the log warns about it.
  - **Beside the edge** it follows the analyzer's missed surface strategy: with `Ignore` it passes on
    as transmitted light, with `Stop` it is lost.

  A ray arriving at `through_bore` meets the rear face from behind. In the bore it passes the plate
  the same way and leaves through `in_front`, together with what the mirror reflects of `mirror`. On
  the rear face it enters the glass and is lost with a warning, except for the part the coating of
  the `rear surface` reflects, which leaves through `behind`. The mirror never reflects it.

Ghost focus
: As in ray tracing, but a ray beside the edge always passes on. The light arriving at each face is
  checked against its LIDT.

## Positioning

The bored mirror is placed by the optical axis arriving at `mirror`, or at `through_bore` if only that
input carries one, and the axis is split onto both outputs. An untilted bored mirror reflects the
light straight back; turned by 45° about its y axis (`Yaw` in the `Alignment` section), it deflects
the reflected light by 90°.

**The axis sees only the edge.** The axis is reflected at the front face as if there were no bore,
even where it runs through the bore. A bore on the axis, as on a scraper mirror that lets the center
of the beam pass, is placed without an error.

**Behind the plate, the axis runs through the bore.** The transmitted axis starts anew at the center
of the bore on the face it enters through, runs parallel to the arriving axis through the plate, and
the nodes connected to `behind` are placed from where it leaves the rear face. A bore beside the axis
therefore shifts the transmitted branch sideways onto the light the bore lets pass. The 3D view draws
no line from the point where the arriving axis meets the mirror to the bore.

**Placed through the bore, the axis comes from behind.** Light at `through_bore` only passes the
bore, so a mirror placed by it gets the optical axis from behind, along the axis of the bore, through
the center of the bore on the rear face. A source set to `Automatic` in front of `through_bore` is
placed behind the bore, aimed along it.

**A tilted mirror wants a tilted bore.** An untilted bore runs along the axis of the mirror, so on a
tilted mirror the light along the arriving beam partly runs into its wall. Tilt the bore along the
arriving beam with its `Tilt direction` and `Tilt angle` (see [Optic shape](../nodes.md#optic-shape)):
on a mirror turned by 45° about its y axis, a bore tilted by 45° with a `Tilt direction` of 180°
(towards −x) runs along the arriving beam. For light from behind through `through_bore` to join the
reflected beam, tilt the bore along the reflected beam instead.

## Ports

`mirror`
: Input at the mirrored front face.

`through_bore`
: Input at the rear face, for light from behind that passes the bore.

`behind`
: Output behind the plate: the light `mirror` sends through the bore and the light the rear face
  reflects of `through_bore`.

`in_front`
: Output in front of the plate: the light the mirror reflects of `mirror` and the light
  `through_bore` sends through the bore.

## Properties

`radius of curvature`
: The radius of curvature of the mirrored front face: negative for a concave (focusing) mirror,
  positive for a convex (defocusing) one, `+infinity` or `-infinity` for a flat mirror, the default.
  It must not be zero, and the face must reach the edge of the `optic shape`.

`center thickness`
: Thickness of the plate on its axis, 6 mm by default. It must be positive and finite.

`material`
: The glass of the plate, by default a draft material "mirror substrate" with a constant refractive
  index of 1.5. Light inside the glass is not traced yet (see [Analysis](#analysis)).

`optic shape`
: The edge of the mirror and the bore through it, by default a circle of 12.5 mm radius with a
  centered circular bore of 2.5 mm radius. The bore can be shifted, turned and tilted, but not
  removed, and `Open` is refused. The bore has to lie within the edge on the front face and on the
  rear face (see [Optic shape](../nodes.md#optic-shape)).

`front surface`
: Coating and laser induced damage threshold of the mirror (see [Surfaces](../nodes.md#surfaces)): a
  fully reflecting coating (`ConstantR` of 100 %) and an infinite LIDT by default. A `Separator` is
  refused.

`rear surface`
: Coating and laser induced damage threshold of the rear face: an ideal antireflective coating
  (`IdealAR`) and an infinite LIDT by default. A `Separator` is refused.
