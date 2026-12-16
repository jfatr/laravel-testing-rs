# Laravel Testing for Rust

Run the same scenario against a PHP server, a Rust application, or both. The default configuration runs PHP CLI. The Octane adapter targets the included Laravel 13 testing application.

For handwritten Rust tests using Eloquent factories, see [Unit tests with an injected application](migration/UNIT.md#handwritten-eloquent-factory-tests).

## Integration versions

Install the packaged runner with Rust 1.99 or newer. For migration, install
PHP 8.4+ and nikic/php-parser ^5 in a trusted Composer project or point
LARAVEL_TEST_PARSER_AUTOLOAD at the absolute path of its vendor/autoload.php.
The runner embeds the translator and uses laravel-browser-rs from crates.io.

```sh
cargo install laravel-testing-rs --version 0.1.2 --locked
cargo laravel-test unit-check /tmp/new-inventory tests/Unit tests/Feature
cargo laravel-test unit-bench /tmp/new-benchmark tests/Unit tests/Feature
```

Both commands require a new output directory. They compile and enumerate
generated cases. Only unit-bench also executes cases with no PHP calls.
Use trusted test sources in a disposable environment. Exit 2 means incomplete
translation. summary.json separates translation, compilation and listing,
and execution time. Service cases need a project bootstrap and are excluded
from execution. Keep generated sources private.

For Browser page objects use `cargo laravel-test browser-migrate` or
`browser-batch`. These use the separate Browser compiler in
`migration/browser`. The original `migrate` and `batch` commands remain
available for existing projects.

The optional TIA integration uses a separate Cargo subcommand. Install the
compatible revision with read access to its repository.

```bash
cargo install --locked --git https://github.com/jfatr/laravel-tia-rs.git --rev 4f60333c9ee2a262d52904436c9a2f0f8f61e91a laravel-tia-rs
cargo laravel-tia run --help
```

The runner expects the version 1 JSON plan, including listed and selected
tests per binary. Browser owns the Chromium process and context APIs. The
runner requests a context on first visit and closes it at case completion.
Update the pinned revisions only after checking these interfaces.

## Install from a trusted checkout

Use Rust 1.99 or later, Composer with PHP 8.4 or later, Node and npm, FrankenPHP with PDO SQLite, PostgreSQL and MySQL, and redis-server for Redis tests. The browser driver needs Chromium and its system libraries. Commands below run from the testing directory.

```bash
cargo run --locked --example install-browsers
composer install --working-dir=php
composer install --working-dir=tenancy
composer install --working-dir=engines
composer install --working-dir=baseline
(cd baseline && npm ci)
cargo install --locked --path .
cargo test --locked --lib
cargo laravel-test --backend both --server octane --workers 2
cargo laravel-test --backend php --php-mode pool
cargo laravel-test --backend rust
cargo laravel-test --suite contract --backend both --server octane
cargo laravel-test --suite isolated --server octane --redis --workers 4 --max-requests 13
cargo laravel-test --suite recovery --server octane --redis --workers 1
```

The runner invokes Cargo to discover libtest entries. The contract, recovery and isolated examples require the octane-lab Cargo feature, enabled automatically by the runner. For standard browser cases use the laravel_test attribute on a function accepting TestApp. Select a single backend with the only argument. See tests/parity.rs, tests/contract.rs and tests/isolated.rs. When using --report, seconds includes server setup and teardown. pool_start_s is part of seconds. Build time is separate.

## Server lifecycle

Rust holds a directory and an exclusive file lock for each slot. A round starts a PHP CLI process to own temporary databases and one FrankenPHP process for each selected PHP slot. Octane processes boot concurrently. Each handles one request at a time. The server validates the Stancl dev-master reference against composer.lock and checks the active lease. The browser and HTTP client carry the same case header. The leased browser uses a loopback HTTP proxy that injects the identifier on each same-origin request and rejects other origins. Keep fixture assets local. The context closes before a successful test releases its slot.

The coordinator creates one central template with two tenants and one empty receipts template. It clones these to independent central, A and B databases for each slot. PostgreSQL uses TEMPLATE, MySQL uses CREATE TABLE LIKE and INSERT SELECT for these specific tables, and SQLite copies the files. Each new lease restores the two tenant rows and clears receipts before its first request, including after an unwinding Rust panic. Tests reuse primary key 1 and count every row without a case filter. Cache, session and file paths are per lease. Redis uses a separate temporary process per slot, per-case key prefixes and a one-hour TTL on fixture writes. The legacy Python benchmark remains a separate experiment and still uses case_id.

### Parallel testing callbacks in the Octane fixture

Each logical slot has a stable, one-based `ParallelTesting::token()`. The
runner boots a separate Laravel CLI application per slot before Octane starts.
Each application invokes `setUpProcess` once. The normal template includes
reference rows. Only an unprepared slot invokes `setUpTestDatabase` with its
central database name. Set `LAB_SEED_MODE=worker` to exercise this path with
an Artisan seeder for each tenant. A failed setup stops the run.

The first request with a valid test lease for each lease invokes `setUpTestCase`
before resetting fixture rows. The callback receives the token and a small
object with the lease `id`. Later requests and Octane recycling within that
lease do not repeat it. Setup failure invalidates the lease. A reused pool
retains its prepared databases and tokens across rounds.

This covers database-backed setup for the supplied fixture. A callback that
requires a PHPUnit TestCase, per-request configuration changes, application
specific database routing or transaction rollback across requests needs
a project adapter. The CLI setup process does not share in-memory state with
Octane. The fixture still resets its own mutable tables explicitly.

Run both modes against disposable databases with the prerequisites below.

```bash
FIXTURES_ONLY=1 bash tenancy/local.sh
LAB_SEED_MODE=worker FIXTURES_ONLY=1 bash tenancy/local.sh
```

Use --database pgsql or --database mysql with explicit LAB_PG_PORT and LAB_PG_USER or LAB_MY_PORT and LAB_MY_USER. Password variables LAB_PG_PASSWORD and LAB_MY_PASSWORD are optional. Use only a disposable local database server with CREATE DATABASE privileges. The coordinator creates randomly named databases and removes its own creations after workers exit. PostgreSQL requires support for DROP DATABASE WITH (FORCE). Hard kills and host crashes can leave processes or databases behind. Normal shutdown and unwinding are covered. Do not expose the fixture routes on a public server.

To run all three drivers with temporary clusters, put initdb, createdb and pg_ctl on PATH. Set MYSQL_BASE to the installation directory containing bin/mysqld or sbin/mysqld. Set TENANCY_RS to a local checkout of laravel-tenancy-rs 0.5.0 with its Cargo.lock. Use a single-user environment. The temporary servers bind to loopback without passwords. The upstream tests use migrate:fresh in these disposable clusters. The environment also needs Python 3 for the shell script to pick ports.

```bash
R8=1 bash tenancy/local.sh
```

This runs the upstream Rust port suites and the PHP Octane integration matrix separately. The shared contract exercises real framework database, notification, storage, event and HTTP fake APIs in both applications. TestApp::observe reads a JSON response from a dedicated testing route. Missing fields are failures. Authentication and frozen time are currently observed in the PHP fixture using a request guard and a test clock. Application-specific schemas, domain resolution, user login, extra Redis keys, cache stores and queue consumers require their own adapters. These tests only load the supplied fixtures.

## Audit a Pest suite before migration

```bash
cargo laravel-test audit /path/to/project/tests inventory.json
```

The audit parses every regular `*Test.php` file below the supplied directory,
skips symlinks and never loads the target project. The output path must be
new. Keep the report private. It contains relative paths, source hashes,
declaration lines, method names and migration diagnostics.

- `declarations` counts static Pest calls and PHPUnit-style test methods.
  Datasets, loops, helper-generated cases, aliases and runtime filters mean
  this can differ from the number of cases executed by Pest.
- `files_per_call` counts files containing each call spelling. It is not type
  resolution. For chained Pest modifiers, check each file's `modifiers`.
- `candidate` means the current translator generated every detected case
  without review items. `partial` means some output requires further review.
  `review` means nothing was generated. None of these prove behavioral parity.
- Parse, read and analysis errors are reported separately and cause exit 2.
  Review items alone leave the inventory command successful.

Inspect shared configuration, helpers and base classes separately. Verify
generated cases against Pest before replacing existing tests.

## Pest migration

```bash
cargo laravel-test migrate baseline/tests/ParityTest.php tests/converted.rs
cargo laravel-test batch baseline/tests converted_batch
cargo laravel-test batch baseline/tests grouped --combined baseline
cargo laravel-test --suite grouped --backend php --pest baseline --workers 4
cargo laravel-test compare baseline baseline/tests/ParityTest.php converted comparison.json
bash migration/verify.sh
```

Run from this directory. The migration command parses PHP with nikic/php-parser and does not execute the input. It accepts a new file name and writes a JSON manifest next to it. Batch processes files ending in Test.php recursively. Output suites include tests/support/application.rs, which must describe the target application. Do not point the standalone parser at a project and assume it has translated global Pest.php configuration or external traits.

### Browser page objects

Pass the PHP sources for page classes and their parents in
`LARAVEL_TEST_PAGES`, separated by the platform path separator. Use the
same setting during migration, reuse and comparison.

```bash
export LARAVEL_TEST_PAGES="/path/to/Form.php:/path/to/Shop.php"
cargo laravel-test batch /path/to/tests/Browser shop --combined /path/to
```

The parser expands methods on an object constructed with the current
browser page. It supports empty promoted page constructors, inherited
public and protected helpers, literal string and numeric arguments, defaults,
class constants, concatenation, interpolated selectors and fluent returns.
Static selector builders must have a single string return expression.
Inherited self calls resolve from the class that defines the method.

The Browser adapter checks visibility and enabled or disabled state through
Playwright. A bounded loop polling visibility on the first locator followed
by a strict visibility assertion retains the polling interval and timeout.
A do/while helper that returns when the first match disappears and throws
on timeout keeps its deadline, including an immediate check for missing nodes.

Private instance helpers can be expanded from their declaring class.
For a bounded loop returning the page object on success, the translator
supports first-locator visibility probes combined with `&&`, `||` and `!`.
Conditions short-circuit in source order. The enabled-state do/while form
checks the first match immediately, then retries at the specified interval.
Both forms require a timeout exception and preserve explicit time budgets.
The generated timeout reports the wait location and budget.

For same-page navigation through `Tests\Support\BrowserEnv::frontendUrl()`
plus a relative path, set `PEST_FRONTEND_URL` to the running HTTP(S) origin
when executing Rust. The adapter reuses the Playwright page and requires
an explicit origin. Start Next.js separately and supply the correct port
for each worker. The adapter does not infer a port or start the server.

### Initial frontend visits, roles and browser fakes

Run migration from the testing crate root. In isolated mode, a first
`visit($this->frontendUrl('reports'))` opens `/reports` at
`PEST_FRONTEND_URL`. A direct `BrowserEnv::frontendUrl()` concatenated with
a literal path works too. `frontendSignInEntrypoint()` targets
`/api/auth/csrf`. Supply a running frontend for each worker and configure
its backend routing. Missing or unreachable origins fail the run instead of
a PHP skip. Case-proxied Octane visits and mixed initial origins are rejected.

Role calls on the current frontend page require a project-owned
`tests/support/browser_roles.rs`. Its source hash participates in suite
reuse. It must define the following function, returning success only after
provisioning the requested role and checking the signed-in UI.

```rust,ignore
pub async fn sign_in(app: &crate::TestApp, page: &laravel_browser::Page,
    helper: &str, email: Option<&str>, modules: &[&str]) -> Result<(), String>
```

The adapter receives the original helper name, including company, advisor,
taxi and admin variants. Admin takes email before page in PHP. Other
supported helpers take page first. Only positional literal emails and
lists of literal modules are supported. Calls requiring a returned PHP
model, employee relationships or a missing adapter stay in review.
See `migration/verify-frontend.sh` for a synthetic role implementation.

Use the isolated PHP CLI server with `TestingBridge\Bridge::install` for
a leading block of imported Laravel `Mail::fake()`, `Storage::fake('disk')`
and `Http::fake()` calls. They share a per-test plan. RecordedMail captures
mail, the disk persists between requests until the test directory is removed,
and HTTP fakes apply to the Laravel client on each request. Browser and
Next.js network calls are outside that client. Later fake resets, custom
response maps and unsupported backends are rejected.

Other loop bodies, constructor effects and unresolved arguments keep the
scenario in review. Page classes are parsed without executing them. Source
hashes invalidate stale comparisons.

Run `bash migration/verify-browser.sh` after installing the baseline npm
dependencies and Chromium with `npx playwright install chromium` inside
`baseline`. The fixture compiles generated Rust against the pinned
Playwright version and exercises local HTML pages in Chromium. It supplies
a minimal application and page handle, without the Laravel server or Next.js.

Batch reuses one PHP parser across files. By default it emits a suite per file.
With `--combined PEST_ROOT`, it emits one Cargo test binary with a separate
module per source file. The manifest matches Pest results by project-relative
path, file hash and test label. For a Pest comparison, include all tests run
by the Pest project. Run `bash bench-load.sh 4 3` on a clean baseline to
compare 30 browser cases across ten files. Check the build time separately
from the per-round medians.

For repeated runs, append `--reuse` after `--combined baseline`. This creates
the suite on first use and preserves file timestamps on a byte-for-byte match
of the generated Rust, index and manifest. Changed sources or local edits
require a new prefix. Cargo still checks dependencies on every invocation.
Each test has its own Tokio runtime and browser context on first visit.
The macro shares the compiled setup and teardown code across cases.

For a warm benchmark, run the following command twice. The optional Node
compile cache can reduce Playwright driver startup on supported Node versions.
Each round still launches a fresh browser process.

```bash
KEEP_LOAD_SUITE=1 NODE_COMPILE_CACHE="$PWD/target/node-cache" bash bench-load.sh 4 3
```

This keeps `tests/generated_load.rs`, `tests/generated_load.rs.json` and
`tests/generated_load.batch.json`. Remove those generated files before
switching back to the temporary benchmark or running every Cargo test target.

Supported cases include it/test with a literal name, an ordinary closure, relative visits, press, simple text clicks, fill with explicit selectors, text equality, path, URL and visible or absent text assertions. The known.txt fingerprints describe the included beforeEach, afterEach, one-repeat expression and effect-check closure, in that order. They are recognized by normalized AST for the bundled fixture only. Arbitrary hooks, datasets, factories and unknown calls require review. Exit 2 means at least one review item. No partial test is emitted for an unsupported case. Review generated selectors and adapt project-specific helpers manually or with a coding assistant. No source is sent to an AI service.

Compare runs Pest once per source file and the Rust runner once for both backends. It checks the source hash, exact JUnit labels and per-backend identities. Regenerate manifests created before the pest_name field. The PHP CLI requires SimpleXML. The output shows missing or failing cases. It compares test outcomes, not full DOM or side-effect traces. The deliberate failure in verify.sh is expected. The script checks that exactly one mismatch is found and deletes its temporary suite.


## Inventory and compare existing projects

Pass project directories explicitly. Inventory only counts files and checks
configuration. Compare executes trusted project tests and requires a ported
Rust suite and a disposable testing environment.

```bash
python3 projects.py /path/to/app /path/to/second-app --mode inventory
python3 projects.py /path/to/app --mode compare --workers 4 --repeat 3
```

## Selection, scheduling and benchmarks

```bash
cargo laravel-test --suite migrated --backend php --pest baseline --workers 1 --repeat 5 --report comparison.json
cargo laravel-test --backend both --report timings.json
cargo laravel-test --backend both --shard 1/2 --history timings.json
cargo laravel-test --backend both --shard 2/2 --history timings.json
cargo laravel-test --tia --backend both --report impact.json
cargo laravel-test --server octane --suite isolated --redis --repeat 5 --reuse-pool --workers 4
FIXTURES_ONLY=1 bash tenancy/local.sh
python3 ci/benchmark.py --output benchmark.json
```

The benchmark uses PHP CLI for both runners, counts process startup and shutdown,
and excludes the Rust build. The Pest project must correspond to the single
suite manifest at `tests/<suite>.rs.json`. Additional tests, ambiguous names,
a changed source hash and missing results invalidate the comparison.
Use `--max-seconds` on the Python command to enforce a median budget. The public
workflow runs the PHP fixture without any private dependencies. Configure
`PEST_MEDIAN_LIMIT_SECONDS` as a repository variable to enforce its budget.
Run the dual benchmark on a machine with both repositories available.

Keep all shard inputs identical except the index. The longest historical cases
are assigned first to the lightest shard. History is optional. TIA requires
`cargo laravel-tia run --plan-json`. The runner reuses the executable returned by TIA when available and builds locally for older plans. The selection is checked against the
current binary before allocating servers. A valid empty plan has outcome
`no_impact`, null success and no rounds. A missing map runs the full selection.

For a single browser suite, start Chromium and the PHP workers concurrently.

```bash
cargo laravel-test --suite parity --backend php --server octane --workers 3 --prewarm-browser --report first.json
```

`--prewarm-browser` starts a fresh browser for each round. It requires PHP
tests with Octane or `--php-mode pool`. Keep the default lazy startup for
HTTP-only tests. For repeated browser tests, `--reuse-browser` automatically
overlaps the first browser launch with pool creation and retains Chromium
across rounds. Select only one browser option. Both exclude Pest comparisons.

```bash
cargo laravel-test --suite parity --backend both --repeat 5 --reuse-browser --workers 4
cargo laravel-test --suite load --backend php --server octane --workers 4 --repeat 3 --reuse-browser --reuse-pool
```

`--reuse-browser` requires at least two rounds. It starts Chromium before
the first test process and releases it after the last. Each test still opens
its own context. A failed test process discards the browser before the next round of
the suite. Reports include `browser_start_s` and `warm_browser` per round.
When `parallel_start` is true, the browser and pool timings overlap.
Use `startup_s` for elapsed setup time before the test process runs.
With lazy startup, any browser launch inside that process is included in
`seconds` only. Sum the round times to include startup and teardown.

Pool reuse is opt-in within a single invocation. The first round includes
startup and the last includes teardown. Every round has a new test process
and every case a new lease. Pool reuse is disabled for Pest comparisons.
The fixture-only database matrix needs the same MySQL and PostgreSQL binaries
as the full matrix but does not require the separate Rust tenancy checkout.

## Side-effect capture

Both PHP adapters count mailables and pushed jobs by concrete class.
Use `app.assert_php_recipient("Receipt", "demo@example.org", false, 1)`
for a sent message or pass true for queued mail. Only direct To addresses
are counted. The recorder rejects missing recipient capture and untracked
event classes, including negative assertions. The example explicitly fakes
ReceiptIssued so tenancy lifecycle listeners continue to run.
