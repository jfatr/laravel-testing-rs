# What changing the PHP reader could save

**On #63 the observed upper limit on elapsed savings is 21.2% on the
large first pass and 8.1% after editing a test.** On Vue it is 16.4% and
6.1%. Those are medians of ratios, not ratios of medians. Even a free reader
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
| vue first | main | all | 3.426 / 3.363 / 56.0 | 0.432 / 0.430 / 55.7 | 12.6 / 12.8 | 2.9 |
| vue first | #63 | all | 2.895 / 2.851 / 56.0 | 0.389 / 0.389 / 55.8 | 16.4 / 16.7 | 2.9 |
| vue edit | main | all | 3.713 / 3.613 / 56.2 | 0.208 / 0.208 / 55.2 | 6.4 / 6.5 | 3.8 |
| vue edit | #63 | all | 2.083 / 2.055 / 54.7 | 0.126 / 0.127 / 53.3 | 6.1 / 6.2 | 2.5 |
| big first | main | all | 105.032 / 110.462 / 877.9 | 34.388 / 33.714 / 841.5 | 30.7 / 29.3 | 775.0 |
| big first | #63 | all | 91.877 / 97.544 / 245.9 | 19.350 / 19.455 / 236.2 | 21.2 / 20.2 | 143.7 |
| big edit | main | all | 47.437 / 44.839 / 909.7 | 19.719 / 18.885 / 872.6 | 42.9 / 43.1 | 754.5 |
| big edit | #63 | all | 16.048 / 15.520 / 249.1 | 1.292 / 1.259 / 159.4 | 8.1 / 8.2 | 146.3 |

<details>
<summary>Breakdown by stage, same units</summary>

| Workload | Rev | Stage | Total | Reader | Wall / CPU % | PSS bound |
|---|---|---|---:|---:|---:|---:|
| vue first | main | tests | 1.911 / 1.888 / 30.7 | 0.347 / 0.345 / 29.1 | 25.4 / 25.5 | 1.4 |
| vue first | main | models | 0.744 / 0.713 / 53.6 | 0.011 / 0.011 / 53.1 | 1.1 / 1.1 | 0.5 |
| vue first | main | facts | 0.877 / 0.853 / 56.0 | 0.066 / 0.067 / 55.7 | 6.5 / 6.7 | 14.2 |
| vue first | #63 | tests | 1.258 / 1.253 / 31.2 | 0.348 / 0.347 / 29.5 | 27.9 / 28.3 | 1.7 |
| vue first | #63 | models | 0.932 / 0.906 / 53.7 | 0.006 / 0.006 / — | 1.3 / 1.3 | 0.5 |
| vue first | #63 | facts | 0.614 / 0.605 / 56.0 | 0.041 / 0.042 / 55.8 | 6.7 / 6.9 | 14.2 |
| vue edit | main | tests | 1.416 / 1.400 / 31.5 | 0.156 / 0.154 / 30.0 | 11.0 / 11.0 | 1.5 |
| vue edit | main | models | 0.875 / 0.839 / 53.7 | 0.010 / 0.010 / 53.3 | 1.3 / 1.3 | 1.3 |
| vue edit | main | facts | 1.034 / 1.019 / 56.2 | 0.042 / 0.043 / 55.2 | 3.9 / 3.5 | 14.1 |
| vue edit | #63 | tests | 0.803 / 0.801 / 31.2 | 0.108 / 0.108 / 29.8 | 14.4 / 14.3 | 1.6 |
| vue edit | #63 | models | 0.758 / 0.734 / 53.7 | 0.006 / 0.006 / 53.3 | 0.8 / 0.8 | 1.4 |
| vue edit | #63 | facts | 0.577 / 0.569 / 54.7 | 0.012 / 0.012 / 42.1 | 2.4 / 2.5 | 12.8 |
| big first | main | tests | 56.406 / 63.778 / 44.6 | 6.553 / 6.706 / 29.9 | 11.6 / 10.9 | 14.5 |
| big first | main | models | 10.388 / 10.198 / 184.9 | 1.088 / 1.067 / 160.0 | 10.8 / 10.9 | 82.1 |
| big first | main | facts | 43.297 / 41.599 / 877.9 | 26.537 / 25.737 / 841.5 | 61.3 / 61.9 | 843.5 |
| big first | #63 | tests | 60.627 / 66.229 / 44.5 | 7.554 / 7.719 / 29.7 | 12.5 / 11.7 | 14.9 |
| big first | #63 | models | 7.877 / 7.720 / 184.9 | 0.957 / 0.949 / 160.2 | 12.2 / 12.3 | 83.0 |
| big first | #63 | facts | 21.638 / 21.201 / 245.9 | 10.563 / 10.525 / 236.2 | 48.8 / 49.6 | 212.6 |
| big edit | main | tests | 0.911 / 0.897 / 44.7 | 0.011 / 0.011 / 29.8 | 1.2 / 1.2 | 14.8 |
| big edit | main | models | 11.412 / 11.159 / 184.8 | 1.189 / 1.180 / 160.2 | 10.5 / 10.6 | 81.7 |
| big edit | main | facts | 34.736 / 32.379 / 909.7 | 18.497 / 17.675 / 872.6 | 53.6 / 54.4 | 754.5 |
| big edit | #63 | tests | 1.457 / 1.399 / 44.5 | 0.014 / 0.014 / 29.8 | 0.9 / 1.0 | 14.6 |
| big edit | #63 | models | 8.612 / 8.420 / 184.9 | 0.931 / 0.917 / 159.4 | 11.1 / 11.2 | 82.1 |
| big edit | #63 | facts | 5.979 / 5.700 / 249.1 | 0.264 / 0.265 / 79.3 | 4.8 / 5.1 | 179.9 |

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
Vue started with main, the synthetic workload with #63. A single-job
Cargo check or build ran in the background. The sampler and background
work can perturb timings, especially short calls. Use the order of magnitude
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
`smaps_rollup` across descendants, sleeping 5 ms between sweeps. The sampler
is outside the tree. Short peaks can be missed. The peak **during** the
reader includes Laravel, generated data and other processes. It cannot
be claimed as memory saved. For a loose upper bound, subtract the highest
sample already reached before the first reader call of each stage (maximum
across stages) from the overall peak. This holds upstream work fixed.
Even that residual includes unrelated allocations. No subtraction of RSS,
no summing peaks of sequential stages. Medians are taken after combining
stages per run, including for percentages.

