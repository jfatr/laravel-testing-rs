# What changing the PHP reader could save

**On #63 the observed upper limit on elapsed savings is 19.6% on the
large first pass and 8.4% after editing a test.** On Vue it is 12.3% and
10.2%. Those are medians of ratios, not ratios of medians. Even a free reader
would leave most of this workload. The large edit drops from 2,734 to
288 parses in the facts stage between main and #63. Mago gets no credit
for that. The revisions have other differences too, including #55 in #63's
history. Treat the two as baselines, not a causal estimate of one patch.

Total and Reader each give **wall seconds / CPU seconds / peak summed
PSS MiB**. Reader memory is the whole tree during a measured call.
The last column is a deliberately loose ceiling on avoidable peak MiB.
A dash indicates no in-call sample in the median run. [Raw runs](runs.jsonl).

| Workload | Rev | Stage | Total | Reader | Wall / CPU % | PSS bound |
|---|---|---|---:|---:|---:|---:|
| vue first | main | all | 3.928 / 3.617 / 136.8 | 0.447 / 0.447 / 93.7 | 12.5 / 12.6 | 70.0 |
| vue first | #63 | all | 2.740 / 2.668 / 136.8 | 0.373 / 0.373 / 93.2 | 12.3 / 12.5 | 70.0 |
| vue edit | main | all | 2.359 / 2.325 / 137.0 | 0.213 / 0.213 / 86.5 | 7.9 / 8.0 | 69.4 |
| vue edit | #63 | all | 1.720 / 1.674 / 136.9 | 0.176 / 0.176 / 86.3 | 10.2 / 10.5 | 70.5 |
| big first | main | all | 92.462 / 93.709 / 875.8 | 25.472 / 24.732 / 840.4 | 28.2 / 26.4 | 771.6 |
| big first | #63 | all | 73.753 / 76.824 / 266.8 | 14.475 / 14.614 / 236.6 | 19.6 / 19.0 | 162.5 |
| big edit | main | all | 35.163 / 33.195 / 909.7 | 14.445 / 13.449 / 872.9 | 39.9 / 39.6 | 754.7 |
| big edit | #63 | all | 10.537 / 10.296 / 266.9 | 0.883 / 0.877 / 159.5 | 8.4 / 8.5 | 163.9 |

<details>
<summary>Breakdown by stage, same units</summary>

