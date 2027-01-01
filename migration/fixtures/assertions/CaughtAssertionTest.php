<?php
use App\Models\User;
use App\Rule;
use PHPUnit\Framework\AssertionFailedError;
use PHPUnit\Framework\ExpectationFailedException;

// Assertions that Rust makes in the other cases. Here the test, or the application, takes the one that fails.
it('takes ExpectationFailedException from expect()', function () { expect(1)->toBe(2); })->throws(ExpectationFailedException::class);
it('takes ExpectationFailedException from the application', function () { expect(fn () => Rule::same(1, 2, 'the row is wrong'))->toThrow(ExpectationFailedException::class, 'the row is wrong'); });
it('takes ExpectationFailedException from the rows', function () { $this->assertDatabaseCount('users', 7); })->throws(ExpectationFailedException::class);
it('takes ExpectationFailedException from a response', function () {
    $response = $this->get('/');
    expect(fn () => $response->assertStatus(418))->toThrow(ExpectationFailedException::class);
});
it('takes AssertionFailedError from expect()', function () { expect(1)->toBe(2); })->throws(AssertionFailedError::class);
it('takes AssertionFailedError from the rows', function () { $this->assertDatabaseHas('users', ['name' => 'nobody']); })->throws(AssertionFailedError::class);
it('takes AssertionFailedError after expectException', function () { $this->expectException(AssertionFailedError::class); expect(1)->toBe(2); });
it('takes AssertionFailedError in toThrow', function () { expect(function () { expect(1)->toBe(2); })->toThrow(AssertionFailedError::class); });
it('takes Exception in toThrow', function () { expect(function () { expect(1)->toBe(2); })->toThrow(Exception::class); });
it('takes the class of a data set in toThrow', function (string $class) { expect(function () { expect(1)->toBe(2); })->toThrow($class); })->with(['by name' => [AssertionFailedError::class]]);
it('takes a nested toThrow that fails', function () {
    expect(function () { expect(fn () => Rule::check())->toThrow(DomainException::class); })->toThrow(AssertionFailedError::class);
});
it('takes another failure where one class is not expected', function () { expect(function () { expect(1)->toBe(2); })->not->toThrow(DomainException::class); });
it('fails: the failure that is not expected', function () { expect(function () { expect(1)->toBe(2); })->not->toThrow(Exception::class); });
it('fails: another exception in toThrow', function () { expect(function () { expect(1)->toBe(2); })->toThrow(DomainException::class); });
it('goes on when the application takes a failure', function () { expect(Rule::attempt(function () { expect(1)->toBe(2); }))->toBe(ExpectationFailedException::class); });
it('goes on when an object takes a failure', function () {
    $rule = new Rule;
    $step = function () { $this->assertDatabaseCount('users', 7); };
    expect($rule->caught($step))->toBe(ExpectationFailedException::class);
});
it('goes on when rescue() takes a failure', function () { expect(rescue(function () { expect(1)->toBe(2); }, 'rescued', false))->toBe('rescued'); });
it('fails: the application takes another exception', function () { Rule::denied(function () { expect(1)->toBe(2); }); });
it('fails: the application throws a failure again', function () { Rule::undone(function () { expect(1)->toBe(2); }); });
it('fails: the application takes no failure', function () { Rule::run(function () { expect(1)->toBe(2); }); });
it('checks in a closure of the application', function () {
    User::factory()->create();
    Rule::run(function () { expect(User::count())->toBe(1); });
    Rule::undone(function () { expect(User::count())->toBe(1); });
    expect(Rule::$undone)->toBeFalse();
    expect(Rule::denied(fn () => throw new DomainException))->toBeTrue();
});
