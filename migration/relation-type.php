<?php
declare(strict_types=1);

use Illuminate\Database\Eloquent\Relations\Relation;

/**
 * The class of relation that a method of a model gives, or '' for a method that is no relation. One without a declared
 * type says it in its comment, or in what it returns: `return $this->belongsToMany(...)->withPivot(...);`.
 */
function relationType(ReflectionMethod $method): string
{
    $type = $method->getReturnType();
    if ($type !== null) return $type instanceof ReflectionNamedType && is_a($type->getName(), Relation::class, true) ? $type->getName() : '';
    if ($method->isStatic() || $method->getNumberOfRequiredParameters() || !$method->getFileName()) return '';
    if (preg_match('/@return\s+\\\\?(Illuminate\\\\Database\\\\Eloquent\\\\Relations\\\\\w+)/', (string) $method->getDocComment(), $documented)) return $documented[1];
    // Every model has the methods of Eloquent's own.
    static $codes = [];
    $code = $codes["$method->class::$method->name"] ??= implode('', array_slice((array) file($method->getFileName()), $method->getStartLine() - 1, $method->getEndLine() - $method->getStartLine() + 1));
    // Its only statement: one with more may do another thing when it is called to be read.
    if (!preg_match('/^[^{]*\{\s*return\s+\$this\s*->\s*(hasOne|hasMany|hasOneThrough|hasManyThrough|belongsTo|belongsToMany|morphOne|morphMany|morphTo|morphToMany|morphedByMany)\s*\(/', $code, $made)) return '';
    return 'Illuminate\\Database\\Eloquent\\Relations\\'.($made[1] === 'morphedByMany' ? 'MorphToMany' : ucfirst($made[1]));
}
