<?php
declare(strict_types=1);

// Laravel declares these helpers only when they do not exist yet. Eloquent calls them for every
// model it builds, and the traits of a declared class never change: remember them.
// Required before the application's autoloader.

if (!function_exists('class_uses_recursive')) {
    function class_uses_recursive($class): array
    {
        if (is_object($class)) $class = get_class($class);
        static $known = [];
        if (isset($known[$class])) return $known[$class];
        $results = [];
        foreach (array_reverse(class_parents($class) ?: []) + [$class => $class] as $type) {
            $results += trait_uses_recursive($type);
        }
        $results = array_unique($results);
        if (class_exists($class,false) || trait_exists($class,false)) $known[$class] = $results;
        return $results;
    }
}

if (!function_exists('trait_uses_recursive')) {
    function trait_uses_recursive($trait): array
    {
        if (is_object($trait)) $trait = get_class($trait);
        static $known = [];
        if (isset($known[$trait])) return $known[$trait];
        $traits = class_uses($trait) ?: [];
        foreach ($traits as $used) {
            $traits += trait_uses_recursive($used);
        }
        if (class_exists($trait,false) || trait_exists($trait,false)) $known[$trait] = $traits;
        return $traits;
    }
}
