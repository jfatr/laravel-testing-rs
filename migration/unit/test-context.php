<?php
declare(strict_types=1);

// Optional bootstrap for PHP application helpers that call test()->method().
// Load before Composer, only inside an isolated unit runner process.
if (function_exists('test')) {
    throw new LogicException('Load the unit context before registering a test framework');
} else {
    function test(): object
    {
        if (func_num_args() !== 0) throw new LogicException('Test registration is not supported');
        if (!function_exists('PestRustUnit\\context')) throw new LogicException('No active unit session');
        return \PestRustUnit\context();
    }
}
