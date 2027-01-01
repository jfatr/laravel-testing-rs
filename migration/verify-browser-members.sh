#!/usr/bin/env bash
# Tests that read, write and call the protected and private members of their test case, in Pest and in Rust on
# both engines. What PHP refuses to a test in Pest, such as a private member of the parent, fails on the three.
set -euo pipefail
cd "$(dirname "$0")/.."
export PAO_DISABLE=1  # with laravel/pao, Pest writes JSON when an agent runs it
fixtures="$PWD/migration/fixtures/members"
dest=$(mktemp -d "$PWD/baseline/MembersXXXXXX")
suite=$(basename "$dest")
targets=()
for name in works fails; do
    for engine in playwright direct; do targets+=("browser_members_${name}_${engine}_$$"); done
done
cleanup() {
    for target in "${targets[@]}"; do rm -f -- "tests/$target.rs" "tests/$target.rs.json"; done
    rm -rf -- "$dest"
}
trap cleanup EXIT
mkdir "$dest/driver"
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 CARGO_INCREMENTAL=0 UNIT_BOOTSTRAP="$dest/boot.php"
# As Pest does: a class of its own for the file, with the traits of uses().
cat > "$dest/boot.php" <<PHP
<?php
require_once '$PWD/baseline/vendor/autoload.php';
require_once '$PWD/php/vendor/autoload.php';
require_once '$fixtures/MembersCase.php';
final class ExampleCase extends MembersCase { use MembersNotes; }
(new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','--no-configuration']);
return (new ExampleCase('scenario'))->begin();
PHP
echo "<?php require_once '$fixtures/MembersCase.php'; uses(MembersCase::class, MembersNotes::class)->in(__DIR__);" > "$dest/Pest.php"
for name in Members MembersMistakes; do
    { sed '/^it(/,$d' baseline/tests/ParityTest.php; tail -n +2 "$fixtures/$name.php"; } > "$dest/${name}Test.php"
done
pest() {
    (cd baseline && "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/$1Test.php" --colors=never --no-coverage)
}
works=$(grep -c "^it(" "$fixtures/Members.php")
fails=$(grep -c "^it(" "$fixtures/MembersMistakes.php")
pest Members
if pest MembersMistakes > "$dest/log"; then echo "Expected Pest to reject the mistakes"; exit 1; fi
grep -Eq "Tests: +$fails failed" "$dest/log" || { cat "$dest/log"; exit 1; }
at=0
for name in Members MembersMistakes; do
    count=$works; [[ "$name" == Members ]] || count=$fails
    for engine in playwright direct; do
        LARAVEL_TEST_BROWSER_ENGINE=$engine php migration/migrate.php "$dest/${name}Test.php" "tests/${targets[$at]}.rs" > "$dest/log" 2>&1 ||
            { cat "$dest/log"; exit 1; }
        if [[ "$engine" == direct ]]; then grep -Fq "Browser engines: $count tests on the direct engine, 0 on Playwright" "$dest/log" || { cat "$dest/log"; exit 1; }; fi
        at=$((at + 1))
    done
done
cargo test --locked --no-run --test "${targets[0]}" --test "${targets[1]}" --test "${targets[2]}" --test "${targets[3]}"
cargo test --locked --test "${targets[0]}" --test "${targets[1]}"
if cargo test --locked --no-fail-fast --test "${targets[2]}" --test "${targets[3]}" > "$dest/log" 2>&1; then
    echo "Expected Rust to reject the mistakes"
    exit 1
fi
test "$(grep -c "^test result: FAILED. 0 passed; $fails failed" "$dest/log")" -eq 2 || { cat "$dest/log"; exit 1; }
# Each for its own reason, on both engines: PHP refuses four and the types of two, and one compares two values.
for reason in '8 at PHP binding [0-9]* (Error)' '4 at PHP binding [0-9]* (TypeError)' '2 pest_9_.* panicked'; do
    test "$(grep -c "${reason#* }" "$dest/log")" -eq "${reason%% *}" || { cat "$dest/log"; echo "expected $reason"; exit 1; }
done
# What isn't there, or is private to the parent, is a warning and a null, as in Pest.
for name in members secret; do
    grep -Fq "Undefined property: ExampleCase::\$$name" "$dest/log" || { cat "$dest/log"; echo "missing: $name"; exit 1; }
done
# The same without a browser.
cat > "$dest/plain.php" <<'PHP'
<?php
beforeEach(function () { $this->visits=1; });
test('calls and reads', function () {
    $this->actingAs($this->member);
    expect($this->visits)->toBe(2);
    expect($this->greeting())->toBe('Hello Ada the editor!');
    expect($this->jot('a'))->toBe(1);
    expect($this->notes)->toBe(['a']);
});
test('writes', function () {
    $this->visits++;
    $this->roles['x']='y';
    $visits=fn () => $this->visits;
    expect($visits())->toBe(2);
    expect($this->roles)->toBe(['editor','x'=>'y']);
});
test('is refused what is private to the parent', function () { expect($this->whisper())->toBe('of the parent'); });
test('is refused what does not exist', function () { expect($this->nothing())->toBeNull(); });
PHP
php migration/unit-batch.php "$dest/plain" "$dest/plain.php" > /dev/null
rustc --edition 2024 "$dest/plain/tests.rs" -o "$dest/plain/run"
if "$dest/plain/run" > "$dest/log" 2>&1; then echo "Expected two failures without a browser"; exit 1; fi
grep -q '2 passed; 2 failed' "$dest/log" || { cat "$dest/log"; exit 1; }
echo "Verified $works tests with members of their case and $fails mistakes in Pest and on both engines"
