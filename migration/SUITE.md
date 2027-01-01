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

Use a disposable checkout and a dedicated PostgreSQL database. Check the connection and the generated
database name before running tests. Template creation empties the database. PHP fallback runs trusted test
code with the permissions of your user.

```bash
composer require --dev laravel/octane nikic/php-parser:^5
cargo laravel-test suite init
cargo laravel-test suite doctor
cargo laravel-test suite test
```

Octane is only for the tests: its worker boots the application, and no server starts. The application needs
no `octane:install`.

`init` writes `laravel-testing.toml` from the project's `phpunit.xml` and `.env` files, puts the Rust tests in
`tests-rust/` and reminds you to ignore `.laravel-test/`. It replaces no configuration. `doctor` boots the application
and checks PHP, Octane, the parser, `rustc`, `rustfmt`, the application's key, the database configuration and
the files that Vite builds, and says what to do about each one that fails.

What a new project meets first:

- The suite needs a database of its own, with a name that says so: a PostgreSQL database ending in `_testing` or `_test`.
  Review the name and connection before running. Template creation empties that database.
- A test estimated to generate more than 8 MB of Rust goes to PHP when fallback is enabled.
- A file whose Rust does not compile stops the build, which names it. Leave it out with `skip` in
  `[translate]` until that is fixed.
- A test that waits for ever, such as for a lock that its own transaction holds, would stop the run: `init` writes
  a `timeout` of 300 seconds for each case.
- `init` turns `split_isolated` on: only cases that need their own process run alone.
- A page with `@vite` needs `npm run build` before, as in Pest.

## Run

While you work, run one file or folder. Add as many as you need:

```bash
cargo laravel-test suite test tests/Feature/Invoices
cargo laravel-test suite test tests/Feature/Invoices/InvoiceCreateTest.php
```

If a worker reports only the exception class, run `cargo laravel-test suite test FILE`
with the affected test file. This phase sets `UNIT_SUITE_DETAILS=1` to show exception
messages. Other phases set it to `0` because messages can contain application data.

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

The runner checks each result against the active Rust case IDs planned for its batch.
A repeated ID or one outside that batch fails the command before retries, even when
the total matches. Different batches can use the same local ID.

Each suite binary writes verdicts to its own temporary file in the run queue. PHP
output and assertion messages can still look like results on screen. They have no
effect on the counts, timings, failure list or retries. After upgrading, rebuild
old binaries before using `suite run`. A missing results file leaves those cases
unreported and fails the run. If a binary dies during a write, complete records
still count for `--failed` and the partial record fails the run. The queue assumes
trusted tests. Code that deliberately edits files can change the results.

### The order of the cases

A run starts the longest cases first, by the durations of the last ones, so the same command can run the
cases in another order the next day. To find the cases that depend on the others, shuffle them:

```bash
cargo laravel-test suite test --shuffle
cargo laravel-test suite test --shuffle --seed 5120 --workers 4
```

The run prints the second line, which repeats it. The seed gives the order of the batches and of the cases
in each one. With one worker they run in exactly that order. With more, each one takes the next case when it
is free, so which cases share a PHP process also depends on how long they take.

The seed gives the numbers that PHP draws too, with or without `--shuffle`: before each case the runner
calls `mt_srand()` with the seed, test file and full name including the dataset. Faker, `rand()`, `shuffle()` and `array_rand()`
then give a case the same values whatever ran before it. Each run takes a new seed and prints it, and
`--seed` repeats a case that failed by chance. `random_int()`, `Str::random()`, UUIDs and the clock are
not covered. The same seed works with `--failed`. `--retries` draws other numbers each time.

A case that calls `pcntl_fork()` copies the seeded generator into each child. Their first `mt_rand()`
draws can coincide even when the parent has drawn nothing yet. With Pest this usually happens only
once the parent has used the generator. Seed each child explicitly if it needs its own sequence.

`--shuffle` and `--seed` go with `test`, `run` and `pipeline`.

### Which case makes another one fail

When a case fails in the suite and passes alone, ask for the reason:

```bash
cargo laravel-test suite bisect "tests/Http/Api/ApiCaptchaTest.php: registration requires captcha"
```

```text
It failed in that run, after 7 cases in its PHP process and 7 in its worker
  alone: passes (3.5 s)
  after the 7 cases in its process: fails (4.3 s)
  after 3 cases: fails (3.9 s)
  ...
tests/Http/Api/ApiCaptchaTest.php: registration requires captcha fails after tests/Http/Profile/ShowTest.php: guest does not see captcha, because of static Symfony\Component\HttpFoundation\Request::$trustedHostsRegexps (not set → [0: '{(?|(?:^(.+\\.)?example\\.com$))}i'])
```

A part of the name is enough when only that case has it. Each run writes what every worker ran, in order, to
`orders/` in its output folder, which keeps the last 20 runs. The command takes the newest one where the
case failed, and repeats on one worker what ran before it with fewer cases each time, first those of
its PHP process and then those of its worker, which share the databases. Then it compares the state of
the process before the case with the one after a case that does no harm, and gives the old values back, a few at a
time, until it knows which one matters. What it cannot give back it lists as possible: rows, sequences,
files under `storage/`, Redis keys, objects in static properties, handlers.

After a failure with preceding cases, the command runs the case alone again. A new PHP process
can still see committed rows, files or Redis keys. If the result alone changes, or a repetition gives
no result, the search stops. A failure alone can also come from an earlier run. Check the starting
state before repeating the search. Different results with different seeds are observations only.

When the order does not repeat the result, the command lists nearby cases on other workers.
It also looks for an order that made a case pass when it now fails alone. Records made before
the change to seeding by dataset need a new run.

The tests have to be the same as in that run. After `pipeline` or `run`, give the same `--output`, and
`--cache` to compile nothing again. `--order FILE` reads the record of another machine, such as one that a CI
job keeps.

### Shares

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
| `build` | Compiles the tests. `--cache DIR` keeps the binaries of unchanged batches. After each build it drops its own entries that no run has used for two weeks and, past `LARAVEL_TESTING_CACHE_MAX_SIZE` (20G by default, 0 for no limit), the least recently used ones, and leaves any other file of `DIR`. |
| `run` | Runs the compiled tests. |
| `pipeline` | Compiles and runs at the same time. |
| `bisect` | Finds the earlier case that makes one fail. |
| `rust` | Runs the tests of `[rust]` against the application in Rust instead of PHP. |

Larger groups share a binary and cache each batch as a library. A batch running alone
can link that library when the generated source, compiler, flags and runtime still match,
even when the partial run uses a different output directory. Otherwise one invocation of
`rustc` compiles and links the batch directly. This saves work on successive edits, but
the next grouped build needs to compile the changed batch as a library. In either case
the runner checks the list of cases in the executable before a worker can take the batch.
With LLVM the runtime library omits bitcode because batches link without LTO. This reduces
both the disk space and the bytes verified on a cache hit. Forge keeps its default flags
because disabling bitcode produced a larger library with Forge 0.2.3 on Linux x86_64.
The build keeps libraries and their sidecars in a temporary directory until linking
finishes. The cache keeps its own links or copies of reusable libraries. Count hard links
once when measuring the output and cache together. Existing output from older versions
is left alone.
The embedded translator digest is shared only within one invocation. Application inputs are still checked on every run.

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
OPcache at the same time: update it. If PHP crashes, or anything else ends its process, the
run says so with the signal and the test.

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

