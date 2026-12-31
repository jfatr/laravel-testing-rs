# Generated suite compile times

The measurements used PR #32 at `52e42ba40ef6a588314bb535489cfe71fdb4c521`. Its newer tip `befaef3ef5da42285ee5c5cb0de88e875628fd99` was merged after the paired measurements. It updates an OpenSSL test vector and adds a comment to the evaluator source. The benchmark ran on Debian 13.7 x86-64 on an AMD EPYC 9V74 cloud host with a four-CPU cgroup quota, a 16 GiB memory limit and a 32 GiB overlay filesystem. Cargo and the suite used four build jobs and four test workers. Stable rustc was 1.101.0 with LLVM 23.1.8. Its Linux linker command used `cc` and the toolchain's bundled LLD.

`bench-compile-fixture.sh` creates a synthetic application from the public Rust backend fixture and gives it 300 translated feature files with 30 cases each. There are 900 HTTP cases, 2,700 cases that check an empty table and write a row through a factory, and 5,400 value assertions. Each database case asserts its own initial state and its own row. The fixture also includes one browser case in a PHP checkout without the feature suite’s hooks. Its application crate is deliberately small.

Run `cargo build --locked --bin cargo-laravel-test` in the repository. From the fixture, run the resulting binary with `laravel-test suite translate tests/Feature` and `laravel-test suite contexts`. Use the same fixture path and lockfile across runs. Keep logs outside generated workspaces. Record wall time as well as the suite's compile and case durations.

| Command | Generated units and profiles | Local reuse |
| --- | --- | --- |
| `suite test` | One runtime rlib, one rlib per batch in a multi-batch group, and one executable per group. A lone batch can compile straight to an executable. Direct rustc uses O0 and no incremental compilation. The linker strips symbols, and batches in a link group share the executable by hard link where possible. | The batch cache keys compiler identity, source digest, flags and input artifacts. `suite test` defaults to `.laravel-test/cache` and `--cache` selects another directory. The build verifies its artifacts and the executable's case list. Use a single private cache for trusted checkouts of the project. |
| `suite rust` | The reference fixture has 450 Cargo units, including 39 generated test-group crates, the evaluator plus its build script, a jobs rlib, the application, the migrations rlib and one test executable. The evaluator, groups and final test use O0 and line tables. Jobs use O1 in one codegen unit with debug information off. The application and 364 registry compile units use O3. | Cargo incrementally builds the workspace and the path application. The evaluator, groups and harness default to 256 codegen units. Non-incremental dependencies default to 16. The generated migrations live apart from the tests so changing a test preserves the migration artifact. LLVM and Forge have separate local targets. |
| `suite browser` | One workspace per side, sharing a target directory. Each side compiles the browser support library and one test executable. The direct Rust-side graph has 521 Cargo units, including 460 registry compile units and 54 build-script runs. The PHP side uses a separate generated models crate and the Rust side uses the application and jobs crate. Application and generated models override O1 dependency defaults to O0 and disable debug information. Jobs use O1 with one codegen unit. | Cargo fingerprints the selected side, dependencies and browser-engine feature. The generated evaluator sources are included in the side's library. The stand-alone data relay used by `suite test` with `rust_data = true` has its own Cargo target, O1 for the binary, O2 for dependencies and O0 for generated models. |

`suite rust` keeps factory bodies, signatures and PHP function tables in the test executable. The evaluator declares their types and links the tables by symbol. This keeps edits to table contents off the evaluator's dependency graph. Each test group imports the evaluator. A group with a file left out can use separate crates for just the files in the invocation.

On the first LLVM build the evaluator's rlib occupied 122 MiB and its incremental state occupied 294 MiB. The jobs rlib contained one codegen object plus archive bookkeeping. Total LLVM incremental state was 811 MiB of the 2.8 GiB debug target after the initial build.

The dispatchers have different invalidation boundaries. In `suite test` a change to translated code invalidates its batch and the group binary that links it. PHP application code alone leaves that artifact key alone when the translation and inputs are unchanged. The optional Rust data relay tracks generated model and factory inputs through Cargo. In `suite browser` the evaluator and factory bodies belong to the side's library and a changed library relinks its harness. The Rust application is a dependency of the Rust-side build.

