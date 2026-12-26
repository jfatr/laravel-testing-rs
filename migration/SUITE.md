# Run a translated suite

`cargo laravel-test suite` translates a project's Pest tests to Rust, builds them and runs them
against the Laravel application with Octane. The binary carries the runner. The project keeps
`laravel-testing.toml`, an optional hook file and the translated tests.

## Install

Each version tag after 0.4.2 has a [release](https://github.com/jfatr/laravel-testing-rs/releases) with
the binary compiled for Macs with Apple silicon (`aarch64-apple-darwin`) and its SHA-256 checksum. The
binary holds the runner's PHP and Rust files, so it needs no checkout of this repository. It still
needs what a suite uses: PHP, and `rustc` and `rustfmt` to translate and compile the tests.
`suite` starts no browser. `cargo laravel-test --reuse-browser` and `--prewarm-browser` do, with the
Playwright driver that compiling the tool leaves in the user's cache: install the tool with
`cargo install` on a machine that uses them.

This downloads and checks it, and compiles the same version when the release has no binary for the
machine or cannot be reached. A file with another checksum stops the installation:

```bash
(
  set -euo pipefail
  version=0.7.0
  root="$HOME/.cargo"
  archive=cargo-laravel-test-aarch64-apple-darwin.tar.gz
  url="https://github.com/jfatr/laravel-testing-rs/releases/download/v$version"
  cd "$(mktemp -d)"
  if [ "$(uname -sm)" = "Darwin arm64" ] && curl -fsSL --fail-early --retry 3 --remote-name-all "$url/$archive" "$url/$archive.sha256"; then
    shasum -a 256 -c "$archive.sha256"
    tar -xzf "$archive" cargo-laravel-test
    # Cargo's record of a copy it installed would describe the downloaded file.
    cargo uninstall laravel-testing-rs --root "$root" 2>/dev/null || true
    mkdir -p "$root/bin"
    mv cargo-laravel-test "$root/bin/"
  else
    cargo install laravel-testing-rs --version "$version" --locked --force --root "$root"
  fi
)
```

Cargo does not know of a downloaded binary: a later `cargo install` of the tool needs `--force`.

The checksum file comes from the same release as the binary, so it only finds a damaged download. In
CI, keep the checksum in the workflow, next to the version, and compare with that one: then a file
replaced in the release does not run either.

```bash
echo "$RUNNER_SHA256  $archive" | shasum -a 256 -c -
```

## A new project

In the folder of the Laravel application:

```bash
composer require --dev laravel/octane nikic/php-parser:^5
cargo laravel-test suite init
cargo laravel-test suite doctor
cargo laravel-test suite test
```

Octane is only for the tests: its worker boots the application, and no server starts. The application needs
no `octane:install`.

`init` writes `laravel-testing.toml` from the project's `phpunit.xml` and `.env` files, puts the Rust tests in
`tests-rust/` and adds `.laravel-test/` to `.gitignore`. It replaces no configuration. `doctor` changes
nothing. It checks PHP, Octane, the parser, `rustc`, `rustfmt`, the application's key, the database server and
the files that Vite builds, and says what to do about each one that fails.

What a new project meets first:

- The suite needs a database of its own, with a name that says so: one that ends with `testing` or `test`, or
  `:memory:`.
- A file whose Rust does not compile stops the build, which names it. Leave it out with `skip` in
  `[translate]` until that is fixed.
- A test whose data set would be more than 8 MB of Rust has no translation: `rustc` needs gigabytes for it.
- A test that waits for ever, such as for a lock that its own transaction holds, would stop the run: `init` writes
  a `timeout` of 300 seconds for each case.
- `init` turns `split_isolated` on: a suite of 14,000 tests with 500 that need a process of their own took a quarter
  less with it.
- A page with `@vite` needs `npm run build` before, as in Pest.

## Run

While you work, run one file or folder. Add as many as you need:

```bash
cargo laravel-test suite test tests/Feature/Invoices
cargo laravel-test suite test tests/Feature/Invoices/InvoiceCreateTest.php
```

`test` translates the selected tests that changed, compiles them and runs them. A test also changed
when one of the `[translate]` `sources` or `helpers` that its translation used did: a constant or an
enum whose value it copied, or the file of a function it calls, for example. `manifest.json` keeps
their digests; a change to another of these files translates nothing. A test with cases that could
not be translated depends on all the `helpers`. The paths can leave out `tests/` and `.php`, or name
the Rust file. It keeps binaries, durations and the cases that failed in `.laravel-test/`, next to
the configuration. Add that folder to `.gitignore`.

After a run with failures, run only the cases that failed:

```bash
cargo laravel-test suite test --failed
```

Add files or folders to run only their failures. A case that failed stays in the list until it
passes, also when it is skipped or other tests run in between. When a run breaks, for example
because the database is down, the cases it did not reach are in the list too, until they pass or
are skipped. A run that cannot translate or select the tests leaves the list as it was. A file
whose failed case has another name now runs whole, and a case in a group that `phpunit.xml`
excludes does not run.
`--failed` does not go with `--tia` or `--tia-record`.

`--retries N` runs the failed cases again in the same command, up to `N` times each, alone and after
the others. When all of them pass, the command succeeds and prints `FLAKY` with their names; with
`--report`, they are under `flaky`. A case that is skipped then has not passed. A run that breaks, with
cases that gave no result, is not repeated, and a retry that breaks fails the command. If a PHP process
breaks in the same batch as a failed case, the runner sees only the failed case. The retries build in
`retry`, inside the output folder. It also goes with `pipeline`.

To share a suite among machines, give each one a part:

```bash
cargo laravel-test suite test --shard 1/3
```

Each part has whole files, and the parts have about the same number of cases. With `--timings FILE`
they take about the same time instead, but every machine then needs the same copy of the file: with
different ones, a test file could be in no part. So with `--shard` the command only reads that file; a
run of the whole suite without `--shard` updates it. Each part prints the name of its split, which
`--report` has under `shard`: if two parts have different ones, their results are not the whole suite.
It goes with `test`, `build`, `run` and `pipeline`, and not with `--failed` or `--tia`. `run` needs what
`build` made with the same `--shard` and durations, and fails with the build of another part.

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
| `build` | Compiles the tests. `--cache DIR` keeps the binaries of unchanged batches. After each build it drops the entries no run has used for two weeks and, past `LARAVEL_TESTING_CACHE_MAX_SIZE` (20G by default, 0 for no limit), the least recently used ones. |
| `run` | Runs the compiled tests. |
| `pipeline` | Compiles and runs at the same time. |
| `rust` | Runs the tests of `[rust]` against the application in Rust instead of PHP. |

## Only the tests a change affects

`--tia`, with any phase, keeps the test files the change can affect and drops the rest before
anything is translated, compiled or run. It needs no coverage driver.

### The recorded map

`--tia-record --tia-map FILE` loads the runner's own PHP extension, `laravel_tia`, into the
processes that run the cases, and writes to `FILE` the application functions each test file ran,
with their lines. The extension is Rust (`migration/tia`, on ext-php-rs): it watches every call of
a user function of the application (not of its `vendor/`) through the Zend Observer API, gives each
function an id the first time the process runs it, and reports the ids each case ran, with the file, lines and name the first time,
so a call costs a few nanoseconds. The runner builds it for
the PHP it runs the first time (cargo, `php-config` and libclang, about 20 s) and keeps it in the
cache, with the `php-config` beside that PHP or the one in `PHP_CONFIG`; when it cannot, or that
`php-config` is of another PHP version, the run goes on, warns and leaves the map as it was. A run with `--tia-record` replaces what
the map knew of the test files it ran and keeps the others; the map records the commit it ran on. Of the
others, it forgets those that ran or read a file that changed since the commit the map had: they run,
and are recorded, the next time.
The map has the format of `cargo laravel-test tia` ([TIA.md](../TIA.md)), with one `php` binary
whose tests are the test files.

The extension also records the files each test reads or asks about (`file_get_contents`, `is_file`, a
`SplFileInfo`, a view Laravel compiles) and the folders it lists (Finder, `scandir`, `glob`), anywhere
in the repository but `vendor/` and what git ignores. This is how a test that scans the source as text
is linked to it. The PHP code that `include` loads is not a read: its functions are recorded. Nor
is what Composer looks for, or the lines Sentry copies around each call of a stack. The files
the application opens while it boots are kept apart, since every test repeats it. A test that runs a
function also depends on what that function read for another test, which a static property can keep
for the rest of the process.

`--tia --tia-map FILE` selects with the map, by line as `cargo laravel-test tia` does: a changed
line inside a function selects the test files that ran that function (the innermost one: a closure
inside a method only selects the tests that ran the closure); a line outside every function (a
constant, a property, an import) selects the test files that ran any code of the file. The test
files that name the file's class themselves run as well, since reading a constant runs no code of
its file. Lines that are blank, comments or namespace imports (`use` at the start of the line; a
trait's indented `use` counts) run nothing: the code that starts using an import changes too. In a file
with a string of several lines they count, since they may be part of it.

Whatever the changed lines are, comments included, these test files run too:

- those that read the changed file, inside the application or elsewhere in the repository;
- when the file is new or deleted, those that listed a folder above it;
- on any change, those that started a process (`grep`, `git`), which can read any file unseen;
- those the map does not know, and those with a case that failed or did not run when it was recorded.

`tia_granularity = "file"` in `laravel-testing.toml`, or `--tia-granularity file`, selects by file
instead, as Pest does: any change to a file the map knows selects every test file that ran code of
it (imports and comments still select nothing). The default is `"function"`.

### The source graph

A changed file no case ran (an interface, an enum, a class only its constants are read from, a
view, a fixture), and any change when there is no map, is placed by a graph of the application's
source, read in Rust:

- A PHP file points at the files of the classes it names (imports, `new`, `::class`, attributes,
  type hints, class strings), at the views and translation files its strings name, and at what
  Laravel resolves by convention: a model's factory, policy and observer, an event's listeners.
- Providers and configuration link the classes they pair, such as an event and its listeners or an
  interface and its binding.
- `php artisan route:list --json` links a test to the controllers, middleware and JSON:API schemas
  of the URIs and route names its strings name (`"api/v1/policies/{$id}"`, `route('claims.index')`).
- A test that calls `artisan('records:purge')` reaches that command; a file under `tests/` or
  `resources/` that is not PHP reaches the files whose strings name it.

The graph does not know which files a test reads. Without a map, the tests whose code, or a helper
under `tests/` that they name, reads files, lists folders or starts processes run on any change; what
`tests/TestCase.php` or the application itself reads is not seen. The graph also reaches far more than
the map does: use it as the fallback, not as the selection. A map of version 0.5.0 or earlier has no
reads and counts as no map, with a warning: record it again.

### What changed

`git diff` from the commit the map was recorded on, when the branch contains it, else from where
the branch left its base (`TIA_BASE`, else `origin/$GITHUB_BASE_REF`, else the remote's default
branch), with the uncommitted and untracked files. A changed Rust test stands for its PHP test file.
Paths given as well narrow the selection. `--changed FILE` gives the changes instead, relative to
the application: a unified diff (`git diff -U0 --relative`) with its lines, or one path per line,
each changed on every line.

```text
TIA: 37 of 4027 test files to run (1.9 s)
TIA: full suite — the change touches the application's wiring (config/queue.php) (0.1 s)
TIA: full suite — no recorded test reads production.Dockerfile (0.1 s)
TIA: the change affects no test; nothing to run
```

The whole suite runs when nothing can place the change: configuration, providers, bootstrap,
routes, migrations, seeders, `tests/Pest.php`, composer, `phpunit.xml`, `.env.testing`, the JSON
translations, a deleted PHP file, a changed file neither the map nor the graph reaches, any other
file of the application's folder that no recorded test reads (a Dockerfile, a guide), one the
application reads when it boots, this configuration and its hooks, any other
file of the Rust tests but `manifest.json` and the answers of Pest, or no common history with the base. The line says which
file it was. A changed file of the repository outside the application's folder that no recorded test
reads selects nothing. `suite impact` prints the selection and stops.

The log names each test as Pest does. A failure shows its line of the test file and the PHP of
that line. The summary lists the tests of one second or more, the longest first, and the tests
that did not run because they could not be translated, with the reason, but not those that PHP
would not run either: a `todo()`, a `skip()` without a condition or a group that `phpunit.xml` leaves
out. A test that is skipped another way, such as from a helper, is in the list. `--report` writes the 50 longest under `slowest` and the others under `untranslated`.

PHP before 8.4.29, 8.5.14 and 8.6.1 can crash, above all on ARM, when several processes fill
OPcache at the same time: update it. If PHP crashes, the run says so with the signal.

`suite test` of files whose tests are all skipped, or in a group that `phpunit.xml` leaves out,
says that there is nothing to run and ends well.

`suite test` also keeps what the translator reads from `helpers` and `sources` in
`.laravel-test/translator.index`, if reading them takes long. Any change to those files, to PHP or
to the translator makes it anew, and it can be deleted at any time.

PHP keeps the translator and its parser compiled in `.laravel-test/translator/`, in OPcache files of
that folder alone, about 14 MB. An update of the tool or of the application's packages uses another
folder, and one without use for two weeks goes. It can be deleted at any time: do it after editing a
package by hand in a way that keeps the file's date.

`suite test` and `suite rust` keep the contexts map up to date. What Pest answered for each test file
(its test case, its traits and its tests in excluded groups) is beside the map, in a file with its name
and `.answers.json`. A run asks again for the tests that changed and writes the map from all the answers, so a
new test runs without `suite contexts`. Commit both with the tests. Without the answers, as in the first
run or after an update of the tool that changes the question, the run asks for all the test files, so
all of them must load.

The answers do not say when something that the tests share changes. After a change to
`tests/Pest.php`, to `phpunit.xml` or to a base test class, such as the type of one of its properties,
run `suite contexts` before the next run, also when a merge brings it.

`--timings` keeps each case's duration, so the next run
starts the longest ones first. Use it: without it, one long case can extend the run. A duration
belongs to its test file and case, so a run of some files, as `--tia` makes, uses what the whole
suite learned, and the other way round. A profile written by 0.4.3 or earlier is started over.
Several runs can share the file: each one adds its durations under a lock, the file `<FILE>.lock`
that stays beside it.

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
| `database` | required | `DB_DATABASE`. It must be `testing` or `test`, or end with one of them after a `_`, `-`, `.` or `/`, also before `.sqlite`. With `:memory:`, each process has its own SQLite database. |
| `databases` | `[database]` | The databases that each worker gets a copy of. |
| `contexts` | `contexts.php` in `tests` | The map with the PHP class that each test file runs in. The runner writes it. |
| `workers` | CPU cores | PHP processes that run cases at the same time, at most. A run whose cases take little, by the durations of `--timings`, starts fewer: each process needs its own copy of the databases. `--workers` sets the number. |
| `pools` | 1 | Parent processes. `workers` must be a multiple of it. A run has no more of them than batches, and one when `workers` is not a multiple. |
| `shared` | `["tests/"]` | Folders whose cases reuse one PHP process for each batch. |
| `isolated` | `fork` | A case that needs its own process starts PHP (`process`) or forks the booted slot (`fork`). |
| `cached_boot` | `true` | Cases boot from configuration and routes compiled once. Laravel does not load the route files then: when they register anything else, such as a `Route::bind()` or a middleware, the run says so and each case loads them. |
| `split_isolated` | `false` | In a `shared` folder, only the cases that need their own process run alone. The others of their files reuse one, as in the rest of the folder. Off, a case that needs its own process gives one to every case of its batch. |
| `codegen` | `"forge"` | The code generator of the compiled tests. With `"forge"`, [Forge](https://github.com/0xtlt/forge) generates the code instead of LLVM where a release of it is known (Apple silicon, and x86_64 Linux with glibc): a build takes about a third less CPU. The first build of a machine installs Rust 1.100.1 with rustup and downloads the release into `~/.cache/laravel-testing-rs/forge`, checked against its digest. When any of it is missing, or cannot compile a small program, the batches compile with the `rustc` on PATH, as with `"llvm"`. If Forge fails later, on a batch, the run stops: set `"llvm"`. On a CI that starts each job with an empty home, keep that folder and rustup's toolchains between jobs, or the 56 MB and the toolchain are downloaded each time. `suite rust` builds its crate the same way, in `.laravel-test/rust/target/forge`: a cold build takes about half the time and a third of the CPU, and the tests run as fast. It uses Rust 1.100.1 also when there is a `rust-toolchain.toml`, and LLVM when a cargo configuration has `rustflags`. `LARAVEL_TESTING_CODEGEN` overrides it. |
| `reuse_postgres` | `true` | Each connection name of the worker database keeps its PostgreSQL session between cases, after `DISCARD ALL`. It also applies when a package binds its own connector. |
| `[template]` | none | Build the suite database once and copy it for each worker, without hooks. See below. |
| `parallel_prepare` | `false` | The `prepare` hook copies the worker databases at the same time, in one child process per worker. Turn it on only when the hook does not lock the database. |
| `unprepared` | `true` | Send queries without server-side prepared statements. |
| `hooks` | none | A PHP file that returns `boot`, `prepare`, `pool`, `application` and `open` closures. |

The test files are those of the `<testsuites>` of `phpunit.xml`, `phpunit.dist.xml` or `phpunit.xml.dist`, and
all of `tests/` as well: the tests of a module can be in `modules/*/tests`. The Rust of a file outside
`tests/` keeps its whole path. As in PHPUnit, an `<env>` leaves a variable that the shell has, unless it has
`force="true"`, and a `<server>` replaces it.

`[translate]` says what the translator reads, and what happens to what it cannot translate:

| Key | Default | Meaning |
| --- | --- | --- |
| `helpers` | `[]` | Files with Pest's configuration, data sets and functions of the tests. Globs are allowed. |
| `sources` | `[]` | Folders of the code whose constants, enums and traits the tests use. |
| `preserve_inactive` | `false` | Keep the tests that Pest always skips, as skipped ones. |
| `skip` | `[]` | Test files to leave out of the translation. Globs are allowed. |
| `untranslated` | `"skip"` | A test without a translation has only its name and the reason in the summary: run it with Pest. With `"php"`, it runs whole in PHP, with the others. |

With `untranslated = "php"` the run has every case of Pest, so it can replace it. Such a test runs in the
same processes and databases, in Pest's own class of its file and by PHPUnit's `TestCase::run()`: with the hooks,
data sets and expected exceptions of Pest. It takes what it takes in PHP. `--report` has them under
`whole_in_php`, and the summary says how many they are. A test with `visit()` stays out: it needs the
server of Pest's plugin.

A data set that PHP computes, such as `->with(fn () => glob(...))`, has no rows in the source. For the files that
have one, the translation asks Pest for the names of the rows, and each case takes the values of its row
from PHP when it runs. When the rows are others by then, the case fails and says to translate the file
again: `suite translate tests/Feature/ExampleTest.php`.

The cases of a file that change files in the application's folders, such as `resource_path()`, or in a disk of
`Storage` that is not a fake, run one at a time, unless a `[[limits]]` says something else. What counts is the code of
the test, its hooks and its helpers: for files that only the application writes, add a `[[limits]]`.

`[env]` sets environment variables. `[ini]` sets php.ini values for the processes that run cases.
The runner turns on the tracing JIT (`opcache.jit = "tracing"`, `opcache.jit_buffer_size = "128M"`);
`[ini]` replaces either value, for example `"opcache.jit" = "disable"`. A run with less than
15 s of cases leaves OPcache and its JIT off, which cost it more than they save. Do not use the `function`
mode, which can hang PHP 8.5 on ARM.

A `boot` hook can keep the suite database between runs: `Suite::freshTemplate($app, $build, $paths)`
runs `$build` only when the files under `$paths` changed. A `prepare` hook can copy it with
`Suite::copyDatabase($pdo, $template, $copy)`, which drops the previous copy once the pools run.

With `[template]`, the runner does both without hooks: it builds the suite database once and copies it
for each worker, on PostgreSQL, MySQL, MariaDB or SQLite. What follows is for PostgreSQL. On MySQL and
MariaDB the copy is made table by table, and the comparison with the template uses the checksum of each table and
the definitions of `information_schema`: a schema with thousands of rows takes longer than on PostgreSQL. A SQLite
file is copied as a file, and `:memory:` from the content of a file that the run keeps. SQLite files of the
workers are deleted at the end of the run.

Without `[template]` nor a `prepare` hook, the runner creates the worker databases that are missing, and
Laravel migrates each one. A suite with only `DatabaseTransactions`, which never migrates, needs `[template]`.

```toml
[template]
seeder = "Database\\Seeders\\RolesSeeder"
```

It creates the database when it is missing and runs `migrate:fresh` on it: with that seeder, with
the default one (`seed = true`) or with none. Everything in `database` is dropped first, and the
other `databases` are created again. The next runs keep it while nothing that built it changed: the
folders of migrations and `database/`, the PHP files loaded by the end of the build, `.env`,
`.env.testing`, `composer.lock`, `[env]`, the `<env>` values of `phpunit.xml`, the shell's for the
names of these files, the PostgreSQL role and the PHP version. Of `phpunit.xml` and the shell, not
what only says how to reach the server: `DB_HOST`, `DB_PORT`, `DB_SOCKET`, `DB_DATABASE` and
`DB_PASSWORD`. A name whose value is new on every run, such as a CI job's token, builds it again
each time. Another variable of the shell does not count, nor do these files when they are named
pipes. Name one that a migration or a seeder reads in `[env]`, which gives it a fixed value, or in
`phpunit.xml`, where the shell's wins. Name in `paths` what a seeder reads elsewhere, such as a JSON
file. Dates that a seeder takes from the clock stay as they were built. The copies are made at the
same time and replace Laravel's parallel testing callbacks: a variable or folder that those prepare
goes in `[env]` or in a hook. A `prepare` hook replaces the copies. Two runs at the same time need a
different `database`: the second one on this machine stops.

`RefreshDatabase` and `LazilyRefreshDatabase` do not run `migrate:fresh` on a copy that is still
what the template held: the case starts with the template's tables and rows. When Laravel is about
to migrate, once per process, the runner compares every table and the catalogs of each database with
the template, row version by row version (some milliseconds), and sets the sequences to their first
values: cases that rolled back changed nothing else. After a case that committed a change Laravel
migrates as always, and the next processes of that worker compare with what it left then, unless a
case also changed the second database of the suite, or `LazilyRefreshDatabase` migrated inside a test,
where the clock and the events can be the test's. It migrates too when `migrate:fresh` could build something else:

- another seeder, `$dropViews` or `$dropTypes`
- a test case with its own `artisan()` or its own version of the method that migrates, or with a
  trait in `uses()` that has private members
- a configuration or a folder of migrations that the test case, `setUp` or the `pool` or
  `application` hook changes before Laravel migrates: the template has those of the application
  without them
- a connection that names one of the `databases` itself, such as in its `url`, and not this
  worker's copy
- a listener of the migration events
- a run with `--tia-record`, whose map links each case to what its seeders run
- large objects, or tables with forced row security, in a database whose role is not a superuser and
  cannot compare them

The `[[fresh]]` files always migrate. Put there a file whose test case changes, before Laravel
migrates, something else that a migration or a seeder reads, such as a static property: the runner
does not compare it, and the next cases of that worker can start from the database that it built. `bash migration/verify-template.sh` checks it on a PostgreSQL server of its
own.

On macOS the runner sets `PGGSSENCMODE=disable` unless the variable is set: libpq otherwise asks
Kerberos at each connection, which can hang a forked process.

Cases of one file can run at the same time. Limit the ones that share a fixed file or database:

```toml
[[limits]]
file = "tests/Feature/ExportTest.php"
group = "export-file"
max = 1
```

Files with the same `group` share the limit. `tests` restricts it to the named tests.

A case that hangs would hold the run for ever. Give the cases a limit in seconds, with `timeout` in
the configuration or `--timeout` in the command:

```toml
timeout = 120
```

The runner ends the PHP process of a case that passes it, with the processes that it started, prints
`TIMEOUT` with its name, or `exit` for a process that hangs at its end, and the case fails at the step it
was in. The others go on. The start of a PHP process has the same limit, apart. The time that a case
waits for its `[[limits]]` does not. A loop in Rust, which needs no PHP, is not stopped, and neither is a
query that the database is still running: it can make the next case of that worker wait. There is no
limit by default.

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

## Requests are Rust

A translated test says what it asks in Rust, and the backend decides who answers. HTTP requests are
`app.get(...)`, `app.post(...)`..., and those of laravel-json-api are `app.json_api(resource)`:

```rust
let response = app.json_api("tags").include_paths(["entityable"]).get(&uri).now();
response.assert_fetched_one(&tag).assert_is_included("companies", &company);
```

`suite test` sends them to the PHP application, through its own `$this->jsonApi()` builder and
`assertFetchedOne()`; `suite rust` sends them to the one in Rust.

The rest of the test is Rust too. Each file declares at its start the classes, methods and functions
of PHP that it uses, and the test calls them with their names in Rust:

```rust
classes! {
    App::Models::Company { factory(); }
    App::Models::Tag { factory(); }
}
methods! {
    create();
    label();
    with_company(company);
}

let company = Company::factory().create().now();
app.set_attr("tag", Tag::factory().with_company(&company).create()).now(); // $this->tag
let other = create!(Tag::factory().with_company(&company) { name: "Urgent" }).now();
checks.expect(other.attr("company").attr("name")).to_be(company.attr("name"))?;
for tag in company.attr("tags").now().iter() {
    checks.expect(tag.label()).not().to_be_empty()?;
}
```

A chain of calls runs nothing by itself: it is one PHP expression, which PHP runs when `.now()` asks
for its value. An exception of PHP fails the test there, and `.result()` returns it instead.

| In PHP | In Rust |
| --- | --- |
| `$user->name`, `$user->name = 'Ana'` | `user.attr("name")`, `user.set_attr("name", "Ana")` |
| `$user->team?->name`, `$user->team ?? 'none'` | `.attr_if_any("name")`, `.or("none")` |
| `$this->user` | `app.attr("user")` |
| `$total + 1`, `(string) $id` | `total.op("+", 1)`, `id.cast("string")` |
| `fn (User $user) => $user->name` | `php_fn!((user: User) => user.attr("name"))` |
| `function () use (&$total) { ... }` | `rust_fn!(() use (&total) { ... })`, whose body is Rust |
| `new class($user) extends Catalog { ... }` | `php_class!((&user) extends Catalog { ... })` |
| `$_SERVER['HOME']` | `Php::constant("$_SERVER").entry("HOME")` |
| `match ($role) { 'a', 'b' => 1, default => 2 }` | `php_match!(role; ["a", "b"] => 1, _ => 2)` |
| `is_string(...)` | `Php::callable("is_string")` |
| `foreach ($rows as $key => $row)` | `for (key, row) in rows.entries()` |
| A closure with loops | A closure of Rust, `app.register(...)`, that PHP calls |
| `expect($name)->toBe('x')` | `checks.expect(&name).to_be("x")?` |

`create();` calls `create()` and `with_company(company);` calls `withCompany()`. When two forms of a
call need two names, the second one says which it is: `owned_by_with(company, value) = "ownedBy";`.

### Classes that only the test has

PHP declares an anonymous class, and the test writes it in Rust:

```rust
let client = php_class!((&answer) extends Client implements Countable {
    use FormatsRows { format_row as pub };
    const LIMIT: "int" = 3;
    pub calls: "array" = list![];
    pub fn new(this, private answer: ?"string") {}
    pub fn send(this, message: Message, max_tokens "maxTokens": "int" = 100) -> "array" {
        this.attr("calls").append(&message);
        if (this.attr("answer").op("===", Null)) {
            RuntimeException::new("no answer").throw();
        }
        for (index, line) in (message.attr("lines")) {
            this.attr("calls").append(&line);
        }
        list![]
    }
}).now();
```

Its methods run in PHP. They have their parameters and `this`, and no variable of the test: give the
class what it needs, as `&answer` here. A type is a class or the text of any other, with `?` before it
when it can be null. The literal after a name is its name in PHP, when camelCase does not give it.
A condition and a list have parentheses. `let`, `=`, `+=`, `if`, `else if`, `while`, `for`, `try`,
`catch (error: Type)`, `finally`, `return`, `continue`, `break` and `unset(...)` are PHP's.

A function with statements is a closure of Rust that PHP calls. Its signature is what PHP sees, and
its body has the variables of the test:

```rust
let count = Shared::new(0);
DB::listen(rust_fn!((query) use (&count) {
    if text_contains(query.attr("sql"), "\"permissions\"") {
        count += 1;
    }
})).now();
```

`use (&count)` shares the variable, which is a `Shared`: `count.get()`, `count.set(...)`, `+=` and
`-=`. Without `&` the closure has its value of that moment, and `use (row as other)` gives it another
name. A body that ends in `()` returns null, and any other ends in `Ok(value)`. A body that uses the
test takes it first, `rust_fn!(app, (id: "int") { ... })`, and one with expectations has
`use (checks)`. A parameter `&items` changes the variable of the caller with `items.set(...)`.

PHP runs these functions, which `php_fn!` writes:

- One expression, `php_fn!((user: User) => user.attr("name"))`: it goes to PHP once, and not back to
  Rust for each row.
- One that calls `once()`, which remembers its result by the function that calls it.
- One that uses `unset` or `echo`, or the `$this` of the object that PHP binds to it.
- The methods of `php_class!`, whose statements a `php_fn!((...) { ... })` can also have.

What has no form in Rust stays in `php!(app, "...")`: `[$first, $second] = $pair` inside a function
that PHP runs, a `for` with `continue`, and a loop whose variable the test reads after it. A loop
within another that checks nothing and does not use `$this` stays there too, since each step would go
to PHP; `suite rust` evaluates it if it has only `foreach`, `for`, `while`, `do` and `if`, and reaches no
`break` or `continue`.

## Models in Rust

`models` writes the application's Eloquent models as models of laravel-rust:

```bash
cargo laravel-test models ../backend ../backend-rust/src
```

It boots the application, so its environment must name a database that is already migrated; it only
reads from it. It writes `models/`, `enums.rs`, `dates.rs`, `fake.rs` and `report.json`, and adds no
`mod` lines to your crate. A file without its first line, `// Generated by ...`, is yours: it stays,
and the report says so.

| From PHP | In Rust |
| --- | --- |
| Columns, casts, enums, `$hidden`, `$attributes` | Typed fields, enums and `Hooks::creating` |
| `belongsTo`, `hasOne`, `hasMany`, `belongsToMany` | Relationship fields, with their filters |
| `morphMany`, `morphOne` | `#[has_many]` and `#[has_one]` filtered by the type, by any key |
| `morphTo` | A method that returns a `Morphable`, the enum of the morph map |
| Through relations, polymorphic many to many | A method that returns the query |
| Scopes made of `where` | Functions that return a `Condition` |
| Factories and their states | `#[factory]` and its methods |
| A state that runs queries or creates rows | An `async` method that returns `laravel::Result<Self>` |
| `afterCreating` in a state | `after_creating` |
| Accessors that only read the row | Methods, `name_attribute()` when a column has that name |
| Setters that are one expression | `Hooks::creating` and `Hooks::updating` |
| `creating`, `saving` and `updating`, in closures and observers | `Hooks::creating` and `Hooks::updating`, with the methods and services that they call |
| `afterMaking` in `configure()` | `Hooks::creating`, for the rows of the factory alone |

`report.json` lists what has no translation, each with its reason: observers, casts to classes,
accessors and factory values that need a service, the configuration or the session, observers of
what happens after a write, and states that read what earlier states gave. Nothing is left out without a line there. `difference` marks what is translated and behaves otherwise, such as
a relation without its order.

Eloquent stores dates in `app.timezone`, and laravel-rust reads and writes UTC. The models hold the
stored text, `Hooks` writes `created_at` and `updated_at` in that timezone, and `dates.rs` converts.
An `insert`, an `upsert` or an update of a query runs no hooks: give them `dates::now_as_stored()`. A
column whose default is `CURRENT_TIMESTAMP` takes the timezone of the connection.

When a factory computes a column from another one, overriding only the second stops with
`... is computed from its ...: give both`: laravel-rust does not say what a value was overridden with.
`with_subscription_id(id)` on the factory gives such a column and computes the others again.
`afterCreating` changes the row and not the model that `create` returned: call `refresh()` to see them.
A factory with `afterMaking` marks its rows with a date that no row has, `dates::MARK`, in
`created_at`, `updated_at` and `deleted_at`. The hook of the model takes the mark away and completes
the row. `insert()` runs no hooks, so it fails with such a factory, and a test that gives the three
dates turns `afterMaking` off.

An observer is translated whole or not at all. In a hook nobody is logged in, so what it takes from
`Auth::user()` stays empty, and rows that it locks are read without a lock: both are a `difference`.

## Against the application in Rust

When part of the application moves to Rust (laravel-rust),
the same translated files run against it:

```bash
cargo laravel-test suite rust
```

`suite rust tests/Feature/UserTest.php` runs the cases of those files, and `--workers 1` runs
them one after another. The crate holds only the files with a case to run, so another choice of
files builds its tests again (not the application or the other dependencies). With
`compile = "all"` it always holds every file of `[rust] tests`: another choice builds nothing, and
a run with a case to run compiles every translated file, but a large suite takes minutes and
gigabytes. Two `suite rust` of a project run one after the other. `--tia` chooses the files as it does for PHP, with the map or the
source graph, among those of `[rust] tests`. The map knows the PHP application only: a change to
the `[rust]` crate, its `helpers` or `schema`, or `laravel-testing.toml` runs every case. With
`--changed`, give their paths relative to the application (`../backend-rust/src/lib.rs`).

Nothing in a translated file says which backend it runs on. The suite build compiles it against
PHP; `rust` compiles it again, with `cfg(rust_backend)`, into a cargo crate in
`.laravel-test/rust/` that depends on the application's crate. Each case runs inside the Rust
test application (`laravel::Application::scope`): a request step goes through
`MakesHttpRequests`, and the steps that PHP answered are answered in Rust:

- **Factories.** `runner/factories.php` reads the application's factories with PHP-Parser and its
  models with Eloquent (table, key, UUID or ULID keys, timestamps, `$attributes`, `belongsToMany`,
  `hasMany` and `belongsTo` relations, casts of PHP, Sanctum's token model) and writes
  `factories.rs`. Each column keeps its PHP above it. Faker calls (`randomElement(Type::array())`
  of a pure expression too, `bothify`), constants, enums, `X::factory()` parents, `Str::`,
  `Hash::make` and `state()` translate. Other PHP of the definition (`fn (array $attributes) =>
  ...`, `now()->addHour()`) runs in the evaluator below, after the given columns, as Laravel runs
  it, with the class constants it reads written as their values; PHP the evaluator cannot do fails
  the case that uses it. Rows go in with `json_populate_record`, so the columns keep the
  database's types without a Rust model.
- **Steps.** `create!`, `models!`, `assert_database_*`, `actingAs` (a Sanctum token row) and the
  short PHP snippets of a step (`$this->x = …`, model attributes, `update`, `refresh`,
  `->relation()->attach()`, `->relation()->create()`, `->relation()->associate()`, `$model->parent`
  of a `belongsTo`, `->is()`, `Model::create` (without the factory, as Eloquent), `new Model([...])`
  then `save()`, `Model::factory()->count()->state()->for()->create()`, dates, `json()`/`collect()`
  of a response, collection methods, `match`, `->{$name}`, casts) are evaluated in Rust. Reading an
  accessor or another relation of a saved model needs PHP. A constraint a write breaks is a
  `QueryException`, for `toThrow()`; `sole()` or `firstOrFail()` without a row fails the case, as
  Laravel's `ModelNotFoundException`. `$this->call($method, $uri, $parameters, $cookies, $files,
  $server, $content)` sends the server's `HTTP_*` and `CONTENT_TYPE` as headers and the content as
  the raw body; `$closure->call($this, ...)` calls an arrow function or closure the evaluator reads.
- **The test case's setUp.** Before each case the helper `TestCase::setUp`, when the helpers file
  has it, does what the PHP test case's `setUp()` does (`$this->user = ...`).
- **Encrypted casts.** `encrypted` and `encrypted:array` (and the like) columns are written and
  read as Laravel does, with laravel-rust's encrypter and the `APP_KEY`/`APP_CIPHER` of the PHP
  tests: `suite rust` reads them from phpunit.xml's `<env>`/`<server>`, then `.env.testing` (never
  `.env`), into `signatures.rs`, so what Rust writes PHP decrypts and the other way round. A cast
  class of the application is the helpers `Class::set` and `Class::get` (given the value and the
  column); without them, writing or reading that column needs PHP.
- **Model events.** `factories.php` lists, for each model, the listeners of its events that are
  the application's code (observers, closures of its models; vendor listeners are left out) and
  its global scopes (the application's and SoftDeletes). A write runs the helper of each event,
  `Task::creating`, `Task::saving`, `Task::updating` (given the columns written and the model, and
  giving the columns back), `Task::created`, `Task::updated`, `Task::saved` (given the model), when
  the helpers file has it. A listener without one, and a query of a model with global scopes, are
  noted and not run: a case that fails afterwards says `needs PHP (Task runs PHP on saving: ...);
  then it failed: ...`, and one that passes passes.
- **Named arguments.** `makeUser(role: 'admin')`, `new Request(uri: ...)`, `->postJson(data: ...)`
  reorder by the PHP signature: `suite rust` reads the functions and methods of the application's
  `tests/` into `signatures.rs` (names and PHP defaults), and the request methods of the test case
  are known.
- **Functions of the files.** The PHP functions a test file declares (and the shared ones of
  `helpers.php`) run in the evaluator when it reads all they do, unless a helper of the same name
  exists: `suite rust` lists their PHP in `PHP_FUNCTIONS`. The evaluator also reads `instanceof`,
  `isset()`, `throw` as an expression, `parse_url()` with its `PHP_URL_*` components,
  `parse_str()` and `preg_match()` into their variables, `preg_replace()`, `strtok()`, `strtr()`,
  `array_unique()`, `base64_encode()`/`base64_decode()`, `str_replace()` with lists and the
  public constants of the application's classes (`TaskEvent::NOTE`), which `factories.php` lists
  with its enums.
  Those functions give what PHP 8.4 gives, or need PHP: `cargo test --test php_functions` compares
  them with the `php` on PATH over random values.
- **Objects.** `new Class(...)` of a model is an unsaved model; a helper may return a plain object
  (`rust_backend::object(class, properties)`) whose properties read and assign, and whose methods
  are the helpers `Class->method`. `new` of another class needs PHP.
- **JSON:API.** `$this->jsonApi('type')` builds a request: `withData`, `withPayload`, `filter`,
  `page`, `sort`, `includePaths`, `query`, `withHeader(s)`, then `get`/`post`/`patch`/`put`/
  `delete`, sent with `application/vnd.api+json`.
- **Closures.** Arrow functions and `function () { ... }` closures are values: a step may keep one
  in `$this->make` and call it later, `($this->make)(...)`, or give it to `array_map`, `tap`,
  `->map()`. Their bodies may assign variables, `foreach` (also into `[$a, $b]`), `if`/`else`,
  `return`, `$n++`, `+=`, `.=`, `$list[] = ...`, `unset($list[$key])`, use `? :` and strings with
  `{$variables}`. A closure that the case's Rust registers (`app.register`) is called the same
  way. `DB::transaction(fn)` runs the closure as committed; one that throws needs PHP.
- **Queries.** `Model::query()`, `Model::where(...)`/`find`/`count`… and `DB::table('t')` read the
  database: `where` (`=`, `!=`, arrays of columns), `whereKey`, `whereNull`, `whereIn`, `orderBy`,
  `latest`, `limit`, then `count`, `exists`, `max`/`min`/`sum`/`avg`, `value`, `pluck`, `first`,
  `get`, `update`, `delete`, `create`, `firstOrCreate`, `insert` and `insertGetId`; `toBase()`
  updates without `updated_at`. A duplicate key throws `UniqueConstraintViolationException`, a
  `QueryException`. `$model->delete()` sets `deleted_at` under `SoftDeletes` and removes the row
  otherwise (`forceDelete()` always removes it); its `deleting` and `deleted` listeners run as the
  helpers `Model::deleting` and `Model::deleted`, or need PHP. `Schema::hasIndex()` reads the
  catalog, by the index's name or its columns, and
  `Model::preventLazyLoading()` changes nothing. `$user->createToken($name, $abilities)` writes a
  Sanctum token: `->plainTextToken`.
- **Time.** `freezeTime()`, `freezeSecond()`, `travelTo()`, `travel(5)->minutes()`, `travelBack()`
  and `Carbon::setTestNow()` move the application's clock (laravel-rust's `travel_to`,
  `freeze_time`...). `Sleep::fake()` changes nothing, since nothing a test waits on sleeps in the
  application in Rust; asserting what slept needs PHP. `Storage::fake('disk')` fakes that disk of
  the application in Rust, which must define it.
- **Doubles.** The test doubles of a file (classes it declares) exist only in PHP: declaring them
  changes nothing here, and a step that uses one needs PHP. So do `resolve(Service::class)` of a
  PHP service and an MCP server (`Server::actingAs()`), which the application in Rust may not have.
- **Configuration.** The application in Rust reads its configuration once, when it is created.
  When a case's `config([...])` sets values that its application was not created with, the case
  runs again, from the start, in an application created with them (`with_config`); its rows roll
  back in between. The values that count are the ones set before the case's first request; a
  value that changes after a request needs PHP. The helpers file maps each PHP key to the Rust
  configuration with `pub fn configure(config: &mut laravel::config::Config, key: &str, value:
  &Value) -> Result<()>`. `config('key')` and `config()->string('key')` read what the case set;
  `app.timezone` is UTC, as the steps keep their dates; another key is read by the helper
  `config`, or needs PHP; `config()->set()` sets as `config([...])` does. `$this->withHeaders()`, `withHeader()` and `withToken()` add headers to
  the requests after them, and `$this->json($method, $uri, $data)` sends any method.
- **HTTP client.** `Http::fake()`, with patterns that answer `Http::response(...)`, a status, a
  body or an array, and `Http::preventStrayRequests()`, use laravel-rust's client fake; the
  assertions (`assertSent`, `assertNotSent`, `assertSentCount`, `assertNothingSent`, `recorded`)
  read the requests it recorded: `url()`, `method()`, `body()`, `data()`, `header()`,
  `hasHeader()`. A closure (`Http::fake(fn (Request $request) => ...)`) answers each request the
  application sends from the case's thread, with what it returns or a failed connection when it
  throws `ConnectionException`; what it cannot answer fails the case.
- **Mail, notifications and jobs.** `Mail::fake()`, `Notification::fake()`, `Queue::fake()` and
  `Bus::fake()` use laravel-rust's fakes, which Bus and Queue share, and `dispatch_sync` records
  too. laravel-rust lists what they recorded only in their `Debug` output (each record's type,
  whether it was sent or queued, and the addresses of its mail), which the evaluator reads; a
  listing it can't read needs PHP. A PHP class names the Rust mailable, notification or job whose
  type or name ends with its short name (`App\Jobs\SyncTask` and `app::jobs::SyncTask`), so two
  jobs, two mailables or two notifications of `app/` with one short name need PHP, and so does
  asking `Mail` or a selection of `Queue` for a name that no mailable or job of `app/` has or
  extends, such as an alias. The class that a test names is read in full, by the imports of its
  file. Not told apart are a class outside `app/` and a `#[job(name = "...")]` that ends like
  another class or is one of laravel-rust's own names. A parent class or an interface names the
  mailables and jobs of `app/` that extend it, where PHP asks for an instance: the assertions of
  Mail, `Queue::fake([...])` and `fakeExcept([...])`. The assertions count what the fakes recorded:
  `assertSent`, `assertQueued`, `assertNotSent`, `assertNotQueued`, `assertNothingSent`,
  `assertNothingQueued`, `assertNothingOutgoing` and the counts of Mail; `assertSentTo`,
  `assertNotSentTo`, `assertSentToTimes`, `assertSentToOnce`, `assertNothingSentTo`,
  `assertSentTimes`, `assertNothingSent` and `assertCount` of Notification, whose notifiable is a
  model matched by its `email` to the notification's mail addresses (after a change of its `email`
  the notifications it had are not found, so `assertNotSentTo` passes); `assertPushed`,
  `assertDispatched`, `assertNotPushed`, `assertNotDispatched`, their counts and
  `assertNothingPushed` of Queue and Bus. Each recorded job counts for the fake that PHP would have
  it in: Bus's when both are faked, and Queue's for the jobs of a batch, which Bus's keeps apart.
  laravel-rust's fake records every job, also those that `Queue::fake([...])` and
  `fakeExcept([...])` leave out, and names them without saying what they are, so a case needs PHP
  when its application dispatched a job that PHP would have run (one the selection leaves out or,
  with `Queue::fake()`, one that isn't `ShouldQueue`); one whose `#[job(name = "...")]` isn't its
  class, or a listener that is neither its PHP class nor that in snake case (`send_receipt` of
  `SendReceipt`); mail, a notification or a listener to the queue with `Bus::fake()` alone; or a
  unique job before another `Bus::fake()`; and when one of the two is faked after a dispatch. With
  mail, a notification or a listener in the queue, or a chain that starts with a batch, what asks
  for every job or for a class that isn't a job of `app/` needs PHP. Two differences aren't seen: a
  job that the PHP application gives to `Queue::push()` itself, which `Bus::fake()` doesn't have,
  and one dispatched in a transaction that rolls back, which PHP's fakes have and laravel-rust's
  don't. A closure in an assertion needs PHP: it reads the PHP mailable or notification, or a job's
  fields, which the fake doesn't list. `Queue::pushed(Job::class)->count()`,
  `Mail::sent(...)->count()` and `Mail::queued(...)->count()`, which the translation counts with,
  are read in a test too; anything else of what those list needs PHP.
- **Helpers.** The PHP helpers of the tests are written in Rust once, in the file of
  `[rust] helpers`, which returns `pub fn helpers() -> Vec<(&'static str, rust_backend::Helper)>`.
  A helper is found by its PHP name (`makeInvoice`), as a static method (`Money::format`), as a
  method of the test case (`TestCase::signIn`), or as a model method (`Invoice->number`).
  `rust_backend` exports `create`, `create_plain`, `update`, `refresh`, `attribute`, `pivot`,
  `query_json`, `object`, `plain_object`, `url_encode`, `hmac_sha256_hex`, `encrypt_string`,
  `decrypt_string` and `php` (to evaluate PHP) for them.
- **Responses.** The assertions the translator leaves to Laravel's TestResponse
  (`httpResponse($response)->...`): `assertJsonValidationErrors` (keys, and messages contained,
  under `errors` or another key) and `assertJsonPath` run in Rust, and so do laravel-json-api's
  (`apiResponse($response)->...`): `assertFetchedOne`, `assertFetchedMany`,
  `assertFetchedManyInOrder`, `assertFetchedNone`, `assertErrorStatus`,
  `assertCreatedWithServerId`, `assertIncluded`, `assertDoesntHaveIncluded` and `assertExactMeta`,
  with the status, the media type and the expected members as subsets of the document's, and a
  model given as the identifier of `jsonApi('type')`. A failed assertion fails the case; it is
  not PHP to run.

A step the evaluator cannot do fails its case with `needs PHP (why): code`. A request to a route
the Rust application does not serve answers 404, as it would in production: a case that asserts
that 404 passes without testing anything, so leave it out of `cases` until the route exists. Use
`cases` to run the cases that pass. The PHP of a step is evaluated recursively in a debug build,
so tests run with a 16 MiB stack (`RUST_MIN_STACK`) unless the environment sets one.

```toml
[rust]
crate = "../api-rust"
helpers = "rust/helpers.rs"
tests = ["tests/Feature/Invoices"]
cases = ["InvoiceSearchTest__it_finds_"]

[rust.env]
APP_KEY = "base64:..."
```

| Key | Default | Meaning |
| --- | --- | --- |
| `crate` | required | The application's crate, relative to the configuration. Its library is `app`. |
| `application` | `app::testing::configure` | The function that returns its test `ApplicationBuilder`. |
| `helpers` | none | The Rust helpers file. |
| `tests` | required | The test files and folders that run against it. |
| `cases` | all | Only the cases whose Rust test name contains one of these. |
| `compile` | `"selected"` | The test files in the crate: those with a case to run, or `"all"` of `tests`. |
| `schema` | `pg_dump --schema-only` of `database`, without `migrations` | SQL that creates the tables of its test database. See below. |

The default schema leaves out Laravel's `migrations` table with its sequence and constraints:
laravel-rust creates its own, always with that name, before it loads the schema. Laravel's table
stays when `config/database.php` gives it another name, since nothing collides. A `migrations` table
with columns other than `id`, `migration` and `batch` is the application's own and stays too: the
cases then fail with `relation "migrations" already exists`, because laravel-rust needs the name.
A `schema` file is loaded as it is, so it must not create `migrations`. The raw output of `pg_dump`
does not load: it has commands for `psql` and empties the `search_path`.

A failure ends with the case's last request, `[last request: GET /api/users]`, which names the
route when the application in Rust does not serve it.

`[rust.env]` sets the test application's environment. Without `DATABASE_URL`, it uses a database
of its own on the PHP suite's server, `<database>_rust`. Tests run with the crate's own
`Cargo.lock`, in a target folder of their own, `.laravel-test/rust/target` (ignored by git), whose
dependencies, the application included, build optimized (`opt-level = 3`): only the tests build
unoptimized, and a case runs several times faster than in a debug build. The cases share one
Tokio runtime. The crate's library registers the migrations (`src/lib.rs`), apart from the tests:
laravel-rust rebuilds its test databases whenever the crate that calls `migrations!` recompiles,
so they last until the schema changes, not until the next translation. The application reaches
PostgreSQL through a relay on `127.0.0.1` that the crate starts (`DATABASE_URL` points to it):
when a case's application closes its connection, the relay rolls the session back, runs `DISCARD
ALL` and keeps it for the next connection to the same database, so a case does not start a server
process. `LARAVEL_TEST_NO_RELAY=1` connects directly.
Only PostgreSQL is supported.

A case's rows are in a transaction, so they go when the server closes its connection. laravel-rust
opens another one and, since 0.5, repeats the query that was running, so the application goes on
with empty tables and no error. The relay sees the server close it, and the case fails instead of
passing without its rows. With `LARAVEL_TEST_NO_RELAY=1` nothing notices.

The application in Rust answers in its own language: give `APP_LOCALE` in `[rust.env]` when the PHP
tests expect another than English, and translate laravel-rust's messages in the crate's
`lang/<locale>.json`.

`bash migration/verify-rust.sh` runs a small suite against both applications on a PostgreSQL server
of its own, and checks that the cases with a wrong count of a fake fail on both.
