# Unit tests without the Pest runner

The compiler reads PHP syntax and emits Rust tests, a manifest and fixed
PHP bindings. Rust constructs inputs, calls the application, stores results
and evaluates supported assertions. Tests that use PHP services still
require PHP. Generated files may contain private application data.

    php migration/unit-audit.php path/to/tests new-report.json path/to/tests/Pest.php
    php migration/unit.php path/to/ExampleTest.php generated path/to/tests/Pest.php
    rustc --test --edition 2021 generated/tests.rs -o generated/run
    UNIT_BOOTSTRAP=/absolute/path/to/trusted/bootstrap.php generated/run

Helper files after the output path are optional. Supply the same files to
both commands. The compiler indexes global functions and literal constants without
executing the files. It recognizes simple function_exists guards. It does
not install Pest.php hooks, configure tenants or provision runtime datasets.
It records the source and helper hashes in the manifest. Pass the helper
files referenced by the suite explicitly, as separate arguments after
Pest.php. The compiler does not follow arbitrary includes. Keep that list
fixed when comparing compiler versions.

### Browser cases with a Laravel test context

Use `--browser-page` only for browser tests. Pass shared scenario directories
with `--sources` to both audit and generation. A static factory returning a
bound scenario closure is compiled from its syntax, including its assertions.
The generated Rust controls the test. The PHP adapter invokes application
helpers on the context returned by the bootstrap. It forwards page commands
to a separate Node process running Playwright. Before it loads the bootstrap
it takes the names of the page types of Pest Browser, of its `Browsable` trait
and of its `Playwright` class, so type hints, `$this->visit()` and
`Playwright::setTimeout()` in the code of the project work without the browser
plugin. The test case has to use `Pest\Browser\Browsable` for that code to
open pages.

    php migration/unit-audit.php tests/Browser audit.json --browser-page --preserve-inactive --sources=tests/Browser/Shared
    php migration/unit-batch.php out --browser-page --preserve-inactive --sources=tests/Browser/Shared tests/Browser/DemoTest.php
    rustc --edition 2021 -Dwarnings out/tests.rs -o out/run
    NODE_PATH="$PWD/node_modules" UNIT_BOOTSTRAP=/absolute/path/to/bootstrap.php out/run --test-threads=1

Install Playwright and its Chromium build before running. The bootstrap must
return a prepared test object, including any traits the file requires. The
compiler does not provision a database or run Pest hooks.

The case serves its own application, as Pest Browser does: `page-server.php`
answers the browser from the PHP process of the case while the test waits for
the page. A page sees the fakes, the user, the clock and the open transaction
of the test. `route()`, `asset()` and `config('app.url')` point at that server,
and a visit takes a path or any URL of the application. After
`withoutExceptionHandling()` an exception of a request fails the test. Set
`UNIT_BROWSER_URL` to visit an application that already runs somewhere else.

The cases of a test process share one Node process, which starts with the first
case and ends with the test process. It lends each page a Chromium that no other
page uses at that time, with a new context, and takes it back when the context is
closed. A suite has as many Chromium processes as pages open at the same time.
Cookies, storage, caches, service workers, permissions and downloads are of the
context. The clipboard is of the browser, so it is emptied before the next case:
Pest Browser shares it between the cases of a process. A browser that does not
close its context, or whose clipboard cannot be emptied, is not used again.

