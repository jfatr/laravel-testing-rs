<?php

use App\Enums\Mood;
use App\Enums\Plan;
use App\Models\User;
use App\Support\Till;
use Illuminate\Support\MessageBag;

final class ShownThing
{
    public string $open = 'a';
    protected int $half = 2;
    private array $shut = ['x' => 1];
    public ?string $nothing = null;
    public int $unset;

    public function __construct(public readonly string $name = 'n', private ?Plan $plan = null) {}

    public function grow(): static { $this->half++; return $this; }
    private function hidden(): int { return $this->half; }
    public static function make(): self { return new self('made'); }
    public function inner(): array { return get_object_vars($this); }
}

abstract class ShownBase { protected string $under = 'u'; public int $seen = 1; private int $mine = 9; public function all(): array { return get_object_vars($this); } }
final class ShownChild extends ShownBase { private string $own = 'o'; public $free; }

it('reads an enum', function () {
    $enum = new ReflectionEnum(Plan::class);
    expect($enum->getName())->toBe(Plan::class)
        ->and($enum->getShortName())->toBe('Plan')
        ->and($enum->isBacked())->toBeTrue()
        ->and((string) $enum->getBackingType())->toBe('string')
        ->and($enum->getBackingType()->getName())->toBe('string')
        ->and($enum->isEnum())->toBeTrue()
        ->and($enum->hasCase('Free'))->toBeTrue()
        ->and($enum->hasCase('Nope'))->toBeFalse()
        ->and($enum->getCase('Free')->getValue())->toBe(Plan::Free);
});

it('reads the cases', function () {
    $enum = new ReflectionEnum(Plan::class);
    expect(count($enum->getCases()))->toBe(count(Plan::cases()));
    foreach ($enum->getCases() as $case) {
        expect($case->getValue())->toBeInstanceOf(Plan::class)->and($case->getBackingValue())->toBeString()->and($case->getName())->toBe($case->getValue()->name);
    }
    expect(array_map(fn ($case) => $case->getBackingValue(), $enum->getCases()))->toBe(array_column(Plan::cases(), 'value'));
});

it('an enum by its own variable', function () {
    foreach ([Plan::class, Mood::class] as $class) {
        $enum = new \ReflectionEnum($class);
        expect($enum->isBacked())->toBeTrue()->and(enum_exists($class))->toBeTrue();
    }
});

it('sets a property', function () {
    $thing = new ShownThing;
    $property = new ReflectionProperty(ShownThing::class, 'half');
    $property->setAccessible(true);
    $property->setValue($thing, 7);
    expect($property->getValue($thing))->toBe(7)->and($property->getName())->toBe('half');
});

it('sets a property of the object', function () {
    $thing = new ShownThing;
    $property = new ReflectionProperty($thing, 'half');
    $property->setValue($thing, 7);
    expect($property->getValue($thing))->toBe(7);
});

it('by the class', function () {
    $thing = new ShownThing;
    $class = new ReflectionClass($thing);
    $class->getProperty('half')->setValue($thing, 4);
    expect($class->getProperty('half')->getValue($thing))->toBe(4)->and($class->hasProperty('half'))->toBeTrue()->and($class->getShortName())->toBe('ShownThing');
});

it('by the name of the class', function () {
    $thing = new ShownThing;
    $property = (new ReflectionClass(ShownThing::class))->getProperty('shut');
    $property->setValue($thing, ['y' => 2]);
    expect($property->getValue($thing))->toBe(['y' => 2]);
});

it('vars of an object from outside', function () {
    expect(get_object_vars(new ShownThing))->toBe(['open' => 'a', 'nothing' => null, 'name' => 'n']);
});

it('vars of an object from inside', function () {
    expect((new ShownThing)->inner())->toBe(['open' => 'a', 'half' => 2, 'shut' => ['x' => 1], 'nothing' => null, 'name' => 'n', 'plan' => null]);
});

it('vars of a child from its parent', function () {
    expect((new ShownChild)->all())->toBe(['under' => 'u', 'seen' => 1, 'mine' => 9, 'free' => null])
        ->and(get_object_vars(new ShownChild))->toBe(['seen' => 1, 'free' => null]);
});

it('vars of an anonymous class', function () {
    $it = new class { public int $a = 1; protected int $b = 2; public function all(): array { return get_object_vars($this); } };
    expect(get_object_vars($it))->toBe(['a' => 1])->and($it->all())->toBe(['a' => 1, 'b' => 2]);
});

it('method_exists of the tests', function () {
    expect(method_exists(ShownThing::class, 'grow'))->toBeTrue()->and(method_exists(new ShownThing, 'HIDDEN'))->toBeTrue()->and(method_exists(ShownThing::class, 'nope'))->toBeFalse();
});

it('method_exists of the application', function () {
    expect(method_exists(Till::class, 'total'))->toBeTrue()->and(method_exists(Till::class, 'nope'))->toBeFalse();
});

it('method_exists of an enum and a model', function () {
    expect(method_exists(Plan::class, 'cases'))->toBeTrue()->and(method_exists(Plan::Free, 'nope'))->toBeFalse()->and(method_exists(User::class, 'save'))->toBeTrue();
});

it('is an enum', function () {
    $value = Plan::Free;
    expect($value instanceof UnitEnum)->toBeTrue()->and($value instanceof BackedEnum)->toBeTrue()->and($value)->toBeInstanceOf(UnitEnum::class);
});

it('each case is one', function () {
    foreach (Plan::cases() as $case) {
        expect($case instanceof UnitEnum)->toBeTrue()->and($case instanceof BackedEnum ? $case->value : $case->name)->toBeString();
    }
});

it('is an interface', function () {
    $thing = new class implements Countable { public function count(): int { return 1; } };
    expect($thing instanceof Countable)->toBeTrue()->and($thing instanceof UnitEnum)->toBeFalse()->and('text' instanceof UnitEnum)->toBeFalse();
    $plain = fn ($value) => $value instanceof UnitEnum ? 'case' : 'other';
    expect($plain(Plan::Free))->toBe('case')->and($plain('text'))->toBe('other')->and($plain(3))->toBe('other');
});

it('a message bag', function () {
    $bag = new MessageBag;
    $bag->add('name', 'The name is missing.')->add('name', 'Again.');
    $bag->add('name', 'Again.');
    expect($bag->get('name'))->toBe(['The name is missing.', 'Again.'])->and($bag->has('name'))->toBeTrue()->and($bag->first('name'))->toBe('The name is missing.')->and($bag->count())->toBe(2)->and($bag->all())->toHaveCount(2)->and($bag->isEmpty())->toBeFalse()->and($bag->toArray())->toBe(['name' => ['The name is missing.', 'Again.']]);
});