The incremental compiler invocation in `migration/unit-build.php` belongs to the standalone unit-batch compiler. The dispatcher that builds the ordinary `suite test` batches uses the artifact cache described above. For `suite rust`, PHP test helper tables can change in the harness alone, while the Rust helpers are source modules of the evaluator.

## Compiler observations

The repository pins Forge v0.3.0. It was also the latest stable release on the measurement date. The rolling nightly artifact was older than that release. Upstream `ad364bc3` is newer source and adds automatic seeding of secondary worktrees, a Linux leaf rebuild path for tests, compiler and object-emission changes, and optional test verdict caching. The stable release already supports manual worktree seeding.

Cranelift came from `nightly-2026-11-13`. A probe put an intentional panic inside `catch_unwind` and asserted that it returned an error. LLVM exited 0. Cranelift exited 101, including with `-Cpanic=unwind`. A translated suite uses this mechanism for assertion failures, skipped cases and teardown. Compiler-only probes can still measure Cranelift, and the panic result rules it out as an equivalent suite compiler on this setup.

| `suite rust`, pinned compiler | First compile | Repeat compile, median of 3 | Test binary, median of 3 |
| --- | ---: | ---: | ---: |
| LLVM | 526.1 s in the setup trial | 0.3 s | 30.20 s |
| Forge v0.3.0, direct backend | 229.5 s | 0.8 s | 36.19 s |

Each repeat passed all 9,000 cases. The LLVM setup trial compiled before the benchmark fixture's schema bug was fixed. Its first-run test results were excluded, and its compile included dependency resolution and a model-fit retry. The Forge build used the corrected schema and an already resolved lockfile. The two cold samples are indicative, and the repeat comparison uses the same successful fixture. Forge built the cold pilot faster. LLVM ran the cases faster on repeat.

Cranelift also compiled the branch's generated Rust workspace with `cargo test --test suite --no-run` and a separate target. The first build took 251.74 seconds, the median repeat took 0.34 seconds, and the target occupied 2.07 GiB. Those are compiler-only timings on the nightly frontend. The application cases were left unrun in this configuration because of the panic probe.

For the PHP-backed suite, use `suite build --jobs 4 --cache CACHE --output OUT tests/Feature` to isolate the build. Use a fresh cache for each cold sample and the same cache for its repeat. The fixture generated 20 batches and four linked binaries. The batch timer includes case-list verification. The full pipeline was timed with `suite test --jobs 4 --workers 4` using an already populated cache.

| Backend | Batch build cold, median of 3 | Batch build repeat, median of 3 | Full warm pipeline | Cache size |
| --- | ---: | ---: | ---: | ---: |
| LLVM 1.101.0 | 15.4 s | 2.0 s | 23.0 s | 42 MiB |
| Forge v0.3.0 | 7.7 s | 1.3 s | 22.1 s | 27 MiB |
| Cranelift | 7.9 s | 1.3 s | 29.9 s (exploratory) | 33 MiB |

All repeated builds reused all 20 batches and four binaries. All three pipelines passed the 9,000 positive cases. The panic probe exercised a separate negative path. Cranelift was injected through a dedicated `rustc` launcher with `-Zcodegen-backend=cranelift` and a separate batch cache. The launcher's `rustc -vV` output identifies the Rust release, so a separate cache is required when experimenting this way with two backends on the same rustc release.

## Small edits to the Rust suite

The baseline edit trials passed the same 9,000 cases. Cargo's fingerprint logs identified the inputs that changed.

| Edit | What Cargo rebuilt at baseline | Compile phase |
| --- | --- | ---: |
| Change one test assertion | One test group and the harness. A concurrent fixture schema refresh also rebuilt the migrations library in this sample. | 7.4 s |
| Change a Rust helper body | The evaluator, all 39 groups and the harness. | 15.2 s |
| Change a PHP factory definition | The evaluator, all 39 groups and the harness. | 15.6 s |
| Change the Rust application's implementation | The application, jobs, evaluator, all 39 groups and the harness. The model-fit step retried the evaluator once. | 26.5 s |