A change to `phpunit.xml`, to `composer.lock` or, in `tests/`, to `Pest.php`, `TestCase.php`,
`Helpers.php`, `Expectations.php` or the folders `Helpers/` and `Expectations/` refreshes all the
answers. The lock file travels with the answers, even when Composer installs the
packages in a different folder: install them before the run. Run `suite contexts` again after a
change to another base class, to another file that calls `uses()` for others, such as one that `Pest.php`
or Composer includes, or to dependencies outside the lock file. `uses()` and groups that depend on the machine, such as
`if (getenv('CI'))`, are not supported: the answers of one machine are used on the others.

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
| `database` | required | `DB_DATABASE`. Use `test` or `testing` as the last word, optionally followed by `.sqlite`, `.sqlite3` or `.db`. SQLite also accepts `:memory:`. |
| `databases` | `[database]` | The databases that each worker gets a copy of. With `[template]`, each name must end with `testing` or `test`. |
| `contexts` | `contexts.php` in `tests` | The map with the PHP class that each test file runs in. The runner writes it. |
| `workers` | CPU cores | PHP processes that run cases at the same time, at most. The runner estimates case time from `--timings`. With in-memory SQLite, automatic selection also respects the CPU capacity available to the process and keeps the smallest pool near its fastest estimate. Each extra worker needs its own heap and database. `--workers` sets the number directly. |
| `pools` | 1 | Parent processes. `workers` must be a multiple of it. Each one has an OPcache of its own, some 150 MB or more in a large application. A run has no more of them than batches, and one when `workers` is not a multiple. |
| `shared` | `["tests/"]` | Folders whose cases reuse one PHP process for each batch. |
| `isolated` | `fork` | A case that needs its own process starts PHP (`process`) or forks the booted slot (`fork`). |
| `cached_boot` | `true` | Cases boot from configuration, routes, event listeners, commands and `blade-icons` sets read once. A folder of the application, but not `storage/`, that a package lists while it boots is listed once for each process. Laravel does not load the route files then: when they register anything else, such as a `Route::bind()` or a middleware, the run says so and each case loads them. |
| `split_isolated` | `false` | In a `shared` folder, only the cases that need their own process run alone. The others of their files reuse one, as in the rest of the folder. Off, a case that needs its own process gives one to every case of its batch. |
| `codegen` | `"forge"` | The code generator of the compiled tests. With `"forge"`, [Forge](https://github.com/0xtlt/forge) generates the code instead of LLVM where a release of it is known (Apple silicon and Linux with glibc on x86_64 or aarch64): a build takes about a third less CPU. The first build of a machine installs Rust 1.101.0 with rustup and downloads the release into `~/.cache/laravel-testing-rs/forge`, checked against its digest. When any of it is missing, or cannot compile a small program, the batches compile with the `rustc` on PATH, as with `"llvm"`. If Forge fails later, on a batch, the run stops: set `"llvm"`. On a CI that starts each job with an empty home, keep that folder and rustup's toolchains between jobs, or the archive (54–75 MB) and the toolchain are downloaded each time. `suite rust` builds its crate the same way, in `.laravel-test/rust/target/forge`: a cold build takes about half the time and a third of the CPU, and the tests run as fast. It uses Rust 1.101.0 also when there is a `rust-toolchain.toml`, and LLVM when a cargo configuration has `rustflags`. `LARAVEL_TESTING_CODEGEN` overrides it. |
| `rust_data` | `false` | `suite test` makes the rows of the factories, and asks for those of `assertDatabaseHas()` and the like, in Rust on PostgreSQL. SQLite supports plain-table assertions. See [The data in Rust](#the-data-in-rust). |
| `reuse_postgres` | `true` | Each connection name of the worker database keeps its PostgreSQL session between cases, after `DISCARD ALL`. It also applies when a package binds its own connector. |
| `[template]` | none | Build the suite database once and copy it for each worker, without hooks. See below. |
| `parallel_prepare` | `false` | The `prepare` hook copies the worker databases at the same time, in one child process per worker. Turn it on only when the hook does not lock the database. |
| `unprepared` | `true` | Send queries without server-side prepared statements. |
| `hooks` | none | A PHP file that returns `boot`, `prepare`, `pool`, `application` and `open` closures. |

The test files are those of the `<testsuites>` of `phpunit.xml`, `phpunit.dist.xml` or `phpunit.xml.dist`, and
the usual `tests/**/*Test.php` files. Module paths support `modules/**/tests` (zero or more levels).
Explicit `<file>` entries and custom suffixes ending in `.php` add files. Absolute paths, `.`,
parent paths and other suffixes cause an error. The XML must be UTF-8.
Suite selection ignores `<exclude>`, `prefix`, `phpVersion` and `defaultTestSuite`.
Naming `tests/Browser` or the entire `tests` directory in the XML includes matching browser files.
The Rust of a file outside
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

With `untranslated = "php"`, tests left out of translation by `skip` also run in PHP. Each runs in the
same processes and databases, in Pest's own class of its file and by PHPUnit's `TestCase::run()`: with the hooks,
data sets and expected exceptions of Pest. It takes what it takes in PHP. `--report` has them under
`whole_in_php`, and the summary says how many they are. Browser tests need the server of Pest's plugin.
Check `untranslated` in the report for their names. In this mode Pest inventories every selected file, even when the translator found no problems.
Missing discovery fails translation. Unreadable data sets and unsupported dependencies produce a failing case so the other tests can run.

A data set that PHP computes, such as `->with(fn () => glob(...))`, has no rows in the source. For the files that
have one, the translation asks Pest for the names of the rows, and each case takes the values of its row
from PHP when it runs. When the rows are others by then, the case fails and says to translate the file
again: `suite translate tests/Feature/ExampleTest.php`.

Cases that change files in the application's folders, such as `resource_path()`, or in a disk of
`Storage` that is not a fake, run one at a time across test files. Cases acquire their `[[limits]]` permit first. What counts is the code of
the test, its hooks and its helpers: for files that only the application writes, add a `[[limits]]`.

`[env]` sets environment variables. `[ini]` sets php.ini values for the processes that run cases.
The runner turns on the tracing JIT (`opcache.jit = "tracing"`, `opcache.jit_buffer_size = "128M"`);
`[ini]` replaces either value, for example `"opcache.jit" = "disable"`. Before PHP 8.5 both stay off,
as is said below. A run with less than
15 s of cases leaves OPcache and its JIT off, which cost it more than they save. Do not use the `function`
mode, which can hang PHP 8.5 on ARM.

It also turns off PCOV (`pcov.enabled = "0"`), when PHP has that extension: PHP has no JIT while PCOV is on,
and `suite test` reads no coverage. `"pcov.enabled" = "1"` in `[ini]` leaves it on.

With PHP 8.5 or later, when there is a `.laravel-test/` folder, as `suite test` makes, a run with less than 40 s of cases keeps
its PHP compiled in `.laravel-test/compiled/` instead, in OPcache files, and the next run starts from
them: about 100 MB for a large application. What was compiled before the last change of a file goes at the
start of each run, also when the file kept its date, and with it what is in a folder that changed: a suite
that writes directly in `app/` or `database/` has them compiled again in each run. Other packages, PHP extensions or settings use
another folder, and one without use for two weeks goes. It can be deleted at any time. An `opcache.*`
value in `[ini]` turns this off. Before PHP 8.5 the first process that compiles a file with
OPcache misses the warnings of the compiler, which Laravel turns into exceptions: a case could pass
where Pest fails. The pools run without OPcache there, also in long runs, which can take longer.
`"opcache.enable_cli" = "1"` in `[ini]` turns it on, with that risk.

When the processes do not share OPcache's memory, each pool loads the classes of Laravel and of the test tools
that its processes loaded before, so that the next ones find them there. Their names stay in
`.laravel-test/compiled/classes.json` for the next run, where the runner keeps PHP compiled in files. Those of the
application and of its other packages are loaded by each process, as before. So are those that a test
doubles by their name, as with Mockery's `overload:` and `alias:`.

Laravel makes a login that fails, and each step of a password reset, last 200 ms, so that their time does not say
whether the user exists. The runner does not wait there. A `Timebox` of the application waits, and `Sleep::fake()`
and `Sleep::preventStraySleeping()` see all of them.

PHP looks for unreachable cycles of objects between cases, and not during one: while a case runs, nearly
all it could look at is in use. A case that holds half of `memory` gets PHP's own collector back at its
next step. One that fills the rest of it in a single step fails with PHP's `Allowed memory size`: raise
`memory`, or set `"zend.enable_gc" = "1"` in `[ini]`, which leaves PHP's own collector on for all.
Until then `gc_enabled()` is false inside a case, where Pest has true.

When `laravel/nightwatch` is installed, the runner sets `NIGHTWATCH_ENABLED=false`, as the `phpunit.xml` of a new Laravel application does:
Nightwatch would trace every case for an agent that is not there. `phpunit.xml`, `.env.testing` (or `.env`
without it), `[env]` or the shell can set another value. Pest, when nothing sets it, runs with Nightwatch on.

A `boot` hook can keep the suite database between runs: `Suite::freshTemplate($app, $build, $paths)`
runs `$build` only when the files under `$paths` changed. A `prepare` hook can copy it with
`Suite::copyDatabase($pdo, $template, $copy)`, which drops the previous copy once the pools run.

With `[template]`, the runner builds the suite database once and copies it for each worker.
It supports PostgreSQL, SQLite, MySQL and MariaDB.

```toml
[template]
seeder = "Database\\Seeders\\RolesSeeder"
```

It creates the database when it is missing and runs `migrate:fresh` on it: with that seeder, with
the default one (`seed = true`) or with none. Everything in `database` is dropped first, and the
other `databases` are created again where supported, so each name must end with `testing` or `test`. The next runs keep the template while the
inputs are the same. These include the
folders of migrations and `database/`, the PHP files loaded by the end of the build, `.env`,
`config/`, `.env.testing`, `composer.lock`, `vendor/composer/installed.json`, `[env]`, the `<env>` values of `phpunit.xml`, the shell's for the
names of these files, the PostgreSQL role or MySQL/MariaDB account, the PHP version and the loaded ini files. Of `phpunit.xml` and the shell, not
what only says how to reach the server: `DB_HOST`, `DB_PORT`, `DB_SOCKET`, `DB_DATABASE` and
`DB_PASSWORD`. A name whose value is new on every run, such as a CI job's token, builds it again
each time. Another variable of the shell does not count, nor do these files when they are named
pipes. Name one that a migration or a seeder reads in `[env]`, which gives it a fixed value, or in
`phpunit.xml`, where the shell's wins. Name in `paths` what a seeder reads elsewhere, such as a JSON
file. The runner compares the inputs before and after the build. When a file changed since PHP
started, including in the same second, it leaves the template unmarked and the next run rebuilds it.
Dates that a seeder takes from the clock stay as they were built. The copies are made at the
same time and replace Laravel's parallel testing callbacks: a variable or folder that those prepare
goes in `[env]` or in a hook. A `prepare` hook replaces the copies.

Without a template or custom preparation hook the runner tries to create missing server
databases for a worker after project process callbacks and before its first case. It leaves existing databases in place.

#### MySQL and MariaDB

Use a dedicated local test server. Names such as `testing` and `shop_testing` are accepted.
For example, set `database = "shop_testing"` at the top level and `DB_CONNECTION = "mysql"`
in `[env]`. Grant the test account all schema privileges on the suite database and on
`shop_testing_test_1`, `shop_testing_test_2` and so on. The runner replaces these databases.
Keep other clients away for the whole run, including background jobs started by tests.
No access to the data directory, global privileges or server plugins is needed.
With `[template]`, a dedicated session holds a server-wide `GET_LOCK` for the database name
through the entire run. The controller prints its PID and MySQL session number. A competing
run reports that session and stops before touching the databases, even through a host alias.
This advisory lock only coordinates cooperating runners on the same server. If the lock
session disconnects, the server releases it and a second run can start while the first is
still using the databases.

Only with `[template]` does the runner redirect named MySQL, MariaDB and SQLite connections
whose URL selects the suite database. MySQL and MariaDB aliases follow the server's
`lower_case_table_names` setting. Redirection happens after application boot. Rows inserted
by a provider at boot through such a URL go into the suite database and can reach other
workers. Avoid these writes. The default connection must use the configured database without
a URL.

MySQL and MariaDB migrate the suite database once. Between runs the runner checks the build
inputs and the database itself against a mark in `storage/framework/testing/mysql-*.template`.
The mark holds a digest and the names of the files checked. No application table is reserved.
A missing mark, a changed definition, next id or seed row, or a new configuration causes a rebuild.
If the directory is unwritable, reuse still works within the run. Each worker uses a private
connection to replay `SHOW CREATE TABLE` in its own schema. This keeps foreign keys, table
options, indexes, partitions, comments and column definitions. `CREATE TABLE ... LIKE` loses
foreign keys. With foreign key checks off in that session, `INSERT ... SELECT` copies the rows,
including Laravel's migration history, explicit zero ids and invisible columns. Generated columns
are recomputed. The runner checks the result before letting Laravel skip a migration.

With hundreds of simple tables, copying and checking can take longer than migrating.
The runner reports once per run if a worker copy with verification or a refresh check with
repairs takes longer than the measured `migrate:fresh` that built the template. The mark
keeps this time for reuse. Concurrent load and changes in server speed affect the comparison.
Measure the full suite without `[template]` before deciding. No extra migration runs for timing.

Use one database, InnoDB tables and small deterministic seeds. Views, triggers, stored routines,
events, cross-schema foreign keys, external storage, replicas, multiple suite databases and more
than 1,024 initial rows in any table fall back to Laravel's migrations. The runner remembers
a seed above the limit until the build inputs change, so subsequent runs migrate only in the
workers. A diagnostic on stderr
also explains when the runner cannot verify the schema. In particular, metadata can hide objects
from an account with limited grants. The runner checks direct grants for SELECT, SHOW VIEW,
TRIGGER, EVENT and EXECUTE. Grants through roles alone can lead to a conservative fallback.
Use `[[fresh]]` for migrations that depend on the name of the database, the worker, time or
random data. As on the other engines, copying shares the values produced by the template build.

A normal `RefreshDatabase` rollback does **not** give back an auto-increment id. The next case
in that PHP process sees the gap, just as in Pest. Resetting the counter after every case can
hide failures. A new process, a commit, or an implicit commit from DDL or `TRUNCATE` can make
Laravel request another migration. At that boundary the runner checks the worker before boot
and again when Laravel asks to migrate. It compares definitions including next ids, probes the
initially empty tables with `EXISTS`, and compares the initial rows of populated tables with a
bounded read, including duplicates. This catches changes from a second session. It replaces
changed rows with `DELETE` and `INSERT ... SELECT`, resets counters with `ALTER TABLE`, and
recreates tables whose definitions changed. A different table list or database collation
requires a new database. A connection already open on a changed copy can carry session state,
so Laravel migrates instead.
This follows Laravel's refresh decisions. A case that commits and opens another transaction
before teardown can fool Laravel itself. As in Pest, cases split between processes cannot depend
on the same sequence of ids as a single process.

Each process still boots PHP application state and each case still runs Laravel setup, a
transaction, application queries and teardown. MySQL connections are opened by Laravel. The
PostgreSQL options `reuse_postgres` and `unprepared` do not change them. More isolated processes
mean more refresh checks. Measure `shared`, `cached_boot` and the worker count on the actual suite.
A tiny suite can spend more time building and checking copies than it saves in migrations.

On a disposable server, measure the cost of syncing redo and the binary log. With
`innodb_flush_log_at_trx_commit=2` a crash can lose recent commits. `sync_binlog=0` leaves flushing
to the OS. Starting with `skip-log-bin` removes binary logging and its recovery and replication
history. Do not use those settings on a shared or valuable server. Size `innodb_buffer_pool_size`
for the active data and indexes across workers, leaving memory for PHP and compilation. Once the
working set fits, a bigger pool may save nothing. The runner changes none of these settings.

Run `DB_USERNAME=suite bash migration/verify-mysql-template.sh` against a disposable local service
with privileges on `testing%.*`. Set `DB_SOCKET` or `DB_PORT` and, if needed, `DB_PASSWORD`. The
script checks both the SQL copier and the number of migrations in a translated Laravel suite.

#### PostgreSQL and SQLite

Use a direct PostgreSQL connection or PgBouncer session pooling. Replacing a copy requires a
session lock across several commands. The controller waits up to 30 seconds for an interrupted
copy at startup. Between cases the worker waits up to 5 seconds, then reports the timeout and
lets Laravel migrate. Cleanup skips a busy copy and continues with the remaining workers.

PostgreSQL waits for the disk at each commit and for each file of a copy, which are some hundreds. The run
that builds the template measures that wait, and says so when it takes a millisecond or more: then a server that
has only test databases runs the suite faster with `fsync = off` and `full_page_writes = off` in its
configuration, a fifth less time in suites of 40 s with waits of 2 ms. If that machine stops, all the
databases of the server can be lost, so the runner never changes it. With a fast disk they save nothing.

An application can read a part of its configuration from the database as it boots, as with
`spatie/laravel-settings`. If the one that boots with the new template has another configuration than the
one that built it, the runner builds it again. Each build runs in a separate child process so that
the second seeder starts with the same static state and the controller keeps its own Eloquent connections.

The tables of a PostgreSQL template and of its copies have `autovacuum_enabled = false`. While the rows of a
case are not committed, autovacuum would record that their tables are empty, and PostgreSQL would then
take a second for a query that joins some hundreds of them.

With `database = ":memory:"`, Laravel owns the single SQLite connection and migrates it in
each process. A `[template]` section reports that fallback. No file named `:memory:` is created.
To share a template across processes, give `database` a file path, absolute or in the application, such as
`/tmp/shop_testing`, with `DB_CONNECTION = "sqlite"` in `[env]`. A suite whose `phpunit.xml` says `:memory:` can
run on a file this way, and then its processes do not migrate. The copies are beside it, and so is a file
with its name and `.template`, which tells what built it. The runner compares the files whole, and copies
the template's again when a case has changed the worker's. The mark includes the contents of every
SQLite template. The runner excludes its own files when it scans the application's `database/` folder.
With persistent SQLite connections, including read connections, Laravel migrates. PHP can reuse a
handle to the previous file even after Laravel disconnects it.

PostgreSQL copies the contents of a database, including large objects and tables with forced row security.
When the role cannot compare them, the runner requests a new copy for each refresh. If replacement
fails, Laravel migrates. PostgreSQL does not copy database-level privileges or settings made with
`GRANT … ON DATABASE` or `ALTER DATABASE … SET`. Avoid `[template]` if your migrations rely on them.

`RefreshDatabase` and `LazilyRefreshDatabase` do not run `migrate:fresh` on a copy that is still
what the template held: the case starts with the template's tables and rows. On PostgreSQL, once per process, before
the application of the case boots and again when Laravel is about to migrate, the runner compares every
table and the catalogs of each database with the template, row version by row version (some
milliseconds), and sets the sequences to their first values: cases that rolled back changed nothing
else. It compares them again only when some transaction of the server has committed since the last time.
After a case that committed a change, the runner replaces the worker's databases with new copies. When it
cannot, because the case has already connected to them, Laravel migrates as always. It migrates too when
`migrate:fresh` could build something else:

- another seeder, `$dropViews` or `$dropTypes`
- a test case with its own `artisan()` or its own version of the method that migrates, or with a
  trait in `uses()` that has private members
- a configuration or a folder of migrations that the test case, `setUp` or the `pool` or
  `application` hook changes before Laravel migrates: the template has those of the application
  without them
- a connection that still selects a suite database after redirection, for example a
  PostgreSQL URL or a connection added later by an application hook
- a listener of the migration events, but not of `SchemaLoaded` without a `database/schema` folder:
  Laravel sends it only after loading a schema file
- a run with `--tia-record`, whose map links each case to what its seeders run

The `[[fresh]]` files always migrate. Put there a file whose test case changes, before Laravel
migrates, something else that a migration or a seeder reads, such as a static property: the runner
does not compare it, and the next cases of that worker can start from the database that it built. `bash migration/verify-template.sh` checks it on a PostgreSQL server of its
own.

On macOS the runner sets `PGGSSENCMODE=disable` unless the variable is set: libpq otherwise asks
Kerberos at each connection, which can hang a forked process.
It also sets `MallocLargeCache=0` unless the variable is set, so that a worker gives back at once the
large blocks that a case frees, such as the pixels of an image.

Cases of one file can run at the same time, unlike in Pest. Within one run, workers, forked children and
fresh PHP cases share a locked clock for `uniqid()`. The runner installs it before loading the
user's `auto_prepend_file`. Limit the cases that share a fixed file or database:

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

In a run of 30 seconds of cases or more, with its databases ready by `[template]` or the `prepare` hook, each pool first
opens and closes an empty case of the test cases that the run uses most. The slots inherit what the suite works out once
for each process, such as its compiled routes, and the plain data in the static properties of its own classes. When that
setup fails, writes outside a transaction, leaves a connection open or loads a class that a test doubles with `overload:`
or `alias:`, the pool begins again without it, and a `NOTE` says why. `UNIT_WARM=0` leaves it out.

When a binary has no more cases to start, it gives its PHP processes back and the next binary
starts on them. A case's duration does not include the time that it waits for a process.

## What a case can leave to the next ones

The cases of a batch share a PHP process, as the tests of a run share one in Pest, and each has its own
application. What Pest leaves to the next test, a batch leaves too: static properties, macros, `putenv()`,
`ini_set()`, the umask, global variables, constants, files, rows that were committed and Redis keys. What
PHPUnit and Laravel put back goes back here as well: the working directory, the output buffers, the error handlers,
the time zone, Carbon's clock, the configuration, the container, the fakes and Mockery. A case that
fails ends its process, so the next one starts in a new one, unlike in Pest.

## Two runs at once

Builds take an exclusive lock on the output folder. Two `suite run` commands can read a build
at once. Only `test` and `pipeline` accept `--retries`. They also lock `retry/` during retries. Give each run a separate
`--report` path to keep both reports. A shared path keeps the last report published.
Concurrent runs need separate databases, except for SQLite `:memory:`, which each process owns.
The controller locks each name in `databases` on the default server, using the real file path for
SQLite. It stops if another run on this machine holds any of these locks, even under another user.

What a run writes to the temporary directory goes away with it. When a signal kills the command, its
folders, `laravel-testing-*` and `suite-*`, stay until a run that starts an hour later.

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

It boots the application, so its environment must name its databases, already migrated; it only
reads from them. It writes `models/`, `enums.rs`, `dates.rs`, `fake.rs`, `connections.rs` and
`report.json`. It adds no `mod` lines to your crate.
A file without its first line, `// Generated by ...`, is yours: it stays, and the report says so.

It reads PostgreSQL, SQLite, MySQL and MariaDB, and finds:

- **Models** in every folder that the application's Composer loads: `app/`, modules and packages of
  the repository. Those of packages under `vendor/` come too when the morph map, a relation, the
  configuration or the code of the application names them.
- **Tables** in any schema: `billing.invoices` in `$table`, the `search_path` of the model's
  connection, and the schemas of the tenants. A table that is not where its connection looks, and is
  the same in every schema that has it, is one of the tenants' (`in the schema of a tenant`). When
  those tables differ, the model is left out with the names of the schemas. Two schemas may have a
  table of the same name: each model gets its own.
- **Factories**: the one that `Model::factory()` gives (`newFactory()`, `#[UseFactory]`, folders,
  `guessFactoryNamesUsing`), or one whose `$model` is that model.

`--boot FILE` runs a PHP file when the application has booted, for one that chooses its tenant while
it runs. With stancl/tenancy, `tenancy()->initialize(App\Models\Tenant::first());` reads the models of
the tenant from its schema and the central ones from theirs.

A model with `$connection` gets `#[model(connection = "...")]`, which the application in Rust has to
define. `connections.rs` lists those connections and their models, and chooses the tenant:
`connections::choose("tenant", url, &["tenant_7"])` for a named connection, and
`connections::within("tenant_7", url, &["tenant_7"], async { ... })` for models without one.
`choose` changes the connection for the whole application: it is for a test or a process of one
tenant, never for a middleware. An application that serves several tenants at once is not supported
for models that name a connection that changes with the tenant.
A new row does not know its connection before it is saved: when a hook such as `creating` reads
other rows, create it inside `within`, not with `.connection("...").create()`, which only Rust
written by hand does. The hook would read those rows from the default connection.

laravel-rust tells a row by one column. A model whose table has a key of several, or none, creates
rows and asks for them; `row.this_row()` is the query of that row alone, to change or delete it, and
`update()` or `delete()` on the row itself stop with an error.

| From PHP | In Rust |
| --- | --- |
| Columns, casts, enums, `$hidden`, `$attributes` | Typed fields, enums and `Hooks::creating` |
| `belongsTo`, `hasOne`, `hasMany`, `belongsToMany` | Relationship fields, with their filters |
| `morphMany`, `morphOne` | `#[has_many]` and `#[has_one]` filtered by the type, by any key |
| `morphTo` | A method that returns a `Morphable`, the enum of the morph map |
| Through relations, polymorphic many to many | A method that returns the query |
| Scopes made of `where` | Functions that return a `Condition`: `User::query().filter(User::active())` |
| Other scopes: conditions, `when`, `whereHas`, an order, a limit | Functions of the query: `User::recent(User::query(), 5)` |
| The order of a relation, its pivot columns, its deleted rows | `lines_in_order()`, `tags_pivot()` and `user_not_deleted()` beside the relation |
| Factories and their states | `#[factory]` and its methods |
| A state that runs queries or creates rows | An `async` method that returns `laravel::Result<Self>` |
| `afterCreating` in a state | `after_creating` |
| Accessors that only read the row | Methods, `name_attribute()` when a column has that name |
| Mutators, also those that write other columns | `Hooks::creating` and `Hooks::updating` |
| Other public methods | Methods: plain when they read the row, `async` when they ask the database or change the row |
| Casts of the application and of packages | What PHP stores for each value of a factory or of an event; the field holds what the row does |
| `creating`, `saving` and `updating`, in closures and observers | `Hooks::creating` and `Hooks::updating`, with the methods and services that they call |
| `created`, `updated` and `saved`, in closures and observers | Listeners of `Created` and `Updated` that run at once, with what they call |
| `deleting`, `deleted`, `trashed`, `restoring`, `restored`, `forceDeleting` and `forceDeleted` | `Hooks::deleting`, a listener of `Deleted`, and the methods `trash()` and `restore()` of a model with `SoftDeletes` |
| `afterMaking` in `configure()` | `Hooks::creating`, for the rows of the factory alone |

`report.json` lists what has no translation, each with its reason: observers, casts to classes,
accessors and factory values that need a service, the configuration or the session, and what `configure()` does to a row after creating it. Nothing is left out without a line there. It is written
always: a model that fails is a `failed` line with its error, the others are translated, and the
command ends with 1. `difference` marks what is translated and behaves otherwise, such as
a relation without its order.

`models` in `report.json` says of each model its events, defaults, casts, accessors, mutators, methods,
relations, scopes, factory and states, each with `translated`, its name in Rust and the reason when it
has none. To ask whether a test may count on some of them:

```bash
cargo laravel-test models --safe ../backend-rust/src User::factory UserFactory::suspended Order::create Order.total
```

A name is a model (`User`, every write of it), a write (`User::create`, `update`, `delete`, `restore`,
`forceDelete`), a factory or a state (with every factory that it creates rows with), a method, a
relation, a scope (`User::active`) or an attribute (`User.total`); `-` reads one name a line. Each
answer has `safe`, `why` it is not, and `but`, what a test should mind: who is logged in, a global
scope, the cache, the log. The command ends with 0 when all are safe and 1 when one is not.

Eloquent stores dates in `app.timezone`, and laravel-rust reads and writes UTC. The models hold the
stored text, `Hooks` writes `created_at` and `updated_at` in that timezone, and `dates.rs` converts.
An `insert`, an `upsert` or an update of a query runs no hooks: give them `dates::now_as_stored()`. A
column whose default is `CURRENT_TIMESTAMP` takes the timezone of the connection.

A state may read what the definition and the states before it gave (`fn (array $attributes) => ...`),
and a parameter that is a model or its key (`User|int $user`) takes the key.
When a factory computes a column from another one, overriding only the second in a test stops with
`... is computed from its ...: give both`: laravel-rust does not say what a value was overridden with.
`with_subscription_id(id)` on the factory gives such a column and computes the others again.
`afterCreating` changes the row and not the model that `create` returned: call `refresh()` to see them.
A state keeps a computed column that an earlier state gave. A state written by hand that builds another
row of the same model, `drop(User::factory().create())`, forgets it: build that row before the factory.
A factory with `afterMaking` marks its rows with a date that no row has, `dates::MARK`, in
`created_at`, `updated_at` and `deleted_at`. The hook of the model takes the mark away and completes
the row. `insert()` runs no hooks, so it fails with such a factory, and a test that gives the three
dates turns `afterMaking` off.

What a listener does for an event is translated whole or not at all: in part it is left out, with the
first thing that has no Rust. It may write columns, create, change and delete rows by queries and
relations, attach and detach, loop over rows, call methods of the application and ask
`wasChanged()`, `getOriginal()`, `trashed()` or `isForceDeleting()`. Its listeners are in the file of
the model: an application whose library is not called `app` calls
`events.discover(env!("CARGO_CRATE_NAME"))` in `with_events`. The row that the test holds does not see
what they change: `refresh()` it.

`delete()` of laravel-rust takes the row away, as `forceDelete()` does. A model with `SoftDeletes` has
`trash()` for PHP's `delete()`, and `restore()`, each with its events in PHP's order.

In a hook nobody is logged in, so what it takes from
`Auth::user()` stays empty, and rows that it locks are read without a lock: both are a `difference`.

## The data in Rust

With `rust_data = true`, `suite test` runs the application in PHP and the data of its tests in Rust: the
models and factories of [`models`](#models-in-rust), as `suite rust` and `suite browser` use them. The same
line of a test, `Issue::factory()->for($project)->create()` or `assertDatabaseHas('issues', [...])`, then does
the same with both backends.

```toml
rust_data = true
```

The first run writes the models and compiles one more program, in `.laravel-test/data/`; later runs compile it
again only when the models, the factories or the schema change. One process of it serves all the workers. PHP
lends it the connection of the case, so its rows are in the transaction of the case, PHP sees them at once and
the rollback takes them away. On SQLite, Rust prepares `assertDatabaseHas()`, `assertDatabaseMissing()`
and count queries for plain tables. The PHP worker executes that SQL on Laravel's existing write PDO,
including for `:memory:` databases. SQLite factories, queries requiring Laravel's grammar, and cases
without an active transaction stay in PHP with a reason in the data report.

What belongs to the application stays in PHP, around each row: the events of the model and its observers, its
mutators and casts for what a test gives, its unique ids, and the `afterMaking()` of a factory's `configure()`
when it calls the application. Also what a step calls before the factory: `$this->owner()`, a function of the
test file, a facade.

When a state has no form in Rust and only gives values to columns, PHP says those values and Rust makes the row
with them. It is the same with a value that Rust does not know how to make, such as `Str::slug($name)`.

A step that Rust cannot make runs in PHP, as without `rust_data`. This is the case of:

- a factory whose `definition()` `models` does not translate (`report.json` says why), and a state that it does
  not translate and does more than give values, such as one with `afterCreating()`;
- a state that reads a column which the test gave before it, when the row has it in another way: a password that
  the model hashes, a date or a decimal. A state reads what the test gave, not what the database keeps;
- a model with a `$dateFormat` of its own, on another connection than the default one, or with a global scope
  that limits its queries at that moment;
- a case that counts, logs or listens to its queries, listens to the events of models, replaces the database with
  a mock, or has no transaction;
- a row whose event stops its insert by returning `false`, or takes one of its columns away;
- a question about the rows on a connection of PostgreSQL with a table prefix;
- a connection with TLS or GSSAPI, whose socket only PHP can use;
- the rows that the application itself makes, and those of the classes and traits under `tests/`.

The first time that Rust sees a step whose model has events, it makes it twice: once without the events, which it
takes back with the numbers that its rows took of the sequences, to know that it can make all of it. The events of a
row run once. Later, a step that fails in the middle and goes to PHP leaves a gap in the numbers of its sequences.

What the application registers with `DB::listen()`, such as a cache that forgets a table when it changes, hears of
each row that Rust writes: an `insert` with its table and columns, and nulls in the place of the values. A
listener that reads the values, and any of a test, leaves the rows to PHP.

One thing differs in the model that `create()` returns. A column without a cast has there what the test gave, as
with PHP; but what the factory's `definition()` gave is as the database says it: `'10.00'` where PHP has `10`,
until `refresh()`.

The run ends with the numbers of both, and the most common reasons for PHP:

```text
Factories: 12637 in Rust, 271 in PHP. Questions about the rows: 2095 in Rust, 217 in PHP
  73 in PHP: ...
  All of them: .../.laravel-test/data/steps.jsonl
```

Each line of `steps.jsonl` has who answered (`rust` or `php`), the step, the reason and its kind (`rows` or
`reads`). `LARAVEL_TESTING_RS_DATA_CHECK=1` asks each question about the rows to both, and adds a `differs` line
when their answers are not the same.

It does not make a run faster: a suite of 9,116 cases took 37 s without it and 42 s with it. It is there so that
the data of a test is the same code with the application in PHP and in Rust.

## Against the application in Rust

When part of the application moves to Rust (laravel-rust),
the same translated files run against it:

```bash
cargo laravel-test suite rust
```

`suite rust tests/Feature/UserTest.php` runs the cases of those files, and `--workers 1` runs
them one after another. Only the files with a case to run are compiled. With
`compile = "all"` every file of `[rust] tests` always is: another choice builds nothing, and
a run with a case to run compiles every translated file, but a large suite takes minutes and
gigabytes. Two `suite rust` of a project run one after the other. `--tia` chooses the files as it does for PHP, with the map or the
source graph, among those of `[rust] tests`. The map knows the PHP application only: a change to
the `[rust]` crate, its `helpers` or `schema`, or `laravel-testing.toml` runs every case. With
`--changed`, give their paths relative to the application (`../backend-rust/src/lib.rs`).

A case that skips itself (`$this->markTestSkipped('...')`) is not one that passed: the run counts it apart, in its total and in cargo's, and lists it with
its reason. It does not fail the run.

A run stops each case at the first thing that is missing. To know what all of them lack, before the port is finished:

```bash
cargo laravel-test suite rust --check
```

It runs no case and compiles nothing. It reads every step of every case, with what each one reaches (the hooks, the
helpers of the tests, the factories, the seeders and the listeners of the models), and looks for it in the source of the
evaluator, in the `helpers` of the project and in the source of the `[rust]` crate. Each case is one of:

- **ready**: the evaluator has every step. Some of them leave undone a part of `setUp()`, of a listener or of a double:
  the evaluator goes on without it and says so only if the case then fails.
- **class**: only classes of the application are missing, which the project has to register in its `helpers`. The same
  translation runs then: no PHP and nothing of the evaluator is missing.
- **port**: other parts of the application in Rust are missing, such as a route, a job or a command. Those that need a
  helper of the project too are counted apart.
- **translator**: it has a form of PHP or of Laravel that the evaluator lacks.
- **php**: it is about the source in PHP, such as an architecture test or a migration that the test runs by its file.
- **unknown**: it depends on a value that only a run tells, a missing step is in a branch that may not run, or the check
  couldn't follow the case to its end.

It prints the totals, how many are ready with and without the cases of **class**, and the reasons, first those that hold back most cases alone. `.laravel-test/rust/check.jsonl`, or
the file of `--report`, has each case with all of its reasons. It reads the PHP of the tests, so they have to be there.
A ready case may still fail: `--check` doesn't know the values, so it can't see that the evaluator, a helper or the
application in Rust refuses one of them. The ready cases that ask a helper of the project are counted apart.

The cases of `[[rust.not_applicable]]` are left out and counted apart, and an entry without a case is an error, as in a
run.

A hook that all the tests share can hold back all of them. `--assume 'Catalog::load'`, once for each, counts as if the
project had that helper, to see what is left behind it.

The last line has the time of each phase:

```text
Times: 27.3 s, 1.9 s preparing (tests 0.3 s, models 1.9 s), 1.1 s writing the crates, 4.7 s compiling, 19.6 s running the cases
```

`tests` is their translation, and `models` what PHP says of the application; both go on at once.
The workspace in `.laravel-test/rust/` has a crate for the evaluator and others for the tests, so that a change compiles
little:

| Change | What compiles |
| --- | --- |
| A test file | Its crate, which it shares with some 8 files of its folder, and the program |
| A helper, trait or support class of the tests, a language, a value of the configuration | The files translated with it, and the tables of the program (`facts.rs`) |
| A model or an enum of the application in PHP | The evaluator and every test |
| The application in Rust or `[rust] helpers` | The same, with the application |

The tests are translated again when they or their sources change. PHP reads the application again when something
changes in the tests, `app`, `database`, `config`, `routes`, `bootstrap`, `lang`, the environment files,
the other folders that Composer loads for the project, its packages or `[env]`.

Nothing in a translated file says which backend it runs on. The suite build compiles it against
PHP; `rust` compiles it again, with `cfg(rust_backend)`, into the cargo workspace in
`.laravel-test/rust/` that depends on the application's crate. Each case runs inside the Rust
test application (`laravel::Application::scope`): a request step goes through
`MakesHttpRequests`, and the steps that PHP answered are answered in Rust:

- **Factories.** `runner/factories.php` reads the application's factories with PHP-Parser and its
  models with Eloquent (table, key, UUID or ULID keys, timestamps, `$attributes`, `belongsToMany`,
  `hasMany` and `belongsTo` relations, casts of PHP, Sanctum's token model) and writes
  `factories.rs`. Each column keeps its PHP above it. Faker calls (`randomElement(Type::array())`
  of a pure expression too, `bothify`), constants, enums, `X::factory()` parents, `Str::`,
  `Hash::make` and `state()` translate. The names, companies and cities are as many as Faker's, so that two rows don't
  share one more often than in PHP. Other PHP of the definition (`fn (array $attributes) =>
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
- **The test case.** A case has the class that `uses(...)->in(...)` of `Pest.php` gives it, with its
  parents and traits: the values of its properties (`protected $tenant = 'acme'`), its methods, and
  with `rust_data` its `setUp()` and the `setUpName()` of its traits, whose PHP the evaluator runs.
  When it can't run one of those, the case goes on, and a failure names what `setUp()` left undone.
  The same holds for the `beforeEach()` that `tests/Pest.php` gives to a folder or a file
  (`uses(...)->beforeEach(...)->in('Feature/Chat')`): it runs after `setUp()`, before that of the file.
  A helper `<TestCase>::setUp` takes its place, by the class or one of its parents. The helper
  `<TestCase>::beginDatabaseTransaction` runs before anything else, as a multi-tenant project
  chooses its tenant there: `schemas(&["tenant_acme", "public"])`.
- **Encrypted casts.** `encrypted` and `encrypted:array` (and the like) columns are written and
  read as Laravel does, with laravel-rust's encrypter and the `APP_KEY`/`APP_CIPHER` of the PHP
  tests: `suite rust` reads them from `[env]`, then phpunit.xml's `<env>`/`<server>`, then
  `.env.testing` (never `.env`), into `signatures.rs`, so what Rust writes PHP decrypts and the other way round. A cast
  class of the application is the helpers `Class::set` and `Class::get` (given the value, the
  column, what the row has so far and the parameters of the cast); without them, writing or reading that column needs PHP.
- **Model events.** `factories.php` lists, for each model, the listeners of its events that are
  the application's code (observers, closures of its models; vendor listeners are left out) with
  their PHP, and its global scopes (the application's and SoftDeletes). A row that a step writes
  fires them as Eloquent does: in its order, until the first answer before a write (`false` stops
  it), with `isDirty()`, `wasChanged()`, `getOriginal()` and what a listener changes in the row,
  after the transaction for an observer that asks so, and not with `withoutEvents()` or
  `saveQuietly()`. The helper of an event, `Task::creating`, `Task::saving`, `Task::updating`
  (given the columns written and the model, and giving the columns back), `Task::created`,
  `Task::updated`, `Task::saved` (given the model), runs in place of all of them for that event. A
  listener stops at a class of the application that has no Rust form, and one of the queue doesn't
  run: a case that fails afterwards says `needs PHP (Task runs PHP on saving: TaskObserver@saving,
  which stops at ...); then it failed: ...`, and one that passes passes. A step whose
  row the model of the application in Rust writes runs its hooks and its listeners of `Created`,
  `Updated` and `Deleted`, and those of PHP only for the events that it doesn't hear. What the
  application itself writes has only its own. A listener that the test adds
  (`Task::creating(fn ...)`) hears the writes of the steps, and those of the application for
  `creating`, `created`, `updating`, `updated`, `deleting`, `deleted` and `retrieved`, for a write by
  the key of one row: what it throws before a write stops the write. One of before a write, or of `retrieved`, that
  changes the model needs PHP, as the application in Rust doesn't see the change. laravel-rust tells the SQL of a
  query and not its values, so a listener of before an insert that reads a value that is being written needs PHP, and so
  does one of another event once the application is entered. For an update, the case runs again: the first time tells
  the row that the update leaves, and the second one gives it to the listener before the update. The rows that a query read and the values
  that it was bound with are those that the relay in front of PostgreSQL saw pass: each value of an array of
  `id = ANY($1)` is a binding, as in the `in (?, ?)` of the builder. A listener of `retrieved` whose rows come without
  their key gets a model with the columns that the query read, and another column of it needs PHP. A listener that throws
  after the last query of a transaction has none left to fail: the case runs again with it before that query.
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
  are the helpers `Class->method`. `new` of another class of the application
  says that the application in Rust lacks it, until a helper makes it; `new` of one of a package needs PHP.
  An object with the helpers `Class->valid`, `Class->current` and `Class->next` is an Iterator: a `foreach` asks it for one
  item at a time, so what its body does is there for the next one. `Request::create(...)->headers` has `set`, `get`,
  `has` and `remove`. A helper that gets a function which PHP runs in the middle of its work gives it to
  `rust_backend::facades::before_queries(&function, |sql| ...)`, which runs it before the query that the second one
  picks; and `rust_backend::data::with_refused(|error| ...)` reads the last error of the database, as the application
  gets it, in a helper that catches the `QueryException` of what the test gave it.
  A helper that gets a `new Client(['handler' => HandlerStack::create(new MockHandler([...]))])` of the test calls
  `rust_backend::guzzle::answered_by(&client, "https://rates.test/*")`: the requests of the application to that address get
  the answers of the test, in their order, and its `Middleware::history()` has them.
- **Jobs and mails that wait.** A pushed job has `->afterCommit`, which is true because laravel-rust holds every job
  until its transaction commits, and `->chained`, whose jobs `unserialize()` gives. A mailable that waits in the queue is a
  `SendQueuedMailable`, whose helper `<Job>::mail` gives the mailable. `app('mail.manager')` and
  `app(Illuminate\Contracts\Mail\Factory::class)` are the mailer of the tests, whose `array` transport keeps what goes out
  from then on.
- **JSON:API.** `$this->jsonApi('type')` builds a request: `withData`, `withPayload`, `filter`,
  `page`, `sort`, `includePaths`, `query`, `withHeader(s)`, then `get`/`post`/`patch`/`put`/
  `delete`, sent with `application/vnd.api+json`.
- **Closures.** Arrow functions and `function () { ... }` closures are values: a step may keep one
  in `$this->make` and call it later, `($this->make)(...)`, or give it to `array_map`, `tap`,
  `->map()`. Their bodies may assign variables, `foreach` (also into `[$a, $b]`), `if`/`else`,
  `return`, `$n++`, `+=`, `.=`, `$list[] = ...`, `unset($list[$key])`, use `? :` and strings with
  `{$variables}`. A closure that the case's Rust registers (`app.register`) is called the same
  way. `DB::transaction(fn)` runs the closure in a transaction of the application's connection,
  which one that throws undoes. A request, a job or a command inside it joins it; with a command,
  what the application does after a commit doesn't wait for the one of the test.
  `DB::transactionLevel()` counts it, those that the application has
  open, and the one of the case. Listeners of `TransactionBeginning`, `TransactionCommitted` and
  `TransactionRolledBack` hear those of the application, and run right after their statement.
  In a listener of an email, which runs once the step is over, `DB::transactionLevel()` is the one
  when the email was sent.
- **Queries.** `Model::query()`, `Model::where(...)`/`find`/`count`… and `DB::table('t')` read the
  database: `where` (`=`, `!=`, arrays of columns), `whereKey`, `whereNull`, `whereIn`, `orderBy`,
  `latest`, `limit`, then `count`, `exists`, `max`/`min`/`sum`/`avg`, `value`, `pluck`, `first`,
  `get`, `update`, `delete`, `create`, `firstOrCreate`, `insert` and `insertGetId`; `toBase()`
  updates without `updated_at`. `DB::select($sql, $values)` gives rows without dates or decimals. A duplicate key throws `UniqueConstraintViolationException`, a
  `QueryException`. `$model->delete()` sets `deleted_at` under `SoftDeletes` and removes the row
  otherwise (`forceDelete()` always removes it); its `deleting` and `deleted` listeners run as the
  helpers `Model::deleting` and `Model::deleted`, or need PHP. `Schema::hasIndex()` reads the
  catalog, by the index's name or its columns, as `Schema::getIndexes()` does, and
  `Model::preventLazyLoading()` changes nothing. `$user->createToken($name, $abilities)` writes a
  Sanctum token: `->plainTextToken`.
- **Time.** `freezeTime()`, `freezeSecond()`, `travelTo()`, `travel(5)->minutes()`, `travelBack()`
  and `Carbon::setTestNow()` move the application's clock (laravel-rust's `travel_to`,
  `freeze_time`...), and `Carbon::hasTestNow()` says whether it is stopped. `Sleep::fake()` changes nothing, since nothing a test waits on sleeps in the
  application in Rust; asserting what slept needs PHP. `Storage::fake('disk')` fakes that disk of
  the application in Rust, which must define it. One that comes after the application has used a disk
  runs the case again with the disk faked from the start, and only empties it.
- **Doubles.** `Mockery::mock()` and `spy()` make a double that answers and counts its calls as Mockery
  does: `shouldReceive()`, `expects()`, `with()`, `andReturn()`, `andThrow()`, `once()`, `never()`,
  `byDefault()`, and the checks of `Mockery::close()`. It takes part when the project says where the
  application in Rust has a place for it: `Mailer::double` gets each double that a test binds as a
  `Mailer` (`mock()`, `instance()`, `swap()`), puts it there and calls it with `doubles::answer`;
  `Mailer::instance` is for a project that only tells the application to answer as the object does.
  `doubles::for_application` runs a closure of the test inside the application, which gets what the
  closure throws as its own error. The application doesn't take any other double: a case that checks
  that it gets no call needs PHP, and so does one that fails with it. The classes that a file declares exist
  only in PHP, and so does an MCP server (`Server::actingAs()`), which the application in Rust may
  not have; `resolve(Service::class)` needs a helper for the service.
  `DB::shouldReceive('commit')`, on a partial double of the connection, fails the commit of the application with what the
  double throws; other methods of the connection need PHP.
  When what is missing is only that place, `Mailer::lacks` says so: it gets the object and gives what the application
  would need, or null when the application already does what the object does. A case that fails with it then says "the
  application in Rust lacks ...", and needs no PHP.
  `Artisan::shouldReceive('call')` is such a double too: laravel-rust runs no command by its name, so `Artisan::double`
  puts it where the application begins its commands. What the test runs with `Artisan::call()` goes to it as well.
  Without that helper the case says that the application in Rust lacks it.
  `Mailer::takes` lists the methods of a facade that the application has a place for, where it doesn't have one for
  all of them. A double of `Bus`, or of its dispatcher, answers `dispatch()` and `chain()` as the queue connection of
  the application, without a helper. `app()->bind()`, `singleton()` and `scoped()` with a closure put there the double
  that the closure makes. A queue connection that the test names and the application doesn't have fails with the
  message that Laravel has for it. Broadcasts don't go to that double, as they don't in PHP. `app()->afterResolving(StoreRequest::class, fn)`
  runs its function once the request is valid: in each request whose route takes that class, right before the first query
  by which the application locks or writes in a transaction. It needs PHP when such a request does neither, as one that is
  refused, for a class that is no form request or that no route takes, for a route of a domain, and when the function reads
  the request. `rust_backend::steps::unheard` does the queries by which a helper gets its
  arguments ready, which `DB::listen()` and the query log don't tell. `expectsDatabaseQueryCount()` counts the queries
  of the application: a case that makes some of its own after it needs PHP.
- **Configuration.** The application in Rust reads its configuration once, when it is created.
  When a case's `config([...])` sets values that its application was not created with, the case
  runs again, from the start, in an application created with them (`with_config`); its rows roll
  back in between. It runs alone then, with the sequences of the database from their start, so that
  an id in a value is the same one again. The values that count are the ones set before the case's first request. A
  value that changes after a request or after a helper that called `reconfigured`, or that is another
  one on each run of the case, takes the case
  to another application, created with it, that has the database, the cache, the disks and the clock
  of the first. That needs PHP while the case has a fake or a double in the application, and for the
  settings of `database`, `cache`, `filesystems` and `session`. The helpers file maps each PHP key to the Rust
  configuration with `pub fn configure(config: &mut laravel::config::Config, key: &str, value:
  &Value) -> Result<()>`. `config('key')` and `config()->string('key')` read what the case set;
  `app.timezone` is UTC, as the steps keep their dates; another key is read by the helper
  `config`, or needs PHP; `config()->set()` sets as `config([...])` does. `putenv()`, `$_ENV` and `$_SERVER` change
  the environment of the case alone, never that of the process: what `$this->refreshApplication()` makes has it, and
  so does the application that `$config['from']['address']` of `$config = require config_path('mail.php')` is read from, by the helper
  `config.mail.from.address`, which gets nothing and gives what the application has in the place of that key.
  `refreshApplication()` needs PHP after a `config([...])` or with a fake, which it would forget. `$this->withHeaders()`, `withHeader()` and `withToken()` add headers to
  the requests after them, and `$this->json($method, $uri, $data)` sends any method.
- **HTTP client.** `Http::fake()`, with patterns that answer `Http::response(...)`, a status, a
  body or an array, and `Http::preventStrayRequests()`, use laravel-rust's client fake; the
  assertions (`assertSent`, `assertNotSent`, `assertSentCount`, `assertNothingSent`, `recorded`)
  read the requests it recorded: `url()`, `method()`, `body()`, `data()`, `header()`,
  `hasHeader()`. `recorded()` has the response of each one too: `status()`, `body()`, `json()`,
  `header()`, `ok()`, `successful()` and `failed()`; when only some of the requests got one, it
  needs PHP. A closure (`Http::fake(fn (Request $request) => ...)`) answers each request the
  application sends from the case's thread, with what it returns or a failed connection when it
  throws `ConnectionException`; what it cannot answer fails the case.
  An address and a form have no types, so what asks for the type of a value that came in one (`$request['page'] === 2`,
  `match`, a strict `in_array()`, `is_int()`, `expect($request['page'])->toBe(2)`) needs PHP when its text could be of a
  number or of a boolean. The evaluator follows such a value through variables, and not as the argument of another
  function, as an item of an array that the test makes or as a property: there it is the text. `==` and `toEqual()`
  read a number and its text alike, and take a boolean that was sent for its text too.
- **Mail, notifications and jobs.** `Mail::fake()`, `Notification::fake()`, `Queue::fake()` and
  `Bus::fake()` use laravel-rust's fakes, which Bus and Queue share, and `dispatch_sync` records
  too. laravel-rust lists what they recorded only in their `Debug` output (each record's type,
  whether it was sent or queued, and the addresses of its mail), which the evaluator reads; a
  listing it can't read needs PHP. A PHP class names the Rust mailable, notification or job whose
  type or name ends with its short name (`App\Jobs\SyncTask` and `app::jobs::SyncTask`), so two
  jobs, two mailables or two notifications of `app/` with one short name need PHP, and so does
  asking `Mail` or a selection of `Queue` for a name that no mailable or job of `app/` has or
  extends, such as an alias. A mailable with another name in Rust is of the class that its
  documentation names first as code, or that of its file when it is the only one there; without that, asking for any other class
  needs PHP once it was recorded. The class that a test names is read in full, by the imports of its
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
  PHP's fake of the bus keeps every batch, also one made of a list (`Bus::fake([SendInvoiceJob::class])`), and never runs
  what the batch does when it ends. A job that the PHP application makes only there waits in the fake too, whatever
  the application in Rust dispatches it in, and no assertion about jobs finds it. One of a batch that a test runs by
  itself (`(new CheckRowsJob($import, 0))->handle()`) does its part and no more, as in PHP.
  laravel-rust's fake records every job, also those that `Queue::fake([...])` and
  `fakeExcept([...])` leave out, and names them without saying what they are, so a case needs PHP
  when its application dispatched a job that PHP would have run (one the selection leaves out or,
  with `Queue::fake()`, one that isn't `ShouldQueue`); one whose `#[job(name = "...")]` isn't its
  class, or a listener that is neither its PHP class nor that in snake case (`send_receipt` of
  `SendReceipt`); mail, a notification or a listener to the queue with `Bus::fake()` alone; or a
  unique job before another `Bus::fake()`; and when one of the two is faked after a dispatch. With
  mail, a notification or a listener in the queue, or a chain that starts with a batch, what asks
  for every job or for a class that isn't a job of `app/` needs PHP. So does a test that gives a job to
  `Queue::push()` itself when `Bus::fake()` takes its class. Two differences aren't seen: a
  job that the PHP application gives to `Queue::push()` itself, which `Bus::fake()` doesn't have,
  and one dispatched in a transaction that rolls back, which PHP's fakes have and laravel-rust's
  don't. A closure in an assertion of mail may ask who gets it (`$mail->hasTo('ada@example.org')`); what else it reads of
  the mail, and a closure for notifications, needs PHP: the fake doesn't list it. `Queue::pushed(Job::class)->count()`,
  `Mail::sent(...)->count()` and `Mail::queued(...)->count()`, which the translation counts with,
  are read in a test too; anything else of what those list needs PHP.
- **Jobs.** A job is an entry of the application, as a request or a command is: `(new SendInvoiceJob($order))->handle(...)`,
  `SendInvoiceJob::dispatch($order)`, `dispatch_sync(...)` and `Bus::dispatch(...)` run the job of the application in
  Rust. It is the one whose documentation starts with the PHP class (`/// `SendInvoiceJob`: ...`), or else the one
  called as it, with or without `Job`; `suite rust` finds them in `src/jobs` when their module is public. Its fields
  get the arguments of the constructor by name (`$orderId` is `order_id`, and a model is its key).
  `withFakeQueueInteractions()`, `setJob(new FakeJob)`, `assertReleased()`, `assertFailed()`, `assertFailedWith()`,
  `assertDeleted()`, `failed(new RuntimeException('...'))`, `uniqueId()`, `$job->tries`, `$job->backoff` and
  `$job->timeout` work, and the closures of `assertPushed()` read the parameters, the `queue` and the `delay` of the
  jobs that the fake recorded. What the names don't tell, two helpers do: `SendInvoiceJob::fields` gets what the job
  in PHP has and gives the fields of the one in Rust, and `SendInvoiceJob::params` the other way round, or null when a
  job in Rust that stands for two in PHP is of the other. With `params`, `Queue` and `Bus` also know
  which of the two was dispatched. `SendInvoiceJob->dispatch` queues it as the application does, when it names the queue
  for each push, and answers false for a job that goes the usual way. `SendInvoiceJob::properties` gives those that laravel-rust has no option for, as
  `failOnTimeout`, from what the job does. A `ShouldBeUnique` job that a test dispatches twice under a fake is recorded once: laravel-rust says so when its
  `#[job]` declares `unique` or `unique_for`. When it doesn't, because the application takes the lock where it queues the
  job, two dispatches with the same arguments are one, the helper `SendInvoiceJob->uniqueId` tells it of the others, and
  what neither tells needs PHP. `SendInvoiceJob::method` and `SendInvoiceJob->method` are
  its own methods. `SendInvoiceJob::exception` tells `assertFailedWith()` the class of the failure: a RuntimeException made
  with a plain message can't be told from `fail('...')`. Services given to `handle()` are ignored when they are the container's; a double needs PHP. The
  job runs without the middleware of the queue, as in PHP, and `Attempt::connection()` is empty.
- **Session, users and facades.** `assertAuthenticatedAs()`, `Auth::user()`, `session()`, `assertRedirect()`,
  `assertSessionHas()`, cookies, signed URLs, `Crypt`, `Password::createToken()`, `Lang::get()`, `trans()`,
  `Exceptions::fake()`, `Embeddings::fake()` and `DB::listen()` are answered from what the application in Rust did.
  `Event::listen(JobProcessing::class, ...)` hears each job of the `sync` queue before it runs.
  A listener gets the SQL as Laravel's builder writes it. Where the application in Rust does the work of one of PHP's
  queries with another text, the helper `QueryExecuted::sql` gets the text it has and gives the one that PHP has, or
  null: it has to read there what the test asks about, such as the lock, so that a query without it isn't taken for PHP's.
  An application that inserts the rows of a model with SQL of its own, without `RETURNING`, says so with the helper
  `Attachment::written_by_hand`, so that `Attachment::creating()` and `created()` of a test hear those inserts.
  `Notification::assert...` needs an application that sends through `laravel::notification`: with another one the
  fake records nothing, so the step needs PHP instead of passing.
- **What the project says.** Four optional helpers tell what the names don't: `Session::headers`, given the user and
  the address, is what the application reads of the user before the guard; `Session::cookies`, given the values of
  `withSession()`, is the header of an application that keeps its own sessions; `App::getLocale`, given the headers, is
  the language of a request; `Server::abilities` is what a token of an MCP server may do.
- **Features of Pennant.** With its store `database` both applications read one table. With `array`, the usual one of the
  tests (`PENNANT_STORE=array`), the evaluator gives the application in Rust its store `memory`, so what
  `Feature::for($user)->activate(...)`, `deactivate()`, `forget()`, `define()` and `flushCache()` do is what
  `laravel::feature` reads, and the test reads what the application activated or found out. A flag is the feature with the
  same name, whatever its case and its dashes: `App\Features\NewDashboard`, `new-dashboard` and `new_dashboard` are one.
  A feature without a flag stays in the test; before the application runs, the helper `Feature::set` has to have taken it
  (the feature, the scope and the value), or the case needs PHP. So it does with a value that the flag doesn't take, and
  when something reads a value after a job ran: Pennant forgets its values after each job of a queue, and laravel-rust
  doesn't tell those from a job that runs at once. What the application answers for a scope that has no value yet is of its
  flag, which laravel-rust gives nobody by the key of the scope: the helper `Feature::value` (the scope, the feature) asks it.
- **Configuration.** `config('...')` without a helper reads what the application in PHP has, or its default when it has no
  such key. Setting a value that it has already changes nothing. One that laravel-rust reads on each request
  (`app.name`, `app.debug`, `session.lifetime`, ...) and another address, user or database of a `pgsql` connection go on;
  another driver and a key that neither side has a place for need PHP, or the `configure` of the project.
- **Container.** `app()->build()`, `bind()`, `singleton()`, `scoped()` and `extend()` with the classes of the test, and
  `forgetInstance()` of what the test bound or of anything before the application runs: laravel-rust makes its services
  once. `resolve(Hasher::class)`, `app('cache')` and the other names of a service of Laravel are what its facade calls.
- **Middleware.** `withoutMiddleware()` holds for a request that the middleware of its route would have let through as it
  was. Those of Laravel that only refuse are judged by the answer: a 401 under `Authenticate` or a 429 under a limit needs
  PHP. So does a text that `TrimStrings` would change, a model in the address without `SubstituteBindings`, a route with a
  session, and any middleware of the application, unless the helper `TestCase::withoutMiddleware` (the list of classes, or
  null for all) says that the application leaves them out. A route of the test takes `web`, `api`, `auth` for who is signed
  in, and the others of Laravel that refuse nothing; the application's own never run around it.
- **The current request.** Before any request `request()` is the one of the console, with `merge()`, `mergeIfMissing()` and
  `replace()`. A job or a command that runs after it needs PHP, for laravel-rust gives them no request.
  A helper may ask for it with `rust_backend::function("request", vec![])`.
- **Other guards.** `Auth::guard('admin')` tells whom the test signed in with it, until the first request: laravel-rust keeps
  one guard with a session. For a request the helper `Auth::guard` gets the guard and the user, and says whether it signed
  them in.
- **Views.** `view($name, $data)->render()` is the template of that name in the application in Rust, for data of texts,
  numbers and arrays. Without such a template, or with a model in the data, the helper `view` gives it.
- **Schedule.** `resolve(Schedule::class)->events()` has the tasks that the application in Rust lists with
  `schedule:list --json`: their `expression`, `command`, `description`, `timezone` and `onOneServer`. The list doesn't
  tell whether a task may overlap, so the helper `Schedule::overlap` gets its name and gives the minutes of its lock,
  false when it takes none, or null when it doesn't know it. `$event->run(app())` runs the command, or a task without
  one by the helper `Schedule::run`, which says whether it knew the task.
  `$event->isDue(app())` and `$event->nextRunDate($from, $nth)` ask the helper `Schedule::due` whether the scheduler runs
  the task at the time of the test's clock, with its `when()` and `skip()`: it gets the name of the task and gives a
  boolean, or null when it doesn't know it. A task that a last `.skip()` stops tells it without running. The helper
  `Schedule::told` gives, by name, the properties that the application has in another place than the list, such as an hour
  of another time zone or `runInBackground`.
- **Resources of JSON:API.** `resolve(Repository::class)->server('v1')->schemas()`, of laravel-json-api, has the types that
  the application in Rust registers, with the helper `Server::resources`: it gets the name of the server and gives, by
  type, how many resources a request without `page` gets, false when it gets them all unless it asks for a page, or null
  when the type has no pages. It has to read them from the server of the application, not from a list of its own.
- **Pictures of Imagick.** One of a plain `gray`, `grey`, `gray90`, `white`, `black` or `transparent`, made by `newPseudoImage()` or
  `newImage()`, is the JPEG (of one grey channel, progressive or not) that ImageMagick 7 writes, byte for byte, and so is the
  TIFF of one made by `newPseudoImage()`.
  With `addNoiseImage()`, uniform or random, it is a JPEG of about the same size. The rest of Imagick needs PHP.
- **Documents of Word.** `new PhpWord` with its sections, headers, footers, tables and texts without a style, the pictures of
  its sections and what `getDocInfo()` keeps, saved by `IOFactory::createWriter()` or `save()`, is a file whose text,
  headers and footers are those of PHPWord; it has no theme and no fonts. `(new TemplateProcessor($path))->getVariables()` reads the variables of one. The rest of PHPWord needs PHP.
- **Files that a package writes.** A spreadsheet, a PDF, a document of Word, a ZIP file, a picture or a signature is written in
  the temporary folder of the case (`sys_get_temp_dir()`, `tempnam()`). One that goes anywhere else, such as
  `storage_path()`, needs PHP. So does a number that PhpSpreadsheet shows in one way or another by its version, such as
  1234.56, and a function for `export()` of FastExcel that takes more than the row.
- **Programs and small objects.** `Process` of Symfony runs the program, with its folder, environment, input and time limit,
  and `mustRun()` throws the exceptions of Symfony with their texts. What the program leaves in the background isn't waited for. `Fluent`, `AnonymousNotifiable` and a class of a package
  that only keeps what its constructor takes need no PHP. Nothing of the application in Rust stays from one request to the
  next as in Octane, so its events and `Model::clearBootedModels()` do nothing. `hasGlobalScope()` knows the scopes that the
  model declares; whether PHP adds another one while it runs needs PHP.
- **Hashed names.** Laravel hides behind `md5()` the names that a test shares with it, such as the key of a rate
  limiter. `rust_backend::language::text_of_md5` gives a helper the text that the case hashed.
- **What stays in PHP.** A test that runs a class of the application itself (`resolve(PriceService::class)->total(...)`,
  `Money::parse(...)`) tests that class: its form in Rust is another program, so the project names it with a helper
  (`PriceService->total`, `Money::parse`). A test that reads PHP source, routes or migrations has nothing to test in
  Rust.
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

A test that runs a command which the application in Rust doesn't have needs no PHP: its case fails and names the command.
A step the evaluator cannot do fails its case with `needs PHP (why): code`. One that asks something of a class of the
application that no helper of the project answers needs no PHP. Its case fails with `the application in Rust lacks the
class App\Services\Ledger: register it in the project's helpers (resolve(Ledger))`, or with `lacks the method
Ledger->close()` when the class is there without it. A class is of the application when its namespace is in the
`autoload` of its `composer.json`. With the helper (`Ledger->close`, `Ledger::open`, `Ledger::resolve` or
`Ledger::__construct`) the same translated file runs. A run ends with both counts:

```text
Of 60 that failed, 21 need PHP, 32 lack a class of the application in Rust and 7 fail for another reason.
Need PHP: 21, or 53 with those that lack a class.
```

A request to a route
the Rust application does not serve answers 404, as it would in production: a case that asserts
that 404 passes without testing anything, so leave it out of `cases` until the route exists. Use
`cases` to run the cases that pass. The PHP of a step is evaluated recursively in a debug build,
so tests run with a 16 MiB stack (`RUST_MIN_STACK`) unless the environment sets one.

A test that reads the PHP source, a route file or a migration has nothing to say of the application in Rust. Declare
it with its reason, and it neither runs there nor counts as passed:

```toml
[[rust.not_applicable]]
tests = "tests/Architecture"            # a test file, a folder or a glob
reason = "the rules are about the PHP classes"

[[rust.not_applicable]]
tests = "tests/Feature/RoutesTest.php"
name = "it caches the routes"           # only this test, with all its data sets
reason = "laravel-rust has no route cache"
```

The run says how many there are in its first line (`812 of 812 cases, 14 don't apply`) and why in its last ones. In
PHP they run as always. An entry without a reason, whose `tests` matches no file of `[rust] tests` or that matches no
case is an error, so one that got old doesn't stay; a run of some files checks the cases of the entries whose files it
has. Don't declare here a case that fails, `needs PHP` or lacks a class: it would hide what the application in Rust lacks.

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
| `not_applicable` | none | The tests that don't apply to it, each entry with its `reason`. See above. |
| `compile` | `"selected"` | The test files that are compiled: those with a case to run, or `"all"` of `tests`. |
| `schema` | `pg_dump --schema-only` of `database`, without `migrations` | SQL that creates the tables of its test database. See below. |

The default schema leaves out Laravel's `migrations` table with its sequence and constraints:
laravel-rust creates its own, always with that name, before it loads the schema. Laravel's table
stays when `config/database.php` gives it another name, since nothing collides. A `migrations` table
with columns other than `id`, `migration` and `batch` is the application's own and stays too: the
cases then fail with `relation "migrations" already exists`, because laravel-rust needs the name.
When a test case in `tests/*.php` uses `DatabaseTransactions`, its cases begin in a database that
has its rows already, so the default schema has the rows of `database` too, and all its schemas.
For a test case in another folder, give a `schema` file.
A `schema` file is loaded as it is, so it must not create `migrations`. The raw output of `pg_dump`
does not load: it has commands for `psql` and empties the `search_path`.

A failure ends with the case's last request, `[last request: GET /api/users]`, which names the
route when the application in Rust does not serve it.

`[rust.env]` sets the test application's environment. Without `DATABASE_URL`, it uses a database
of its own on the PHP suite's server, `<database>_rust`. The `array` drivers of the PHP tests
(cache, session, mail) are laravel-rust's `memory` and the like, unless `[rust.env]` names others,
and `APP_KEY` is that of the PHP tests. Tests run with the crate's own
`Cargo.lock`, in a target folder of their own, `.laravel-test/rust/target` (ignored by git), whose
dependencies, the application included, build optimized (`opt-level = 3`): only the tests build
unoptimized, and a case runs several times faster than in a debug build. Each case that runs at a
time has a Tokio runtime with one worker, which it leaves to the next case. The crate's library registers the migrations (`src/lib.rs`), apart from the tests:
laravel-rust rebuilds its test databases whenever the crate that calls `migrations!` recompiles,
so they last until the schema changes, not until the next translation. The application reaches
PostgreSQL through a relay on `127.0.0.1` that the crate starts (`DATABASE_URL` points to it):
when a case's application closes its connection, the relay rolls the session back, runs `DISCARD
ALL` and keeps it for the next connection to the same database, so a case does not start a server
process. The savepoint that laravel-rust makes around each query of a test goes to the server with
the query, and not in trips of its own. `LARAVEL_TEST_NO_RELAY=1` connects directly, and so does a
`DATABASE_URL` that requires TLS, which the relay does not speak.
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

## Browser tests against both applications

`suite rust` starts no browser. `suite browser` gives browser tests the same property: one translated file,
whose flow, page and data are Rust, runs against the application in PHP and against its port to laravel-rust.
Nothing in the file says which: the command that builds it does.

```toml
[browser]
crate = "../backend-rust"             # the application in Rust; [rust] crate when it is left out
application = "app::testing::configure" # what gives its test application
tests = ["tests/Browser"]             # the default
helpers = "tests/rust_helpers.rs"     # as in [rust]
workers = 4
# database = "tests_template"         # PostgreSQL: a database already prepared, copied for each case; a new one by default
# boot = "tests/tenant.php"           # PHP that runs when the application has booted, before its models are read
```

`LARAVEL_TEST_JOBS` is how many processes translate the files, up to 8 by default. `1` translates one after another.

```bash
cargo laravel-test suite browser php                 # today, with the application in PHP
cargo laravel-test suite browser rust                # the same files, with the one in Rust
cargo laravel-test suite browser compare --report comparison.json
LARAVEL_TEST_BROWSER_ENGINE=direct cargo laravel-test suite browser compare
```

To reproduce one case, copy its exact `case` name from the report, including
`it` or the dataset label when present. Give its source file if more than one
file uses that name.

```bash
cargo laravel-test suite browser compare tests/Browser/MistakesTest.php --case 'it expects another text'
```

`compare` runs each case on both, one application after the other, and says one of these with both times:

| Verdict | Meaning |
| --- | --- |
| passes on both | The only one that is a pass. |
| fails on both | Both messages follow: read them, they may be of different steps. |
| only PHP passes, only Rust passes | The two applications differ. |
| can't be compared | A step needs PHP, or the test skips itself, on one side at least. The reason follows, with the failure of the other side. |
| the application in Rust lacks a class | The project has to register it. It isn't a pass, and it isn't what only PHP does. |
| didn't run | No result, or a failure before the first step of the case: no server, no database, old models. |

The command ends with an error unless some case passed and every other one passed, can't be compared or lacks a class,
without a failure on the other side, so read the count of those too. It has no `--tia`: the map knows the
tests of `suite test`, so give the files or folders to run. `--report` also has the SHA-256 of each file in Rust, checked before and after.
For each side that ran, `runs.php` or `runs.rust` gives the paths to its complete Cargo
`log` and case `results` JSONL. The command prints the log path if tests fail or
results are missing. The next run of that side replaces these files.

### Write a first browser case

In a Laravel project with Pest configured, install Pest Browser and its driver:

```bash
composer require --dev pestphp/pest-plugin-browser:^5 nikic/php-parser:^5
npm install --save-dev playwright
npx playwright install chromium
```

Include the browser folder in the Laravel test case in `tests/Pest.php` with
`pest()->extend(Tests\TestCase::class)->in('Browser');`. Write this in
`tests/Browser/HomeTest.php`. Use a path and heading your application serves.

```php
<?php

it('renders the home page', function () {
    visit('/')->assertPathIs('/')->assertSee('Welcome');
});
```

Run it with Pest, then [install the Rust runner and its browser](../README.md#install-from-a-trusted-checkout).
Run `cargo laravel-test suite init` if you need a suite configuration. Add `[browser]` to `laravel-testing.toml` and check its testing
database settings before running the browser suite.

```bash
vendor/bin/pest tests/Browser/HomeTest.php
cargo laravel-test suite browser php tests/Browser/HomeTest.php
```

Once the Rust application serves the same path, set `[browser] crate` and run
the same file in `compare`. Use a visible result as the wait after an action
before checking a change to the database.

### What ties a browser test to PHP

`migration/fixtures/browser-data` has a small application twice, in PHP and in Rust, with 40 cases, 14 of
which have to fail. `migrate` writes each case of the first column with `only = "php"` and a call to
a PHP process for each step.

| Step | `migrate` | `suite rust` | `suite browser` |
| --- | --- | --- | --- |
| `Model::factory()` with states, `count`, `for`, `has`, `hasTasks`, `forWorkspace`, `hasAttached`, sequences | PHP | evaluator, by the PHP of the factory | the factory of the model in Rust |
| `create`, `update`, `save`, `refresh`, `fresh`, `delete`, `restore` | PHP | evaluator, with the observers it can read | the model in Rust, with its observers |
| Attributes with casts, enums, dates and relations in a text, a selector or a URL | PHP | evaluator, dates in UTC | evaluator, in the application's timezone |
| Queries, `assertDatabaseHas`, `assertDatabaseCount`, `assertSoftDeleted`, `assertModelMissing` | PHP | evaluator | evaluator |
| `route()`, `url()` | PHP | the routes of the application in PHP | the routes of the application in PHP |
| `actingAs` | PHP | Sanctum | the `web` guard; a page that signs out ends it |
| `travelTo`, `freezeTime`, `travelBack` | PHP | the application's clock | the clock of both applications |
| `config()`, `cache()`, `session()`, `app()`, a facade's `fake()` | PHP | what the section above lists | some |
| An accessor, a state or a sequence with a closure, `make`, `recycle`, `afterCreating`, a date in a timezone whose clocks change | PHP | some | needs PHP |
| A model whose observer calls a class of the application, or whose cast or factory has no Rust form | PHP | helper, or a note | needs PHP, with the listener's name |

A database step doesn't wait, as in Pest: assert what the page shows after the click before asking the database.

### Where the data comes from

- **Against PHP**, `migration/models.php` writes the models of the application in a crate in `.laravel-test/browser/models`.
- **Against Rust**, the application's own models and factories are used. What its models lack of a step (a column, a
  state) is said by the cases that use it, and the others run.

The rows go through the typed models of laravel-rust, so observers and defaults run. Reading, queries and database
assertions go through the evaluator of `suite rust` (`migration/unit/backend.rs`), with
`migration/unit/models.rs` for the types, SQLite, MySQL and MariaDB. Dates, enum cases and collections keep their
type for a matcher: `expect($task->due_at)->toBe('2026-01-15 18:45:00')` fails, as in Pest.

What has no Rust form is found at translation time where the code says it. `manifest.json` has for each case
`data`: `rust` (whole in Rust), `php` (with `data_reason`) or `none`, and the command prints the totals. What only
shows when the case runs fails with `needs PHP (...)`, or with the class that the application in Rust lacks, and each is
counted apart too, never as a pass.

### Models that change

The command keeps the digest of `app`, `database`, `config`, `routes`, `bootstrap`, `tests/Pest.php`,
`tests/TestCase.php`, `.env.testing`, `phpunit.xml` and `composer.lock`, and of every file of `[template] paths`.
When one is other it migrates and writes the models again, and says which file changed. So do another PHP, another
`[env]`, seeder or `boot`, another value of a variable of the shell that the application names, and other rows in
`[browser] database`; other `tests` or `[rust] data` write the models again without the migrations. The compiled tests look at the digest too: run by hand
after a change, every case fails before its first step with the name of the file.

### How the server sees the rows

The browser visits another process when the application is in PHP. The rows are committed in a database that only
that case has, a copy of a migrated template, with its own server; when the case ends, the next one that takes the
server gets a new copy. Nothing has to be cleaned: a case that dies leaves rows that no other sees. On a server the
template is `<database>_browser_<8 digits>`, and the copies add `_1`, `_2`...: the digits are of the folder of the
project, so two checkouts don't meet. The ones of `suite rust` and of `rust_data` say `_models_` and `_data_`. They stay when
the folder is deleted, and so do `<database>_browser`, `_models` and `_data` of older versions: drop them when no
checkout uses them. Two containers with the same path, `database` and server still meet: give each its own `database`. Against Rust the
server is in the test's process and answers on the connection of the test, whose transaction goes back.

| Way | SQLite | PostgreSQL | MySQL, MariaDB |
| --- | --- | --- | --- |
| **A copy for each case** (used) | 0.2 ms, a file | 12–18 ms, `CREATE DATABASE ... TEMPLATE` | 28 ms for 15 tables, statement by statement |
| Committed rows, then a clean-up | the copy costs less | 7 ms, and a case that dies skips it | **3.5 ms, only the tables with rows** (used; any doubt makes a new copy) |
| One shared connection | not possible between processes | needs a proxy of its protocol, and the page waits while the test has a query open | the same |

Every PostgreSQL case starts its sequences at the start on both sides. On MySQL and MariaDB the application in Rust
goes on counting, as `RefreshDatabase` does: don't write a key by hand in a test.

### Time and memory

The 19 cases of `browser-data` that pass on both, on PostgreSQL, a machine of 4 cores and Playwright. 12 rounds,
one way after the other in each; the median, and the quartiles of the time. The memory is the peak of the processes
of the tests, browsers and PHP included, without the database.

| Data and application | 1 at once | 4 at once |
| --- | --- | --- |
| Data by PHP, application in PHP (`migrate`, a server for each case) | 9.24 s (8.92–9.65), 519 MiB | 4.66 s (4.44–4.90), 736 MiB |
| Data by Rust, application in PHP | 6.27 s (5.87–6.65), 402 MiB | 3.82 s (3.41–4.05), 590 MiB |
| Data by Rust, application in Rust | 4.25 s (4.06–4.55), 342 MiB | 2.26 s (2.18–2.70), 393 MiB |

The first build of the two crates takes about 4 to 6 minutes; after a change of a test, some seconds.

`bash migration/verify-browser-data.sh` checks all this against Pest, with differences planted in the port.

## PHPUnit conditions

A standalone Rust body skips PHP when the file has no mapped class or only inherits
Laravel's default fixture. Extra traits, custom setup or teardown, PHPUnit conditions,
Pest hooks and project application or open hooks keep the fixture active.
Regenerate the translations and context map with `suite test` after upgrading.
The Rust application backend has no PHP fixture.

The worker uses the installed PHPUnit's ordered lists for `#[Before]`, `#[PreCondition]`,
`#[PostCondition]` and `#[After]`, including inherited methods and traits in Pest's
declaration order. It keeps the default positions of `setUp()` and `tearDown()` even
when older PHPUnit versions list an attribute on the same method again. Forked workers
inherit the pool's method lists for the classes loaded there.

Pest runs the global and file `beforeEach` inside setup. The runner's project `open`
hook runs between those two. Preconditions follow setup. Only a successful body reaches
PHPUnit's checks for unmet expectations and then the postconditions. These can still
see the body's database rows. Pest's global and file `afterEach` run in that order
before Laravel's `tearDown()`, including the callbacks that roll transactions back.
The first cleanup request marks the end of the body, even for a mock created by its
last call. Objects with destructors lose the bridge's strong reference at this point.
Objects retained by the test remain available to cleanup. Without an output expectation,
capture lasts through teardown. Unexpected output goes to stderr and an unbalanced
buffer alone does not fail the case.

A skipped or incomplete fixture counts as skipped in the batch. Cleanup still runs.
For skips in teardown the runner follows the installed PHPUnit version. These fail
in PHPUnit 12 before 12.5.43 and PHPUnit 13 before 13.4.6.
In those older releases a teardown assertion also replaces an incomplete result.
Pest runs the parent teardown in a finally block, so an error there replaces an
error from the global afterEach. A higher-priority After hook can stop the list
before it reaches that block.

The translated file afterEach reports errors separately from PHP. It can fail a
case that Pest keeps incomplete, or report a failure that a later skip or incomplete
in tearDown would replace in recent PHPUnit. The translated cleanup can also run
after a PHP hook has stopped the native hook list. When a base class calls
`expectException()` during setup, an exception thrown by the translated body can
still fail the case even if it matches. The PHP fixture does not catch exceptions
across the Rust body boundary.
The worker uses PHPUnit internals for hook
metadata and expectations.
This does not run PHPUnit's class-level hooks or its full event and reporting system.

`bash migration/verify-conditions.sh` compares a disposable Laravel application on
SQLite with Pest, including deliberate failures. Pass `4.7.5` or `5.0.0` to check the
older PHPUnit versions those releases require. CI also runs
`php migration/test-lifecycle.php` against the installed PHPUnit, comparing
single faults and pairs across the PHP hook lists.