| Workload | Rev | Stage | Total | Reader | Wall / CPU % | PSS bound |
|---|---|---|---:|---:|---:|---:|
| vue first | main | tests | 1.940 / 1.885 / 112.5 | 0.366 / 0.365 / 93.7 | 18.8 / 19.4 | 45.7 |
| vue first | main | models | 1.047 / 0.869 / 136.8 | 0.010 / 0.010 / 53.5 | 1.0 / 1.2 | 83.5 |
| vue first | main | facts | 0.929 / 0.919 / 56.1 | 0.042 / 0.042 / 56.1 | 4.2 / 4.3 | 13.8 |
| vue first | #63 | tests | 1.152 / 1.124 / 111.9 | 0.279 / 0.278 / 93.2 | 20.3 / 22.0 | 45.1 |
| vue first | #63 | models | 1.195 / 1.178 / 136.8 | 0.008 / 0.008 / 52.5 | 0.8 / 0.8 | 83.5 |
| vue first | #63 | facts | 0.465 / 0.458 / 55.7 | 0.033 / 0.033 / 55.7 | 7.6 / 7.7 | 13.6 |
| vue edit | main | tests | 1.084 / 1.062 / 95.0 | 0.180 / 0.181 / 86.5 | 16.7 / 17.0 | 27.5 |
| vue edit | main | models | 0.541 / 0.531 / 137.0 | 0.008 / 0.008 / 53.5 | 1.1 / 1.1 | 83.5 |
| vue edit | main | facts | 0.819 / 0.813 / 56.5 | 0.025 / 0.025 / 55.5 | 3.4 / 3.5 | 14.1 |
| vue edit | #63 | tests | 0.818 / 0.810 / 86.8 | 0.163 / 0.163 / 86.3 | 19.9 / 19.8 | 19.5 |
| vue edit | #63 | models | 0.574 / 0.563 / 136.9 | 0.006 / 0.006 / 53.6 | 1.1 / 1.1 | 84.9 |
| vue edit | #63 | facts | 0.412 / 0.390 / 54.8 | 0.011 / 0.011 / 42.4 | 2.7 / 2.9 | 12.9 |
| big first | main | tests | 53.223 / 58.434 / 149.4 | 6.095 / 6.240 / 97.8 | 12.1 / 11.4 | 82.2 |
| big first | main | models | 8.010 / 7.898 / 266.7 | 0.798 / 0.794 / 160.2 | 10.1 / 10.2 | 162.6 |
| big first | main | facts | 28.755 / 27.377 / 875.8 | 17.825 / 16.952 / 840.4 | 61.8 / 61.7 | 842.9 |
| big first | #63 | tests | 50.090 / 53.432 / 149.2 | 6.312 / 6.427 / 97.4 | 12.6 / 11.9 | 82.2 |
| big first | #63 | models | 8.079 / 7.948 / 266.8 | 0.799 / 0.800 / 159.8 | 9.5 / 9.6 | 162.5 |
| big first | #63 | facts | 15.220 / 15.045 / 246.3 | 7.404 / 7.421 / 236.6 | 48.4 / 49.1 | 214.0 |
| big edit | main | tests | 1.869 / 1.849 / 72.2 | 0.017 / 0.017 / 70.1 | 1.0 / 1.0 | 4.9 |
| big edit | main | models | 7.467 / 7.314 / 266.8 | 0.944 / 0.933 / 159.3 | 10.4 / 10.6 | 164.0 |
| big edit | main | facts | 26.052 / 24.285 / 909.7 | 13.526 / 12.632 / 872.9 | 51.9 / 52.0 | 754.7 |
| big edit | #63 | tests | 1.340 / 1.331 / 92.8 | 0.018 / 0.018 / 52.4 | 1.3 / 1.3 | 26.0 |
| big edit | #63 | models | 5.696 / 5.598 / 266.9 | 0.720 / 0.715 / 159.5 | 12.6 / 12.8 | 163.9 |
| big edit | #63 | facts | 3.565 / 3.397 / 249.5 | 0.138 / 0.139 / 79.5 | 3.8 / 4.0 | 182.4 |

</details>

## Scope of the ceiling

One pass here means three sequential stages. The first is the real CLI
`suite translate --jobs 1` including the formatters. The next two invoke
`migration/models.php` and `migration/runner/factories.php` directly, including
Laravel startup, reflection, generation and writes. This is a workload for
someone producing all three outputs. A project translating just tests pays
only the first row of each breakdown. The CLI does not always run these three
commands together. The edit selects one test for translation and explicitly
refreshes both application outputs, preserving their caches. An outer cache
that skips an entire stage also eliminates its potential saving.

Each series starts in an empty output directory. Register translated tests
in a temporary Git repository before the edit, outside the clock. Append a
comment to one translated file, then restore it. No test compilation or
execution. Pest and parallel Pest would measure execution, a different
operation. No assertion, fallback, runner or application code changed.

Linux 6.18.64, Debian 13.7, host `f1553a298885`, EPYC 9V74, four CPU quota,
16 GiB. Rust 1.101.0, Cargo dev CLI on both revisions, PHP CLI 8.4.27 with
OPcache available, Laravel 13.50.0, PHP-Parser 5.10.0, SQLite.
One translation job, one application reader at a time. The CLI still
starts separate formatters for chunks of up to 1,000 files. Three series
per revision, alternating in pairs with order reversed between rounds.
Vue started with main, the synthetic workload with #63. The other verification
queues were paused. The sampler can perturb
timings, especially short calls. Use the order of magnitude
of the ceiling, not small differences between runs. For each revision
and app, group the rows in runs.jsonl by series to replay summary.py.
The revisions were `b2ad17b` and `17cdc09`.

