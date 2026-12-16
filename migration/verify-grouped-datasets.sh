#!/usr/bin/env bash
# Discovery reads syntax only. Runtime must check the actual projected rows.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
mkdir "$dest/sources"
cat > "$dest/sources/Types.php" <<'PHP'
<?php
namespace App;
final class Labels {
    public const ITEM='blue';
    public const COLORS=[self::ITEM,'red'];
}
enum Access {
    case A;
    case B;
    case C;
    case D;
    private static function normalize(mixed $v): ?self {
        return match(true) { $v instanceof self => $v, default => null };
    }
    public static function extra(): array { return [self::B]; }
    public static function reserved(): array { return [self::A,...self::extra()]; }
    public static function internal(self $v): bool {
        return in_array(self::normalize($v),self::reserved(),true);
    }
}
PHP
cat > "$dest/boot.php" <<'PHP'
<?php
require __DIR__.'/sources/Types.php';
function __(string $key,array $vars): string {return $key.'-'.$vars['name'];}
return new stdClass;
PHP
cat > "$dest/ProjectionTest.php" <<'PHP'
<?php
use App\Access;
use App\Labels;
test('filter enum cases',function(Access $mode) {
    expect($mode)->toBe(Access::C);
})->with(fn(): array => array_values(array_filter(Access::cases(),
    fn(Access $mode): bool => !Access::internal($mode) && !in_array($mode,[Access::D],true))));
test('spread a public constant',function(string $color) {
    expect(in_array($color,['red','blue'],true))->toBeTrue();
})->with([...Labels::COLORS]);
test('nested captures',function(string $key,int $value,string $message) {
    expect($message)->toBe('label-'.strrev($key));
    expect($value===1 || $value===2)->toBeTrue();
})->with([
    ...collect(['ab'=>'ba','cd'=>'dc'])->flatMap(fn(string $label,string $key): array =>
        collect([1,2])->mapWithKeys(fn(int $value): array => ["{$key} {$value}"=>[
            $key,$value,fn(): string => __('label',['name'=>$label]),
        ]])->all())->all(),
]);
test('unset loop temporary',function(){
    $rows=['a'=>1,'b'=>2];
    foreach($rows as $name=>$value) {
        $temporary=$value*2;
        expect($temporary)->toBeGreaterThan(1);
        unset($temporary);
    }
});
PHP
export UNIT_BOOTSTRAP="$dest/boot.php"
php migration/unit.php "$dest/ProjectionTest.php" "$dest/out" --sources="$dest/sources" || { cat "$dest/out/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run" | tee "$dest/result"
grep -q '8 passed; 0 failed' "$dest/result"

cat > "$dest/queue.php" <<'PHP'
<?php
namespace Illuminate\Contracts\Queue;
interface ShouldQueue {}
namespace App\Jobs;
class Sample implements \Illuminate\Contracts\Queue\ShouldQueue {
    protected array $options=['old'=>true];
    public function options(): array { return $this->options; }
}
return new \stdClass;
PHP
cat > "$dest/QueueTest.php" <<'PHP'
<?php
use App\Jobs\Sample;
function restoredSample(string $payload): Sample {
    $job=unserialize($payload);
    assert($job instanceof Sample);
    return $job;
}
test('only locally serialized jobs may round trip',function() {
    $bytes=serialize(new Sample);
    $first=restoredSample($bytes);
    (function(): void {unset($this->options['old']);})->call($first);
    expect($first->options())->toBe([]);
    expect(restoredSample($bytes)->options())->toBe(['old'=>true]);
});
PHP
export UNIT_BOOTSTRAP="$dest/queue.php"
php migration/unit.php "$dest/QueueTest.php" "$dest/jobs" || { cat "$dest/jobs/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/jobs/tests.rs" -o "$dest/jobs/run"
"$dest/jobs/run"
