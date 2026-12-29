Status: finished

# What the translated tests cost to compile

Can the translated tests be in [Blood](https://github.com/anomalyco/blood), with a bridge to the application in Rust?
Does something else make them compile far faster, without the disk, RAM and CPU of the whole machine?

## Recommendation

1. **Do now, without code.** Set `debug = 0`, or `line-tables-only`, for the tests. Rust's default is `debug = 2`. On
   Linux a file goes from about 505 MB of target directory to 90 MB, and to 59 MB with `CARGO_INCREMENTAL=0`. Delete the
   old target directory. For 40 files it also saves more than half of the CPU.
2. **Do first, in the translator.** Give the browser output the layout that `cargo laravel-test suite` has for Unit and
   Feature tests: the runtime once in a crate, and about 16 files in each program. For 120 files with `debug = 0` a
   clean build goes from **131 s to 23 s**, from **490 to 81 seconds of CPU**, and from **10.6 to 1.0 GB** of disk.
   The price is a slower change of one test, 3.1 s and not 1.8 s with 30 files in each program, or 2.5 s with 15, and
   more RAM at the peak, 3.1 GB and not 1.4 GB. With `-j2` it is 1.8 GB and 47 s.
3. **Then measure again, on a Mac too.** Only if that is not enough, look at tests as data that a compiled Rust program
   reads. In the prototype a change of a test compiles nothing, and one file of eight cases runs in 0.4 s.
4. **Do not move to Blood.** The prototype works. But most of the gain comes from thin tests, which send steps to
   another process, and not from the language: the same 960 thin tests compile in 6.6 s in Blood and in 11.2 s in Rust,
   with 20 and 16 seconds of CPU. That does not pay for a second runtime and a new output of the translator in a
   language that is, in its own words, early pre-alpha.
5. **Do not spend time on** mold, wild, sccache, Cranelift or a dylib of the runtime. The first three save nothing
   useful here, Cranelift gave one test a wrong result, and the dylib is slower than a few programs.

## How it was measured

- A virtual machine with 4 cores (Intel Xeon, 2.1 GHz) and 16 GB of RAM, Linux x64, Ubuntu 24.04. **Nothing here was
  measured on macOS**, nor on a machine with more cores.
- rustc 1.100.1, nightly 1.103.0 of 2026-12-28 where it says so, PHP 8.4.29, Clang 18.1.3, Blood 0.0.26.
- The suite is the 20 files of `migration/fixtures/bodies`, translated for the direct engine and repeated six times
  under other names: 120 files and 1002 tests. A file has 330 KB, or about 710 KB when a test keeps its page in PHP. The
  copies have the same bodies, so a real suite can compile a little slower in one program.
- "Clean" compiles all the tests with the dependencies already compiled. Those take 80 to 110 s and 270 to 370 s of
  CPU once for each set of settings, and 1.4 GB, or 2.7 GB with `debug = 2`.
- "One change" adds a line to the body of one test and builds everything again.
- Each number is the median of 3 runs, except where it says one run. RAM is the peak of the memory of all the
  processes together, without the file cache. The raw numbers are in `prototypes/results.jsonl`.
- For behaviour, the 167 tests of the 20 files ran against Chromium and the PHP application of the fixtures. The 85
  that must pass passed and the 82 that must fail failed, today and in the layouts: runtime in a crate with 20
  programs, with 1, with 4, and over a dylib. Pest itself did not run here.

```bash
export REPO=$PWD IN=/folder/of/translated/files WORK=/new/folder LOG=/new/folder/results.jsonl
KEY=debug0 CARGO_PROFILE_DEV_DEBUG=0 prototypes/shared-runtime/run.sh today copied 6 3
KEY=debug0 CARGO_PROFILE_DEV_DEBUG=0 prototypes/shared-runtime/run.sh few few:4 6 3
```

## 1. The baseline, and what it is made of

Measured, 120 files, `debug = 0`:

| Build | Wall | CPU | Peak RAM | Disk | One change: wall | One change: CPU |
|---|---:|---:|---:|---:|---:|---:|
| Today: 120 programs, each with its runtime | 130.7 s | 490 s | 1.4 GB | 10.6 GB | 1.8 s | 2.5 s |
| Today, `batch --combined`: 1 program, 120 runtimes | 178.2 s | 214 s | 7.2 GB | 1.7 GB | 28.2 s | 32.7 s |
| Runtime in a crate, 120 programs | 97.7 s | 352 s | 1.4 GB | 9.2 GB | 1.4 s | 2.0 s |
| Runtime in a crate, 1 program | 49.6 s | 68 s | 2.6 GB | 0.7 GB | 9.3 s | 10.9 s |
| **Runtime in a crate, 4 programs** | 22.8 s | 81 s | 3.1 GB | 1.0 GB | 3.1 s | 4.1 s |
| **Runtime in a crate, 8 programs** | 30.2 s | 109 s | 2.1 GB | 1.4 GB | 2.5 s | 3.5 s |

What this says about what we knew:

- **The copy of the runtime is real, and it is not the largest part.** Moving it to a crate saves 28% of the CPU.
  Half of the 330 KB is the PHP adapter, which is a text and not code.
- **The number of programs is the largest part.** From 120 programs to 4 saves another 55% of the CPU of today. Each
  program costs about 2.3 s of CPU, for what it compiles of the libraries and for its link, and 59 MB.
- `batch --combined` has one program already, but with 120 runtimes in it. It uses less CPU than separate files, and it
  is slower, needs 7.2 GB of RAM, and a change of one test takes 28 s. The two changes have to go together.
- One program for everything is slower than four, because the first half of rustc uses one core. It is also the worst
  for one change.

The size of the debug information is the other half of the disk:

| Build | Wall | CPU | Peak RAM | Disk | One change: wall | One change: CPU |
|---|---:|---:|---:|---:|---:|---:|
| Today, 40 files, `debug=2` (the default) | 97.3 s | 363 s | 1.7 GB | 19.7 GB | 2.6 s | 5.0 s |
| the same, `split-debuginfo=unpacked` | 84.0 s | 313 s | 1.4 GB | 7.5 GB | 2.5 s | 3.8 s |
| the same, `line-tables-only` | 57.7 s | 214 s | 1.5 GB | 6.6 GB | 1.8 s | 2.8 s |
| 1 program, 120 files, `debug=2` | 64.1 s | 102 s | 3.0 GB | 1.7 GB | 11.9 s | 17.7 s |
| the same, `split-debuginfo=unpacked` | 64.2 s | 107 s | 3.1 GB | 1.1 GB | 11.5 s | 14.1 s |
| the same, `line-tables-only` | 53.6 s | 76 s | 2.7 GB | 0.8 GB | 10.0 s | 11.9 s |
| the same, `debug=0` | 49.6 s | 68 s | 2.6 GB | 0.7 GB | 9.3 s | 10.9 s |

A default build of 120 files would need about 59 GB (estimate from the 40 files). On macOS the debug information stays
in other files, so the sizes there are different.

For a project of 184 files, by a straight line from these numbers (**estimate**, for this machine): from about 750 to
170 s of CPU, and from about 16 to 2 GB, with 12 programs.

## 2. Rust with less work, one change at a time

Measured, 120 files and `debug = 0` where it does not say another thing:

| Build | Wall | CPU | Peak RAM | Disk | One change: wall | One change: CPU |
|---|---:|---:|---:|---:|---:|---:|
| Today, lld (the default of Rust here) | 130.7 s | 490 s | 1.4 GB | 10.6 GB | 1.8 s | 2.5 s |
| Today, mold 3.0.0 | 163.0 s | 611 s | 1.4 GB | 12.5 GB | 1.7 s | 2.7 s |
| Today, wild 0.11.0 | 141.6 s | 537 s | 1.1 GB | 10.3 GB | 1.7 s | 2.6 s |
| 1 program, lld | 49.6 s | 68 s | 2.6 GB | 0.7 GB | 9.3 s | 10.9 s |
| 1 program, mold | 52.0 s | 70 s | 2.6 GB | 0.7 GB | 9.6 s | 11.8 s |
| 1 program, wild | 51.3 s | 70 s | 2.6 GB | 0.7 GB | 8.7 s | 10.4 s |
| 1 program, GNU ld | 54.5 s | 72 s | 2.7 GB | 0.7 GB | 13.6 s | 14.7 s |
| Today, 20 files, lld | 26.9 s | 100 s | 1.4 GB | 1.8 GB | 1.7 s | 2.4 s |
| Today, 20 files, GNU ld | 43.8 s | 164 s | 4.5 GB | 1.7 GB | 4.7 s | 4.9 s |
| Today, incremental off | 124.2 s | 471 s | 1.5 GB | 6.9 GB | 2.7 s | 3.6 s |
| 1 program, incremental off | 42.8 s | 60 s | 2.6 GB | 0.1 GB | 40.5 s | 57.0 s |
| 4 programs, incremental off | 19.5 s | 69 s | 3.0 GB | 0.3 GB | 12.1 s | 16.8 s |
| Today, incremental off, sccache with a full cache | 117.6 s | 456 s | 1.7 GB | 6.9 GB | 2.5 s | 3.4 s |
| 1 program, nightly | 40.0 s | 77 s | 2.7 GB | 0.6 GB | 6.4 s | 7.6 s |
| 1 program, nightly, `-Zthreads=4` | 30.6 s | 84 s | 2.8 GB | 0.6 GB | 6.2 s | 7.5 s |
| Today, nightly, Cranelift | 135.6 s | 500 s | 1.7 GB | 20.0 GB | 1.7 s | 2.3 s |
| 1 program, nightly, Cranelift | 39.8 s | 70 s | 2.6 GB | 0.7 GB | 6.2 s | 7.4 s |
| 4 programs, nightly, Cranelift | 23.3 s | 82 s | 3.3 GB | 1.2 GB | 2.9 s | 3.6 s |
| 120 programs over a dylib of the runtime | 81.0 s | 278 s | 1.0 GB | 3.0 GB | 1.1 s | 1.3 s |
| 1 program over a dylib | 55.5 s | 73 s | 2.6 GB | 0.9 GB | 8.1 s | 9.5 s |
| 4 programs over a dylib | 31.9 s | 98 s | 2.9 GB | 1.0 GB | 3.0 s | 3.6 s |
| Today, `-j2` (one run) | 264.1 s | 554 s | 1.0 GB | 10.6 GB | 2.2 s | 2.8 s |
| 4 programs, `-j2` | 46.9 s | 91 s | 1.8 GB | 1.0 GB | 3.7 s | 4.6 s |
| 4 programs, `-j1` | 71.4 s | 72 s | 1.0 GB | 1.0 GB | 3.7 s | 4.2 s |

- **Linkers.** Rust uses lld on Linux x64 already. mold and wild were not faster here, with four links at once on four
  cores. Do not take that to macOS, where the linker is another one: it was not measured.
- **Incremental.** Off is right for CI, where nothing is changed after. On a developer's machine it is wrong with few
  programs: one change then takes 12 s.
- **sccache** does not store programs, which are almost all the work here. It said so in its own statistics.
- **Cranelift** saves nothing over LLVM of the same nightly. And one test that must pass failed, three times of three:
  "waits until a check of PHP is right" counted 0 events and not 1. With LLVM of the same nightly it passes. The
  cause was not looked for.
- **A dylib** makes 120 programs small, 3.0 GB in all, and gives the fastest change, 1.1 s. A clean build is still 81 s, and
  each program needs the path of the libraries when it runs.
- **Fewer jobs** do not reduce the CPU. They reduce the RAM and leave cores for other work.

Together, for CI: 4 programs, `debug = 0`, incremental off: 19.5 s, 69 s of CPU, 0.3 GB. For development: the same with
incremental on, and 15 or 16 files in each program.

### What has to change in the translator

`BrowserCompiler::suite()` and `pageCases()` write the runtime into each file, and `batch.php` writes the files. They
would write `use` lines, and a list of modules for each program. The bodies of the tests stay as they are:
`prototypes/shared-runtime/make-suite.py` does it from outside, by removing text. The runtime crate needs what that
script does by hand: public functions, exported macros, the functions of `on_direct`, and the PHP files as constants.
`laravel-testing-rs` compiles `migration/unit/runtime.rs` for itself already, so it can export this crate too, and
then its version and the version of the translation have to be the same. Risks: a name of the test file that is the same
as one of the runtime (`Application` was the one case here), and that a test which ends its program now takes
others with it, at most 16 files.

## 3. Blood

### What it is (read in its repository, at the tag v0.0.26 and the main branch of 2026-12-29)

| Question | Answer |
|---|---|
| Maturity | "Early pre-alpha and will change a lot, with no backward compatibility before 1.0". Eight releases, 0.0.19 to 0.0.26, in the seven days from 2026-12-22 to 2026-12-28. The notes of 0.0.26 have a long list of breaking changes |
| Safety | Its security policy says that the ownership checker has known gaps and "still accepts some unsafe programs" |
| Licence | MIT. No outside pull requests |
| macOS Arm64 | macOS 15 or newer, tested in its CI, with a release. **Not tried here** |
| Linux x64 | glibc 2.27 or newer, Clang 16 or newer, a processor with AVX2. Used here |
| Concurrency | Tasks in scopes, over a pool of threads |
| HTTP and sockets | TCP and Unix sockets in `std`, HTTP client and server in a package. TLS is not audited |
| Test runner | `blood test`, with filters, tags, time limits and seeds |
| C FFI | Both ways: `extern service` calls C, and `@export` with `cdylib` or `staticlib` is called from C |

The archive came from its release on GitHub, and its SHA-256 is the one in the repository.

### The prototype

`prototypes/blood-bridge` has a small application in Rust (laravel-rust, SQLite in memory, a page) and three cases by
hand: data, from `migration/fixtures/Database.php`; a page in Chromium, from `baseline/tests/ParityTest.php`; and one
that must fail. The two that must pass passed and the other failed, over both bridges. Then 120 generated files of
eight cases with sixteen steps each, the average of the fixtures: all 960 passed over the socket.

Both bridges send the frames that the PHP bridge has today, a line with a step and its values. There is one difference
that matters. PHP gets the number of a closure, and `bindings.php` has its code. An application in Rust has no such
closures, so **each step needs a name and code in the host**.

| | a. In process, C ABI | b. Out of process, Unix socket |
|---|---|---|
| Async | Each case has a thread with its own runtime. A call from Blood blocks until the answer | The same, in the host |
| Panics | A panic must not cross into C, so each function and step catches it and answers as an exception. An abort or a stack overflow ends the tests too (not tried) | A panic is an answer. A host that dies closes the socket |
| Ownership | The caller owns both buffers and copies the answer. Blood has no global variables, so the case is a number | Only bytes |
| Transactions | One application for each case. Two cases at once did not see each other's rows | The same |
| To start | `LD_LIBRARY_PATH`, because Blood refuses `$ORIGIN`, and a copy of the 90 MB library | Start and stop a process |
| Change of the application | Copy the library again. The tests loaded another one without a new link | Restart the host. The tests do not change |

The socket is the better one: it is simpler, and a crash or a change of the application stays on its side.

What the bridge needs from the application:

| | PHP bridge today | `suite rust` today, in the test's own program | Host of the prototype |
|---|---|---|---|
| Factories and models | Yes, the original PHP runs | Yes, from the PHP factories, with limits | One model, by hand |
| Transaction for each test | Yes | Yes | Yes |
| `actingAs` | Yes | Yes | Yes |
| Time travel | Yes | Yes | Yes |
| Fakes of mail, queue, events, HTTP | Yes | Many, others need PHP | No |
| The application calls a closure of the test | Yes, frames `? ` and `= ` | Yes | No |
| The page | Browser engine in Rust, in the test program | The same | In the host |

The first two columns are read from `migration/UNIT.md`, `migration/SUITE.md` and the code. `migration/unit/backend.rs`
has almost all that a complete host needs. It is linked into the tests, and it could be behind a socket.

### The cost, against the same tests in Rust

Measured, 120 files, 960 cases. The thin tests in Rust use the same socket and link the standard library only. For
Blood it is the compile and link without a run: `blood test` has no option for that, so its library was missing on
purpose.

| | Clean: wall | Clean: CPU | Peak RAM | Disk | One change | Only check the types after a change |
|---|---:|---:|---:|---:|---:|---:|
| Blood, socket | 6.6 s | 20 s | 0.4 GB | 67 MB | 0.6 s one test, 1.7 s all | 0.1 s |
| Blood, in process | 5.5 s | 17 s | 0.3 GB | 57 MB | 0.4 s one test | 0.1 s |
| Rust, thin tests, one program | 11.2 s | 16 s | 0.5 GB | 121 MB | 1.6 s | 1.2 s |
| Tests as JSON | 0 | 0 | 0 | 0 | 0 | none |

These rows and the ones of section 1 are not the same tests, so compare them with care: 1002 translated tests with all
that they do in Rust, and 960 thin ones.

Changing one test and running its file of eight cases, with the host already compiled: 0.4 s as JSON, 0.9 s in Blood,
2.0 s in thin Rust.

### Verdict

Blood is fast, its messages of compile errors are good, and its check of types after a change is much faster than Rust's.
**It is not worth it once the Rust output is fixed.** Over thin tests in Rust it saves about 5 s in a clean build
and 1 s in a change, on this machine, and no CPU in a clean build. The cost:

- A new output of the translator. About 750 lines in 25 of its files write Rust today (counted with a search, so more
  or less).
- The runtime of the tests again in another language:
  107 KB of `runtime.rs`, 120 KB of `testing.rs`, and the browser functions.
- A complete host with named steps. It is needed by any language other than Rust.
- Worse failures in this version: a failed `assert` gave the line but not the two values, and an error of the bridge
  gave its type but not its message.
- A new language with a release almost every day, for people who maintain PHP and Rust.

## 4. Alternatives

| Option | Change and run | Translator | Type checks lost | Debugging | Verdict |
|---|---|---|---|---|---|
| **Tests as data, read by one Rust program** | Measured: 0.4 s for a file, nothing to compile. All 960 cases in 32 s | A new output, but simpler than a language. Loops, closures and `try` need a form too | All, until the test runs. The translator can check names | Needs its own messages with the PHP line. No debugger | The best next step if step 2 is not enough. `backend.rs` evaluates a part of PHP already |
| Thin tests in Rust over a host | Measured: 2.0 s for a file | Small for the data. The page needs a message for each operation | None in the test. Steps are names | As today | Good second option |
| Rhai, Lua (mlua), Starlark, a JavaScript engine | Estimate: like the data | A new output, and a binding for each function of the runtime | Almost all | A line of the script | No. It is the interpreter plus a language. Lua or JavaScript only if the data needs too much logic |
| WebAssembly components | Estimate: not faster. Rust to WebAssembly is still rustc | An interface for each step | None | Worse | No. It isolates, and that is not the problem |
| Zig, Go or C through FFI | Estimate: like Blood | A new output, runtime and host | Some | Good tools | No, for the reasons of Blood, though they are more mature. Go has a compiler known to be fast |
| Hot reload of a dylib | Measured in part: 1.1 s to build after a change | Small | None | As today | No. The build is the cost, and not the start of the program |

"Estimate" was not measured.

## What was not done

- macOS, and a machine with many cores. A comment in `src/suite.rs` says that macOS checks each new program the first
  time, about 0.2 s, one at a time. With 184 programs that would be more than 30 s (estimate), and few programs avoid it.
- The Playwright engine: the suite is on the direct engine, with a few tests on Playwright.
- A real project. The files of the fixtures have between 2 and 14 tests.
- Fakes and closures of the application in the host.

## The prototypes

| Folder | What it is |
|---|---|
| `prototypes/shared-runtime` | `make-suite.py` writes a layout from today's output, `run.sh` measures it, `check.py` runs its tests |
| `prototypes/blood-bridge` | The host, the client in Blood, the interpreter of JSON, `make-tests.py` and `measure-languages.sh` |
| `prototypes/thin-rust` | The same tests in Rust over the same socket |

They are for measuring. Nothing in the project uses them.