* Vue starter kit at `b2c1b6d01fa4fff511673caac3f179b2f094d816`, SQLite
  migrated, edit `tests/Feature/ExampleTest.php`.
* Synthetic from #63 with one case per file instead of five. 870 models,
  286 factories, 185 enums, 540 seeders, 120 jobs, 5,100 test files.
  4,845 translated cases. The 255 files with an extra example class are
  reported for review (`expected a concrete named double`). A pilot editing
  one of those files was excluded. The measured edit is
  `tests/Feature/Region1Test.php`. The generator is a reading workload,
  not a suite of passing tests.

The temporary vendor instrumentation wraps PHP-Parser's entire
`ParserAbstract::parse` (including lexing) and each `NodeTraverser::traverse`
with a NameResolver. It includes visitor work shared with resolution, for
example call discovery in #63. Intervals use monotonic nanoseconds, unioned
across processes, and per-process user plus system CPU deltas. The inclusive
figure deliberately overstates what a replacement can remove. It assumes
free parsing, no transport, no PHP reconstruction and unchanged other work.
File reads outside these calls, parser construction and later destruction
are outside the interval. Probe writes are in the total, outside the
interval. The first parse can include autoloading.

Total CPU uses waited children. Sample summed Linux PSS via
`smaps_rollup` across descendants by PPID, sleeping 5 ms between sweeps.
The kernel here omits the optional per-thread children files. A separate
32 MiB child allocation verified the sampler included child memory. The sampler
is outside the tree. Short peaks can be missed. The peak **during** the
reader includes Laravel, generated data and other processes. It cannot
be claimed as memory saved. For a loose upper bound, subtract the highest
sample already reached before the first reader call of each stage (maximum
across stages) from the overall peak. This holds upstream work fixed.
Even that residual includes unrelated allocations. No subtraction of RSS,
no summing peaks of sequential stages. Medians are taken after combining
stages per run, including for percentages.

## Exactness

Mago **1.74.1**, released `mago-syntax` and `mago-names`, default settings,
against PHP-Parser's newest supported version (8.5) and NameResolver.
The Rust reader runs in isolation. Its dependency
graph is outside the product workspace. The two crates offer MIT or
Apache-2.0 and require Rust 1.100, above the application's 1.99 minimum.

All 442 PHP fixtures were accepted by both. Of 4,971 public PHP files,
4,969 were accepted by both. Every observed disagreement about acceptance
is below, including the negative controls. A Mago tree with any parser
errors is a rejection even though the library can recover a partial tree.

| File | PHP-Parser | Mago |
|---|---|---|
| Framework `tests/Foundation/Fixtures/bad-syntax-strategy.php` | unexpected `)` | rejected |
| Folio `resources/boost/skills/folio-routing/SKILL.blade.php` | duplicate function import at line 94 during name resolution | accepted |
| `broken.php.txt` and `octal.php.txt` | EOF and invalid octal | both rejected |
| `unicode.php.txt` | out-of-range Unicode escape | accepted |
| `import.php.txt` | duplicate model alias | accepted, resolves the use at byte 118 to the second model |
| `new.php.txt` | accepted | accepted |

Folio's file is a Blade document containing examples. Its conflict is a
resolver error, not a syntax error. PHP 8.4 `php -l` independently rejects
both the duplicate-alias and Unicode probes. Checking only Mago's error
list would miss both. The positive probe includes a property hook,
attribute, enum, Pest call, closure in a constant, pipe, escaped strings,
numbers and an indented interpolated heredoc.

**Different decoded numbers on valid input.** Framework
`tests/Support/SupportNumberTest.php` has five magnitudes twice, lines
278–282 and 356–360. Shown as half-open byte ranges, these are all
same-span literal conflicts in the public corpus. Mago returns the integer
18446744073709551615 for every one. PHP-Parser returns floats.

