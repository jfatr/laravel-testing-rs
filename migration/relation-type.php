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
    // Eloquent's own morphTo() is how a model makes one.
    if ($method->getDeclaringClass()->name === Illuminate\Database\Eloquent\Model::class) return '';
    if ($type !== null) return $type instanceof ReflectionNamedType && is_a($type->getName(), Relation::class, true) ? $type->getName() : '';
    if ($method->isStatic() || $method->getNumberOfRequiredParameters() || !$method->getFileName()) return '';
    if (preg_match('/@return\s+\\\\?(Illuminate\\\\Database\\\\Eloquent\\\\Relations\\\\\w+)/', (string) $method->getDocComment(), $documented)) return $documented[1];
    // Several models may have it from one class.
    static $codes = [];
    $code = $codes["$method->class::$method->name"] ??= withoutComments(implode('', array_slice((array) file($method->getFileName()), $method->getStartLine() - 1, $method->getEndLine() - $method->getStartLine() + 1)));
    // Its only statement: one with more may do another thing when it is called to be read.
    if (!preg_match('/^[^{]*\{\s*return\s+\$this\s*->\s*(hasOne|hasMany|hasOneThrough|hasManyThrough|belongsTo|belongsToMany|morphOne|morphMany|morphTo|morphToMany|morphedByMany)\s*\(/', $code, $made)) return '';
    $class = 'Illuminate\\Database\\Eloquent\\Relations\\'.($made[1] === 'morphedByMany' ? 'MorphToMany' : ucfirst($made[1]));
    return staysQuery($code, $class) ? $class : '';
}

/**
 * Whether each call after that of the relation gives the relation again: `->where(...)->latest()`, and not
 * `->where(...)->delete()`. Laravel's comments say it of its methods; any other one is a scope or a macro.
 */
function staysQuery(string $code, string $class): bool
{
    $depth = 0;
    $tokens = array_values(array_filter(PhpToken::tokenize('<?php '.substr($code, strpos($code, '{') + 1)), static fn (PhpToken $token) => !$token->is([T_WHITESPACE, T_OPEN_TAG])));
    foreach ($tokens as $at => $token) {
        if ($token->text === ';' && $depth === 0) return ($tokens[$at + 1] ?? null)?->text === '}';
        if (in_array($token->text, ['(', '[', '{'], true)) $depth++;
        elseif (in_array($token->text, [')', ']', '}'], true)) $depth--;
        // `return $this->hasMany`
        elseif ($depth === 0 && $at > 3) {
            if ($token->is(T_OBJECT_OPERATOR)) continue;
            if (!$token->is(T_STRING) || ($tokens[$at + 1] ?? null)?->text !== '(' || $token->text === 'restore') return false;
            foreach ([$class, Illuminate\Database\Eloquent\Builder::class, Illuminate\Database\Query\Builder::class] as $owner) {
                if (!method_exists($owner, $token->text)) continue;
                $said = (string) (new ReflectionMethod($owner, $token->text))->getDocComment();
                if (!preg_match('/@return\s+(?:\$this\b|static\b|\\\\?Illuminate\\\\Database\\\\Eloquent\\\\Relations\\\\)/', $said)) return false;
                break;
            }
        }
    }
    return false;
}

/** A piece of PHP with a space for each comment. */
function withoutComments(string $code): string
{
    return implode('', array_map(static fn (PhpToken $token) => $token->is([T_COMMENT, T_DOC_COMMENT]) ? ' ' : $token->text, array_slice(PhpToken::tokenize('<?php '.$code), 1)));
}
