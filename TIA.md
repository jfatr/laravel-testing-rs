# Test impact analysis: `cargo laravel-test tia`

Test impact analysis for Laravel for Rust (`laravel-rust`) suites: given the changes in your
working tree, run only the tests whose covered code changed. It is the Rust counterpart of
Pest's `--tia`, and works for any libtest-compatible test binary: unit tests, integration
tests and browser tests from `laravel-browser-rs`.

```bash
cargo laravel-test tia record                 # on the base branch (CI): writes the map for HEAD
cargo laravel-test tia run                    # locally: runs the tests affected since the map
cargo laravel-test tia run --base origin/0.x  # start looking for a map at the merge base
cargo laravel-test tia explain src/http/router.rs:120
cargo laravel-test tia explain "laravel-rust::http routing::matches_wildcards"
```

## How it works

`record` builds the workspace tests with `-C instrument-coverage`, applied only to workspace
crates through `RUSTC_WORKSPACE_WRAPPER` (dependencies are not instrumented). It lists every
test binary, runs each test in its own process with its own `LLVM_PROFILE_FILE` (as nextest
runs them), and reads which functions each test executed with `llvm-profdata show --covered`.
One `llvm-cov export` per binary gives the lines of every function. It also reads rustc's
dep-info (`.d`) files to learn the non-Rust inputs of each crate (`include_str!`,
`include_bytes!`, SQL, templates). The map is JSON, stored as `<map-dir>/<commit>.json`.

`run` finds the newest map recorded for HEAD or one of its ancestors and diffs the working
tree (staged, unstaged and untracked files) against that map's commit, so a map older than
the base is still safe: whatever changed since it was recorded is in the diff. Then:

| Change | Selected |
| --- | --- |
| A line inside a function (Rust, or JavaScript a browser test ran) | the tests that executed the innermost function around it; on the first or last line of a nested function or closure, also those of every function around it |
| A line of a Rust file outside every function (`const`, `static`, `macro_rules!`, attributes, `use`, struct fields): its value can be inlined or expanded elsewhere | every test binary that links the crate it is compiled into (coverage cannot see a value compiled into another crate), or the whole test binary it belongs to |
| A line of a JavaScript file outside every function the browser ran | every test that executed code in that file |
| Only blank lines or `//` comments, in a Rust file (in JavaScript every change counts) | nothing |
| A Rust file the map has no functions for (types-only modules) | every test binary that links the crate it belongs to, or the whole test binary it is compiled into |
| A new Rust file | every binary that links its package |
| A Rust file no recorded target compiled (feature-gated, unused) | nothing; record with the features the suite runs with |
| A file of a proc-macro crate | every binary that links that crate, on top of the line rules: the expansion changes wherever the macro is used |
| A dep-info input (`include_str!` file, …) | every test binary that links that crate, or the whole binary |
| A non-Rust file under a package's `tests/` directory that no `inputs` entry matches | that package's integration test binaries |
| `Cargo.lock`, any `Cargo.toml`, `build.rs`, `rust-toolchain*`, `.cargo/config*` | the full suite |
| No map for this history, or the map's commit is not in the clone | the full suite |

Tests with no recorded run (added since the map, or ignored when it was recorded) and tests
that failed while recording always run; `--no-list` skips listing the current tests, so it
cannot see the new ones. `--granularity file` selects by file instead of by function, like Pest.

The selection runs with `cargo nextest run -E '<filterset>'` when nextest is installed, and
otherwise runs the selected libtest binaries directly with `--exact`. Arguments after `--` go
to the runner; `--cargo-arg` goes to the build (features, `-p`).

## Configuration

Files read at run time (fixtures opened with `std::fs`, a frontend driven by browser tests)
are invisible to coverage and dep-info. Declare them in the workspace manifest, or in a
`laravel-tia.toml` at the workspace root with the same keys (it takes precedence, and editing it
does not force a full run the way editing `Cargo.toml` does), or in the file `LARAVEL_TIA_CONFIG`
names:

```toml
[workspace.metadata.laravel-tia]   # or [package.metadata.laravel-tia]
full-run = ["database/migrations/**"]
ignore = ["docs/**", "*.md"]

[[workspace.metadata.laravel-tia.inputs]]
paths = ["tests/fixtures/next-app/**"]
binaries = ["laravel-browser-rs::next"]

[[workspace.metadata.laravel-tia.inputs]]   # tests that read sources at run time
paths = ["crates/*/src/**/*.rs"]
binaries = ["laravel-rust::core"]
tests = ["workspace_layout::*"]
```