| PHP value | First range | Second range |
|---:|---|---|
| 1e21 | 13298–13320 | 18114–18136 |
| 1e24 | 13393–13418 | 18192–18217 |
| 1e27 | 13492–13520 | 18273–18301 |
| 1e30 | 13597–13628 | 18357–18388 |
| 1e33 | 13714–13748 | 18445–18479 |

In the positive probe the bytes 408–427 represent 2^63 as a PHP float
and a Mago unsigned integer. The heredoc segment has identical decoded
bytes `4141f09f8d8e20` but starts at 315 versus 319, ending at 337 in both.
No comment byte or span differences on jointly accepted files. No
different resolved spelling at a shared name span. That last check
does **not** establish equal coverage or PHP's namespace fallback rules.

Unmatched observations, PHP-Parser / Mago. The mapped column is a
subset of nodes. These counts include positions with only one reader's
record, even when the value at a slightly different position is identical.

| Corpus | All nodes | Mapped kinds | Names | Values |
|---|---:|---:|---:|---:|
| Fixtures | 45281 / 221875 | 1464 / 233 | 1242 / 1432 | 18 / 163 |
| Folio | 8803 / 41946 | 369 / 149 | 192 / 306 | 11 / 121 |
| Framework | 875877 / 4397087 | 35728 / 4575 | 22839 / 20021 | 183 / 1230 |
| Livewire | 119197 / 600415 | 7085 / 9869 | 2841 / 2407 | 1136 / 9330 |
| Pest | 118268 / 579538 | 3996 / 1621 | 4078 / 2334 | 178 / 1157 |
| Positive probe | 44 / 191 | 4 / 2 | 0 / 2 | 2 / 2 |

The diff compares multisets, with multiplicity, at half-open byte spans.
It maps common kinds in `compare.py`, preserves all other native kinds
with a reader prefix, and includes CST wrappers, punctuation and alternative
groupings. It compares tokens for comments, not their attachment to nodes.
It compares declared and resolved names (including PHP namespace candidates),
not runtime lookup. String and name bytes are hex, integers decimal, floats
big-endian IEEE 754 hex. Document strings can appear as multiple pieces.
Unmatched rows describe a conversion workload, not a count of bugs. This
is a differential test, not a proof of equivalent trees or a full converter.

Directly trusting the exposed values can silently change a test, even
on a file accepted without errors. A fallback only on parse failure
cannot cover it. A safe adapter would also have to interpret raw numeric
tokens with PHP's overflow rules, validate escapes and imports, and
preserve the AST conventions consumed by the translator.

## Isolated reading

The same 5,411 jointly accepted PHP files, 25,114,261 bytes in the
fixtures and four clones. Exclude the two files with a refusal and
all standalone probes. Five alternating pairs per worker count, warmed
filesystem, no translation, Laravel, IPC for trees, or output formatting.
Time includes startup, file reads, parsing, name resolution and release of
the result on each file. One Rust thread or four, one PHP process or four
using pcntl. Identical sorted manifest and round-robin assignment. PHP
reuses a parser per worker. Rust uses a fresh arena per file. Measurements
here and below use the same host and Linux process-tree meter as above,
without PHP instrumentation or concurrent verification jobs.

[Measurements](readings.jsonl). Each cell gives wall seconds / CPU
seconds / peak summed PSS MiB. The sampler also consumes CPU outside
the timed tree, which can affect four workers under a four-CPU quota.

| Workers | PHP-Parser | Mago | Elapsed ratio |
|---:|---:|---:|---:|
| 1 | 15.576 / 15.529 / 82.4 | 0.794 / 0.786 / 29.1 | 19.6× |
| 4 | 6.636 / 20.460 / 192.3 | 0.308 / 0.946 / 51.5 | 21.5× |

This compares the work each front end implements. The differences
above remain. It does not time the cost of making them equivalent.

## What adopting it would require

### A. Send compact facts to PHP

The useful boundary is the return value of `said()` in #63. It reduces
test-file references to names, constant declarations, a list of reads
and a function flag. Laravel and reflection still have to decide what
the names mean. The original implementation on main also stores PHP nodes
in that result. #63's representation makes the handoff smaller.

