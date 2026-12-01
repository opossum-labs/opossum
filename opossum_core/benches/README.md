# Benchmarks of `opossum_core`

These benches find where `opossum_core` spends its time. They measure the same light on three levels, from a
whole analysis down to single ray operations, so a number on one level can be compared with the numbers below it.

| Level | Bench | Group | Measures | Throughput |
|---|---|---|---|---|
| Whole analysis | `analysis_bench` | `ray trace to detector by rays` | `OpmDocument::analyze` of a source and a fluence detector | rays/s |
| | | `ray trace through lens and mirror by rays` | the same with a lens and a folding mirror in between | rays/s |
| Stages | `fluence_estimator` | `ray tubes by rays` | the triangulation a source does for every bundle (`RayMesh::new`) | rays/s |
| | | `fluence map by rays` | the 101 × 101 map a fluence detector draws, per estimator | rays/s |
| | | `fluence map by grid` | that map on 31², 101² and 301² points, of 16000 rays | points/s |
| Single operations | `ray_bench` | – | `propagate`, `refract_paraxial`, `refract_at`, `diffract_at` of one ray | – |
| | `surface_benches` | – | `intersect` of one ray with a plane, sphere, cylinder and parabola | – |

The benches with a number of rays share the source in [`common/mod.rs`](common/mod.rs): 1000 to 64000 Sobol rays
over 15 mm × 15 mm with a Gaussian energy profile.

Not covered yet: the ghost-focus analysis, which draws a 101 × 101 fluence map on the surfaces it passes for every
bundle.

## Setup

- Install samply: `cargo install --locked samply`.
- On Windows, samply records through `xperf`, which comes with the
  [Windows Performance Toolkit](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/). Without it, samply
  stops with "Could not find an xperf installation". Install the toolkit from the
  [Windows ADK](https://go.microsoft.com/fwlink/?linkid=2243390), unchecking everything but
  **Windows Performance Toolkit**. If samply still does not find `xperf`, add the toolkit's folder (by default
  `C:\Program Files (x86)\Windows Kits\10\Windows Performance Toolkit`) to `PATH`. Record from a terminal run as
  administrator.
- On Linux, samply may ask to lower `kernel.perf_event_paranoid`; follow its message.
- Bench executables inherit `strip = true` from the release profile, so a profiler sees no function names. Build
  them with symbols while profiling:
  - PowerShell: `$env:CARGO_PROFILE_BENCH_DEBUG="true"; $env:CARGO_PROFILE_BENCH_STRIP="false"`
  - bash: `export CARGO_PROFILE_BENCH_DEBUG=true CARGO_PROFILE_BENCH_STRIP=false`

  A change of these settings rebuilds everything, so keep them set for the whole session.

## Workflow

### 1. Measure the whole analysis

```sh
cargo bench -p opossum_core --bench analysis_bench
```

Look at how the throughput changes with the number of rays (see [Reading the results](#reading-the-results)).

### 2. Profile the whole analysis

```sh
cargo bench -p opossum_core --bench analysis_bench --no-run   # prints the path of the executable
samply record <executable> --bench --profile-time 10 "ray trace to detector by rays/64000"
```

`--profile-time` runs only the loop of that one bench for 10 s, without any analysis, so the profile holds little
else. samply keeps the profile in `%LOCALAPPDATA%\samply\profiles\` on Windows (`~/.local/share/samply/profiles/`
elsewhere) and opens it in the Firefox Profiler:

- **Call Tree** with **Invert call stack**: the functions with the most time of their own, the hot spots.
- **Flame Graph**: the width of a bar is its share of the time.
- Allocation, `memcpy`, `clone` or `drop` high up point to memory traffic, not to the math.
- On Windows and macOS samply also records the time a thread waits. A thread waiting for parallel workers (KDE
  runs on rayon) shows that wait; the work is in the worker threads.

### 3. Compare with the stages

```sh
cargo bench -p opossum_core --bench fluence_estimator
```

Add up the stages for the same number of rays: `ray tubes by rays` and `fluence map by rays/Voronoi` (a fluence
detector draws a Voronoi map unless told otherwise). If the whole analysis takes about as long, the slower stage is
the one to work on. If it takes much longer, the time goes between the stages (building and placing the source,
tracing, recording the hits, copying the light), and only the profile of step 2 shows where.

### 4. Zoom in

Profile the stage the same way, e.g. `"fluence map by rays/Voronoi/64000"`. Profile a small number of rays as well
(`/1000`): the function whose share grows with the rays is the one that scales badly. For refraction and
intersection, `ray_bench` and `surface_benches` give the cost of a single operation.

### 5. Optimize and prove it

```sh
cargo bench -p opossum_core --bench <bench> -- --save-baseline before
# change the code
cargo bench -p opossum_core --bench <bench> -- --baseline before
cargo test -p opossum_core
```

Only this comparison tells whether a change helped; a profile is no measurement. Then repeat step 1: a function
that took 5 % of the time and now runs twice as fast saves 2.5 % of the whole.

## Reading the results

In the terminal, each bench prints:

- `time: [low estimate high]`: the 95 % confidence interval; the middle value counts.
- `thrpt`: the throughput, elements per second (see the table above).
- `change`: on later runs, the change against the last run or the given baseline.

The HTML reports are in `target/criterion/report/index.html`, one per group in
`target/criterion/<group>/report/index.html`. A group's `lines_throughput.svg` shows the throughput over the number
of rays or points, and its shape tells the kind of bottleneck:

| Throughput as the number grows | Meaning | Look for |
|---|---|---|
| stays flat | linear: a fixed cost per element | the inner loop: math, allocations or clones per ray |
| falls | worse than linear | searches over all rays, triangulation, neighbor lookups |
| rises | fixed costs dominate the small sizes | setup, allocating grids, bounding boxes |
| drops at one size | the data no longer fits the cache | the size of the data per ray |

## Running a part

```sh
cargo bench -p opossum_core --bench fluence_estimator -- "by rays"   # only the groups matching the filter
cargo test -p opossum_core --bench fluence_estimator                 # every bench once, to check it still runs
```

`fluence_estimator` takes several minutes, most of them for KDE maps of many rays or on many points.

## Profiling the CLI

The benches leave out reading the model and writing the reports. To see those as well, profile the CLI built with
symbols (`.exe` on Windows):

```sh
cargo build --profile profiling -p opossum_cli
samply record target/profiling/opossum_cli -f <model>.opm -r <report directory> -s false
```

In the Call Tree, right-click `OpmDocument::analyze` and choose **Focus on subtree only** to set the report writing
aside.