## Exactness stops the experiment

Mago **1.74.1**, released `mago-syntax` and `mago-names`, default settings,
against PHP-Parser's newest supported version (8.5) and NameResolver.
The isolated Rust reader is the experiment's prototype. Its dependency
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

**Don't adopt.** Directly trusting the exposed values can silently change a
test, even on a file accepted without errors. A fallback only on parse
failure cannot cover it. A safe adapter would also have to interpret raw
numeric tokens with PHP's overflow rules, validate escapes and imports,
and preserve the AST conventions consumed by the translator. This settles
the direct replacement at the exactness gate. No standalone race, build
cost extrapolation, adoption designs or production integration benchmark
were used to claim a speedup. No draft PR.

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
```

The last file is the exhaustive difference list, about 264 MiB. Each row
holds a path, reader and unmatched `[category, start, end, value]` entries.
An `errors` row instead gives the two diagnostics, with null for acceptance.
The five probes run even with no corpus directories. No public project or
extracted literal dump is tracked.

## Verification

The standalone comparison built with the locked release graph and passed
format and Clippy with warnings denied. The repository passed
`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`php migration/test.php` and `migration/verify-rust.sh` with PostgreSQL 17.12
(127 shared cases, one exclusion control, 131 with Rust data and the
expected failure and fallback checks). The concurrent `cargo test --no-fail-fast`
had one failure, `a_pending_image_does_not_delay_completed_negative_reads`.
The browser group and then all library tests passed separately with
`--test-threads=1` (53 passed, one ignored in the library). The Playwright
download returned HTTP 403, so these checks used system Chromium 156
with Playwright 1.65.1. The other migration verification scripts were
not run. The experiment changes only files under `ci/mago`.