[Prototype](prototype.py) and [reader](src/bin/facts.rs). The harness
makes a fresh app with #63's small model set, 1,000 test files and 5,000
Pest cases. Its only inputs are that generator's output and the same app
after a comment edit to Region1Test.php. It runs the whole factory step,
including a Rust scan, JSON via a temporary file, PHP startup, Laravel,
normal cache lookup, generation and writes. One reader, all six orders
of main, #63 and #63 plus the reader. These are **step** costs. Do not
apply the observed ratio to the three-stage workload above.

Before timing, an oracle checks all 950 exported records on each snapshot
against the PHP implementation with strict array equality. It checks every
path was exercised. The other 50 files declare a class and take the normal
PHP path. A separate disposable copy uses exported facts only inside #63's
cache-miss closure. All runs reuse the same absolute output path because it is embedded
in generated Rust. Generated factories and seeders must match the reference
by relative name and SHA-256 on every run. The private cache itself includes
the script's hash and is excluded. No application vendor or repository
translator is patched for this trial.

[Measurements and hashes](prototype-runs.jsonl). Wall seconds / CPU
seconds / peak summed PSS MiB. The JSON file was 251,647 bytes. Decode
it once per PHP process on a miss, outside the per-file record storage.

| Factory step | main | #63 | #63 with Mago |
|---|---:|---:|---:|
| First | 3.143 / 3.116 / 110.7 | 3.003 / 2.972 / 70.9 | 0.913 / 0.891 / 71.3 |
| Edit | 1.089 / 1.046 / 118.4 | 0.345 / 0.335 / 67.5 | 0.505 / 0.483 / 69.5 |

The prototype matched #63 byte for byte in all twelve trials. The seeder
also matched main. Main's generated Rust already differs from #63's,
including the set of static tables the generator writes. The handoff
targets #63's compact representation. It cannot replace main's reader
unchanged.

Against #63, the first pass saves 2.09 seconds (70%) on this narrow
workload. Each of the six first passes won. After a single edit the
median increases by 0.16 seconds (46%). Five of six edits lost. Rust
still scans all the files before PHP can use its cache. This is a more
favorable workload for cold reading than a full application with
hundreds of models and factories to inspect.

The oracle is an experimental control only.
The Rust extractor implements this workload's syntax, including class
constant reads and method argument labels. It does not cover arbitrary
PHP such as container-resolved receivers, aliases in other contexts,
dynamic calls or namespace fallbacks. A deployable reader would need
explicit rejection of unproved syntax, parser-version and content keys,
and a miss list from PHP or another way to avoid rescanning warm files.
Running the oracle in production would pay for both readers.

### B. Rebuild PHP-Parser nodes

Price the receiving end independently on the first 1,000 test files of
#63's full generator (five cases per file). PHP-Parser supplies real
resolved trees, including positions. This gives the producer an ideal
schema to target. One cache file per source, one tree live at a time,
five runs in alternating order. Encoding includes PHP parsing and writing.
Decoding includes reading, reconstructing objects and dropping the tree.
The PHP serialization trial consumes only the harness's own temporary data.

| Operation | Wall s / CPU s / peak PSS MiB | Bytes read or produced |
|---|---:|---:|
| Read and resolve PHP | 1.998 / 1.992 / 24.5 | 2,441,603 |
| Read, resolve and serialize | 3.736 / 3.684 / 24.6 | 123,623,569 |
| Unserialize | 0.923 / 0.912 / 22.5 | 123,623,569 |
| Read, resolve and encode JSON | 3.853 / 3.813 / 24.6 | 85,954,429 |
| JsonDecoder | 2.403 / 2.370 / 22.5 | 85,954,429 |

JSON decoding alone exceeds local reading. Native decoding leaves
about 1.08 seconds for the entire producer and handoff, at 51 times
the input size. These are resolved trees from this specific batch,
so do not substitute the byte count from a different 1,000-file sample.

