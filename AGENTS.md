# AGENTS.md

Project guidelines for coding agents working in the **OPOSSUM** repository.

## Language Policy

- **English only**: All repository content must be written exclusively in English. This applies to:
  - Code comments and doc comments
  - Documentation (`README.md`, `doc/book/src/` handbook, changelogs, etc.)
  - User-facing UI strings (buttons, menus, labels, tooltips, dialogs, status messages)
  - Error messages and log messages
  - Test names, fixtures, and assertions
  - Commit messages

## Workspace Layout & Boundaries

OPOSSUM is a Cargo workspace (Rust Edition 2024):

- `opossum_core` — Core optical simulation library (graph model, optical nodes, analyzers, `.opm` document I/O and migrations).
- `opossum_core/opm_macros_lib` — Procedural macros for `opossum_core`.
- `opossum_reporter` — Report generation, HTML export, plotting, and Graphviz output.
- `opossum_scene` — Conversion of optical models to 3D glTF/GLB scenes.
- `opossum_optimization` — Numerical optimization engine for optical systems.
- `opossum_registry` — Material/coating asset registry and loader.
- `opossum_cli` — CLI runner for `.opm` models.
- `opossum_backend` — Actix-web REST API server (OpenAPI via `utoipa`, undo/redo history).
- `opossum_gui` — Dioxus desktop/web frontend communicating with `opossum_backend`.
- `dioxus_glb_viewer` — Standalone Dioxus/three.js 3D viewer component (must remain independent of `opossum_core`).
- `dioxus_uom_input` — Standalone Dioxus physical-unit input component (must remain independent of `opossum_core`).
- `schott_converter` — Utility crate for converting Schott glass catalogs.
- `xtask` — Workspace automation tasks.

### Architectural Boundaries & Excluded/Temporary Paths

- `optoscene` is an independent sibling workspace (`exclude = ["optoscene"]` in `Cargo.toml`); treat it as a separate project unless explicitly asked to modify it.
- **`opossum_core/playground/`** holds temporary scratch files only. Ignore it during codebase analysis and do not rely on or modify it unless explicitly instructed.
- Do not manually edit generated/output directories (`opm_examples/`, `doc/book/book/`, `target/`, `mutants.out/`) or treat them as sources of truth.

## Build, Test & CI Workflow

- During iteration, run focused checks first (e.g., `cargo test -p <crate>`).
- **Mandatory final check**: Always run `cargo xtask ci` after completing changes. It runs formatting checks, strict Clippy lints (`--pedantic`, etc.), and the test suite. Do not treat a task as finished while `cargo xtask ci` fails.
- Note that `.cargo/config.toml` sets `RUST_TEST_THREADS = "1"` so tests run serially by design.
- Useful workspace commands:
  - `cargo xtask ci` — Full CI check (fmt, strict clippy, tests).
  - `cargo xtask fixtures` — Regenerate `.opm` test fixtures in `opossum_core/files_for_testing/opm`.
  - `cargo xtask examples` — Regenerate example `.opm` files into `opm_examples/`.
  - `cargo doc --no-deps --features doc-images` — Build API docs (KaTeX header is injected automatically via `.cargo/config.toml`).

## Rust, Clippy & Domain Conventions

- **No casual lint suppression**: Fix Clippy pedantic warnings cleanly instead of adding `#[allow(clippy::...)]`. Only add narrowly scoped, justified allows when truly unavoidable.
- **Dioxus async safety** (enforced via `clippy.toml`): Never hold `generational_box::GenerationalRef`, `generational_box::GenerationalRefMut`, or `dioxus_signals::WriteSignal` across `.await` points.
- **Physical units (`uom`)**: Represent physical quantities with `uom` types and `opossum_core` unit macros (`millimeter!`, `nanometer!`, `degree!`, `joule!`, `percent!`, etc.) rather than raw `f64` values.
- **Error handling & safety**:
  - Use `OpmResult<T>` / `OpossumError` (or the crate's error type, e.g., `ReporterResult`).
  - Avoid `.unwrap()` and `.expect()` in production code (acceptable in tests).
  - Avoid `unsafe` code (`opossum_scene` enforces `#![forbid(unsafe_code)]`).
- **Documentation**: Document public APIs (`opossum_scene` sets `#![deny(missing_docs)]`; `opossum_cli` sets `#![warn(missing_docs)]`). Include `# Errors` sections on fallible public functions so Clippy pedantic passes cleanly.

## `.opm` File Format, Schema Stability & Migrations

- Serialized `OpmDocument` types are guarded by `opossum_core/tests/opm_schema_drift.rs` and `opossum_core/tests/opm_format_stability.rs`.
- Frozen schemas for previous versions under `opossum_core/files_for_testing/spec/v<N>/` must not be silently broken.
- When making intentional changes to the serialized `.opm` format:
  - Add or update document migrations under `opossum_core/src/opm_document/migration/`.
  - Update the current version's schema file when appropriate (`UPDATE_SCHEMA=1 cargo test -p opossum_core --test opm_schema_drift`).
  - Regenerate fixtures/examples with `cargo xtask fixtures` and `cargo xtask examples` as needed.

## Testing, Handbook & Git Conventions

- **Tests**: Add or update unit/integration tests for every bug fix and new feature. Never weaken or remove existing assertions just to make CI pass.
- **Handbook**: For user-facing feature or UI changes, check whether the mdBook handbook in `doc/book/src/` should be updated.
- **Commits**: Use English **Conventional Commits** (`feat`, `fix`, `refactor`, `test`, `doc`, `perf`, `style`, `chore`, `ci`, with optional scope such as `feat(core): ...` or `fix(gui): ...`). `cliff.toml` (`git-cliff`) filters out non-conventional commits when generating `CHANGELOG.md`.
