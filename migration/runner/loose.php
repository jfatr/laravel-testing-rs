<?php

namespace PestRustUnit;

// Without strict_types, as a test file that does not declare them: PHP gives a string parameter the text of
// a date, for example.
function looseCall(\Closure $method, array $arguments): mixed
{
    return $method(...$arguments);
}
