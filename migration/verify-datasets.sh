#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
dataset('sizes', ['zero'=>[0],'a'=>-1,'ok'=>true,'items'=>[[1,2]]]);
test('rows', function ($n) { expect($n)->toBe($n); })->with('sizes');
test('plain', function ($n) { expect($n)->toBe($n); })->with([1,'yes',true,null,[[-1]],1]);
test('typed', function (array $ns, bool $flag, int $n, string $metadata) {
    expect($ns[0])->toBe($n)->and($flag)->toBeTrue();
})->with(['sample'=>[[-1],true,-1,'ignored']]);
PHP
php migration/unit.php "$dest/ExampleTest.php" "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
php -r '
$r=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
if ($r["standalone"]!==3 || count($r["cases"])!==11 ||
    !str_ends_with($r["cases"][4]["name"],"(1) #1\"") ||
    !str_ends_with($r["cases"][9]["name"],"(1) #2\"")) exit(1);
' "$dest/out/report.json"
cat > "$dest/BlockedTest.php" <<'PHP'
<?php
dataset('later', fn()=>[1,2]);
test('lazy',function($n){expect($n)->toBe(1);})->with('later');
test('invalid row',function(int $n){expect($n)->toBe(1);})->with([1,'x']);
PHP
status=0
php migration/unit.php "$dest/BlockedTest.php" "$dest/blocked" || status=$?
test "$status" = 2
test ! -f "$dest/blocked/tests.rs"