Rust would also have to produce the exact schema, including doc comments,
token offsets, attributes and PHP scalar semantics. A Mago CST serialized
directly cannot be passed to PHP-Parser's JsonDecoder. The comparator
exports observations, not that converter. JSON also needs a representation
for non-UTF-8 bytes. Native object serialization couples the writer to
PHP classes and is unsafe to accept from an untrusted cache. Neither
receiver time includes conversion in Rust.

### C. Move the translator

[Counted scope](scope.py) on b2ad17b, physical lines including comments
and blanks. The file groups are an estimate of the surface to audit, not a
prediction of Rust LOC.

| Responsibility | Files | PHP lines | Disposition |
|---|---:|---:|---|
| Entry points, common compiler, lowering | 8 | 8,620 | Port test analysis and code generation |
| Unit analysis and lowering | 26 | 15,692 | Port control flow, names, aliases, hooks, datasets, package recognition and refusals |
| Browser translation | 14 | 6,358 | Port selectors, navigation, setup and page analysis if covering all modes |
| models.php and runner/factories.php | 2 | 7,188 | Split syntax, generation and cache logic from inspection |
| Contexts and datasets | 2 | 272 | Keep Pest discovery in PHP |
| Selected runtime files | 5 | 3,888 | Keep PHP execution and fallback separate |

Roughly 24,300 lines of common and unit code, 30,670 including browser,
plus part of the 7,188 mixed lines. This excludes many helpers, tests and
the Rust evaluator already in place. The inspection protocol must preserve
the booted container, route and observer registration, reflection, casts,
trait ownership, schema queries, dynamic defaults, clocks, application
configuration and the lifetime of each case. See ModelWriter::relations,
ModelWriter::factory, testUses and runner/contexts.php. PHP still has to
execute dynamic Pest registration, datasets, untranslatable expressions
and application code. A thin inspector alone cannot replace that runtime.

Highest risk of the three. A port must independently justify removing the
PHP analysis layer and maintain byte ranges, per-case verdicts, isolation,
doubles, Sleep::fake(), static state and each `needs PHP (reason)`.
Require differential tests with failures as well as passes before any
cutover. No rewrite or speculative estimate of its performance.

### Dependencies and builds

All three reuse the same pinned front end. Five direct Mago crates plus
serde_json in the isolated study. On Linux x86-64, Cargo metadata with
`--filter-platform x86_64-unknown-linux-gnu` gives 92 registry packages
including 11 Mago crates. Compared by package name with the tool's locked
workspace, 41 names are new. Different resolutions of shared packages
make the count by name and version 59. Adding the dependencies together
could unify versions. All 11 Mago crates declare MIT OR Apache-2.0 and
Rust 1.100.0. Linking would raise the tool's declared 1.99 minimum.
A separate executable moves this requirement to its own build.

The signatures for `parse_file_content`, `ResolvedNames::iter` and `ResolvedNames::all`
match in released 1.60.0, 1.70.0, 1.73.0, 1.74.0 and 1.74.1 sources.
The cst directory is unchanged from 1.73.0 to 1.74.1, with differences
in 55 files from 1.60.0. This source comparison is limited to these
interfaces. Pin the graph and rerun the corpus on upgrades because a
stable API does not guarantee identical parsing or diagnostics.

[Measurements](build-runs.jsonl). Offline release builds with four jobs,
three alternating pairs on fresh targets. The control builds a small
serde_json program. The study's clean build selects just the facts binary.
Local rebuilds edit a comment in the binary's source with dependencies
already built. Cargo release defaults apply, with no incremental codegen.
Sizes are individual, unstripped Linux executables as produced by Cargo.

| Target | Build | Wall s / CPU s / peak PSS MiB | Bytes |
|---|---|---:|---:|
| JSON control, 5 packages | Clean | 6.405 / 11.668 / 303.7 | 498,288 |
| JSON control | Local edit | 0.292 / 0.310 / 167.1 | 498,288 |
| A, facts | Clean | 86.189 / 249.902 / 745.3 | 1,389,680 |
| A, facts | Local edit | 12.269 / 17.782 / 326.8 | 1,389,680 |
| Front end only | Local edit | 9.376 / 13.995 / 313.5 | 1,308,256 |
| Comparison exporter | Local edit | 10.027 / 14.782 / 325.5 | 1,436,864 |

