<?php
namespace App;

use PHPUnit\Framework\Assert;

// Code of the application that makes assertions, as the testing helpers of a package do.
final class Rule
{
    public static bool $undone = false;

    public static function check(): void { Assert::fail('application denied the request'); }
    public static function same(mixed $expected, mixed $actual, string $message = ''): void { Assert::assertSame($expected, $actual, $message); }
    public static function skip(): void { Assert::markTestSkipped('the application has no such service'); }
    public static function incomplete(): void { Assert::markTestIncomplete('the application does not do this yet'); }
    public static function run(\Closure $step): mixed { return $step(); }
    public static function attempt(\Closure $step): string { return (new self)->caught($step); }
    public function caught(\Closure $step): string
    {
        try {
            $step();
        } catch (\Throwable $error) {
            return $error::class;
        }
        return 'nothing';
    }
    public static function undone(\Closure $step): mixed
    {
        self::$undone = false;
        try {
            return $step();
        } catch (\Throwable $error) {
            self::undo();
            throw $error;
        }
    }
    private static function undo(): void
    {
        try {
            self::$undone = true;
        } catch (\Throwable) {
            self::$undone = false;
        }
    }
    public static function denied(\Closure $step): bool
    {
        try {
            $step();
        } catch (\DomainException) {
            return true;
        }
        return false;
    }
}
