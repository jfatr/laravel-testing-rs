# Experimental Pest bridge

The existing migrate and audit commands report native Rust generation. They
now accept harmless imports, nested describe labels, void closures and selected
strict scalar checks. Run php migration/native-test.php for the isolated Rust
assertion check.

The following separate experiment generates Rust plans and PHP adapters.
It still needs Pest, the project's real test bootstrap, and Laravel. Rust
selects steps and evaluates supported comparisons. PHP executes the application,
fixtures, hooks, datasets, and remaining logic. JSON:API status checks also
retain the package's original validation. A new Rust process starts per
invocation, so this is not a speed benchmark.

    php -d memory_limit=1G migration/hybrid.php /path/to/tests /tmp/new-output
    cd /tmp/new-output
    rustc --edition 2021 -D warnings steps.rs -o steps

Use a fresh destination outside the input. All generated files are private
and must stay together. The compiler embeds plans.txt. Regenerate and rebuild
after any source or plan change. The generator only parses test sources.
Only run trusted generated tests in a disposable copy with isolated databases.
Overlay the generated tests at the same relative paths, retaining Pest.php
and support files. Run from that copy's application root, for example:

    php -d auto_prepend_file=/tmp/new-output/bridge.php vendor/bin/pest tests/Unit

Run the original separately and compare JUnit labels, failure and skip status,
datasets, assertion counts and side effects before accepting any migration.
Do not replace an existing auto_prepend_file or assume child processes inherit
the CLI flag. Run the synthetic regression using a disposable Pest installation:

    bash migration/verify-hybrid.sh /path/to/disposable-pest-project

## Reading stats.json

- declared counts static declarations using the existing inventory.
- with_rust_check counts declarations with at least one generated Rust
  comparison site. Tests without one are left intact.
- rust_checks counts static comparison operations, including those in branches.

These are candidate counts only. Unreached branches, skipped cases, dynamic
types, custom assertions, test doubles and nonstandard responses can leave
all comparisons in PHP. Values without a supported representation fall back
to Pest. Generated files need review for scope-sensitive code, custom Pest
extensions, exception handling, line numbers and changes in assertion counts.
The protocol supports ordered steps and repeatable checks in conditional
blocks. The bridge does not replace ParallelTesting, RefreshDatabase or
tenant setup. No production database or real application test execution
is required for generation.
