<?php
use App\Rule;
use PHPUnit\Framework\AssertionFailedError;
use PHPUnit\Framework\SkippedWithMessageException;

// PHPUnit doesn't take its own exceptions for the one that a test expects, unless the test names one of them.
it('fails: a failed assertion is no Exception', function () { $this->assertSame(1, 2); throw new Exception('never'); })->throws(Exception::class);
it('fails: a failed assertion is no Throwable', function () { Rule::check(); })->throws(Throwable::class);
it('fails: a failed assertion is no RuntimeException', function () { Rule::check(); })->throws(RuntimeException::class);
it('fails: a failed assertion has the expected text', function () { Rule::check(); })->throws(Exception::class, 'application denied');
it('fails: a failed assertion after expectException', function () { $this->expectException(Exception::class); Rule::same(1, 2, 'the row is wrong'); });
it('fails: a failed assertion after expectExceptionMessage', function () { $this->expectExceptionMessage('denied'); Rule::check(); });
it('fails: a failed assertion of a double', function () {
    $double = Mockery::mock(stdClass::class);
    $double->shouldReceive('go')->andReturnUsing(fn () => Rule::check());
    $double->go();
})->throws(Exception::class);
it('takes a failed assertion by its name', function () { Rule::check(); })->throws(AssertionFailedError::class, 'denied');
it('takes a failed assertion after expectException', function () { $this->expectException(AssertionFailedError::class); Rule::check(); });
it('takes an exception of the application', function () { throw new DomainException('no'); })->throws(Exception::class, 'no');
it('takes a failed assertion in toThrow', function () { expect(fn () => Rule::check())->toThrow(Exception::class, 'denied'); });
it('is skipped when Exception is expected', function () { Rule::skip(); })->throws(Exception::class);
it('is skipped when another exception is expected', function () { Rule::skip(); })->throws(DomainException::class);
it('is skipped after expectException', function () { $this->expectException(DomainException::class); Rule::skip(); });
it('takes a skip by the name of its parent', function () { Rule::skip(); })->throws(AssertionFailedError::class);
it('is incomplete when another exception is expected', function () { Rule::incomplete(); })->throws(DomainException::class);
it('fails: another class in toThrow', function () { expect(fn () => Rule::check())->toThrow(DomainException::class); });
it('fails: another message in toThrow', function () { expect(fn () => throw new DomainException('no such año'))->toThrow(DomainException::class, 'yes'); });
