# Laravel Testing for Rust

[![crates.io](https://img.shields.io/crates/v/laravel-testing-rs.svg)](https://crates.io/crates/laravel-testing-rs)
[![docs.rs](https://img.shields.io/docsrs/laravel-testing-rs)](https://docs.rs/laravel-testing-rs)
[![Rust](https://github.com/jfatr/laravel-testing-rs/actions/workflows/rust.yml/badge.svg)](https://github.com/jfatr/laravel-testing-rs/actions/workflows/rust.yml)
[![CodeQL](https://github.com/jfatr/laravel-testing-rs/actions/workflows/codeql.yml/badge.svg)](https://github.com/jfatr/laravel-testing-rs/actions/workflows/codeql.yml)

Run the same scenario against a PHP server, a Rust application, or both. The default configuration runs PHP CLI. The Octane adapter targets the included Laravel 13 testing application.

For handwritten Rust tests using Eloquent factories, see [Unit tests with an injected application](migration/UNIT.md#handwritten-eloquent-factory-tests).

To translate a whole Pest suite and run it, in the folder of the Laravel application:

```bash
cargo install laravel-testing-rs --locked
composer require --dev laravel/octane nikic/php-parser:^5
cargo laravel-test suite init     # writes laravel-testing.toml
cargo laravel-test suite doctor   # checks what a run needs, and says how to fix it
cargo laravel-test suite test
```

See [Run a translated suite](migration/SUITE.md).

## Integration versions

Install the packaged runner with Rust 1.99 or newer. For migration, install
PHP 8.4+ and nikic/php-parser ^5 in a trusted Composer project or point
LARAVEL_TEST_PARSER_AUTOLOAD at the absolute path of its vendor/autoload.php.
The runner embeds the translator and uses laravel-browser-rs from crates.io.

```sh
cargo install laravel-testing-rs --version 0.7.0 --locked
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

Test impact analysis is built in: `cargo laravel-test tia record|run|explain`
(see [TIA.md](TIA.md)). It was the separate `laravel-tia-rs` crate.

```bash
cargo laravel-test tia run --help
```

The runner expects the version 1 JSON plan, including listed and selected
tests per binary. Browser owns the Chromium process and context APIs. The
runner requests a context on first visit and waits for it to close before
returning or propagating an assertion panic. The lifecycle regression keeps
a Playwright tab across two cases and verifies that the closed tab rejects
navigation while the new tab still works.
Update the pinned revisions only after checking these interfaces.

For a [pair of Pest context tests](migration/fixtures/BrowserContext.php)
that capture a page on a shared object and probe it in the next test,
the consumer records `prerequisite_line` in its manifest. Selecting the
consumer alone replays the producer in the same process, closes the first
context and tries to navigate its retained tab to `about:blank`. A timeout
fails the check. Unsupported changes to either half keep the pair in review.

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

The application in Rust must use laravel-rust 0.5, whose types are in this crate's API. If it uses
`refresh_database` and the database server closes a test's connection, laravel-rust opens another
one without the rows the test wrote, and nothing is reported.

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

To run all three drivers with temporary clusters, put initdb, createdb and pg_ctl on PATH. Set MYSQL_BASE to the installation directory containing bin/mysqld or sbin/mysqld. Set TENANCY_RS to a local checkout of laravel-tenancy-rs 0.7.0 with its Cargo.lock. Use a single-user environment. The temporary servers bind to loopback without passwords. The upstream tests use migrate:fresh in these disposable clusters. The environment also needs Python 3 for the shell script to pick ports.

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
- `generated_rows` counts generated test rows after expanding datasets.
  Each file's `review_sites` entries distinguish the declaration line from
  the diagnostic line, which can refer to a helper or Page Object. A
  file-level problem can affect several declarations and has no declaration
  line. A missing line is reported as null.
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

### Shared Pest compiler

Unit, Feature and Browser use `migration/compiler.php`. The two commands
keep their existing outputs. `unit.php` writes standalone Rust tests and
`migrate.php` writes asynchronous cases for the browser runner.
Both use the same dataset expansion, nested groups, hook scopes, variables,
factory calls and Pest expectations. An unsupported row sends the whole
declaration to review. The audit counts each translated declaration once
in `generated` and reports expanded cases per file in `generated_rows`.

```php
use App\Models\User;

beforeEach(function () { $this->user = User::factory()->create(); });
afterEach(function () { $this->user->delete(); });

it('shows the saved name', function (string $name) {
    $this->user->update(['name' => $name]);
    $page = visit('/profile');
    expect($page->text('#name'))->toBe($name);
    $page->assertSee($this->user->name);
})->with(['Alice', 'Bob']);
```

A browser case calling PHP services uses `#[laravel_test(only = "php")]`.
Run it with `--backend php --php-mode isolated` and set `UNIT_BOOTSTRAP`
to an absolute trusted PHP bootstrap that returns the test context. See
[migration/UNIT.md](migration/UNIT.md) for the application adapter.
Each row keeps one CLI process and its objects alive through setup, browser
actions and cleanup. The browser's HTTP server runs in a separate process.
Both receive the same `LARAVEL_TEST_EFFECTS` path. Use its parent directory
for case-local resources, such as a SQLite file opened by both processes.
In-memory SQLite, uncommitted transactions and CLI authentication do not
cross process boundaries. Configure browser authentication separately.

A page assigned to a property such as `$this->screen` in a setup hook
remains available to the body and cleanup. Local variables stay scoped
to their closures. Cleanup runs even when a browser assertion fails.
See [BrowserDatabase.php](migration/fixtures/BrowserDatabase.php) and
[BrowserEffects.php](migration/fixtures/BrowserEffects.php) for runnable
fixtures. Run `bash migration/verify-browser.sh` and
`bash migration/verify-browser-effects.sh` to check them.

### The application of a real project

A browser suite of a Laravel project depends on what its PHP process holds: the
transaction of `RefreshDatabase`, the user of `actingAs()`, the fakes and the
clock. Set `LARAVEL_TEST_BROWSER_SERVER=case` for `migrate` and `batch` and
each case serves its own application, from the process that prepares its data:

```bash
LARAVEL_TEST_BROWSER_SERVER=case LARAVEL_TEST_BROWSER_HELPERS=tests/Pest.php \
    cargo laravel-test batch /path/to/tests/Browser shop --combined /path/to
UNIT_BOOTSTRAP=/absolute/path/to/bootstrap.php NODE_PATH=/path/to/node_modules \
    cargo laravel-test --suite shop --backend php
```

There is no second process and no database to share, and fakes are the ones
that Laravel has. `UNIT_TEST_FILE` tells the bootstrap which file the case is
of, such as `tests/Browser/LoginTest.php`. Rust drives the page of each case
that it can translate whole. A case that gives its page to code of the project,
or needs an operation that the Rust driver lacks, holds its page in PHP
instead, through Node and Playwright, as
[`unit --browser-page`](migration/UNIT.md#browser-cases-with-a-laravel-test-context)
does. Its row in the manifest has `"page": "php"`.

In both modes `visit()`, `navigate()` and `goto()` take a path or a URL that PHP
computes, such as `route('login')`. A URL of another site fails. A field or a
button is found by id, by name, by `@test-id` and then by its whole text, and
the driver repeats a check for up to 5 seconds, as Pest does.

Run `bash migration/verify-page-server.sh /path/to/vendor/autoload.php` to check
both kinds of page with cases that pass and cases that must fail.

### Browser operations and inventory

Run `php migration/browser-surface.php` after installing the baseline dependencies.
It reads the public methods of Pest Browser’s `Webpage` and checks translation
with each supported positional argument count. These probes cover sample
arguments. They do not check DOM behavior. Interactive calls (`dd`, `debug`,
`shell`, `tinker`, `waitForKey` and `wait()` without seconds) require review.

Run `bash migration/verify-webpage.sh` to compare Pest’s JUnit counts with
the assertions executed against each translated backend in Chromium.
The [Webpage cases](migration/fixtures/BrowserWebpage.php) exercise field
and markup reads, pointer events, form submission, history and URL checks.
A negative control selects only the second radio in a group. Without a
value, `assertRadioNotSelected` checks the whole group. If an attribute
is missing, `assertAttributeDoesntContain` returns without recording a
runtime assertion, matching Pest. The static manifest counts potential
checks. For query strings, dotted or space-separated keys use underscores
and bracketed parameters use the top-level name. Local `assertUrlIs` checks
the application origin and path, ignoring query strings, fragments and
trailing slashes on the current URL. The expected path may contain `*`.

Run `bash migration/verify-browser-operations.sh` for Chromium checks against
both PHP and Rust. [BrowserOperations.php](migration/fixtures/BrowserOperations.php)
covers script results in expectations, navigation, keyboard and form input,
uploads, locator chains, DOM assertions, JavaScript errors and screenshots.
The Rust helper `app.download(&page, selector).await?` starts listening before
the click and returns the suggested name and bytes.

Each generated `visit()` sets the Pest desktop viewport to 1728 × 1117 CSS
pixels, the device scale factor to 2 and the timezone to UTC. The pinned
browser driver returns the tab after its first navigation. Scripts running
during that first load may see Playwright’s original defaults. Subsequent
navigation on the same tab keeps the settings. `resize()` preserves scale
and timezone, and `withTimezone()` affects the current tab from that call
onward. Native `TestApp::visit()` callers keep their existing behavior.

`assertNoConsoleLogs()` checks `console.log` calls. Warnings and informational
messages are allowed. `assertNoSmoke()` also checks JavaScript errors.
The first document uses Playwright events. Later top-level navigations
and reloads start with fresh flags for that document.

`script()` and `evaluate()` require JSON-compatible results.
`waitForEvent()` accepts the load states
`load`, `domcontentloaded` and `networkidle`. Set `PEST_SCREENSHOTS_DIR` to
choose the output directory. Capture names must be plain file names.

Both `navigate()` and driver `goto()` accept a local path or a configured
frontend route. Only `goto()` also accepts `about:blank`. Both keep the
current tab and default to `load`. A literal
options array can set `waitUntil` to `commit`, `domcontentloaded`, `load` or
`networkidle` and `timeout` to an integer from 1 to 3,600,000 milliseconds.
Unknown or repeated options and arbitrary external URLs require review.
Static frontend routes are recorded for warmup, including calls on a
driver variable. Dynamic Page Object paths are evaluated on navigation.

```bash
php migration/browser-audit.php /path/to/tests/Browser browser-calls.json
```

To retain unconditional Pest skips and todos, append `--preserve-inactive`
to `migration/migrate.php`, `migration/batch.php` or `migration/audit.php`.
The manifest lists them under `inactive`. Rust marks those tests with
`#[ignore]` and forced execution fails until the source is enabled and
regenerated. The normal audit keeps them in review. A dynamic registration
predicate still requires review. A single `if` guarding `markTestSkipped`
inside a case or hook runs at its original position. Its manifest row
carries `runtime_skip`. Rust libtest cannot ignore a running test, so
the raw test process exits unsuccessfully with a typed `Skipped` error.
The Flesip runner records that outcome as `skipped`, separately from
passes and failures. A later skip cannot hide an earlier failure.
Use the default mode for strict JUnit comparison.

This static inventory includes helpers and calls after an unsupported statement.
It follows explicit closure captures, implicit arrow-function captures and
typed page parameters. It probes each recognized browser operation separately. `emitted` means the
isolated expression translated, `needs_context` includes unresolved arguments
and unsupported signatures, and `review` flags unknown operation names.
Page Object and project calls are counted separately. Use the regular audit
to measure complete declarations and run the generated suites to check behavior.

### Browser page objects

Pass the PHP sources for page classes and their parents in
`LARAVEL_TEST_PAGES`, separated by the platform path separator. Use the
same setting during migration, reuse and comparison. A directory input
recursively includes `*Page.php`, `*BlobFiles.php` and files declaring traits.

```bash
export LARAVEL_TEST_PAGES="/path/to/Form.php:/path/to/Shop.php"
cargo laravel-test batch /path/to/tests/Browser shop --combined /path/to
```

Set `LARAVEL_TEST_BROWSER_HELPERS` to the project's `tests/Pest.php` or
a list of PHP helper files separated by the platform path separator.
Browser uses the Unit compiler's parser for global functions, literal
constants and `expect()->extend(...)` definitions, including negation
of single predicates. It also recognizes counter assertions in test fakes
under `Tests\Support\Fakes`. It does not execute the files or install global
hooks from them. Use the same inputs for migration, reuse and comparison.
The manifest records their digests alongside Page Object dependencies.

The parser expands methods on an object constructed with the current
browser page. It supports empty promoted page constructors, inherited
public and protected helpers, unambiguous method traits, positional and
named literal arguments, literal dataset parameters, defaults,
class constants, concatenation, interpolated selectors and fluent returns.
A public string constant such as `visit($this->frontendUrl(Panel::DETAILS))`
can supply the initial relative path. Private constants and external URLs
are rejected for this visit.
Page `press($button)` clicks the button as in Pest. A surplus positional
string literal is ignored as in PHP. Use locator `press('Tab')` for a key event.
`pressAndWaitFor($button, $seconds)` uses the same click and waits one
second by default. A literal delay can range from zero to 3600 seconds.
`waitForText()` accepts text and numeric literals. `assertRoute()` uses
Laravel's URL generator with the supplied parameters and checks the
relative path in the current tab.
`withKeyDown('Shift', fn ($tab) => $tab->click('#row'))` releases the key
after the callback, including on errors and assertion panics. The driver
also accepts separate `keyDown()` and `keyUp()` calls with literal keys.

`screenshot()` uses one pixel per CSS pixel, hides the caret and disables
animations for the capture. The default covers the entire page.
`screenshot(fullPage: false)` captures the current viewport.
`screenshotElement()` uses Playwright’s locator defaults.

`assertScreenshotMatches(fullPage: false, openDiff: false)` compares a viewport
capture with Pest’s base64 PNG. The default captures the full page. Use
`PEST_SNAPSHOTS_DIR` to point the Rust runner at an existing Pest snapshot
directory. It defaults to `tests/.pest/snapshots`. For example, the second
assertion in `test('a photo', ...)` in `tests/Browser/PhotoTest.php` uses
`Browser/PhotoTest/a_photo__2.snap`. Dataset rows have separate names.

A missing reference is created locally and fails in CI. To replace references,
run a single backend with `PEST_UPDATE_SNAPSHOTS=1`, then compare both backends
with updating disabled. Any byte mismatch fails. The offline HTML report
highlights exact pixel differences, so its colors may differ from Pest’s
pixelmatch view. Reports go under `ImageDiffView` in `PEST_SCREENSHOTS_DIR`
(default `tests/Browser/Screenshots`). Set `openDiff: true` or `PEST_OPEN_DIFF=1`
to open them. Run `bash migration/verify-snapshots.sh` to generate temporary
references with Pest and check both matches and a deliberate mismatch in Chromium.

`assertNoAccessibilityIssues()` checks the current document with Pest
Browser’s axe script after the page loads. The default level (1) reports
critical and serious issues. Use 0 for critical only, 2 to include moderate
issues or 3 for all four levels. Failures list the rule and affected
selectors. The runner looks for the script under `vendor/pestphp/pest-plugin-browser/resources/js/axe.min.js`
in the working directory or under `baseline/`. Set `PEST_BROWSER_AXE_PATH`
to use another local copy. A missing script fails the test.

`withinFrame('#details', fn ($frame) => $frame->fill('#name','Ada'))`
waits for the iframe and checks that the element has a content frame.
Both callback forms accept direct page actions in a closure or arrow,
including in a Page Object. Frame callbacks support explicit selectors
for clicks, typing, form controls and element assertions, plus rendered
text checks. A callback that needs an unsupported operation such as
frame navigation stays in review. The next chained action runs on the
outer page.

`select()` accepts option values and visible labels. Matching follows DOM
order, waits for delayed options and handles multiple selections. Page
Objects can index repeated rows, wait for an exact or minimum count,
conditionally fill a range and compare a path independently of its query
and fragment. A wait with a rejection message can capture the failure
immediately. A script guard can check an integer result or require a
nonempty subset of integer choices using PHP string comparison.
Static selector builders must have a single string return expression.
They can escape literal labels with `preg_quote($label, '/')` for role selectors.
A text getter can wait for visibility before it reads the first matching
element with `innerText()`. A chain that opens a dialog, checks that the
description is visible and returns its trimmed text can be assigned to
a local variable. Later reads leave earlier values intact.
Inherited self calls resolve from the class that defines the method.
An override may forward to the same parent method, and public static
selectors can be shared across pages. Integer selector offsets support
addition and subtraction. A literal enum case or null can choose a filter.
A bounded input wait treats the string `0` as populated. A conditional
visibility check can guard several actions. The translator preserves
focus changes, enabled-state checks and strict trimmed-text comparisons
after preceding page actions. Dynamic typing targets can use explicit
selectors, field names or `@test-id` references. The field expression
is evaluated once before typing. Conditional branches can invoke actions on
existing pages, including fluent calls on a Page Object.
Action methods can bind computed strings from local variables, model
properties and concatenations. Each argument is evaluated once at that
step in the chain. Dynamic text works in form values and relative frontend
paths. Operations requiring static selectors still go to review when a
selector cannot be resolved.
Simple local assignments, locator and script reads, and bounded backend
polling can also be expanded. A poll checking explicitly for null and false
accepts zero as a valid result. A subclass may delegate to the parent
poll with a closure that runs a test fixture step before each callback.
The wrapper's timeout and forwarded arguments are preserved.

A constructor can take `visit('/')` directly. A fluent method can return
another typed Page Object constructed around the same tab, optionally
waiting for the next screen. Later actions use that class while the
original variable retains its own methods. URL polling can check multiple
required and excluded fragments against one observation per iteration.
Browser actions in a `try` block with a `finally` block and no catch run
on the same page, including cleanup after errors and panics.

Reads work on both named Page Objects and inline constructions such as
`(new Panel($page))->maybeVisible($selector)`. Arguments are evaluated
once in call order, including selectors used repeatedly during a wait.
Page methods can iterate over a literal list of selectors. Multiple actions
inside one visibility guard share a single check, even if the first click
changes the state of the element. A nullable form field can be guarded
by an explicit comparison with null.
Child constructors may forward the current tab to the parent and promote
private readonly string arguments. Each instance retains its own values
when building selectors and routes. A script count can supply the next
row index before a click. Price comparisons in form fields use the same
verified decimal parser as footer amounts.
Standalone helpers can accept the current tab or a typed Page Object,
run actions and return a backend probe. A captured static arrow can forward
its first parameter, the live tab, to a static closure that reads the page.
It binds the closure visible when the arrow was declared. Both signatures
are checked, including default arguments and union types for the page.
The compiler also recognizes
a bounded do/while helper that reads a value, returns on a match, waits
on the tab between attempts and throws a timeout exception. A callback
can capture a Page Object by value, read its text into a local and return
that text when it contains a literal substring. On a miss it must return
null. Each attempt makes one read, including the successful attempt.

A Page Object can snapshot a string returned by a script, trigger an
action and poll until the script result changes. A soft deadline lets
the next assertion decide whether an unchanged table is acceptable.
Visibility guards that throw a runtime exception preserve the final check.

A bounded do/while can return the first nonempty script string, keep the
first array snapshot, or wait for a boolean script. String reads preserve
whitespace unless the Page Object explicitly trims it. Download probes
can encode a marker once with `json_encode` before the loop. A page
number read can strip non-digits from a displayed label and compare the
result with the expected step. A URL guard can also advance a queue and
return a different Page Object after navigation. A zero-argument static method on a test fixture can
run after each unsuccessful read, before the pause. The generated case
uses the PHP service for this step, keeps `"0"` as valid text and saves
the requested screenshot if the wait expires. A helper that clicks a
dismiss button and waits for a script to return false runs the click once
and repeats only the observation.

A Page Object can wait for visibility before a script or a first-locator
visibility check. Enum-dependent labels are resolved before polling.
A summary reader can wait for the first run of digits, including zero,
and a containing wait can compare that count against a target. A redirect
reader checks the URL suffix after navigation and returns the final URL
if it stays unchanged. Measurements can resize the viewport and wait for
a control before reading JSON. The PHP service decodes associative arrays
with `JSON_THROW_ON_ERROR`, including a nullable result when the original
method explicitly returns null for an empty measurement.

Variadic string arguments can supply a list of table headers. A loop can
build a local selector for each label and a strict column lookup uses the
first matching index, including zero. A preview wait can reject both zero
and the previous fingerprint. A script wait comparing against a string
preserves PHP's strict equality, so a numeric result cannot end the wait.
Row text checks can delegate to a two-argument containment helper.
Redirect waits using `parse_url(..., PHP_URL_PATH)` compare only the path.
The action returned by the successful branch runs after the wait.

The compiler reads a static blob recorder from those same hashed inputs.
It runs the recording script on the current tab before a download action,
polls the original script by MIME type and strictly decodes the first
nonempty Base64 result in PHP. Local `hash_file('sha256', $path)` checks
can compare these bytes with the original fixture. A preview assertion
can reload its model, read the first media item and its relative disk
path, then compare the stored digest with the bytes and the browser's
SHA-256 result. File and model lookups run after the preceding page action.

Page methods can use `expect(...)->toBeTrue()` and `toBeFalse()` with
list reads, `in_array`, `sprintf` and `implode`. These checks use the same
assertion compiler as top-level tests, including their diagnostic arguments.
A script that joins menu labels and returns an empty array for an empty
result keeps the original separator and item order. Table header reads
can trim cells, discard empty strings and reindex the list while retaining
the label `0`. A form read can collect named input values in declaration
order, evaluating each field once. A multiline name column can select the last nonempty line
in each cell, preserving blank rows. Named integer counts require a minimum
row width check that covers every selected index. A short row fails the test.

A menu helper can return immediately if a direct button is visible, check
the trigger before clicking it, then probe the item. A helper that closes
the menu after reading it returns the value observed before cleanup.
A menu helper can retry a script directly or check visibility
before attempting to choose an option. When the last attempt fails, the
generated test reports the Page Object’s exception message, including bound
selectors in concatenations, `%s` substitutions and fixed `%.0f` durations.
For a text or URL containment check, the generated timeout message can
include the expected value, elapsed limit and a final read from the same
source. An unrelated call in that diagnostic requires review.
When the helper reads visible options after a script timeout, the generated
test runs the diagnostic script once and preserves the message for an empty
result. A switch can read its current state once and click only when the
script returned false.

A Page Object can compare a typed enum parameter with a case, wait for
visibility to match that result and fill a field only in the matching branch.
Selector builders can use a late-bound class constant, up to eight
integer placeholders in `sprintf`, or a label selected by an enum.
Numeric arguments are checked before use. An upload helper may receive
a string computed by `base64_encode` in the test. A count helper can open a
tab and wait for its contents before reading the locator count.
These steps run when the expression is evaluated.
A private string set by the first action can supply a path or selector in
the same chain. A new chain cannot inherit those mutable values.
A nullable string guarded by `?? throw` is checked when that branch runs.

Visibility assertions retry transient duplicate matches within the same
five-second deadline. A selector that remains ambiguous still fails.
Pest `text()` uses the nullable DOM `textContent`, including hidden children.
An explicit `innerText()` read still uses rendered text. The translator
supports `foreach` over dataset values using an existing Page Object,
action chains ending in a count, and optional menu checks that click once
before polling. A wait can stop at the first visible label from a fixed list
or after removing one row from the initial count. When a wait distinguishes
success and error notifications, it can return the expected error text and
keep timeout screenshots on the failure path.

Read methods may reuse a selector for a wait and a subsequent attribute,
text or enabled-state check. A required script result can distinguish
`null` from the string `"0"`. Integer reads support PHP's cast after
trimming or a validated digit filter that preserves a minus sign.
Text projections also support an indexed cell and removing grouping spaces,
nonbreaking spaces and dots.

Report KPI checks poll every 250 ms, retain the last available amount
and use the original tolerance of 0.005. A missing card is retried.
A diagnostic script for a failed field check runs only on failure.

Numeric Page Object reads can parse an amount such as `-1.234,56 €`
or a pagination string such as `1–10 de 9.876`. Chromium reads the text.
The PHP service applies the recognized digit filter, separator changes and
numeric validation. Footer checks repeat the original script every 200 ms
until the displayed amount differs from the expected value by less than
0.005 or the deadline expires. The recognized helpers use different rules
for decimal points. One treats dots as thousands separators. The other
accepts both `1.234,56` and `1,234.56`, treating a single separator as
decimal only when followed by two digits. Other parsing logic remains in review.

On timeout, an enabled-state wait retains the bound selector and the
Page Object’s formatted duration. Fixed decimal precision uses PHP rounding.

The Browser adapter checks visibility and enabled or disabled state through
Playwright. A bounded loop polling visibility on the first locator followed
by a strict visibility assertion retains the polling interval and timeout.
A private pathname check can wait while a route matches a literal or
starts with a prefix. It reads `window.location.pathname` once per poll
and preserves the helper's fallback on a script error or an empty result.
A setup action can run once before polling a delegated visibility check.
A screenshot at the timeout runs only if the deadline expires. Enum labels
passed to nested menu helpers are evaluated before polling begins.
Selectors, text and path fragments can include strings read earlier in
Chromium. When a loop waits for removal and then checks visibility again,
the generated test runs that final check even if the deadline expired.
A do/while helper that returns when the first match disappears and throws
on timeout keeps its deadline, including an immediate check for missing nodes.

Private instance helpers can be expanded from their declaring class.
For a bounded loop returning the page object on success, the translator
supports first-locator visibility probes combined with `&&`, `||` and `!`.
Conditions short-circuit in source order. The enabled-state do/while form
checks the first match immediately, then retries at the specified interval.
Both forms require a timeout exception and preserve explicit time budgets.
The generated timeout reports the wait location and budget.

For loops that only pause before a fallback, reaching the deadline resumes
the remaining actions. A conditional fluent return can choose a direct
button or a menu. Bounded select helpers check for an already open menu
before clicking, then poll for an option. A null option leaves the menu open.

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
a PHP skip unless the source itself checks availability before the visit.
An initial `visit($this->frontendUrl($path))` accepts a string computed by
the test, including a query. The runtime validates it before opening the
tab and prefixes a missing slash. Absolute URLs, host-relative URLs
starting with two slashes, backslashes and control characters are rejected.
A route can interpolate one variable or model field as a whole segment,
such as `"/invoices/{$invoice->uuid}/edit"`. The segment accepts letters
and digits in ASCII, hyphens and underscores. Dynamic paths are omitted
from static warmup. Case-proxied Octane visits and mixed initial origins are rejected.

Role calls on the current frontend page require a project-owned
`tests/support/browser_roles.rs` or an absolute path in
`LARAVEL_TEST_BROWSER_ROLES` during migration and compilation. Its source
hash and role model mode participate in suite reuse. It must define the
following function, returning success only after
provisioning the requested role and checking the signed-in UI.

```rust,ignore
pub async fn sign_in(app: &crate::TestApp, page: &laravel_browser::Page,
    helper: &str, email: Option<&str>, modules: &[&str]) -> Result<(), String>
```

The adapter receives the original helper name, including company, advisor,
taxi and admin variants. Admin takes email before page in PHP. Other
supported helpers take page first. Named arguments are supported. The UI
receives a nullable email and module strings. To provision a PHP fixture set
`LARAVEL_TEST_ROLE_MODELS=before` and implement
`browserRoleModel($helper, $email, $modules)` on the trusted bootstrap context.
It receives the original module values, including enums. Mode `1` looks up
the assigned model after sign-in. Without a model hook, assignments stay in
review. See `migration/verify-frontend.sh` for a synthetic implementation.

With the bundled Flesip adapter, a role on the current frontend tab can
check the active entity kind, read `frontendActiveEntity($page)` and
call `frontendOwnsActiveEntity($page)`. The kind check recognizes the
exact `activeContext.entity.kind` lookup with a null fallback. Ownership
uses the corresponding membership. Each read observes the current page,
so switching companies is visible to the next assertion.

The platform fixture uses `browserPlatformModel($platformRole, $email)`
in mode `before`. The translator recognizes explicit `ADMIN` and
`COMMERCIAL` cases of `PlatformRoleEnum` and the default admin case.
It marks these rows with `platform_host` and accepts `platformFrontendUrl`
on the same page. Flesip starts Next.js with `SUPER_ADMIN_HOST=localhost`
for these rows and restarts it when switching back to customer cases.
The original test checks the landing page for each role.

### Disposable Flesip verification

```bash
python3 migration/flesip/verify.py /path/to/flesip-monorepo
```

Use a trusted checkout with Composer and pnpm dependencies installed, local
PostgreSQL tools, Redis, rsync, PHP, Node, Rust, the migration parser and
baseline Playwright with Chromium. The runner copies backend and frontend
sources without environment files, clones workspace dependencies, initializes
a temporary PostgreSQL cluster and Redis server, and starts Next.js on localhost.
It runs a single worker with `PEST_PHP_PORT` set to the loopback target of
Next.js rewrites. The normal PHP server chooses a free port by default.

Run `python3 -B -m unittest discover -s migration/flesip` with PHP on the
path to check the launcher, local asset server and report aggregation.
These checks run in CI without a Flesip checkout.

In batch mode, users prepared by the test and users created by the role
helper both publish the supported Pennant flags and upload fixtures before
frontend sign-in. This includes the navigation flag set by the Entities
group in `beforeEach` and the TPV flag defined by `TpvSeeding`. The test
router serves the original catalog SVG files from `public/images/banks`
on the disposable backend. Missing files still reach Laravel.

The Flesip adapter mirrors explicit per-user Pennant activation and
deactivation for `ItemVariants` and `CompanyDirectDebitRemittances` from
the fixture process into Laravel requests. Each update keeps its original
user and test directory. When an original Browser row omits a role email,
the adapter uses the helper's default in that row's cloned database so
pre-visit fixtures and the browser act as the same user. Standalone role
checks keep synthetic addresses. To verify both user flags in separate processes and check the TPV helper, use
`python3 migration/flesip/verify.py /path/to/flesip-monorepo --user-features`.

The runner translates the project's `Contacts/EmptyContactsListTest.php` and
the focused [role checks](migration/flesip/Roles.php). It creates synthetic
users at `@example.test` using the project's role helpers and checks the
workspace through the login form. These checks cover access, not all actions
available to each role. The runner cleans up the temporary services, generated
test files and database on exit.

Run the same command with one of these optional flags for focused checks.

| Flag | Coverage |
|---|---|
| `--batch` | Compile all translatable rows, verify the manifest against the Rust test list and execute each row in Chromium. |
| `--batch Payrolls --payroll-actions` | Run the four files that open payroll row actions. The isolated patch waits for the menu itself and uses the row's view button for details. The remittance case closes the menu before clicking that button. Reports use the `patched-` prefix. |
| `--batch Remittances --remittance-payrolls` | Run four remittance files with [the payrolls fixture](migration/flesip/remittance-payrolls.patch) enabled before sign-in. Only the disposable copy changes. Reports use the `patched-` prefix. |
| `--batch Hr --employees-empty` | Test the current employee table's empty label in the disposable Page Object. These results have a separate `patched-` prefix. |
| `--batch Advisor --task-filter-fix` | Apply the [TaskActionFilter patch](migration/flesip/task-filter.patch) to the disposable backend. The filter can receive a relation as well as a concrete builder. Reports use a separate `patched-` prefix. |
| `--batch Invoices --face-module` | Run only the FACe file with the same module fixture as the invoice submission feature tests. The isolated database includes the module even when the download flag is off. Results use a separate `patched-` prefix. |
| `--batch Account` | Limit the run to a directory under `backend/tests/Browser`. |
| `--numbering` | Verify numbering persistence and call history with the project’s fake counter and two independent Laravel processes. |
| `--models` | A branch employee, an existing owner, a nested role argument and a sign-in form with a callback URL. The form case checks the application's own redirect. |
| `--projects` | Both original `ProjectVocabularyTest.php` cases, including the failing ordinary company fixture on revision `16c4095b57`. |
| `--projects-with-fix` | Both vocabulary cases with a [fixture patch](migration/flesip/project-vocabulary.patch) in the temporary copy only. The original seeder adds legal activity 6910 to the ordinary company when it creates a civil workflow. |

For model-based sign-in in `before` mode, the trusted context implements
`browserEmployeeModel($company, $assignedBranch, $email)` and
`browserFixtureAddress($user)`. The focused checks use synthetic
`@example.test` accounts. Batch runs also accept the original `.test` and `@test.com`
fixtures and use the application's testing factory defaults. Each row runs
in its own process with a fresh clone of the seeded database and a separate
cache prefix. CLI fixtures and Laravel requests use the same local S3 fake
and synchronous queue during a batch. Only the CLI clears the disk at the
start of each row. The Flesip role adapter allows 90 seconds for initial route
compilation on navigation. Assertion timeouts remain unchanged. The HTTP client rejects unplanned outgoing Laravel requests.

In the Flesip lifecycle probe, the paired cases use the Laravel Blade form
to sign in a synthetic admin before the first visit. The second case runs
with a fresh browser context. This verifies tab cleanup. Tests of the
original `browsingAs` helper itself still require separate support.

For expense uploads the disposable HTTP server uses a copy of the
project's fake upload fixture with a persistent local disk. The CLI
fixture still resets the disk per case. OCR tests share the fixture's
isolated Redis prefix with requests and process the queue from the CLI.
The payroll batch fixture also reinstalls the project's three-page PDF
converter and suppresses only the job attaching the original document.
To test upload routing, persistence and queue isolation in five Laravel
processes, run `python3 migration/flesip/test_uploads.py /path/to/flesip/backend`.
This check uses a temporary Redis server and no external OCR provider.

For synchronous bulk exports the HTTP fixture holds a per-test lock while
handling `POST /api/v2/bulk-exports`. CLI reads from `bulk_exports` wait up
to 25 seconds for that request to return. The lock is also released on
exceptions. The test still checks the actual status and file contents.
On failed Reports and Exports rows, `bulk_export_states` records aggregate
status counts when available, before the runner drops the temporary database.

The batch includes the source of the numbering fake in the helper list.
When a seeder returns the fake, requests use the same numbering sequence
and counter value. Only sequence keys, dates and numbers are stored in the
temporary directory. A shared lock makes the CLI wait for an in-flight
request to publish its counter before reading the history and evaluating
`assertGenerated()` with the Unit compiler's counter checks.

The Flesip bootstrap uses the checkout's fake FACe client. Each HTTP
application binds the same fake certificate store as the CLI scenario. The CLI
and request processes exchange the configured acceptance or rejection and
the fake's submission records inside the disposable fixture directory.
Run `php migration/flesip/test-face.php /path/to/flesip/backend` to verify
the exchange independently of the browser and the application server.

For VeriFactu, the disposable HTTP application uses the project's local
census fake. The CLI reads its recorded calls once, in order. The batch
also indexes the AEAT notification fake to check `assertNotified()` against
its source and receiver. Telescope shares the watcher selection made by
the test seeder. Verify each exchange with `php migration/flesip/test-census.php /path/to/flesip/backend`
and `php migration/flesip/test-telescope.php /path/to/flesip/backend`.
Subscription fixtures bind the current Laravel test case to Pest for
time travel inside the original project helpers.

The chat endpoint tests share only the integer daily message limit between
Laravel applications. The isolated HTTP server uses a synthetic provider
only for those tests and only with the HTTP and chat job fakes together.
Run `php migration/flesip/test-chat.php /path/to/flesip/backend` to verify
the zero limit, unrelated settings and isolation from other tests.

For the two register-account tests the CLI owns the original Laravel mock.
HTTP requests record the dispatched template enum in the isolated test
directory. The CLI replays each template once to the mock callbacks, which
only inspect the template or increment a counter. Recipients and message
attributes are omitted. Other test files do not enable this fixture.

The isolated Exports group serves files on the local S3 test disk through
the frontend download route. This lets the browser finish the download
before the application displays its completion message.

Use `--batch --notification-module` to check the four advisor message
files and the Desk audience tests with the notification module contracted
by the disposable advisor fixture. This uses the project’s subscription
helper and keeps the original authorizations and test assertions. It
does not add the paid push or SMS channels. Results are marked as patched.

Use `--batch --page-fix desk-heading --page-fix provider-menu --page-fix notice-search`
to check three Page Objects in the disposable copy. Each option selects only
its corresponding test file. The changes use the current Desk heading, pick
“Crear” from the provider menu, and wait for the notification table to change
after typing a search. The runner leaves the original test bodies intact and
writes these results to `patched-flesip-*.jsonl`. Use a single option to
check one change. The group and retry filters must match the selected files.

Use `--batch --item-rows` with `--retry` to test the
[document line selectors](migration/flesip/item-rows.patch) in a disposable copy.
The table can render a single spanning cell after each line. These selectors
index rows with adjacent cells and use the same rule for quote and delivery
note line counts. Reports use the `patched-` prefix.

Use `--batch Entities --entity-assignments` to check the people list
after its separate branch query has populated the row. The disposable
Page Object waits for the assigned branch before the original assertions
read both rows. These runs are recorded separately as `patched-flesip-*.jsonl`.

Use `--batch Pos --pos-open-till` to test the six sales files that select
products immediately. In the disposable Page Object, opening the POS also
opens the till through its closed notice with an opening amount of 50.
The cancellation flow uses the invoice dialog’s named fields with
`fill()` and Tab, as in the invoice Page Object. It still waits for the
confirmation button and verifies the resulting sale. Ordinary batches
use the original Page Object.
The runner writes these diagnostic results to `patched-flesip-*.jsonl`.

Batch mode writes the compiled inventory and a JSONL execution report to
`local-results/browser/`. Each result identifies the source file, digest,
PHP line, Rust test name, duration and outcome. The process exits unsuccessfully
if any selected row fails or times out. Declarations still in review appear
only in the manifest. A passing batch covers the rows that were generated.
An unhandled PHP service exception reports the binding number and exception
class. The runner keeps the message and object private for exception assertions
and callback handling.

Repeat `--only-file tests/Browser/Group/ExampleTest.php` with `--batch`
to compile a set of test files across directories. Paths are relative
to the backend and must belong to the selected group and fixture.
Use `--batch --new-since previous.rs.json` for newly generated rows and
changed test files, or `--batch --retry previous.jsonl` for previous failures.
A retry alone compiles the source files with failed or timed-out rows.
The runner still checks names, line numbers and test file hashes before
executing the requested rows. Filtered manifests cannot serve as a baseline
for `--new-since`. Combining both flags scans the whole selected directory
and runs the union. Changes to shared Page Objects and the
runtime require a full rerun to validate previously passing rows.
The runner runs `next build --turbopack` once per disposable lab, then
serves that build with `next start` across the entire batch and restarts.
It checks the compiled login, dashboard and auth routes and verifies that
the API rewrite targets this lab's Laravel port. These checks accept localized
static pages and the locale prefix on Next.js rewrites. A build from another lab
would still reference its old port. The runner copies pnpm dependencies and
workspace packages into the temporary monorepo, using copy-on-write clones
on macOS when available. Runs in the same checkout take turns using a file
lock so only one disposable frontend runs at a time.
For literal frontend paths the manifest records `frontend_routes`. The
runner requests the login form and matching local page routes before each
case. It skips parameters, queries and API routes except the CSRF readiness
probe. It never follows redirects from protected routes.
The batch runner restarts its disposable Next.js server after two consecutive
navigation timeouts or a failed warmup. It retries the warmup once and
keeps all test failures in the report without replaying the tests.
To count unique executions across reports, run
`python3 migration/flesip/report.py suite.rs.json first.jsonl second.jsonl`.
Pass `--patched patched-flesip-*.jsonl` after the original reports to compare
isolated changes on rows that failed or timed out without a successful run.
The comparison lists excluded attempts when the file, line, name or source
digest differs. It leaves the original counts and `--failed-retry` selection unchanged.
Add `--operations browser-calls.json` from the same full Browser tree to
count direct calls in generated, inactive and pending declarations. The
report checks source hashes for the test files and counts each call once
even when a dataset has multiple rows. Calls in helpers have a separate
column. These counts describe the source and do not measure branch coverage.

Rows with conflicting outcomes stay visible in the mixed column. Stale
test digests and truncated report lines are rejected. Add
`--navigation-retry navigation.jsonl` to create a fresh retry file containing
only rows for which every recorded attempt timed out during navigation or
frontend warmup. Rows with any success or another failure remain in the
summary and are excluded from this retry file. The file contains test
identifiers and source digests without the browser diagnostics.
Use `--failed-retry failures.jsonl` to include all rows with failures or
timeouts and no successful attempt. With `--patched`, use
`--unresolved-retry unresolved.jsonl` to select the subset that also lacks
a successful run with isolated changes. Add `--retry-group Projects` to
limit any retry file to one group while retaining a full summary. When Laravel
returns HTTP errors during a failing case, the execution report includes
counts by method, route template, status and exception class. The counts
describe requests observed during that row and do not establish causality.

### Browser fakes

Use the isolated PHP CLI server with `TestingBridge\Bridge::install` for
Laravel `Mail::fake()`, `Queue::fake()`, `Bus::fake([Job::class])`, `Storage::fake('disk')` and
`Http::fake()` calls before the first visit. They share a per-test plan. RecordedMail captures
mail, the disk persists between requests until the test directory is removed,
and HTTP fakes apply to the Laravel client on each request. Browser and
Next.js network calls are outside that client. A final Laravel report request
can use a fresh fake disk after the browser click. The translator keeps
`Storage::fake` in the PHP process immediately before
`actingAs(...)->get(...)->assertRedirect()` when only report checks and
parking the page remain. Other late resets stay in review.
An ordered `Http::fake([...])` map accepts unique literal patterns and fixed
`Http::response` replies with a string or array body and optional status.
Both Laravel processes reject stray requests when that map is present.
Dynamic handlers and response sequences stay in review.

With `Notification::fake()` before navigation, the bridge records only
recipient class, key and notification class. A two-argument
`Notification::assertSentTo($recipient, Notice::class)` accepts a matching
delivery from either process. Mail assertions can check an exact recipient
with a typed arrow function using `hasTo`, or check for no sent or queued
mail across both processes. After navigation,
supported per-class Mail, Queue and Bus assertions add the CLI counts to
deliveries recorded by the HTTP bridge. The bus records regular, synchronous
and after-response dispatches only for explicitly selected jobs. Matchers that need the original
PHP objects stay in review. After an explicit HTTP fake or a fixture poll,
a positive `Http::assertSent` checks matching requests recorded in the
local Laravel process. This covers jobs processed by the test fixture.
With an explicit HTTP fake, `Http::assertNothingSent()` and
`Http::assertSentCount($n)` for a literal integer add the local count to
the server's count. The bridge records only the number of outgoing Laravel
client requests per response. A missing count fails the assertion.
Request order and negative predicates across processes stay in review.

The router records queue pushes by default. For an application that needs
synchronous jobs, call `TestingBridge\Bridge::install($app, recordQueue: false)`.
An explicit `Queue::fake()` still takes precedence.
A pre-visit `Feature::define(Flag::class, fn (): bool => true)` or its false
counterpart installs the same Pennant flag in both PHP processes. Scoped
or dynamic resolvers require review. Run
`bash migration/verify-browser-pennant.sh /path/to/laravel` with a local
Laravel installation containing Pennant to exercise both values in Chromium.

Other loop bodies, constructor effects and unresolved arguments keep the
scenario in review. Page classes are parsed without executing them. Source
hashes invalidate stale comparisons.

Run `bash migration/verify-browser.sh` after installing the baseline npm
dependencies and Chromium with `npx playwright install chromium` inside
`baseline`. The fixture compiles generated Rust against the pinned
Playwright version and exercises local HTML pages in Chromium. It supplies
a minimal page handle and local PHP server with Eloquent and SQLite.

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

The example check generates a suite under `tests/` and another outside
the repository. It compares their manifests and expands the local runtime
includes before comparing the code. It also checks the formatted local
suite against `tests/migrated.rs` with `rustfmt --edition 2024`.

Set `PEST_BIN` to an absolute path for a different Pest entry point.
Use `PEST_COMPARE_PHP_MODE=isolated` to run the comparison with the
per-test PHP server when FrankenPHP is unavailable. By default suites
with PHP-only cases use the isolated server and dual-backend suites
use Octane.

Compare runs Pest once per source file and the Rust runner once for both backends. It checks the source hash, exact JUnit labels and per-backend identities. Regenerate manifests created before the pest_name field. The PHP CLI requires SimpleXML. The output shows missing or failing cases. It compares test outcomes, not full DOM or side-effect traces. The deliberate failure in verify.sh is expected. The script checks that exactly one mismatch is found and deletes its temporary suite.


## Mobile tests

`TestApp::mobile` opens the app in the iOS simulator or the Android emulator against the server of
the test, so the same steps run with `--backend php` and with `--backend rust`:

```rust
#[laravel_test]
async fn shows_the_order(app: TestApp) {
    let mobile = app.mobile(&IPHONE).await;
    mobile.get_by_text("Pedidos").click().await;
    mobile.get_by_text("Silla").assert_visible().await;
    mobile.close().await;
}
```

`laravel-browser-rs` documents `Mobile`, the simulator or emulator it needs and `agent-device`. The
app must have its API at `http://localhost:9898`, and on iOS each test erases the simulator's
keychain: give the tests a simulator of their own.

### Migration from TypeScript

`mobile-audit` and `mobile-batch` read a suite of `*.e2e.ts` files written for `e2e` and
`@e2e-dev/mobile`. They need Node 22 and the suite's own packages installed: its TypeScript, 7.1 or
later, gives the syntax and the types. `LARAVEL_TEST_TYPESCRIPT` points to another one. Nothing of
the suite runs.

```sh
cargo laravel-test mobile-audit ../app/e2e/tests inventory.json --profile mobile.json
cargo laravel-test mobile-batch ../app/e2e/tests tests/mobile --profile mobile.json
cargo laravel-test --suite mobile --backend php --workers 1
```

Both exit with 2 while something is in review. The audit prints how many files translate whole and
which calls stop the others, with how many files each one stops alone. The batch writes the tests,
the helpers they reach, and a manifest beside them with the source line of each test and of each
item in review. A test is only generated when everything it reaches translates; nothing is left out
in silence. The manifest's `dropped` lists what a test can go without: steps that run only with an
environment variable or with Metro, installing the app, which every test starts with new, the
`momentum` of a scroll of the whole screen, and the blocks that only remove data. A test with `skip` in its options becomes one with `#[ignore]` and its reason.

The generated suite includes `tests/support/mobile.rs`, yours to write: `application()` for the Rust
backend, with its `BrowserServiceProvider`, `mobile_app()`, `platform()` and `credentials(account)`. This repository's own is an
example: `MOBILE_APP` is the app, an `.apk` for Android and a `.app` for iOS, and
`LARAVEL_BROWSER_EMULATOR` or `LARAVEL_BROWSER_SIMULATOR` the phone.

One run uses one platform. What compares `platform` in TypeScript asks `platform()` in Rust. A test
with `platforms`, or with a `test.skip` on the platform, returns at once on the others and says so
with `--nocapture`: Rust counts it as passed.

#### Data

Suites like these make and check their data through the HTTP API of a shared account. In Rust your
project does it, with its factories and its models. Name in the profile the helpers that give a client
of the API, or that call it:

```json
{
  "data": ["openApi"],
  "given": {"orders/02-edit.e2e.ts": {"draftOrder": "An order in draft named «Mesa»."}}
}
```

`await api.createArticle('Silla', 12.5)` becomes `api.create_article("Silla", 12.5).await`, with the
types of the TypeScript method. `given` is for a test that goes on from what an earlier file left: it
starts with `given("draftOrder").await`.

A `finally` or an `afterEach` that only removes data is dropped, with what it reads to do it. The first
word of a method says what it does: `remove`, `delete`, `cancel` or `reset`, among others, remove, and
`find`, `get` or `count` read. `clean_start` names the rest of those that remove. A block that does
anything else stays whole. So your project must give each test a clean database, with both backends:
the PHP server is new for each test, but the database it reads isn't.

Each call is a `POST /api/laravel-testing/data` to the server of the test, with the method and its
arguments, and the test fails with the name of any method that the project lacks. With PHP,
`php/laravel-router.php` answers it, only in the `testing` environment, with the object that
`tests/mobile-data.php` returns (`LARAVEL_TEST_DATA` points to another file):

```php
return new class {
    public function createArticle(string $name, float $price, array $taxIds = []): string
    {
        return (string) Item::factory()->create(['name' => $name, 'price' => $price])->id;
    }

    public function draftOrder(): void { /* the scene */ }
};
```

A router of your own calls `TestingBridge\Data::asks()` and `answer($file)` once Laravel has booted. An
argument the test leaves out takes the default of the method: it travels as `null`, or not at all in an
object, so a `null` that the test gives goes to review where the argument could also be left out, or
inside an object. In Rust, `application()` has the same
methods:

```rust
.with_routing(|routing, _| {
    routing.api(|route| {
        answer_data(route, |method, args| async move {
            Ok(Some(match method.as_str() {
                "createArticle" => json!(create_article(&args).await?),
                _ => return Ok(None),
            }))
        });
    });
})
```

`tests/mobile_data.rs` runs both.

#### What stays in review

- Data over HTTP that the profile doesn't name, a client of the API opened with arguments, and two
  clients with a method of the same name: the project answers by the name of the method alone.
- What Node does outside the app: files, processes, proxies.
- Tests that go on from another one in a `serial` group, or in an earlier file without its `given`.
- A helper called with a platform that isn't the phone's, and a list that a helper changes for its caller.
- `test.skip` on what the screen shows, `not.toBeSelected`, `not.toHaveText`, the role `radio`, the
  network of the device, and regular expressions that look ahead or behind.

The optional profile says the rest of what the code can't:

```json
{
  "clean_start": ["cancelRequests"],
  "needs": {"orders/02-edit.e2e.ts": "the order of 01-create"}
}
```

`clean_start` names helpers that only remove what earlier runs left, and `needs` the files that
depend on data of another and have to wait for it. An action waits 10 seconds here and 30 in `e2e` when the test gives no
timeout.

`migration/verify-mobile.sh` checks the translation of the fixtures and compiles it.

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
are assigned first to the lightest shard. History is optional. TIA uses
`cargo laravel-test tia run --plan-json`. The runner reuses the executable returned by TIA when available and builds locally for older plans. The selection is checked against the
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