The branch moves the generated factory functions and their model table into the harness. The evaluator declares the matching typed Rust symbols and calls the same functions. Factory changes that alter generated types or typed adapters can still rebuild the evaluator.

For the comparison, both revisions used the same fixture path and lockfile, with separate warm target states. Three alternating pairs changed the factory's default password string and restored it on the next pair. The measured intervals exclude test execution. All six runs produced the same 9,000 passing case names.

| Factory edit | Base | Branch |
| --- | ---: | ---: |
| Compile phase, median of 3 | 19.8 s | 9.0 s |
| Samples | 21.6, 18.3, 19.8 s | 9.0, 8.3, 13.8 s |
| Crates rebuilt | 41 | 1 |
| Test execution, median of 3 | 34.10 s | 40.73 s |

This edit benefits compilation. Test execution was slower in the branch samples, with individual times between 31 and 42 seconds across the two revisions.

## LLVM batch archives

The group executable links without LTO. The branch omits LLVM bitcode from the LLVM batch libraries, using the same flag as the LLVM runtime library. Forge keeps its existing archive flags. The flag is part of the batch key and the partial run uses that same key when looking for a full run's archive.

The initial experiment added `-Cembed-bitcode=no` only for the LLVM batch rlibs through a compiler launcher. The production comparison then alternated base and branch binaries through three pairs of empty-cache builds, followed by a repeat in each cache. Every build verified the same 9,000-case inventory.

| Measurement | Base | Branch |
| --- | ---: | ---: |
| Batch build, median of 3 | 13.7 s | 9.7 s |
| Cached batch build, median of 3 | 1.5 s | 1.4 s |
| Cache size | 41.0 MiB | 32.5 MiB |

All repeats reused 20 batches and four binaries. The branch also passed all 9,000 cases in a complete cached pipeline.

`suite test` ages out unused entries after two weeks. Its local cache limit defaults to 20 GiB and can be set with `LARAVEL_TESTING_CACHE_MAX_SIZE`. The external Forge store is managed separately by Forge.

## Evaluator codegen units

Alternating three LLVM builds of the base profile and three with 32 evaluator codegen units gave the following results. Each build removed only the evaluator's Cargo artifacts with `cargo clean --package laravel-test-evaluator` and timed `cargo test --test suite --no-run --timings`. Registry units, the application and jobs were already built. The evaluator's dependents rebuilt and the test harness linked in each sample. Its Cargo timing includes codegen and the archive step.

| Measurement | Base, 256 units | Trial, 32 units |
| --- | ---: | ---: |
| Full rebuild with warm dependencies, median | 52.47 s | 52.03 s |
| Full rebuild samples | 61.67, 48.75, 52.47 s | 64.02, 44.64, 52.03 s |
| Evaluator alone, median | 44.49 s | 44.04 s |
| Evaluator rlib | 121.6 MiB | 119.8 MiB |
| Evaluator incremental directory | 293.0 MiB | 291.0 MiB |

The 0.44 second difference is smaller than the spread of repeated runs. The branch keeps the default profile.

## Browser smoke build

The browser checkout has one case that visits a local application route and checks its response. The run used `suite browser rust --config browser.toml`, the direct browser engine, and Chromium 156.0.8078.79. The browser command inherits Cargo's compiler configuration. The suite's pinned Forge selection applies to the Rust and batch commands.

| Browser backend | Empty target, whole command | Repeat, median of 3 | Case on repeat, median of 3 | Target |
| --- | ---: | ---: | ---: | ---: |
| LLVM | 431.35 s | 2.08 s | 0.9 s | 2.34 GiB |
| Forge v0.3.0 | 240.13 s | 2.55 s | 0.8 s | 1.83 GiB |

Each browser run passed the case. The Forge browser builds selected the pinned backend library through `RUSTFLAGS` with its matching rustc and used a separate target. The warm differences are at the scale of process startup. A PHP configuration repair for verification fell between the cold samples, and a short baseline package check overlapped the Forge cold sample. The browser times include model preparation, Cargo and application startup. The generated library carries the evaluator, and the final link happens in the integration test harness. One browser case checks this entry point and provides no estimate for the run time of a large browser suite.

