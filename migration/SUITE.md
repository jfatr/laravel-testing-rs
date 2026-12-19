# Run a translated suite

`cargo laravel-test suite` translates a project's Pest tests to Rust, builds them and runs them
against the Laravel application with Octane. The binary carries the runner. The project keeps
`laravel-testing.toml`, an optional hook file and the translated tests.

While you work, run one file or folder. Add as many as you need:

```bash
cargo laravel-test suite test tests/Feature/Invoices
cargo laravel-test suite test tests/Feature/Invoices/InvoiceCreateTest.php
```

`test` translates the selected tests that changed, compiles them and runs them. The paths can
leave out `tests/` and `.php`, or name the Rust file. It keeps binaries and durations in
`.laravel-test/`, next to the configuration. Add that folder to `.gitignore`.

For the whole suite:

```bash
cargo laravel-test suite translate
cargo laravel-test suite contexts
cargo laravel-test suite pipeline --output out --timings timings.json
```

Every command reads `laravel-testing.toml` in the current folder, or the file in `--config`,
and takes the same files and folders.

| Phase | What it does |
| --- | --- |
| `test` | Translates what changed, compiles and runs. |
| `translate` | Writes one Rust file for each test file, and `enums.rs` with the application's enums that they use. |
| `contexts` | Writes the PHP class that each test file runs in. |
| `build` | Compiles the tests. `--cache DIR` keeps the binaries of unchanged batches. |
| `run` | Runs the compiled tests. |
| `pipeline` | Compiles and runs at the same time. |

## Only the tests a change affects

`--tia`, with any phase, keeps the test files that `vendor/bin/pest --tia` would execute and
drops the rest before anything is translated, compiled or run. Pest's own Test Impact Analysis
decides, as `tests/Pest.php` configures it (`pest()->tia()`), from its recorded graph: the
directory in `PEST_TIA_DIRECTORY` or the one `Pest.php` sets. It boots Pest as `pest --tia`
does, reads what changed since the baseline commit and asks the graph, without running a test
and without writing to the graph. The selection keeps the affected files, the files of tests
that failed in the baseline, and the test files the baseline does not know. Paths given as well
narrow it.

```text
TIA: 7 of 650 test files to run (5 affected by the change, 2 new to the baseline; 0.6 s)
TIA: full suite — composer.lock changed since the baseline (0.4 s)
TIA: the change affects no test; nothing to run
```

The whole suite runs whenever Pest would run it: no baseline graph, a baseline commit outside
the history, a fingerprint drift (composer.lock, phpunit.xml, the JavaScript lockfiles), a watch
pattern hit (config, routes, …), PHP changes outside the project, or PHP changes without a
coverage driver (pcov, or Xdebug: the analysis runs with `XDEBUG_MODE=coverage`). Pest's own
message says why, before the `TIA:` line. Any failure of the analysis runs everything too.

`--timings` keeps each case's duration, so the next run
starts the longest ones first. Use it: without it, one long case can extend the run.

The run shows each batch's results as it ends. The tests of small folders share a batch when
they run the same way, so the build compiles and starts fewer of them. Each batch compiles as a
library, and one binary links about 16 of them: macOS checks every new executable the first time
it runs, one at a time for the whole machine, which made a binary per batch slow to build. Each
batch's `run` is a hard link to its binary, which runs the batch named by its folder.

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `root` | required | The Laravel application. |
| `tests` | `.` | The folder of the Rust tests. |
| `database` | required | `DB_DATABASE`. It must end with `_testing` or `_test`. |
| `databases` | `[database]` | The databases that each worker gets a copy of. |
| `workers` | CPU cores | PHP processes that run cases at the same time. |
| `pools` | 1 | Parent processes. `workers` must be a multiple of it. |
| `shared` | `["tests/"]` | Folders whose cases reuse one PHP process for each batch. |
| `isolated` | `fork` | A case that needs its own process starts PHP (`process`) or forks the booted slot (`fork`). |
| `cached_boot` | `true` | Cases boot from configuration and routes compiled once. |
| `codegen` | `"forge"` | The code generator of the compiled tests. With `"forge"`, [Forge](https://github.com/0xtlt/forge) generates the code instead of LLVM where a release of it is known (Apple silicon): a build takes about a third less CPU. The first build of a machine installs Rust 1.100.1 with rustup and downloads the release into `~/.cache/laravel-testing-rs/forge`, checked against its digest. When any of it is missing or fails, the batches compile with the `rustc` on PATH, as with `"llvm"`. `LARAVEL_TESTING_CODEGEN` overrides it. |
| `reuse_postgres` | `true` | Each connection name of the worker database keeps its PostgreSQL session between cases, after `DISCARD ALL`. It also applies when a package binds its own connector. |
| `parallel_prepare` | `false` | The `prepare` hook copies the worker databases at the same time, in one child process per worker. Turn it on only when the hook does not lock the database. |
| `unprepared` | `true` | Send queries without server-side prepared statements. |
| `hooks` | none | A PHP file that returns `boot`, `prepare`, `pool`, `application` and `open` closures. |

`[env]` sets environment variables. `[ini]` sets php.ini values for the processes that run cases.
The runner turns on the tracing JIT (`opcache.jit = "tracing"`, `opcache.jit_buffer_size = "128M"`);
`[ini]` replaces either value, for example `"opcache.jit" = "disable"`. Do not use the `function`
mode, which can hang PHP 8.5 on ARM.

A `boot` hook can keep the suite database between runs: `Suite::freshTemplate($app, $build, $paths)`
runs `$build` only when the files under `$paths` changed. A `prepare` hook can copy it with
`Suite::copyDatabase($pdo, $template, $copy)`, which drops the previous copy once the pools run.

Cases of one file can run at the same time. Limit the ones that share a fixed file or database:

```toml
[[limits]]
file = "tests/Feature/ExportTest.php"
group = "export-file"
max = 1
```

Files with the same `group` share the limit. `tests` restricts it to the named tests.

A file that changes constants or other state of the whole process needs a new one:

```toml
[[fresh]]
file = "tests/Feature/ConstantsTest.php"
```

## Slots

The pools boot while the `prepare` hook copies the worker databases, and each slot starts once its
own database is ready. The environment variables that the hook sets reach the cases, but not the
pools' own boot.

When a binary has no more cases to start, it gives its PHP processes back and the next binary
starts on them. A case's duration does not include the time that it waits for a process.
