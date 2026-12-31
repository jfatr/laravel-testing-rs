<?php

declare(strict_types=1);

/**
 * Whether a value has a name in it: in a text, a key, or the class of an object, however deep.
 *
 * It goes into each object once. print_r() writes an object again for each way that leads to it, and a listener that
 * holds a service provider leads to everything that the application has made: that text took 25 GB in a large project
 * that starts with no `memory_limit`. The container stays out: what it has made for others says nothing of the value.
 */
function reaches(mixed $value, string $name): bool
{
    $seen = new SplObjectStorage;
    $waiting = [[$value, 0]];
    while ($waiting) {
        [$one, $depth] = array_pop($waiting);
        if (is_string($one)) {
            if (str_contains($one, $name)) return true;
            continue;
        }
        if (is_object($one)) {
            if ($one instanceof Illuminate\Contracts\Container\Container || $seen->offsetExists($one)) continue;
            $seen->offsetSet($one);
            if (str_contains($one::class, $name)) return true;
            $function = $one instanceof Closure ? new ReflectionFunction($one) : null;
            $one = $function ? [$function->getClosureThis(), ...array_values($function->getStaticVariables())] : (array) $one;
            $depth = 0;
        }
        // An array may have a reference to itself.
        if (!is_array($one) || $depth > 50) continue;
        foreach ($one as $key => $item) {
            if (is_string($key) && str_contains($key, $name)) return true;
            if (is_string($item) || is_array($item) || is_object($item)) $waiting[] = [$item, $depth + 1];
        }
    }
    return false;
}