Cranelift was also tried with `cargo test --test suite --features direct --no-run` on a separate target. Compilation took 253.47 seconds on an empty target and a median of 0.39 seconds on three repeats. Its target occupied 1.90 GiB. This compile-only result has no browser verdict or browser execution time.

## Forge store and Git worktrees

The default Forge integration hands the backend flag directly to rustc for both `suite rust` and `suite test`. Those calls bypass the Forge Cargo wrapper, the unit store and worktree seeding.

Invoking the official Forge launcher in the generated Rust workspace used the store. A cold `forge +1.101.0 test --test suite --no-run` with an empty target and store took 254.2 seconds. It compiled 411 units and stored 367 of them. The Cargo target occupied 2.07 GiB and the unit store occupied 604 MiB. Three repeat test runs passed all 9,000 cases, with a median Cargo build time of 0.31 seconds and median test time of 36.94 seconds. A separate set of three fresh targets reused the same store and required a median of 100.56 seconds. Each restored 367 units and compiled 44. Forge reported 1.07 GB restored by hard links and copies per run.

A separate Forge v0.3.0 experiment ran a one-test Rust crate with `serde_json` offline in three real Git worktrees. It set the same `FORGE_STORE` for all three and used `forge +1.101.0 test --offline --explain-misses`.

| Worktree | Cargo time | Units restored from the store | Units compiled |
| --- | ---: | ---: | ---: |
| Initial build | 2.77 s | 0 | 10 |
| Fresh target, same store | 0.19 s | 10 | 0 |
| Fresh target after `forge worktree seed` | 0.11 s | 3 | 0 |

The explicit seed reported 10 of 13 units seeded, 27.0 MB copied and two incremental snapshot references. The stored units and seeded units both saved work in the third checkout. The store occupied 29 MiB and the target directories occupied 40, 29 and 36 MiB when measured separately, which can count hard-linked files more than once. Keep the store and target on the same filesystem for hard links and reflinks where supported.

[Forge v0.3.0 cache and worktree documentation](https://github.com/0xtlt/forge/blob/v0.3.0/docs/cli.md#forge-worktree-seed) · [Unreleased worktree change](https://github.com/0xtlt/forge/pull/1863)

## Verification

The fixture script reproduced 300 translated files with 9,000 active cases. Local formatting, Clippy with warnings denied, and the PHP migration test passed. The full local Cargo suite passed on retry with 715 passed, zero failed and six repository-marked ignores. The retry used the same tests serially after fixing library lookup for the task-local PHP binary and enabling Zend OPcache. These local repository builds omitted debug information to fit the test targets on disk.

GitHub Actions passed the Rust, public fixture and CodeQL workflows on the draft's code and initial benchmark commit. Public verification included both database-template engines, the browser page comparisons, models, conditions and lifecycle checks.

The local PostgreSQL `verify-rust.sh` check passed. It compared 49 cases on PHP and Rust, checked the excluded case, passed 56 cases with their rows supplied by Rust, and exercised the expected fake and connection-loss failures. `verify-unit.sh` also passed.

The local template, new-project, conditions, browser and MariaDB template checks passed. The template run includes the PHPUnit mock-boundary fixture. The browser check used system Chromium because the Playwright browser download was unavailable on this machine.

The supplementary `verify-packages.sh` run with Livewire 4.4 and Inertia 3.8 found three of seven expected `Box::fill` reference-parameter diagnostics. The same check against the unmodified `befaef3` sources with the same dependencies also found three. Its positive group passed and both revisions produced all 23 expected failing verdicts in the negative group.

## Measurement limits

The cold Rust and browser figures are individual samples. Coverage used one Linux host, the synthetic application and a single browser case. Forge changes after v0.3.0 were reviewed in source. The store experiments exercised a local store and real Git worktrees, with portable incremental restores after an edit in a second full-suite worktree and remote S3 outside measured scope.
