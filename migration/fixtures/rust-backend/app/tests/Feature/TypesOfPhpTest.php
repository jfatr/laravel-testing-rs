<?php

use App\Enums\Plan;

// No file of these tests declares strict types: PHP makes a value of the type of another, or throws.
function type_text(string $value): string { return $value; }
function type_int(int $value): int { return $value; }
function type_gives(mixed $value): string { return $value; }
function type_maybe(?float $value = null): ?float { return $value; }
function type_bool(bool $value): bool { return $value; }
function type_of_int(int $v): int { return $v; }
function type_of_float(float $v): float { return $v; }
function type_of_string(string $v): string { return $v; }
function type_of_bool(bool $v): bool { return $v; }
function type_of_gives_float(int $v): float { return $v; }
function type_of_gives_int(mixed $v): int { return $v; }
final class TypedKeeper { public $loose; public function __construct() {} public function keep(string $v): string { return $v; } public static function of(int $v): int { return $v; } }

it('a number for a text', fn () => expect(type_text(5))->toBe('5'));

it('a text for a number', fn () => expect(type_int('12'))->toBe(12));

it('a bool for a number', fn () => expect(type_int(true))->toBe(1));

it('what it gives', fn () => expect(type_gives(7))->toBe('7'));

it('a text that is no number', fn () => expect(fn () => type_int('abc'))->toThrow(TypeError::class));

it('a float', fn () => expect(type_maybe('1.5'))->toBe(1.5));

it('a bool', fn () => expect(type_bool(1))->toBeTrue()->and(type_bool(''))->toBeFalse());

it('texts for an integer', function () {
    expect(type_of_int(' 12'))->toBe(12)->and(type_of_int("\n12\t"))->toBe(12)->and(type_of_int('+5'))->toBe(5)->and(type_of_int('007'))->toBe(7)->and(type_of_int('1e3'))->toBe(1000)->and(type_of_int('5.'))->toBe(5)->and(type_of_int('-0'))->toBe(0)->and(type_of_int(3.0))->toBe(3)->and(type_of_int(false))->toBe(0);
});

it('texts that are none', function (string $text) {
    expect(fn () => type_of_int($text))->toThrow(TypeError::class)->and(fn () => type_of_float($text))->toThrow(TypeError::class);
})->with(['12abc', 'abc', '', '0x1A', '- 5', '+', '.', '1_000', 'inf', 'nan']);

it('out of range', fn () => expect(fn () => type_of_int('9223372036854775808'))->toThrow(TypeError::class)->and(type_of_float('9223372036854775808'))->toBe(9223372036854775808.0));

it('texts', fn () => expect(type_of_string(1e15))->toBe('1.0E+15')->and(type_of_string(-0.0))->toBe('-0')->and(type_of_string(true))->toBe('1')->and(type_of_string(false))->toBe('')->and(type_of_string(0.1 + 0.2))->toBe('0.3'));

it('bools', fn () => expect(type_of_bool('0'))->toBeFalse()->and(type_of_bool('0.0'))->toBeTrue()->and(type_of_bool(0.0))->toBeFalse());

it('what it gives of another number', fn () => expect(type_of_gives_float(3))->toBe(3.0)->and(type_of_gives_int('8'))->toBe(8)->and(fn () => type_of_gives_int('x'))->toThrow(TypeError::class));

it('methods', fn () => expect((new TypedKeeper)->keep(5))->toBe('5')->and(TypedKeeper::of('6'))->toBe(6)->and(get_object_vars(new TypedKeeper))->toBe(['loose' => null]));

it('an array is no text', fn () => expect(fn () => type_of_string([]))->toThrow(TypeError::class));

it('keeps the cases in an array', function () {
    expect(collect(Plan::cases())->map(fn (Plan $plan) => $plan)->all())->toBe(Plan::cases())
        ->and(array_map(fn (Plan $plan) => $plan, [Plan::Free]))->toBe([Plan::Free])
        ->and(array_map(fn (Plan $plan) => $plan->value, [Plan::Free]))->toBe(['free'])
        ->and(array_filter(Plan::cases(), fn (Plan $plan) => $plan === Plan::Free))->toBe([Plan::Free]);
});
