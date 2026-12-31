#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
namespace App;
interface Reader { public function read(): int; }
class Item {
    public function __construct(public int $number) {}
    public function sameType(object $other): bool { return $this::class === $other::class; }
}
trait AddsOne { public function add(int $n): int { return $n+1; } }
PHP
cat > "$dest/good.php" <<'PHP'
<?php
declare(strict_types=1);
namespace Tests\Examples;
use App\{Item as Base, Reader, AddsOne};
const INCREMENT = 2;
function makeItem(int $n): Base {
    return new class(number: $n) extends Base implements Reader {
        use AddsOne;
        public function read(): int { return $this->add($this->number); }
    };
}
function nestedReader(array $items): Reader {
    return new class($items) implements Reader {
        public function __construct(private array $items) {}
        public function read(): int {
            static $index = 0;
            return $this->items[$index++];
        }
    };
}
function wrapped(array $items): array {
    $mutator = new class {
        use AddsOne;
        public function change(array &$input): void { $input[] = $this->add(4); }
    };
    $mutator->change($items);
    return $items;
}
test('trait method with local array reference',function(){
    $obj = new class {
        public string $flag_type = '';
        public int $calls = 0;
        public function __get($key) { $this->calls++; return $this; }
    };
    $field = 'flag';
    $obj->{$field.'_type'} = 'value';
    $obj->child->name;
    expect($obj->flag_type)->toBe('value')->and($obj->calls)->toBe(2);
    $factory = new class {
        public function make(array $items): Reader {
            try {
                return nestedReader($items);
            } catch (\RuntimeException $error) {
                throw $error;
            }
        }
    };
    $reader = $factory->make([7,9]);
    expect($reader->read())->toBe(7)->and($reader->read())->toBe(9);
    $original = [1];
    $noop = new class { public function validate(array &$data): void {} };
    $noop->validate($original);
    expect($original)->toBe([1]);
    expect(wrapped($original))->toBe([1,5])->and($original)->toBe([1]);
});
test('anonymous class identity',function () {
    $count = 0;
    $counter = new class($count) {
        public function __construct(public int &$count) {}
        public function bump(): void { $this->count++; }
    };
    $counter->bump();
    expect($count)->toBe(1);
    $count = 4;
    expect($counter->count)->toBe(4);
    $one = makeItem(4);
    $two = makeItem(8);
    expect($one->sameType($two))->toBeTrue();
    expect($one->read())->toBe(5);
    expect($two->read())->toBe(9);
    $a = new class(1) extends Base {};
    $b = new class(1) extends Base {};
    expect($a->sameType($b))->toBeFalse();
});
test('typed callback and constants in a double',function () {
    $formatter = new class {
        public function format(\Closure $callback): string {
            return json_encode(array_map($callback,[INCREMENT]),JSON_THROW_ON_ERROR);
        }
    };
    expect($formatter->format(fn(int $value) => $value + 1))->toBe('[3]');
});
test('imported variable constructor',function () {
    $type = Base::class;
    $object = new $type(number: 7);
    expect($object->number)->toBe(7);
    expect('max:'.$object->number)->toBe('max:7');
    expect((-2).true.false.null.'end')->toBe('-21end');
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    if [[ -e "$dest/$1/strict.php" ]]; then php -l "$dest/$1/strict.php"; fi
    php -l "$dest/$1/bindings.php"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite good
"$dest/good/run"
sed "s/Base::class;/'stdClass';/" "$dest/good.php" > "$dest/bad.php"
compile_suite bad
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'Unlisted constructor' "$dest/log"
cat > "$dest/model-context.php" <<'PHP'
<?php
namespace Illuminate\Database\Eloquent;
abstract class Model {}
namespace App;
class ModelItem extends \Illuminate\Database\Eloquent\Model {}
PHP
cat > "$dest/model.php" <<'PHP'
<?php
use App\ModelItem;
test('constructs a fresh object of the same anonymous model class', function () {
    $type = new class extends ModelItem {
        public int $calls = 0;
        public function hit(): void { $this->calls++; }
    };
    $type->hit();
    $model = new $type;
    expect($model === $type)->toBeFalse();
    expect($model::class)->toBe($type::class);
    expect($model->calls)->toBe(0);
    expect($type->calls)->toBe(1);
});
PHP
compile_suite model
UNIT_REPORT_CHECKS=1 UNIT_BOOTSTRAP="$dest/model-context.php" "$dest/model/run" --nocapture 2> "$dest/log"
grep -q 'case_0: 4 checks' "$dest/log"
sed 's/new class extends ModelItem/new class/' "$dest/model.php" > "$dest/unlisted-object.php"
compile_suite unlisted-object
if UNIT_BOOTSTRAP="$dest/model-context.php" "$dest/unlisted-object/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'Unlisted constructor' "$dest/log"
cat > "$dest/review.php" <<'PHP'
<?php
test('nested assertions',function () {
    $a = new class { public function run() { expect(2)->toBe(1); } };
    expect($a)->not->toBeNull();
});
test('reference argument',function () {
    $a = new class { public function write(int &$value) { $value = 2; } };
    expect($a)->not->toBeNull();
});
test('source location',function () {
    $a = new class { public function path() { return __FILE__; } };
    expect($a)->not->toBeNull();
});
PHP
status=0
php migration/unit.php "$dest/review.php" "$dest/review" || status=$?
test "$status" = 2
test ! -f "$dest/review/tests.rs"
cat >> "$dest/context.php" <<'PHP'
enum Kind { case First; case Last; }
final class Pretender {
    public static function query(): int { return 7; }
}
PHP
cat > "$dest/arguments.php" <<'PHP'
<?php
declare(strict_types=1);
use App\{Item, Kind};
function entries(string $prefix = 'default', int ...$values): array {
    return [$prefix,$values];
}
test('helper rest arguments retain names and positions',function () {
    expect(entries())->toBe(['default',[]]);
    expect(entries('x',2,3,last:4))->toBe(['x',[2,3,'last'=>4]]);
    expect(entries(values:9))->toBe(['default',['values'=>9]]);
});
test('typed callback with named and unpacked arguments',function () {
    $read = fn(string $first, int ...$args): array => [$first,$args];
    expect($read('empty'))->toBe(['empty',[]]);
    $args = ['entry',3,5,'last'=>7];
    expect($read(...$args))->toBe(['entry',[3,5,'last'=>7]]);
    $item = new Item(...['number'=>8]);
    expect($item->number)->toBe(8);
});
test('object mutations preserve identity',function () {
    $state = (object)['history'=>[], 'count'=>0];
    $alias = $state;
    $name = 'label';
    $state->$name = 'original';
    $state->history['nested'][] = $state->$name;
    $state->count++;
    ++$state->count;
    $alias->count--;
    expect($alias->count)->toBe(1);
    expect($alias->history)->toBe(['nested'=>['original']]);
    expect($alias::class)->toBe(stdClass::class);
    $class = Kind::class;
    expect($class::cases())->toBe([Kind::First,Kind::Last]);
});
PHP
compile_suite arguments
"$dest/arguments/run"
cat > "$dest/invalid.php" <<'PHP'
<?php
declare(strict_types=1);
use App\Pretender;
function numbers(int ...$values): array { return $values; }
test('invalid helper element',function () { expect(numbers(1,'2'))->toHaveCount(2); });
test('invalid callback element',function () {
    $read = fn(int ...$args): array => $args;
    expect($read(1,'2'))->toHaveCount(2);
});
test('query requires a model',function () {
    $type = Pretender::class;
    expect($type::query())->toBe(7);
});
PHP
compile_suite invalid
if "$dest/invalid/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 3 failed' "$dest/log"
grep -q 'Invalid service class' "$dest/log"
grep -q 'TypeError' "$dest/log"