A could ship the separate executable for this measured cost. B and C
would pay for the same parser graph. The exporter exercises traversal
and JSON output, the reader just parsing and resolution. Neither includes
a PHP-Parser converter or a port. Their final sizes, build times, possible
extra dependencies and the size delta if linked into the existing CLI
are unknown. The control is not a build of that CLI. No production
dependencies, toolchain requirements or generated files changed.

## Verdict

**Don't adopt.** The cold factory result makes compact facts worth
remembering, but the prototype regresses after one edit and only proves
equivalence on the guarded generator. The isolated reading ratio does
not account for transport, PHP semantics, Laravel or #63's existing
reuse. A broader integration needs a way to send only misses, an
independent reason to maintain another implementation of the analysis
and a differential gate on real workloads. A rewrite is not justified
by this ceiling. Branch only, no draft PR.


## Reproduce

Use disposable clones and vendors, with no concurrent writers. The
instrumentation temporarily edits two files inside the specified Composer
vendor and one test. It restores them in a finally block. Run from the
repository root on Linux. Keep downloads outside the repository.

```bash
set -eu
d=$(mktemp -d)
git worktree add --detach "$d/main" b2ad17b
git worktree add --detach "$d/facts" 17cdc09
for rev in main facts; do
  CARGO_TARGET_DIR="$d/target" cargo build --locked --bin cargo-laravel-test \
    --manifest-path "$d/$rev/Cargo.toml"
  cp "$d/target/debug/cargo-laravel-test" "$d/$rev-bin"
done
checkout() {
  git init -q "$d/$2"
  git -C "$d/$2" fetch -q --depth 1 "https://github.com/$1.git" "$3"
  git -C "$d/$2" checkout -q --detach FETCH_HEAD
}
checkout laravel/vue-starter-kit vue b2c1b6d01fa4fff511673caac3f179b2f094d816
(cd "$d/vue" && composer install --no-scripts --no-interaction &&
  cp .env.example .env && touch database/database.sqlite &&
  php artisan key:generate && php artisan migrate --force)
composer create-project laravel/laravel "$d/kit" 13.11.0 --no-scripts --no-interaction
# Check the framework and parser versions above if Composer resolved newer releases.
sed 's/for k in range(5))/for k in range(1))/' "$d/facts/migration/bench-facts.py" > "$d/make.py"
python3 "$d/make.py" "$d/kit/vendor/autoload.php" "$d/big"

for app in vue big; do
  vendor="$d/vue/vendor"
  file=tests/Feature/ExampleTest.php
  if [ "$app" = big ]; then
    vendor="$d/kit/vendor"
    file=tests/Feature/Region1Test.php
  fi
  order="main1 facts1 facts2 main2 main3 facts3"
  if [ "$app" = big ]; then order="facts1 main1 main2 facts2 facts3 main3"; fi
  for id in $order; do
    rev=${id%?}
    python3 ci/mago/share.py "$d/$app" "$vendor" "$d/$rev" "$d/$rev-bin" "$file" \
      > "$d/$app-$id.jsonl"
  done
  for rev in main facts; do
    python3 ci/mago/summary.py "$d/$app-$rev"*.jsonl
  done
done
checkout laravel/folio folio 3ea73cedbd61d1e6a9eb25cf203adb4f382cf751
checkout laravel/framework framework 9956ba446f30ec93eea79912ab27cc3e41206486
checkout livewire/livewire livewire 2da0c8f445381177404b7bad678f46d8d4e44d51
checkout pestphp/pest pest 0adb5f71e25d9a16390d503351e0d68fa33f0a56
cargo build --manifest-path ci/mago/Cargo.toml --release --locked
python3 ci/mago/compare.py "$d/kit/vendor/autoload.php" migration/fixtures \
  "$d/folio" "$d/framework" "$d/livewire" "$d/pest" > "$d/diff.jsonl"
mkdir "$d/public"
mv "$d"/{framework,livewire,pest,folio} "$d/public/"
python3 "$d/facts/migration/bench-facts.py" "$d/kit/vendor/autoload.php" "$d/full"
python3 ci/mago/bench.py "$d/kit/vendor/autoload.php" "$d/public" "$d/full" > "$d/readings.jsonl"
python3 ci/mago/prototype.py "$d/main" "$d/facts" "$d/kit/vendor/autoload.php" > "$d/prototype.jsonl"
python3 ci/mago/build.py > "$d/build.jsonl"
python3 ci/mago/scope.py
```

