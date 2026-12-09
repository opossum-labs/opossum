# Introduction

![OPOSSUM icon](../images/Logo_text.svg)

## What is OPOSSUM?

OPOSSUM is a framework for simulating **laser-optical systems** — from a two-lens
telescope on a bench to a high-energy laser facility with hundreds of components.

Its guiding idea is **holistic design**. Instead of looking at one optic or one
effect at a time, you describe the *entire* system as a single model: every light
source, every component, down to the parameters that matter — surface curvatures,
glass materials, coatings. You then let OPOSSUM's **analyzers** examine that one
model in different ways: trace the energy flow, ray-trace the beam, hunt for ghost
foci, and so on. You **build the system once and analyze it as often as you like**,
without rebuilding it for every kind of question.

> OPOSSUM is young and under active development. Please feel free to use it — we
> would be glad if you did. If you hit a bug, miss a feature, or think something
> should work differently, we welcome your
> [issues on GitHub](https://github.com/opossum-labs/opossum/issues).

## Who is it for?

OPOSSUM is meant for the people who design, build and run laser systems: laser engineers,
researchers and the operators of laser facilities, whether the system is a large facility or a
smaller setup on its own or within a larger installation. It aims to be usable without expertise in
simulation software, so that newcomers to laser system modeling can work with it as well as
experienced engineers and scientists.

## Why holistic laser simulation?

Modern laser systems keep growing in scale and complexity, and the experiments
they drive demand ever more precise laser parameters. Meeting those demands means
**tightly tolerancing the whole system**.

The hard part is usually not knowing *what* the experiment needs — the required
output energy, pulse shape, spectrum, and focal spot are often well defined. The
hard part is working out *how* to get there. Which chain of components, with which
parameters, actually delivers those numbers at the end? That question is rarely
obvious and almost never trivial.

It is made harder by the fact that, in a real system, parameters **couple**. A
pulse stretcher, for example, does not only change the effective pulse duration;
it can also imprint spatio-temporal couplings that reshape the spatio-angular
distribution in the focal plane. Push on one parameter and another one moves. More
often than not you cannot optimize parameters independently — you have to find a
compromise, and to find it you have to see the whole picture at once.

That is what holistic simulation is for: carrying every small aberration through
the entire system and describing how the subsystems couple, so that the final
laser parameters you predict are realistic rather than the idealized output of one
isolated stage.

## Why another simulation tool?

There is no shortage of excellent software for modeling optical phenomena — so why
build another one? The answer lies in the gaps the existing tools leave:

- **Single-aspect tools.** Many do one thing extremely well — geometric ray
  tracing, wavefront propagation, non-linear material effects, parasitic lasing,
  straylight — but only that one thing.
- **Thesis-ware.** A lot of code is written during a master's or PhD project and
  quietly abandoned afterwards, once no successor needs it. What remains is often a
  collection of scripts: powerful and highly customizable, perhaps, but hard to
  use, hard to understand, and rarely documented or maintained.
- **Closed source.** Some tools are commercial black boxes. You cannot see what
  happens behind the curtain, and you usually cannot couple them to other codes to
  build a broader picture of a setup.
- **One model per tool.** Because of all this, modeling the full system means
  rebuilding it in each tool and writing the interfaces between them yourself —
  tedious, error-prone, and painful to keep in sync whenever the setup changes.
- **Built for lens design, not lasers.** Most high-end optics software is tailored
  to classical lens and objective design, which is not quite the same problem as a
  large laser system.
- **The comprehensive codes are out of reach.** The tools that *can* model
  everything — such as the in-house codes at the National Ignition Facility or the
  Laser Mégajoule — are not available in the public domain, neither to use nor even
  to read.

OPOSSUM is an attempt to unify all of this in one place. That is a great deal to
take on, and likely the work of decades — but someone has to start.

## What we envision

OPOSSUM is built around a few commitments:

- **Holistic modeling** — describe and analyze the complete system, with all its
  coupled effects, in one place.
- **Open source** — accessible to everyone, with nothing hidden behind a curtain.
- **Documented and maintained** — so it does not become yet another abandoned
  script collection.
- **Design decoupled from analysis** — set a system up once, then analyze it in
  many different ways without redefining it.
- **A community** — users who put the tool to work, tell us what helps and what
  does not, contribute code, and share their own models.

The Concepts part of this handbook starts with
[Modeling optical systems](../concepts/optical_graph.md), which shows how OPOSSUM
turns a real optical setup into a model it can analyze.