The suites of `migrate` and `batch` can have these pages on the
[direct engine](../README.md#pages-in-php-on-the-direct-engine), without Node. The files of
`unit --browser-page` can't: they compile with `rustc` alone, without the library.

`page.cjs` follows Pest Browser method by method: how it finds an element by
id, name, text, `@test-id` or selector, what it repeats until the time limit and
what each check compares. `pest()->browser()` and `Playwright::setTimeout()` in
the helper files set the time limit, the user agent and the color scheme. Any
other browser setting, a visit of several pages and `assertScreenshotMatches`
stay in review. Screenshots are only written with `PEST_SCREENSHOTS_DIR`.

A change to `page.cjs` needs the same one in `src/direct/pages/`, and a case in
`tests/page_engines/cases.rs`, which `verify-page-engines.sh` runs on both.

`bash migration/verify-browser-page.sh` runs the same file in Pest Browser and
translated, and both have to agree case by case. It also checks that a case finds
nothing of what another left in the browser. `verify-page-server.sh` checks
the server of a case with cases that pass and cases that must fail.

On Playwright 1.51 or newer, text checks on the main page count matches
then check visibility together for 2 to 100 matches. Larger sets check
only the first 100 individually, as in Pest. Both frame callbacks and
selectors that enter a frame retain the enclosing frame visibility check.

For simple names, presence checks query id, name and exact text together.
Actions and exact counts keep the original priority between those matches.
CSS and test ids keep their own selector rules. When navigation interrupts
a count, the assertion retries the read. An explicit one-shot locator count
propagates the error. The verification script forces navigation during
each kind of read and checks the outcome on the replacement document.

### Conditional fixture registration

A provider that chooses between a skip diagnostic and a loop of tests is
compiled as two guarded Rust entries. The loop evaluates its rows at runtime.
The manifest counts the declaration once, regardless of the runtime row count.
The generated batch runner recognizes dynamic skip results. The standard
`rustc --test` harness treats them as errors. Use the batch runner for these
cases. Literal skip and todo markers remain ignored with `--preserve-inactive`.

### Additional source directories

Pass one or more `--sources=DIR` arguments to unit-audit.php, unit.php,
unit-batch.php or unit-check.php to index PHP declarations recursively.
Use the same paths for discovery, generation and verification.
An explicit --sources=FILE.php indexes global application functions
from a Composer autoload file, including declarations guarded by
function_exists. Supply only trusted files. Discovery parses the source
without executing it. The application bootstrap must load the functions.
At runtime the adapter checks the declaring file digest before calling
a function. By-reference signatures are excluded.

Pass each shared JSON dataset as an explicit `--sources=FILE.json`.
Directory scans skip JSON. A named provider can select a list by key,
pair its labels with its records, or partition records by a negative
line value. The compiler embeds those rows and records the input SHA-256
in the report. Regenerate the suite after changing an input file.
Run `bash migration/verify-json-datasets.sh` to check both registration
and the rejection of undeclared files.

Explicit lists of indexed enum cases keep their selected order.
Dynamic unset keys must be non-integer strings at the final level to
preserve PHP append indices. Literal usleep statements of up to two
seconds compile to Rust delays. Application methods named assert…WithinLimit,
assert…WithinLimits or assert…WithinBatchLimits must be public, non-static
void methods declared under App. Calling one adds no assertion by itself.

Tests calling Storage::fake directly take a shared lock for the entire
case, including cleanup. The lock covers one Rust binary. Separate binaries
still need separate disk roots or serial execution.

    php migration/unit-audit.php "$APP/tests" report.json "$APP/tests/Pest.php" \
        --sources="$APP/app/Enums" --sources="$APP/tests/Support/Fakes" \
        --sources="$APP/tests/Support/Traits" --sources="$APP/tests/Support/Arch"

An enum's cases can supply dataset rows in source order. The compiler also
recognizes literal array tables returned by local parameterless helpers
and integer arithmetic in named rows. An unresolved row still rejects
the whole declaration. Rebuild whenever the indexed sources change.
The manifest records the SHA-256 digests of referenced source declarations
under `source_sha256`.

For test classes under the Tests namespace, supported assertion methods
are inlined into the Rust test. Instance assertions require an unambiguous
method name. The adapter checks the receiver's class and source digest
before accessing fields declared by the fake. Trait checks require a
bootstrap context using the same trait. Static checks can read frozen
string-to-integer count maps under `tests/Support/Arch/Baselines` with
nikic/php-parser at runtime. The adapter parses those files as data.
Dynamic includes and executable baseline expressions are unsupported.

    bash migration/verify-sources.sh

By default the manifest keeps inactive declarations in review. Pass
`--preserve-inactive` to the audit and generator to retain unconditional
`skip` and `todo` markers as separate inactive entries. Their Rust
functions carry `#[ignore]` and fail if forced to run. The reason is
recorded in the manifest. Unsupported modifiers stay in review.

    php migration/unit-batch.php generated --preserve-inactive --helper=tests/Pest.php tests/ExampleTest.php
    rustc --edition 2021 generated/tests.rs -o generated/run
    UNIT_BOOTSTRAP=/absolute/path/to/trusted/bootstrap.php generated/run

Use this batch runner for runtime skip predicates, including supported
conditional groups and markTestSkipped. It counts a runtime skip as
ignored. Rust libtest (`rustc --test`) supports static ignores only and
reports a runtime skip as an error. Neither runner launches Pest.

Supported architecture rules use application reflection and, for
dependency checks, the architecture object description library. Rust
checks the resulting facts. The rules of one symbol, such as `toBeFinal`,
`toBeReadonly`, `toExtendNothing` or `toUseStrictTypes`, use the conditions of
Pest. A filter such as `classes()` is of the rule that follows it, and
`ignoring()`, of the rule before it. `toOnlyBeUsedIn`, `toUseNothing` and other
unsupported rules stay in review.
Run `migration/verify-{inactive,architecture,state}.sh` individually with
the application vendor autoloader as the first argument. Temporary file
operations use a private directory per case. Availability checks for gs
and pdftk inspect executable paths without running a shell.

### Reading audit results

The audit counts declarations for which translation succeeded. A dataset
may generate multiple Rust cases. Neither count measures executed cases,
passing cases or code coverage. Compare generated binaries against the
original suite in an equivalent isolated application environment before
retiring any Pest tests.

The manifest's checks field counts generated assertion sites. Branches,
loops and callbacks can execute each site zero or more times. To print
the actual counts per case, including hooks, run the binary with

    UNIT_REPORT_CHECKS=1 UNIT_BOOTSTRAP=/absolute/path/to/trusted/bootstrap.php generated/run --nocapture

The counter is printed on stderr when a case reaches the reporting step.
A test body that executes no checks fails even if a setup hook passed.
A body explicitly marked throwsNoExceptions must contain a service
call and have no assertion sites. Its check count stays at zero and
errors still propagate. Mockery expectations are reported separately.

## Compile a suite inventory before attempting execution

Select the directories from the target test configuration explicitly.
Use non-overlapping directories containing files ending in Test.php.

    php -d memory_limit=1G migration/unit-check.php new-check \
        --helper=tests/Pest.php tests/Arch tests/Unit tests/Integration tests/Feature

The checker processes 64 files at a time, lints generated PHP, compiles
Rust with warnings denied and compares the binary's --list output with
the generated case IDs. It removes the temporary binary after listing.
It never runs test bodies or boots the application. Keep the output
directory private as it includes generated source and file paths.

Read summary.json for declaration counts and expanded case counts.
Each numbered directory contains a report.json with source hashes, case
IDs and any incomplete file indexes with review reasons. Exit status 2
means translation is incomplete, including files with zero declarations.
A compilation or inventory error stops the check without a final summary.
Even a successful check cannot verify application setup, shared hooks,
data isolation or parity with Pest. Executable batches still reject
incomplete files.

## Handwritten Eloquent factory tests

The `unit` option on `#[laravel_test]` injects a PHP Unit session.
Import `laravel_testing::unit::TestApp` for these tests. The HTTP and
browser tests keep their existing `laravel_testing::TestApp` and macro
options. Use a separate test binary for handwritten Unit tests.

```rust
use laravel_testing::{laravel_test, unit::{Model, Result, TestApp}};

struct User;

impl Model for User {
    const CLASS: &'static str = r"App\Models\User";
}

#[laravel_test(unit)]
async fn creates_a_user(app: TestApp) -> Result<()> {
    let user = app.factory::<User>().create().await?;
    assert!(user.exists());
    assert!(!user.key().is_empty());
    Ok(())
}
```

The marker selects an Eloquent class at runtime. PHP runs its default
factory and checks the database for the returned key. The Rust result
stores that key and a snapshot of the check. It does not expose every
model attribute or issue another query when `exists()` is called.
The Unit transport makes synchronous calls on the test's own thread.
Short printable ASCII strings without spaces use a direct token (1–512
bytes). Arbitrary bytes retain hexadecimal encoding. Large repeated or
periodic strings use bounded compact tokens only after an exact byte
comparison. Regenerate the Rust binary and PHP adapter together when
changing this protocol. The private build cache hashes both files.

For a self-contained smoke test, supply a Composer installation with
Laravel, Octane and Faker. The script creates a temporary SQLite
application and checks that two tests share a process and connection
without sharing rows.

    bash migration/verify-manual.sh /absolute/path/to/vendor/autoload.php

For your own application use a disposable testing database with its
schema already prepared. The CLI bootstrap must load Composer and boot
the Laravel console kernel. The Octane launcher uses its own bootstrap.
An optional UNIT_OCTANE_CONTEXT closure can prepare each sandbox.

    UNIT_BOOTSTRAP=/absolute/path/to/bootstrap.php cargo test --example unit
    cargo test --example unit --no-run
    UNIT_LARAVEL_ROOT=/absolute/path/to/app php migration/octane.php \
        migration/unit/octane-bootstrap.php 4 --manual --reuse /path/to/test-binary

Use the test executable printed by Cargo. Omit `--reuse` for per-case
forking. The launcher boots the application with APP_ENV=testing.
The adapter starts a transaction on each selected model connection and
rolls it back after the case. Factory callbacks that write to other
connections, commit transactions or perform external actions need
separate isolation. Keep those tests on disposable infrastructure.

## Application setup

Keep the binary beside adapter.php, bindings.php and strict.php. The last
two preserve each source's parameter coercion rules. Standalone cases need
no PHP at runtime. By default each service case starts PHP from scratch. A bootstrap
can load an autoloader or return a prepared test object for cases marked
context. For uses declarations it must provide the requested class or trait.
Only public members are accessible. PHP retains object handles for the life
of a case, including models and HTTP responses. The answers
travel on a descriptor of their own: what the application, PHP or a process that
they start writes to stdout goes to stderr.

Only run trusted generated code with isolated testing infrastructure.
Process isolation alone does not roll back database writes. Supply equivalent
setup and teardown for framework and tenant resources. Protected test
methods, application-specific helpers, implicit setup, custom assertions,
reference parameters and object destruction timing require review.

If application support code calls `test()->method()`, an isolated runner
bootstrap may load `require_once '/absolute/path/migration/unit/test-context.php';`
before Composer. This opt-in global function returns the current test object.
It rejects registration arguments and calls outside a session. Do not mix it
with a test framework or load it in production. It does not run Pest hooks.

## Reuse a booted Laravel Octane application

Regenerate and recompile the service suites before using this opt-in runner.
Use a trusted, disposable Laravel installation with laravel/octane, a
single-threaded Unix PHP CLI with pcntl and posix, and Rust 1.89 or newer.

    export UNIT_LARAVEL_ROOT=/absolute/path/to/isolated-test-app
    php migration/octane.php migration/unit/octane-bootstrap.php 6 generated/run another/run

The launcher boots one Laravel application per worker and runs the binaries
in order, in parallel within each binary. It calls Octane Worker::handleTask
over private named pipes. This uses Octane's task lifecycle independently of
the HTTP browser runner and needs no running FrankenPHP server. Directly
running a binary with UNIT_BOOTSTRAP retains the original CLI path.

For tests using $this, set UNIT_OCTANE_CONTEXT to the absolute path of a
PHP file returning a closure. It receives the sandbox application, generated
case ID and directory containing the bindings. A legacy or manual binary
can supply an empty ID. Return a fresh test object per task. If the test
needs teardown, return `new PestRustUnit\OctaneCase($test, $test->close(...))`.
The launcher calls the close callback after releasing adapter handles,
including when a case fails, before reporting success. The application can
still call a closure of the test there, as in Pest: Rust runs it, with the
handles it captured, and an error in it fails the case. An object with a
destructor that nothing in PHP still holds is destroyed when the test body
ends, so a closure that uses it in the teardown fails with a message that says
so. While PHP holds a closure of the test, Mockery is closed, and the streams,
temporary files and environment of the test are released, after the teardown.
The case ends there, inside the task: the closures written in the test are
removed from the container callbacks and the event listeners, so what Octane
does afterwards does not call them. A closure of the test that it reaches in another way fails the case. A
custom launcher bootstrap can
instead return [booted Worker, context closure or null]. Send diagnostics
to stderr. Boot the worker in the testing environment only.

By default each task forks from its worker after boot. This isolates PHP statics,
callbacks, generated bindings and Mockery expectations across tests. The
runner waits for task completion and successful child shutdown. Avoid opening
database connections, network clients or other fork-sensitive resources
during boot. Open them inside the task and provide per-case database and
filesystem isolation. Use the original CLI path if boot cannot be forked
safely. Run the lifecycle regression with

    bash migration/verify-octane.sh /absolute/path/to/vendor/autoload.php

## Batch compilation and optional process reuse

Compile fully translated files from one project into a single binary.
Use one --helper=PATH argument per shared helper file if needed.

    php migration/unit-batch.php generated tests/FirstTest.php tests/SecondTest.php
    rustc --test --edition 2021 generated/tests.rs -o generated/run
    php migration/octane.php migration/unit/octane-bootstrap.php 6 generated/run

Each source retains its own imports, helpers, hooks and datasets. The
manifest maps case IDs to source indexes and lines. The batch compiler
rejects partial files. Run unit.php individually to inspect review items.
Keep generated files and manifests private.

For a reviewed set of stateless cases, the following command also reuses
the PHP process within each slot. It accepts exactly one service binary.

    php migration/octane.php migration/unit/octane-bootstrap.php 6 --reuse generated/run

Octane creates a task sandbox per case. The runner clones the configuration
repository, creates a new context, closes Mockery, clears object handles
and temporary fixtures, restores the time zone and clears Carbon's test
clock. A disconnected task or worker exception discards that process.
The slot then continues with the default per-case fork.

Process reuse provides weaker isolation. Arbitrary static properties,
singletons, global variables, external writes and shutdown handlers can
survive across cases. Shutdown callbacks run at process exit. Keep tests
depending on these behaviors in separate, isolated runs. Compare with
the default mode using one worker, then parallel workers, and check the
original Pest results before opting in. Time compilation separately.

### Incremental builds and fixed worker threads

For the same reviewed stateless batch, use a private cache outside version
control. Run the build command after editing tests or helpers.

    binary=$(php migration/unit-build.php .unit-cache tests/FirstTest.php tests/SecondTest.php) &&
        php migration/octane.php migration/unit/octane-bootstrap.php 6 --reuse "$binary"

The builder prints the executable path to stdout. It hashes the ordered
inputs, helpers, PHP files indexed via --sources, translator, runtime, available parser dependency metadata
and PHP and Rust versions. It checks generated files on a hit and uses
rustc incremental compilation on a miss. Test results are never cached.
Use a dedicated directory trusted by the current user. Delete the cache
when no builds or tests are running to reclaim old versions or recover
from an interrupted build.

This binary accepts --list and --test-threads=N. Each thread runs multiple
cases and reports failures by case ID. Use the rustc --test command above
for other libtest flags. Omit --reuse for per-case fork isolation. With
--reuse, only successful tasks return their open pipes to the pool.

### Timing and process isolation

When running `octane.php` by hand, set `UNIT_SUITE_DETAILS=1` to include exception
messages in worker and cleanup diagnostics. By default these show the class and a hint.
Messages can contain application data. Keep detailed logs private.

Set `UNIT_REPORT_CASES=1` for batch and case records on stderr. A batch
number indexes the binaries in launch order, starting at zero. Each PASS,
FAIL or SKIP line contains the case ID and wall seconds, including lock
waits. Look up the PHP file and line in that binary's report.json.

With `UNIT_PROFILE_CASES=1`, Octane also prints PROFILE followed by the
case ID and three durations in nanoseconds. These cover context creation,
the session including callbacks and transport, and context cleanup. Time
spent waiting for a worker, booting a fresh process, and closing the
transport falls outside these three intervals. Parallel durations overlap.

A custom worker bootstrap can optionally return a third element, a closure
taking the case ID and bindings directory. Returning true runs that case
in a fresh PHP executable with the same bootstrap and slot number. This is
useful for OS libraries that cannot run after fork without exec. This mode
requires isolated slots. `UNIT_OCTANE_SLOT` is one-based.

### Reuse within a generated batch

For a sequence of named binaries built by unit-build.php, a bootstrap may
return a fourth element, a closure taking the bindings directory. Run with
`--batch-reuse` before the binaries. A true result opts the entire binary
into one child per active slot. Rust reuses its channel until it exits or
a case fails. The controller waits for those children to exit before the
next binary starts, including their PHP shutdown handlers. A nonzero child
exit fails the run. False or a missing callback preserves case isolation,
including any per-case fresh process selection. Do not opt in a batch
that needs that selection, relies on fresh PHP statics, or uses libtest.

By default, fake storage disks use a lock across the binary. Only a
controller that verifies separate Laravel parallel tokens for every
worker may set `UNIT_OCTANE_DISKS=token`. Explicit paths under the testing
disk directory still acquire the lock.

### Support Unit and Feature suites

The [Support harness](support/README.md) connects these hooks to Support's
Laravel test lifecycle and database setup. It requires a disposable checkout.

## Translation scope

Helper inputs can declare literal constants and named functions. Fixed-arity
functions with required positional parameters can also be passed as first-class
callables. The compiler reads simple `expect()->extend(...)` definitions from
the helper AST without running the helper file. Supported bodies project
`$this->value` through optional local assignments, perform one expectation
and return `$this`. Negation applies to that check. The original subject
remains available to subsequent assertions.

In service cases PHP handles comparisons of numeric strings and dates, object
conversion for string operations, strict iterable membership and conversion
of array-like objects for key checks. A service exception raised in a Rust
callback can be caught by the invoking PHP code.

Supported syntax includes simple beforeEach hooks, a single afterEach,
nested describe groups, literal datasets, array captures by value,
object construction, class constants, named arguments, method calls,
properties and scalar operations. Simple local and shared helper bodies
are translated together with their callers. Unsupported steps discard
the entire case. An unsupported dataset row discards its declaration.

Property expectations restart from the original subject after a check.
The PHP adapter uses PCRE for toMatch and rejects invalid patterns even
when negated. Local capture arrays from preg_match and preg_match_all can
be used in subsequent checks. A translated PHP assert runs as a Rust
guard even when PHP assertions are disabled and adds no Pest check.

Run only trusted tests with a trusted bootstrap. Single-argument
file_get_contents reads existing local files without stream wrappers.
A require of database_path('operations/example.php') runs in PHP at test
time. Only literal filenames made of letters, digits, underscores and
hyphens with a .php extension in that directory are accepted. The
compiler never executes the operation during analysis. Migration files
are limited to timestamped PHP basenames under database/migrations.
Environment helpers can save and restore the worker's environment. CLI
fixtures use a case-local executable with a literal output script. The
adapter never searches the host PATH for an absent fixture.

Literal fopen calls for php://memory and php://temp create a stream
owned by the current case. The adapter checks the handle before CSV,
read, write, seek and close operations and closes leftover handles during
cleanup. It rejects unregistered streams. Use a fresh handle per test.

Translated sys_get_temp_dir and tempnam calls share a private directory
per case. The adapter restricts file_put_contents, unlink, file streams,
GD image output and directory operations to this tree. Nested temporary
directories are supported. Writes require a canonical parent and reject
links. Cleanup removes residual entries without following symbolic links,
including after a Rust assertion fails. Application code still has its
normal permissions and sees the original system temporary directory.
For tests using Tests\\Support\\TemporaryTestDirectory::path or cleaning
up an export's tempFilePath, the Rust runner starts a fresh PHP CLI process
with a dedicated sys_temp_dir. This also isolates application-created
files. These tests require UNIT_BOOTSTRAP and reject Octane execution.
Review tests that expect application and fixture paths to match.

Dynamic factory states must be public instance methods on a concrete
factory, take no required arguments and return a factory. Laravel MCP
response assertions can be exercised with

    bash migration/verify-mcp.sh path/to/vendor/autoload.php

Shared scalar and array fixtures may contain constant expressions and
enum case properties. Named dataset rows also support constant expressions,
nested arrays, string concatenation, selected string and array builders,
and parameterized callbacks for Closure parameters.
The callback runs when invoked by the test. A zero-argument arrow function
for a typed non-Closure parameter still supplies a bound value.

A nested offset read with `??` evaluates the fallback only when an
intermediate key is absent or the final value is null. A present false,
zero or empty string is preserved. Direct reads still require the key.

A do-while loop runs the body before evaluating the condition. Locals
assigned on every exit path remain available after the loop, including
the last observation made by a polling loop.

While conditions and computed for-loop bounds are evaluated on every iteration. Supported steps
include updates to the counter and method calls on a mutable calendar
object. A supported continue guard still runs the step. In foreach and while
loops a guarded break commits assignments before exiting the inner loop.
A direct guard ending with continue 2 inside a nested foreach advances
the outer loop after committing changes in both loops.
The end and reset helpers read an array endpoint from a value copy.
Tests depending on a persistent PHP array cursor require review. Common global
Laravel aliases such as Bus, DB and Str assume Laravel's default mappings.
Verify those mappings before running tests in applications with custom aliases.

The compiler resolves file-local function imports of Pest\Laravel\actingAs,
assertDatabaseHas, getJson, mock, partialMock, postJson, seed and travelTo,
including grouped imports and aliases, to calls on the current context. The bootstrap must provide those methods. A nested
describe group can pass supported locals by value to its tests. A helper
can start with one static integer, boolean or null local. Each test owns
its own cell across repeated calls. State is never shared between tests.
A helper may return from a catch without finally, or end with a single
return in a try with cleanup in finally and no catches.

When a source path is supplied, __DIR__ and __FILE__ in tests and shared
helpers use the real path of their declaring file. Rebuild generated
suites after moving the project. Class bodies still require review for
source location constants.

Certificate fixtures require the PHP OpenSSL extension. The adapter tracks
keys, signing requests and certificates created by this case. It accepts
only those objects for inspection and export to a local variable, and a private
key in PEM text that is written in the test.
An unencrypted export can be re-imported within the same case after
matching its digest against the local fixture registry. Custom
OpenSSL config files and caller-supplied keys are unsupported. Use synthetic
data only and keep fixture output out of logs.

A zero-argument static:: call in a test can refer to a public or protected
static method of an explicitly required trait. The context must actually
use the trait. The adapter checks the method declaration before invoking
it with test case scope. Catch blocks can update a previously initialized
local. A try block without finally may end with a return in a helper.

Buffered GD output requires the GD extension. Zero-argument ob_start and
ob_get_clean manage a stack of fixture buffers. Single-argument imagepng,
imagegif, imagejpeg and imagewebp require an active fixture buffer.
Unbalanced buffers fail the case. Install extensions used by your fixtures
in the PHP worker before execution.

A concrete global test class extending a supported class or implementing
a supported interface can be loaded on demand after bootstrap. Final
trait probes and final read-stream doubles are supported too. The fourth
stream_open argument can be passed by reference inside PHP. Other methods
follow the anonymous double restrictions below. Static properties and name
collisions require review. Use separate workers for files that declare
different doubles under the same global name.

The compiler accepts first-class static method references to supported
services. Application methods beginning with assert can supply a value
or throw. Calling one does not count as a test assertion. Laravel
collection each callbacks can use an assertion as their arrow expression.
A failed expectation propagates to the Rust test.

Anonymous doubles can also appear inside another double. Regex captures
used in conditional expressions share a cell with the surrounding function,
so a skipped match leaves previous captures intact. An empty collect()
captured from a describe group is constructed separately for each test.
Tests relying on mutations between cases require review.

Anonymous test doubles can extend an application class, implement
interfaces and use traits. Rust evaluates the constructor arguments.
PHP runs the double's methods with resolved class imports. Callbacks
invoked through variables or properties in a double must be PHP closures. Repeated
construction at the same source location preserves class identity.
Methods containing test assertions, reference parameters or source
location constants require review. Variable constructors accept only
the exact names of imported App classes. An unlisted class fails the
case at runtime. Object expressions support ::class. Variable class
names support zero-argument query(), factory(), withoutGlobalScopes()
and addGlobalScope() on Eloquent models, cases() on enums and zero-argument
model() and type() calls on JSON:API schema classes. Other dynamic static
calls require review. PHP concatenation of strings, integers, booleans and
null is evaluated in Rust, preserving binary strings.

A registration loop can iterate over a literal array with unique string
keys and register a single test or it call per iteration. Its title can
interpolate the key. Closures capture row values by value. The audit
counts one declaration and emits a separate Rust case per row. An invalid
row leaves that declaration in review.

Inline tables and file-local dataset registrations accept named rows,
scalar shorthand and positional lists of literal arguments. A literal null
can bind to a nullable class. Union types accept a matching literal type
without scalar conversion. Named rows
can reference class constants, enum cases, names and backing values.
These are evaluated at runtime by the PHP application. Anonymous
rows also accept resolvable class-name literals and use compact labels
with duplicate counters. Multiple with modifiers form a Cartesian product
in declaration order. Named rows may supply zero-argument arrows for
explicitly typed parameters. Closure parameters keep the callable.
Other supported parameters evaluate the expression after setup.
A parameterless function or arrow returning a literal table with an optional array return type
can provide rows without running registration code. A provider may first
assign constant values to variables that its rows use. File constants can
supply tables and rows directly. A dataset that the file does not declare is
the one of the closest `Datasets.php` or `Datasets/` folder, as in Pest, and
its digest goes to the manifest. The compiler also understands array_keys and
array_values on tables with explicit, unique, nonnumeric string keys.
Named rows may build strings with local helpers that use literal inputs,
interpolation, concatenation and conditional expressions. Dynamic providers,
unknown datasets and labels that require unsupported formatting go to
review. Named helper arguments are evaluated in source order before
binding them to parameters. A variadic parameter collects extra positional
arguments with zero-based keys and preserves extra named arguments.
Repeated names and unknown names without a variadic parameter reject
the case. Service calls can unpack arguments with the PHP spread operator.

Mockery doubles require Mockery in the application's Composer autoloader.
The adapter verifies outstanding expectations at shutdown. A failed
verification fails the Rust test even if its own assertions passed.
Explicit shouldHaveReceived and shouldNotHaveReceived calls on spies
and facade spies each count as a check. Mockery verifies chained argument
and call counts. Verification at shutdown remains separate from the
manifest. Set UNIT_REPORT_MOCKERY=1 to print the separate expectation
count on standard error before closing each active container. Run one
case per process when comparing these counts with Pest so facade mocks
cannot leak across cases. Context mock helpers need a configured Laravel
test object.

Literal file constants can contain nested arrays. PHP normalizes dynamic
array keys and handles spread, overwrite and append operations. Writes
support nested keys and appends on existing local arrays and on object
properties with literal names. Property assignments can use variable
names. Standalone increments and decrements can target named properties.
Unset accepts local variables and literal nonnumeric string keys. Reads
from ArrayAccess objects use PHP offset semantics. Rust evaluates array
reads and supports local +=, -=, .= and lazy ??= assignments.
Conditional writes preserve the original array on paths that skip the write.
List assignments support nested lists, skipped positions and literal
keys, including destructuring in foreach. Targets can include public
properties on the test context. Filter callbacks can receive
the value, the key or both. Dotted key checks look for the literal key
first, then traverse nested arrays, including integer offsets. The
right-hand array is evaluated once. A missing key fails the generated
test.

By-value foreach loops iterate arrays in Rust. PHP Traversable objects
are read one entry at a time, preserving duplicate keys and null values.
For a loop consisting of one keyed assignment to a local array, PHP
normalizes the key and Rust updates the entry in place, retaining its
position on overwrite. Loop appends to sequential lists also stay in Rust.
Sparse arrays use PHP to choose the next index. Two string arguments to str_contains use a byte
search in Rust. Other argument types retain PHP coercion rules.
Simple increasing for loops accept literal integer bounds and local
integer limits that the body leaves unchanged. Locals initialized before
a loop carry their values between iterations and retain their initial
values on empty input. A simple if guard with a single continue skips
the remaining statements. Reference iteration and reads of variables
initialized only inside the loop require review.

Named helpers declared inside describe groups are indexed with the other
file functions. PHP validates supported union and intersection types in
generated bindings. Nullsafe chains skip arguments, later calls and
offsets when the receiver is null. PHP diagnostics use stderr so a
notice cannot be mistaken for an adapter response.

The compiler supports lazy boolean expressions, ternaries, match and
if branches with conditional assertions. An unmatched expression without
a default fails the case. Values
assigned inside branches remain available when defined on every path.
A missing else retains the previous value if one exists. Helpers and
callbacks support if guards ending in an early return, including inside
loops and nested conditions. Returns across try or finally boundaries
require review. A helper returning early leaves its caller running.

Array spreads and callbacks with by-value captures are supported.
array_map and array_filter accept closures and selected PHP builtins
such as strval and is_string. Callback variables can hold closures or callable pairs of an App class
and its public static method, such as a filter from application configuration.
For multiple input arrays PHP handles key normalization and padding.
PHP binds named arguments and supported defaults including class
constants, then calls the Rust callback body. Callbacks can check results
and call services recursively within the same case.

Callbacks may capture initialized locals by reference. Rust shares the
same value across the enclosing function and all callbacks that explicitly
capture that local by reference. By-value captures keep the value from
closure creation. Supported writes include assignments, array appends
and standalone increments and decrements. Unsetting a shared local,
using it as a loop target or counter, and capturing an unavailable local
require review. Helpers and callbacks support typed variadic parameters.

A method of the application can write its parameters by reference: a variable, an
entry with a plain key or a property gets what the call wrote, also when the call is in
a branch, a loop or a condition, or ends with an exception. When only PHP knows the class of the
object, every method of `app/` with that name and a parameter by reference there counts.
PHP receives the original property or a persistent cell shared with callbacks. Its actual
signature decides whether it can write, including for named arguments and variadics.
An uninitialized variable with an unknown signature, a spread into possible references
or an ambiguous method callable stays in review.

Binding an array element or property can create a key, create a property or
make a copy share a reference. Later arguments run in separate steps. The
translator therefore keeps the test in review unless those arguments are
literals, plain variables or closures that do not capture the root by value.
This includes implicit captures inside nested arrows. An explicit reference
capture keeps the live cell and `$this` keeps the object handle. For unknown
signatures, later expressions that can change a plain variable also need review.

### Limits of the translation

- A method named by a string such as `$f = 'App\Fz\Stat::st'; $f($n);` can lose
  a write to `$n` by reference. This can produce a false pass. Keep these tests in Pest.
- The message of `UnhandledMatchError` can show a type instead of a value when
  the subject is a PHP reference. The translator leaves a match without a default
  on a potentially shared local in review. Exact message parity remains open.
- PHPUnit can use the declaration file and line to compare closures. Generated
  closures do not retain those locations. The adapter accepts identical closures
  and lets PHPUnit compare closures from application files. Comparing two
  different closures stops the case if either came from generated code.
  This guard follows PHPUnit's own traversal of arrays and objects, including
  cycles, for equality, containment, subset and property checks.

An expression can write a variable on some paths only: after `&&`, `||` or `??`, in an
arm of `match`, in an argument of a nullsafe call or in the condition of `if`, `elseif` or
`while`. A test that then reads a variable without an earlier value stays in review, since PHP
raises an error when that path did not run. The test reads what the path that ran left in it. As in PHP, a variable beside an operator, in
a key or in an index is read after the expression that follows it: `$i + $i++` adds the new value.

An `Error` that PHP raises, such as a division by zero, an undefined method or a `match` without
the case, reaches the `catch` and the `toThrow()` of the test, like an exception. One of the
translation itself ends the case.

A single each assertion can check every element of an iterable, including
a negated assertion with literal arguments. Reading value after a positive
toBeInstanceOf check retains the original object.

A test may call the classes that the application itself runs. `Illuminate` and
a list of vetted classes always, and any other by what Composer says of it:

- a namespace that the application's `composer.json` loads, outside `autoload-dev`, or the one of a module
  that a plugin of Composer adds to it, such as `wikimedia/composer-merge-plugin`;
- a Laravel package that the application requires, outside `require-dev`: one that
  Laravel discovers, or that requires `illuminate/*` or another Laravel package,
  such as Livewire, Filament, Passport, Socialite or Cashier;
- a library required by a Laravel package of the same vendor,
  when neither its class nor the ancestors in that package use files, processes or
  sockets themselves.

The compiler reads `composer.json`, `vendor/composer/installed.json` and the file
of the class, and runs none. The digest of that file goes with the translation, so
an update of the package translates the test again. A class that extends one of a test framework, a
parameter by reference and a class that Composer does not find stay in review.
Only PHP knows the class of an object, so a variable that one of its methods takes by
reference fails the case when it runs.
A test without an application around it has the list only.

A test may also use what PHP and Composer know by name: the constants of PHP, its functions that only compute, the
functions of the application's packages that touch no files or processes themselves, the aliases of the facades
without an import, `Facades\App\...` and `use function` of Pest's Laravel plugin or of
`PHPUnit\Framework`. A function that runs programs, such as `exec()`, or that takes a variable by
reference stays in review.

`suite` translates PHPUnit classes as well: their test methods, by name, `@test` or `#[Test]`, with their
`setUp()`, `tearDown()`, data providers and own methods. The rest of the class stays in PHP, where the methods
of the test see it. `setUpBeforeClass()` and `tearDownAfterClass()` run around the cases of the class that one
process runs, and not once in the whole run.

`Livewire::test()` and `livewire()` give a component whose checks, and those that a
package such as Filament adds to it, run in PHP as Livewire's own. So do the checks of
a response that have no form in Rust: of the session, the view, cookies and Inertia.
Each one counts as a check, and what it throws fails the case. The facade of a
package can be a mock, as Laravel's own can. `$this->fail()` in a callback that the
application calls throws PHPUnit's failure, which `fails()` and `throws()` expect.

`toMatchSnapshot()` compares with the snapshot that Pest wrote under
`tests/.pest/snapshots`. A missing one fails the case: run Pest with
`--update-snapshots` to create or change it. An `as:` name stays in review.

Rust checks selected scalar, string, collection and HTTP expectations.
Rust compares counts from selected Laravel Queue, Bus, Event, Mail and
HTTP fake queries. It also checks empty notification and queue records.
Jobs using InteractsWithQueue can check failed, deleted and released
states with Laravel's queue assertions. Enable fake interactions on the
job before invoking it. Laravel verifies the state and Rust checks that
the assertion chain retains the same job instance.
Laravel's NotificationFake verifies recipient, on-demand and count
assertions. A typed callback can supply the notification class. Each
successful notification assertion counts once, including when multiple
recipients are checked.
Laravel checks for empty bus batches, dispatches, events and sent or
queued mail. Bus checks include synchronous and after-response dispatches. Callback
filters execute against the same fake as the application. Provide a
test bootstrap with the necessary facade bindings and isolate external
operations before running generated tests. The compiler does not install
fakes for the application.

For direct artisan calls on the test context, Laravel runs the pending
command once and verifies supported output expectations, including when
a closure returns the command assertion. An explicit run() immediately
after a supported exit assertion returns the checked code without
invoking the kernel a second time. Rust checks
the returned exit status for assertSuccessful, assertOk, assertFailed,
assertExitCode and assertNotExitCode. The two explicit exit code checks
also accept a wrapped command. The adapter verifies its PendingCommand
type before running it. The bootstrap must isolate any
command side effects. The verification fixture uses a mocked kernel.

Database checks use the Laravel container's db binding. Rust compares
existence and row counts for one table, model class or model at a time.
Model checks use the model key and connection. Multi-row assertions and
multiple tables in one check require review. The same isolated database
must be available to the application and the adapter.

`expectsDatabaseQueryCount` listens for Laravel query events from the
point of registration to the end of the service session. An explicit
connection restricts the count to that connection. Each expectation has
an independent counter. The adapter checks these counters before the
bootstrap's external cleanup, so queries issued by external cleanup are
outside the measurement. A missing event dispatcher fails the test.

Rust checks JSON counts, status codes and key lists. For selected
assertions on Laravel HTTP and JSON:API responses it calls the framework's
original validators, verifies response identity and checks the expected
fetch or creation status. A failed document check fails the case even
with the correct status. Use the same Laravel and JSON:API testing
packages as the source suite. Each document assertion contributes one
manifest check, regardless of the number of internal PHPUnit checks.
The toEqual, toEqualWithDelta and toEqualCanonicalizing comparisons use PHPUnit constraints
to preserve PHP equality semantics. Mixed numeric comparisons reject
integers outside the exactly representable range of a double. Addition
and subtraction of floating-point values use the same conversion limit
for integer operands. Integer-only arithmetic checks for overflow. Rust
counts both constraints of an inclusive comparison, matching PHPUnit's
equality and strict ordering checks.

### Fluent control operators

- `sequence` cycles through inline callbacks and expected values. Callbacks
  receive an expectation for the item and optionally one for its key.
  A sequence with fewer items than expectations fails.
- `when` and `unless` evaluate a boolean or callable condition once and
  execute the selected inline callback. The chain keeps its original value.
- `match` accepts a selector or a selector closure and a literal array.
  Keys follow PHP array normalization and loose comparison. Matching
  callbacks continue to the next key. A scalar match ends the search.
  An unmatched selector fails the case.

Use inline arrow functions or closures for expectation callbacks. Nested
operators have separate parameter scopes. A callback can read the outer
subject through `$item->value`. A closure can share initialized local
variables via `use (&$total)`. Captures by value retain the value at closure
creation, even when another arm writes to the same variable.

Negating an operator stops on the first failed supported predicate. A
skipped conditional has no failed predicate and therefore fails under
negation. Service errors and insufficient sequence items still fail the
test. Dynamic callback arms, early returns and sharing the expectation
object itself by reference are unsupported.

Custom expectations may use an arrow, a void body, a returned expectation
or a final `return $this`. Negation of supported compound predicates stops
at the first mismatch, including inside a column loop. Service exceptions
propagate. A predicate that cannot be short-circuited rejects translation.

Value-aware toHaveKey checks distinguish absent keys from null values.
A literal dotted key wins over a nested path. The value comparison uses
PHPUnit equality. Comparison, regex and instance checks retain optional
diagnostic messages. File-level helpers in the global namespace can use
a matching function_exists guard around a single declaration. Named data
rows can supply constant expressions to supported string builders.

Laravel filesystem adapters handle existence, contents, count and
directory assertions. The fake checks include batch predicates and
mail and queue totals. Rust compares computed HTTP status expressions
against the response status without converting the expected value to a string.
The adapter reads status and JSON from Laravel test responses. It reports
service exceptions to Rust for supported toThrow checks and catch clauses.
An inline toThrow may use a stored closure and a string class constant
for the expected message. It can also check messages from translated
strings, concatenations and local constants. A single typed inspection closure receives
the actual exception after the type check. Its assertions run in Rust.
PHP string values preserve arbitrary bytes, including invalid UTF-8.
Test names and dataset labels still require valid text.
A negated single-class check rejects that
exception and its subclasses. Worker or transport failures still fail
the case. assertNoContent accepts a status expression (default 204)
and checks the body separately.
A throws modifier accepts a literal exception class and an optional literal
message substring, including on individual dataset rows. Only the test
body is wrapped. Setup and cleanup failures propagate independently.
An inline expectException or expectExceptionMessage starts at the next
statement. Exceptions before that point still fail the test. Exception
codes and multiple exception specifications go to review.

A literal repeat count creates separate rows with independent setup and
cleanup. A supported conditional skip or markTestSkipped runs the original
predicate at runtime. The native batch runner reports skips separately from
passes. Rust libtest cannot mark a running test ignored, so its direct
runner returns a Skipped error in this situation. Use the batch runner for
execution when the suite relies on conditional skips.

Named datasets can project finite lists and maps through supported AST
expressions. Discovery never runs callbacks. Nonliteral inputs such as
dates and constructed objects are created in the generated case, after
setup. Check clock-sensitive rows when comparing against Pest registration
time. Mock-only cases require registered expectations and successful
Mockery verification. A pending queue dispatch is released before the
next assertion.
Property reads can use a variable name. For Countable objects, toHaveCount
and toBeEmpty inspect the PHP object without replacing the chain subject.
Catch clauses match PHP classes and interfaces and can use the exception
object. Unmatched exceptions propagate. A failed assertion still triggers
the generated finally and cleanup blocks. A process crash or transport
failure can prevent cleanup.

A helper may return a positional array of callbacks, including a match
with separate arrays in each arm. The compiler lowers an expectation
inside an untyped arrow callback only when its result is discarded by
the test or by a verified trait method. Wider datasets keep their full
row labels when the test accepts only the leading positional arguments.
Extra values must be literals or unevaluated arrow functions with parameters.

Collection projections can read indexed enum backing values, exclude a
named case by identity, and build named rows from bounded integer ranges.
Multiple for-loop initializers run in source order. A break skips the
update expression. An exception handler that verifies a caught error
and returns can bypass a terminal failure. The failure on success runs
outside the catch so it cannot satisfy the exception expectation.

## Verification

`bash migration/verify-all.sh` runs every `verify-*.sh` on a clean Linux machine and
says which ones fail. It installs the Laravel project that some of them ask for.
With names, such as `verify-all.sh sources page-bodies`, only those run. The checks that
take a database run on each one: `browser-data` on SQLite, `browser-data-pgsql` and
`browser-data-mysql` on servers of their own.

    bash migration/verify-string-transport.sh
    bash migration/verify-case-semantics.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-projections.sh

The first command requires PHPUnit and Mockery. It checks both successful
cases and deliberately unmet expectations, including a skipped case.

    bash migration/verify-unit.sh
    bash migration/verify-helpers.sh
    bash migration/verify-values.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-control.sh
    bash migration/verify-dynamic.sh
    bash migration/verify-references.sh
    bash migration/verify-objects.sh
    bash migration/verify-datasets.sh
    bash migration/verify-responses.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-comparisons.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-artisan.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-fakes.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-mockery.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-lifecycle.sh
    bash migration/verify-packages.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-database.sh /absolute/path/to/vendor/autoload.php
    bash migration/verify-fuzz.sh

The response fixture requires Laravel JSON API Testing and PHPUnit.
The comparison fixture only requires PHPUnit.
The database fixture uses Eloquent, a factory and a fresh in-memory SQLite
database per case. It supplies a small test context for actingAs and HTTP
responses. It requires Laravel, Faker and PDO SQLite. It does not exercise
the full authentication middleware or application router.

The audit counts declarations once, even when datasets generate many cases.
The standalone count covers tests with no PHP calls. The service count
covers tests with Rust logic and PHP bindings. Both are static candidates.
Neither includes cases from the hybrid step runner. Exit code 2 from
unit.php means the source was not completely translated. Compare manifest
labels, counts, failures and side effects with Pest before accepting a
migration. Type checking alone cannot verify the application contract.

### Random programs

`bash migration/verify-fuzz.sh` writes Pest tests of random programs, runs them
with Pest and with `suite test`, and compares each case by name, result and failure
line. A missing result, a transport error or an incomplete batch is a difference.
It needs Linux with /proc and PHP posix to stop runaway programs. Only the programs
are fixed. Composer resolves Laravel, Pest and Octane within version ranges. `SEED`, `FILES` and `CASES` give others:

    SEED=7 FILES=8 CASES=100 KEEP=1 bash migration/verify-fuzz.sh

- `migration/fuzz/generate.php` writes programs with types and without undefined
  behaviour, of what the translator resolves in Rust or restructures: closures,
  references, loops with jumps, `match`, `try`, spreads, datasets, hooks and expectations.
  It runs each one first, so the checks have the values that PHP computes. A share
  of the programs has a check that is wrong on purpose.
- `migration/fuzz/compare.php PROJECT` compares the tests that a project has. A
  program that does not compile or does not end is a difference, and does not stop
  the others. A program that the translator refuses is not: it lists the reasons, most frequent first.
- `migration/fuzz/reduce.php PROJECT FILE CASE` leaves the least of a program that still differs.
- `migration/fuzz/KnownTest.php` has what was translated wrong once. Add the reduced program there.

### Recorded answers of PHP

`php migration/record.php` runs random expressions (PHP functions, `Str`, `Arr`, collections and
Carbon) in PHP and in the evaluator of `migration/unit/`, and prints each one with another answer.
"Needs PHP" is no difference. The first line has the seed: `php migration/record.php SEED COUNT`
repeats a run. Add the expression of a difference to `RECORDED` in `tests/php_functions.rs`. No
workflow runs it: run it by hand with a new seed after a change of the evaluator.

### Public unit fixtures

With the tenancy and baseline Composer dependencies installed, run
`VERIFY_RUST_UNITS=1 php migration/test.php` to include the generated Rust
control-flow, comparison and Laravel fake fixtures used by GitHub Actions.
The standalone verify-fakes.sh command with a single Laravel and Mockery
autoload file also exercises the facade spy and notification fixtures.

The public parity fixture runs the original Pest declarations and the
generated Rust suite separately. It compares ordered case names and
runtime assertion counts. Pest is required only for the reference run.

Dynamic model scopes are checked against the application namespace and Eloquent Scope interface before construction. Variable method names on payload builders are limited to public single-argument with* methods returning the builder type. Enum predicates must be public instance methods returning bool with no required arguments. Invalid targets fail the case. Exception fake callbacks preserve their exception type for Laravel's matching logic. Process assertions use the configured Laravel fake.

### Architecture checks in isolated PHP workers

Pass the trusted helper file as an additional input to the compiler and
audit, or use `--helper=path/to/Limits.php` in batch mode. In the isolated
worker bootstrap, load `migration/unit/architecture-context.php` before
Composer and make the helper class available by autoload or require_once.
Keep this bootstrap separate from Pest. It defines a limited global
`expect` function and refuses to replace an existing one.

For final classes in `Tests\Support\Arch`, the translator recognizes
public static void methods named `assert*` ending in a fixed sequence of
`expect($array)->toBeEmpty($message)` calls. PHP executes the original
method, including its file operations. Only supply trusted helpers and
run them in a disposable test environment. Each array and diagnostic
travels to Rust for immediate validation. A changed helper file or a
different number of observed checks fails the case. Other assertion
patterns remain subject to review. See `migration/verify-fixtures.sh`
for a complete example.

For commands that clean up a literal `tests/Support/Fixtures/<folder>/`
glob with a named `tmp-` prefix, the isolated adapter redirects the
booted application's base path to a fresh temporary tree. This requires
a Laravel application with `setBasePath`. The original root is restored
at session cleanup. Tests reading unrelated files through the base path
may require additional fixtures. Explicit UUID test directories under
`storage_path('app/...-test-'.Str::uuid()->toString())` are also placed
in private temporary storage. The file adapter checks every removal.

For built-in architecture presets, supply the matching project version with
`--sources=vendor/pestphp/pest/src/ArchPresets`. The compiler reads the PHP
syntax without loading Pest. Unsupported rule chains remain in review.
Run `migration/verify-architecture.sh path/to/vendor/autoload.php` to check
both conforming and deliberately failing examples. Setup callbacks must execute
a check in the test body, even when their assertions were defined in a hook.

Bounded integer ranges can use `max(1, (int) env(...))` with integer defaults
and process variables ending in `_SEED` or `_SEEDS`. Export overrides before
translation: with another value, `suite` and `unit-build.php` translate again. The
compiler does not read Laravel's .env file. Each generated case seeds the application process when
the source calls `mt_srand`. Nested literal registration providers produce one
Rust test per combination and reject duplicate labels.

The bounded PostgreSQL race helper runs only with a private PHP CLI process.
A Rust callback performs the competing work in the child while the holder
polls for a lock and commits. Both the group and the case may declare runtime
skip predicates. Run `bash migration/verify-races.sh` with pcntl and posix
to exercise the process boundary without a database.

For registries that list constructor-free definitions, index both the
registry and the definitions with `--sources`, together with the enum used
to select the rows. The compiler reads literal getters and the enum match
as syntax. It assumes the default registry has no runtime overrides.
Regenerate when changing definitions or their registration order.

The local storage fixture recognizes the loopback MinIO health check on
port 9000. It keeps both the source skip reason and the guard on cleanup.
Only run these cases with a disposable test bucket. The generated test
retains the original upload and deletion operations. An indexed
`tests/Support/*/concurrency_probe.php` is executable application code.
Include only trusted sources. The isolated CLI runner checks its path,
digest, temporary files and testing environment before starting the process.
A real lock test requires a dedicated test Redis store.

Run `bash migration/verify-infrastructure.sh` to test registry expansion,
a synthetic subprocess, source drift and a simulated unavailable endpoint.
It needs neither Redis nor MinIO.

Bound service expressions run in the declared application class scope.
The generated Rust case checks the returned value. Public boolean predicates
on application services and void domain guards do not count as assertions.
Indexed public static fixture properties use isolated CLI processes.
Use `bash migration/verify-application-callbacks.sh` to exercise shared
constructor inputs, private calls and helper state.