`$d/diff.jsonl` is the exhaustive difference list, about 264 MiB. Each row
holds a path, reader and unmatched `[category, start, end, value]` entries.
An `errors` row instead gives the two diagnostics, with null for acceptance.
The five probes run even with no corpus directories. No public project or
extracted literal dump is tracked.

## Verification

All three isolated binaries built with the locked release graph. Their
format, release Clippy with warnings denied, release test builds, Python
compilation and PHP syntax checks passed. The experiment changes only
files under `ci/mago`. The repository passed
`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`php migration/test.php` and `migration/verify-rust.sh` with PostgreSQL 17.12
(127 shared cases, one exclusion control, 131 with Rust data and the
expected failure and fallback checks). The concurrent `cargo test --no-fail-fast`
had one failure, `a_pending_image_does_not_delay_completed_negative_reads`.
The browser group and the library passed in isolation. A complete
`cargo test --no-fail-fast -- --test-threads=1` rerun passed with
746 passed and six ignored across targets. The Playwright
download returned HTTP 403, so these checks used system Chromium 156
with Playwright 1.65.1. Where a headless shell was needed we also used
Debian's Chromium headless shell 156. The pinned Chromium 159 was unavailable.

Of the 69 `migration/verify-*.sh` files, **62 passed and seven did not**
after retries, counting the frontend and direct browser helpers through
`verify-browser.sh` and the mock boundary through `verify-template.sh`.
Reruns included serial browser checks, allowing slow builds to finish,
and `PAO_DISABLE=1` where tests expected Pest's text format. The browser
data check passed on SQLite including the planted errors, missing server,
and three rounds of 48 cases with eight workers. The browser operations
check passed all 140 cases and its separate diagnostics. All 56 browser
page cases agreed with Pest.

The model fixture check agreed after each of 21 steps on SQLite,
PostgreSQL and MariaDB 11.8.9. The mobile check used TypeScript 7.1.2.
For the process fixtures a temporary PHP 8.4.27 executable needed a
library search path for libargon2, because the test clears its child's
environment. The process checks then passed.

Four migration checks also failed when rerun against `migration/`
extracted directly from b2ad17b with the same dependencies.

| Check | Observation on the unchanged translator |
|---|---|
| verify-dynamic | Mutation of the loop bound returned 0, expected 2 |
| verify-helpers | Unknown named argument returned 0, expected 2 |
| verify-packages | All 23 negative cases failed, but the diagnostic count for Box::fill differed |
| verify-sources | Found two occurrences of fake_disk_guard(), expected one |

The remaining three failures are browser checks. No assertions or
browser policies were changed.

* `verify-snapshots.sh` ran four translated cases successfully, then
  Chromium blocked the local image comparison HTML with
  `ERR_BLOCKED_BY_ADMINISTRATOR`.
* `verify-page-bodies.sh` stopped at its Pest reference. The full run
  had a callback timing failure and a negative origin case that passed.
  Retrying Callbacks and Origins together still gave eight failures and
  one unexpected pass in OriginsMistakes. Pest accepted the negative
  test visiting `portal.invalid`. The Rust comparison did not run.
* `verify-page-engines.sh` passed three of four tests. With both hosts
  using the same Chromium 156 in a serial run, `both_hosts_answer_alike`
  reported five differences. The slow link and a locator click timed out
  only under Playwright, with subsequent URL and event log differences.
  The two hosts also differed in time to fail a date field fill.