`serial = ["laravel-browser-rs::*"]` records those binaries one test at a time: use it when tests
share a listener across processes (the browser bridge's `SO_REUSEPORT` port), so code one test
triggers can run in another test's process. Application code served by `serve_for_test` runs in
the test's own process and needs nothing.

`binaries` and `tests` are globs over nextest binary ids and test names; leave `tests` out to
run the matched binaries whole, and `binaries` out to match every binary. `fallback = true`
applies the entry only to files the map has no functions for, so a frontend file the browser
tests executed is selected by its lines and the rest (styles, config, files no test loaded)
falls back to the entry.

## JavaScript in browser tests

When `laravel-browser-rs` sees `LARAVEL_TIA_JS_COVERAGE_DIR`, every page it opens records V8
precise coverage through Playwright, and on teardown writes the scripts it ran with their
source maps. If the page exposes Istanbul counters (`window.__coverage__`, from an
instrumented build), it writes those too. `record` sets that variable for each test, maps the
V8 functions back to the original files through the source maps (Next's webpack and Turbopack
paths included), keeps the files `git ls-files` tracks, and adds them to the map as functions
with line spans: a change inside a component or a helper selects the browser tests that ran it.
When the browser could not save part of a test's coverage (a source map it could not fetch, a
teardown that timed out, a file it could not write), it leaves an `incomplete-*.json` marker;
`record` lists those tests and the map makes them run on every change to a non-Rust file, so a
gap never hides a test.

```toml
serial = ["laravel-browser-rs::*"]

[[inputs]]
paths = ["frontend/**"]
binaries = ["laravel-browser-rs::*"]
fallback = true
```

## CI

Record on every push to the base branch and publish `<map-dir>/<commit>.json` as an artifact
keyed by the commit; locally, download it into `target/laravel-tia/maps/` (or point
`--map-dir` / `LARAVEL_TIA_MAP_DIR` at it). `record` refuses a dirty tree unless
`--allow-dirty`.

## Requirements

`llvm-profdata` and `llvm-cov` of the same LLVM major version as rustc: the `llvm-tools`
rustup component, Homebrew's `llvm@<major>`, or `LLVM_PROFDATA` / `LLVM_COV`.

## Limits

- Code that runs at compile time (`const fn` in consts, proc macros, build scripts) is not
  seen by coverage; build scripts force a full run, proc-macro crates run every binary that
  links them.
- Tests that read files at run time (lint-style tests over the sources, fixtures) need an
  `inputs` entry; otherwise a change to those files does not select them.
- A subprocess that clears its environment writes its profile outside the per-test directory;
  `record` lists the profiles that appeared during the recording and leaves them in place;
  that coverage is not attributed, and untracked `.profraw` files never count as changes.
- Record with the features and packages the suite runs with (`record -- --workspace
  --all-features`): a file no recorded target compiled selects nothing. `run` reuses the map's
  cargo arguments unless `--cargo-arg` is given.
- Doctests are not mapped; run `cargo test --doc` separately.
- Only libtest-compatible harnesses can be split per test; a binary that cannot `--list` is
  recorded and run whole.
- Runtime dependencies outside the workspace (a database schema, environment variables)
  are not tracked.
- JavaScript coverage only sees code that ran in the browser: server components, API routes
  and middleware of a Next app run in Node and fall back to the `inputs` entry. A full reload
  resets Istanbul counters; V8 coverage keeps them across navigations of one page.

## Plan before provisioning test servers

`cargo laravel-test tia run --plan-json --cargo-arg --test --cargo-arg parity` builds
and lists the current suite, then prints a version 1 JSON object on stdout.
Diagnostics go to stderr. The plan does not start the test runner, but it
lists each test binary by running it with `--list --format terse` and then with
`--list --format terse --ignored`. A libtest binary only prints its tests there;
a `harness = false` target whose `main` ignores its arguments runs its whole
suite, up to twice (the second listing runs only after the first succeeds). Each entry in `targets` is keyed by binary ID and includes
`listed`, `selected` and `all`. A binary whose listing exits with an error is
listed as `["*"]` and is planned either whole (`all`) or not at all; one that
exits successfully without printing any `name: test` line is listed as `[]`. A missing
coverage map requests all tests and sets `full_reason`. Consumers should check
the binary ID and inventory before filtering. An empty selection means no
impact only for a known binary with a matching inventory.

The plan also reports Cargo build time in seconds (`build_s`) and the local
`executable` path for each built test target. Consumers can reuse this binary
immediately after validating its inventory. Paths are specific to this build
and machine. Do not execute paths from saved or externally supplied plans.
