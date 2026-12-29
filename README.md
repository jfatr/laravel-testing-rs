# Laravel Testing for Rust

[![crates.io](https://img.shields.io/crates/v/laravel-testing-rs.svg)](https://crates.io/crates/laravel-testing-rs)
[![docs.rs](https://img.shields.io/docsrs/laravel-testing-rs)](https://docs.rs/laravel-testing-rs)
[![Rust](https://github.com/jfatr/laravel-testing-rs/actions/workflows/rust.yml/badge.svg)](https://github.com/jfatr/laravel-testing-rs/actions/workflows/rust.yml)
[![CodeQL](https://github.com/jfatr/laravel-testing-rs/actions/workflows/codeql.yml/badge.svg)](https://github.com/jfatr/laravel-testing-rs/actions/workflows/codeql.yml)

Run the same scenario against a PHP server, a Rust application, or both. The default configuration runs PHP CLI. The Octane adapter targets the included Laravel 13 testing application.

For handwritten Rust tests using Eloquent factories, see [Unit tests with an injected application](migration/UNIT.md#handwritten-eloquent-factory-tests).

To translate a Pest suite, start in a disposable checkout of the Laravel application. Use a dedicated
PostgreSQL test database. Review the generated database name and connection before running the suite.
Template creation empties that database. PHP fallback runs application and test code with your permissions.

```bash
cargo install --path /path/to/laravel-testing-rs --locked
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
The runner embeds the translator and uses laravel-browser-rs 0.5.2 from crates.io.
Both projects use Laravel Rust 0.7.0.

```sh
cargo install laravel-testing-rs --version 0.9.2 --locked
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

The application in Rust must use laravel-rust 0.7, whose types are in this crate's API. If it uses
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

The body of a test reads, writes and calls the members of that context as Pest's
does: the protected ones, and the private ones that its own class or its traits
declare. A private member of the parent, or one that doesn't exist, is an error. So
return an object of a class of its own that extends the test case and has the traits
of `uses()`, as Pest makes for each file.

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
that it can translate whole, [with the project's own code](#code-of-the-project-that-takes-the-page)
inside. A case that needs something that has no Rust holds its page in PHP
instead, through Node and Playwright, as
[`unit --browser-page`](migration/UNIT.md#browser-cases-with-a-laravel-test-context)
does. Its row in the manifest has `"page": "php"` and, in `page_reason`, what Rust
could not translate. `migrate` and `batch` end with how many tests are Rust whole and
how many keep their body in PHP, with those reasons, so a suite that passes in Rust is
not taken for one that was translated.

In both modes `visit()`, `navigate()` and `goto()` take a path or a URL that PHP
computes, such as `route('login')`. A URL of another site fails. A field or a
button is found by id, by name, by `@test-id` and then by its whole text, and
the driver repeats a check for up to 5 seconds, as Pest does.

Run `bash migration/verify-page-server.sh /path/to/vendor/autoload.php` to check
both kinds of page with cases that pass and cases that must fail.

### The same browser tests against an application in Rust

`cargo laravel-test suite browser compare` runs one translated file, whose models, factories and queries are Rust
too, against the application in PHP and its port to laravel-rust, and says which cases tell them apart. See
[Browser tests against both applications](migration/SUITE.md#browser-tests-against-both-applications).

### Code of the project that takes the page

With a server for each case, Rust also has the project's code that takes the page or
opens it. Its body is written where the test calls it:

- Methods of the test case, of its traits and of its parents, through any number of
  levels, with defaults, named arguments, early returns and the page that they give back.
- Static methods of other classes under the tests' folders, functions of the test file and
  of `LARAVEL_TEST_BROWSER_HELPERS`, and closures of the test, also when a method takes them.
- The closure that a class gives, in `OrderCard::check()->call($this)` and
  `(OrderCard::check())()`. A closure that never runs counts no check.

The translator reads which class has each method from `pest()->extend(...)->in(...)` and
`uses(...)->in(...)` of the helper files and from Composer. PHP is asked again when the test
runs: if it would call another method, or the file changed, the test fails and asks for a
new translation.

A page opens at the first step or check that looks at it, as in Pest, and not where the test
calls `visit()`. Each `visit()` has a browser context of its own.

What the application keeps, such as a binding, a listener, a model event or the callback of a
fake, stays in PHP as it is written, with the variables that it shares with the test. PHP can
call it while Rust waits for the browser.

A `try` with the page runs in Rust with its `catch` and `finally`. A failed step or check of
the page is PHPUnit's `ExpectationFailedException` there, as in Pest, so a `catch` of
`RuntimeException` takes it. A step that the engine can't run fails the test, whatever encloses it.

`collect($rows)->map(fn ($row) => $this->textOf($page, $row))` is a loop in Rust. An array of closures that the test
gives to a method, chosen by a key, is one branch for each. A wait whose closure tries `Bus::assertDispatched()` runs
here too. A private property of the test case is read and written in PHP, where it is.

Two things stop the test when it runs, with `needs PHP` and the line, and not when it is translated: the page given
to an object that the test case keeps, and a helper that takes Playwright's own page (`$page->page()->context()`)
behind an early return, such as a recorder that only some runs turn on.

These keep the whole body in PHP: a method that calls itself, a `return` inside a `finally`, a
`try` whose test skips itself, a page that one branch opens and the test uses later, and `on()`,
`inDarkMode()` and the other options of a browser context.

A project declares these in its [names file](#initial-frontend-visits-roles-and-browser-fakes):

```json
{
    "hosts": ["portal.localhost", "*.portal.localhost"],
    "sign_in_roles": ["signInThrough", "enterAs"],
    "sign_in_parameters": ["page", "user"],
    "sign_in_default": {"enterAs": "admin"}
}
```

- `hosts`: the hosts of the application besides the case's own server, for tests that visit a
  URL that a method computes, such as `visit($this->tenantUrl($tenant, '/orders/'.$order->id))`.
  `*` is one label. PHP computes the URL, and the browser goes to that host, so the application
  sees the tenant. It has to be `http`, at the port of the case's server, which `config('app.url')`
  has. Any other host or port fails the test. Names under `localhost` need no DNS.
  A host with a port, such as `*.app.localhost:3000` or `*.app.localhost:*`, is another server of the project: its
  own frontend. The browser goes there with the URL that PHP computes, and `frontendUrl`, `signInThroughFrontend` and
  the like are then written in Rust like any other method, without `PEST_FRONTEND_URL` and without a role adapter.
- `sign_in_roles`: the methods that sign in with a page and a user, which the
  [role adapter](#initial-frontend-visits-roles-and-browser-fakes) does with the address of
  that user. One that isn't listed is written in Rust like any other method. `signInThroughFrontend`
  and `signInThroughFrontendUi` are of the list unless the project has a frontend of its own.
- `sign_in_parameters`: how the project calls the two parameters.
- `sign_in_default`: the method of the test case that gives the user when a test leaves it out.
  Without it, the default is what the sign-in method assigns in its first statement, such as
  `$user ??= $this->member()`. If it does neither, the test stays in PHP.

Run `bash migration/verify-page-bodies.sh /path/to/vendor/autoload.php`, with the Composer
autoload of a project that has Laravel, Pest Browser, Mockery and Playwright, to run the
[fixtures](migration/fixtures/bodies) in Pest, on Playwright and on the direct engine.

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
In a test written in Rust, `download()` of a [locator](#locators) starts listening before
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
The first document uses the events that the browser driver recorded. Later top-level navigations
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
A runner can record that outcome as `skipped`, separately from
passes and failures. A later skip cannot hide an earlier failure.
Use the default mode for strict JUnit comparison.

This static inventory includes helpers and calls after an unsupported statement.
It follows explicit closure captures, implicit arrow-function captures and
typed page parameters. It probes each recognized browser operation separately. `emitted` means the
isolated expression translated, `needs_context` includes unresolved arguments
and unsupported signatures, and `review` flags unknown operation names.
Page Object and project calls are counted separately. Use the regular audit
to measure complete declarations and run the generated suites to check behavior.

### Tests on the direct Chrome engine

Set `LARAVEL_TEST_BROWSER_ENGINE=direct` while migrating to run browser tests
without Playwright or Node where possible. The test process then drives the
headless Chrome itself, with `laravel_browser::direct`. It is off by default,
experimental and for Unix.

```bash
LARAVEL_TEST_BROWSER_ENGINE=direct php migration/migrate.php tests/Browser/ShopTest.php tests/shop.rs
```

The translator chooses for each test. One goes to the direct engine when every
operation and selector it uses is on the list in
[browser-direct.php](migration/browser-direct.php), and to Playwright otherwise.
Nothing falls back while a test runs. The translator prints how many tests went
to each engine and why, and writes `engine` and `engine_reason` in the manifest.

Selectors are Playwright's: CSS with `:has()`, `:has-text()`, `:text-is()` and
`:visible` anywhere, `text=`, `role=`, XPath, `internal:role=button[name="Save"i]`,
`internal:label=`, `internal:text=` and the like, joined by `>>`. What both engines
are known to read alike is written in
[browser-selectors.grammar](migration/browser-selectors.grammar), and nothing else is
taken. A selector that the engine can't read is an error, never an absence.

The translator follows a selector to where it is written: variables, helpers,
conditions, the items of a list or a dataset, `??`, `sprintf()` and `implode()`. One
that a helper builds is accepted by its shape: fixed texts, numbers, and any other
value between quotes, such as `'internal:role=button[name="'.$name.'"i]'`. A value
outside quotes, such as `'#row-'.$id`, is checked when the test runs: it can only be a
name or a number there, of letters, digits, `-` and `_`.

A selector that only the test knows, such as one that comes whole from the page or
`'text='.$name`, is read with the same grammar just before its step. If it isn't in
it, the test fails there, where Playwright might read it and go on. The error says so,
with the place where the selector stops being known:

> the direct engine didn't run this step: the test built the selector "i:near(#one)",
> and from "near(#one)" on it isn't one that this engine is known to read as
> Playwright does

To run one test on Playwright whatever it uses, put this comment anywhere in it and
translate the file again. Pest ignores it, and the other tests stay as they are:

```php
it('finds the nearest price', function () {
    // browser-engine: playwright
```

These stay on Playwright: frames, held keys (`withKeyDown`), native drag and drop,
accessibility checks, screenshot comparisons, a second `visit()` in one test,
clicks with a position, delay or time limit, `:near()` and its kin, and a selector
known only as the test runs where the test expects a failure.
Tests with `LARAVEL_TEST_BROWSER_SERVER=case` and tests that sign in through a
[role adapter](#role-adapters-on-the-direct-engine) can go to the direct engine too,
and so can the ones whose [page is in PHP](#pages-in-php-on-the-direct-engine).

Three things differ. Text that is no date fails when filled into a date field, which
Playwright empties. A file attached to a text field fails, where Playwright does
nothing. Screenshots don't stop the animations inside frames.
`LARAVEL_BROWSER_CHROME` names another Chrome. `--reuse-browser` and
`--prewarm-browser` start the Chromium of Playwright only.

Run any `migration/verify-browser*.sh` or `verify-webpage.sh` with the variable
set to check the fixtures on it. `verify-browser-shop.sh` compares both engines
and Pest by itself, with page objects that build their selectors, and
`verify-browser-roles.sh /path/to/vendor/autoload.php` does with role sign-ins, with
and without a server for each case.

#### Pages in PHP on the direct engine

A case with `"page": "php"` in the manifest calls its page through a socket. On
Playwright a Node process answers there. On the direct engine the test process
does, so that case starts neither Node nor Playwright. Neither PHP nor the test
changes. Held keys, drag and drop, devices, dark mode, languages, time zones,
geolocation, dialogs, several pages in one test, screenshots, locators and
accessibility checks all work.

The body of such a case is PHP that can call any code of the project, so its
engine is chosen in two steps:

1. While translating, [page-direct.php](migration/page-direct.php) follows what the
   case can reach in `app` and `tests`, by the names it calls or writes. If it finds
   something that the direct engine lacks, the case is for Playwright and the manifest
   says why, such as `withinFrame`.
2. While running, a page may still ask for something missing that a package or the data
   brought. If no page of the case is open yet, the case begins again on Playwright, whole,
   and only that run counts. A line on the standard error says so. If a page is open, it
   may have written something outside of the test's transaction, and a second run would
   write it twice. So the test fails, and says what is missing: put the comment
   `// browser-engine: playwright` in it and translate it again.

A case that fails for any other reason isn't run again: that could hide its failure.

These stay on Playwright: `withinFrame` and selectors that enter a frame, `evaluateAll`,
`selectText` and `tap` of a locator, `:near()` and its kin, clicks with a position or a
delay, context options other than those that Pest's own methods set, and selectors that
aren't valid. Other messages of a failed step are worded differently. Checks have the
same messages.

`bash migration/verify-page-engines.sh` compares every operation on both.
`verify-page-direct.sh /path/to/vendor/autoload.php` runs whole cases without Node, and
others that must fail, begin again or stop with the notice.

#### Role adapters on the direct engine

An adapter written for Playwright needs no change if it only uses what both
engines have. The translator compiles a copy of it, and of the files that it
includes, with the names of the direct engine in the place of
`laravel_browser::Page`, `playwright()`, `playwright_rs` and `crate::TestApp`. It
can use:

- of the application, `url`, `request` and the assertions that take a page, and
  `visit` in `prepare_panel_admin` alone, whose tests stay on Playwright;
- of `Page`, all of it: `visit`, `click`, `press`, `fill`, `text`, `url`,
  `assert_see`, `assert_dont_see` and `assert_path`;
- of `playwright()`, `goto`, `reload`, `go_back`, `go_forward`, `evaluate`, `title`,
  `content`, `wait_for_url`, `wait_for_function`, `wait_for_load_state`, `locator`,
  `get_by_role`, `label`, `text`, `placeholder` and `test_id`, `local_storage`,
  `session_storage`, `add_init_script`, `set_extra_http_headers` and
  `set_default_navigation_timeout`;
- of a locator, its usual actions and reads, `count`, `wait_for`, and `expect` with
  `to_be_visible`, `to_be_hidden` and `to_contain_text`;
- of the context, `cookies`, `add_cookies`, `clear_cookies`, `storage_state`,
  `set_storage_state`, `set_extra_http_headers`, `add_init_script`, and `request`,
  whose requests share the cookies.

The list is in [browser-roles.php](migration/browser-roles.php). If the adapter uses
anything else, in any of its functions, every test that signs in stays on
Playwright, and the manifest says why: `the role adapter uses BrowserContext.new_page`.
These small changes make most adapters fit:

- Name what you import instead of `use laravel_browser::playwright_rs::protocol::*`.
- Keep its functions in the adapter, or in files that it takes with `include!` or
  `mod`, inside the crate. A function of `crate::` or of another crate that takes a
  page can't be copied.
- Give a type to a value that the translator can't follow, such as
  `let tab: &Page = ...` for one that comes out of a tuple or a list.
- Read `page.url()` after a `goto`, instead of the status of its response.
- Read or change storage with `storage_state` without options. Passkeys, IndexedDB
  and the private file system aren't restored.

A `static` in an adapter lasts for one test on both engines, because each test has
its own copy. Keep sessions that several tests share in a file. After changing the
adapter translate again: until then the build stops and says so.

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

The adapter receives the original helper name. The helpers of a project are
listed in its own `laravel-test.names.json`, or in the file that
`LARAVEL_TEST_PROJECT_NAMES` points to, so the translator holds no name of an
application:

```json
{
    "module_roles": ["browsingAsMember"],
    "admin_roles": ["browsingAsAdmin"],
    "platform_roles": ["browsingAsStaff"],
    "platform_enum": ["App\\Enums\\StaffRole", ["ADMIN", "SALES"]]
}
```

A helper in `module_roles` takes page, email and modules; one in `plain_roles`
takes page and email; one in `admin_roles` takes email before page.
`role_parameters` renames those parameters. Named arguments are supported. The UI
receives a nullable email and module strings. A change to this file needs a
fresh translation. To provision a PHP fixture set
`LARAVEL_TEST_ROLE_MODELS=before` and implement
`browserRoleModel($helper, $email, $modules)` on the trusted bootstrap context.
It receives the original module values, including enums. Mode `1` looks up
the assigned model after sign-in. Without a model hook, assignments stay in
review. See `migration/verify-frontend.sh` for a synthetic implementation.

With `LARAVEL_TEST_BROWSER_ROLES` set, `observations` maps helpers that read the
current account to `entity` or `owner`, and `session_kind` names the helper and
the keys of its account kind. The adapter answers them in `observe_entity`.
Each read observes the current page.

The platform fixture uses `browserPlatformModel($role, $email)` in mode
`before`. The first case in `platform_enum` is the default. These rows are
marked with `platform_host` and accept `platformFrontendUrl` on the same page.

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


## Browser engine

`app.visit` opens its page on the engine that the run asks for, and the test does not change:

```bash
cargo laravel-test                                     # Playwright, the default
cargo laravel-test --engine direct                     # Chrome, without Playwright or Node
LARAVEL_TEST_BROWSER_ENGINE=direct cargo test
```

`app.visit_frontend` does the same for a frontend that another server has, such as Next.js, at the origin of
`PEST_FRONTEND_URL`.

The direct engine is experimental and for Unix. It has one tab for each test, so a second visit takes
the tab of the first, and using the earlier page then fails. Translated tests do not follow this choice:
[their engine](#tests-on-the-direct-chrome-engine) is chosen for each one when migrating.

### Locators

The page finds its elements by role, label, text, placeholder, test id or selector. Every step works on both
engines, and waits until its element can take it:

```rust
let page = app.visit("/invoices/new").await;
page.get_by_label("Customer").fill("Acme").await;
page.get_by_label("Tax").select("Reduced").await;
page.get_by_role("checkbox").named("Paid").check().await;
page.locator("#logo").set_files(&["tests/logo.png"]).await;
page.get_by_role("button").named("Issue").exact().click().await;
page.get_by_role("status").assert_text("Issued").await;
let file = page.get_by_role("link").named("Download").download().await;
assert_eq!(file.name, "invoice.pdf");
```

- A name or a text matches a part of it in any case. `exact()` after it asks for the whole one. `nth`, `first`
  and `last` choose one of several, and a step that finds several fails.
- Steps: `click`, `double_click`, `hover`, `focus`, `fill`, `type_text`, `press_key`, `check`, `uncheck`,
  `select`, `set_files` and `download`.
- Assertions wait five seconds: `assert_visible`, `assert_hidden`, `assert_text` for a part of the text,
  `assert_value`, `assert_count`, `assert_enabled`, `assert_disabled`, `assert_checked` and `assert_unchecked`.
- Reads: `text`, `texts`, `value`, `attribute`, `count` and `is_visible`.
- The page also has `reload`, `back`, `forward`, `title` and `evaluate`, which runs a script.

The page does not give the one of Playwright, so that a test works on any engine. Frames are not covered yet. In
a role adapter, `app.pest_visit(path)` opens another tab of the translated test as a `laravel_browser::Page`.

## Steps in plain language

The page of `app.visit` also takes goals instead of selectors. A model finds the way the first time, and
later runs replay what it did, without a model:

```rust
#[laravel_test]
async fn issues_an_invoice(app: TestApp) {
    let customer = "Acme SL";
    let page = app.visit("/invoices").await;
    page
        .act_with(
            "emite una factura a {cliente} con base imponible de 100 €",
            &[("cliente", customer)],
        )
        .await;
    page.assert("la factura está emitida con un total de 121 €").await;
    app.assert_sent::<InvoiceIssued>("App\\Mail\\InvoiceIssued", 1);
}
```

Name the program that answers, for one run or in `laravel-test.toml`. There is no default, as it uses your
subscription. `claude` and `codex` use the login of their CLI and run without shell tools. Any other
program gets the prompt in its input and writes the JSON reply. It starts in an empty folder:

```bash
LARAVEL_TEST_AGENT=claude cargo laravel-test --suite invoices
LARAVEL_TEST_AGENT="claude --model haiku" cargo laravel-test --suite invoices
LARAVEL_TEST_AGENT=off cargo laravel-test --suite invoices   # only replay
```

```toml
[agent]
command = "claude"
```

When the test passes, each step is written to `tests/agent/<test file>/<test>/`. Review and commit these
files: they hold the actions, and the lines of the page that prove the result. PHP and Rust share them, so
a step recorded on one backend checks the other.

- With `CI` set, only recordings run, unless `LARAVEL_TEST_AGENT` is set there. A step without a
  recording, or whose recording no longer matches the page, fails.
- Elsewhere, when a replay stops, the model goes on from the current page and the file is updated. Check
  its diff, as the change can be a regression. Delete a file to record its step again.
- Pass values that change on each run, such as those of a factory, with `act_with` and `assert_with`. The
  recording keeps `{cliente}`. Without them, the recording holds the text that was typed.
- `act` needs something new on the page as proof, and `assert` needs lines that prove the claim. If there
  are none, the step passes with a notice and is not recorded, so it fails in CI. For a claim that
  something is absent, use `page.assert_dont_see`.
- A replayed `assert` checks only the lines of its recording. Check amounts, mail and rows that matter with
  exact assertions too.
- The accessibility tree of the page goes to the provider of the model. Use test data only.
- `act` and `assert` mix with the other steps of the page and with [locators](#locators), which call no model.
- The recordings are the same on both browser engines.
- It covers browser pages, and does not see images, upload files or accept `confirm()` dialogs.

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
