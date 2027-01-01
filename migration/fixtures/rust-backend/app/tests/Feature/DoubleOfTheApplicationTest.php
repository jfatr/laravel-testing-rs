<?php

use App\Support\Teller;
use App\Support\Till;

// A class of the tests over one that only PHP has: what it writes itself runs, with what its parent only keeps.
final class CountingTill extends Till
{
    public array $seen = [];
    public function total(array $coins): int { $this->seen[] = $coins; return 7; }
    public function tell(): int { return count($this->seen); }
    public function both(array $coins): int { return parent::total($coins) + 1; }
}

final class NamedTeller extends Teller
{
    public function name(): string { return $this->name.'/'.$this->shift.'/'.$this->kind.'/'.self::DESK; }
}
final class OwnTeller extends Teller
{
    public function __construct(public string $who) { parent::__construct($who.'!', 2); }
    public function name(): string { return $this->name.$this->shift; }
}
final class QuietTeller extends Teller
{
    public function __construct() {}
    public function open(): string { return 'quiet'; }
}

it('a double of a class of the application', function () {
    $till = new CountingTill;
    expect($till->total([1, 2]))->toBe(7)->and($till->seen)->toBe([[1, 2]])->and($till->tell())->toBe(1)->and($till)->toBeInstanceOf(Till::class);
});

it('anonymous', function () {
    $till = new class extends Till { public int $calls = 0; public function total(array $coins): int { $this->calls++; return 1; } };
    expect($till->total([]))->toBe(1)->and($till->calls)->toBe(1);
});

it('bound', function () {
    app()->instance(Till::class, $till = new CountingTill);
    expect(app(Till::class)->total([3]))->toBe(7)->and($till->tell())->toBe(1);
});

it('given to another class of the tests', function () {
    $user = new class(new CountingTill) { public function __construct(private Till $till) {} public function run(): int { return $this->till->total([1]); } };
    expect($user->run())->toBe(7);
});

it('promoted and defaults', function () {
    expect((new NamedTeller('Ada'))->name())->toBe('Ada/1/clerk/front')
        ->and((new NamedTeller(name: 'Ada', shift: 3))->name())->toBe('Ada/3/clerk/front');
});

it('a constructor of its own', function () {
    $teller = new OwnTeller('Eve');
    expect($teller->name())->toBe('Eve!2')->and($teller->who)->toBe('Eve')->and($teller instanceof Teller)->toBeTrue()->and($teller instanceof Countable)->toBeFalse();
});

it('no constructor of the parent', function () {
    expect((new QuietTeller)->open())->toBe('quiet');
});

abstract class Tally
{
    public function __construct(protected int $n = 1) {}

    public function total(): int
    {
        return $this->n;
    }
}

it('calls the parent of a class without a name', function () {
    $tally = new class(4) extends Tally
    {
        public function total(): int
        {
            return parent::total() + 1;
        }
    };

    expect($tally->total())->toBe(5);
});
