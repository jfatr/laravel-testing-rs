<?php
namespace App;

use PHPUnit\Framework\Assert;

// Code of the application that makes assertions, as the testing helpers of a package do.
final class Rule
{
    public static function check(): void { Assert::fail('application denied the request'); }
    public static function same(mixed $expected, mixed $actual, string $message = ''): void { Assert::assertSame($expected, $actual, $message); }
    public static function skip(): void { Assert::markTestSkipped('the application has no such service'); }
    public static function incomplete(): void { Assert::markTestIncomplete('the application does not do this yet'); }
}
