<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S, Name, Identifier};

// Only compare known scalar types. Null uses the unit value in emitted Rust.
function rustScalar($value): array
{
    if ($value instanceof S\String_) return ['string', quoteRs(lit($value))];
    if ($value instanceof S\Int_) return ['int', $value->value.'i64'];
    if ($value instanceof E\ConstFetch && $value->name instanceof Name && $value->name->isUnqualified()) {
        $name = strtolower((string) $value->name);
        if ($name === 'null') return ['null', '()'];
        if (in_array($name, ['true','false'], true)) return ['bool', $name];
    }
    throw new DomainException('line '.$value->getStartLine().' expected scalar');
}

function rustChecks($actual, array $chain, ?string $page): array
{
    $out = [];
    while (true) {
        if ($page !== null && $actual instanceof E\MethodCall && $actual->var instanceof E\Variable
            && $actual->var->name === $page && $actual->name instanceof Identifier &&
            in_array((string)$actual->name,['text','url'],true)) {
            $type = 'string';
            if ((string)$actual->name === 'url') {
                argsOf($actual,0);
                $left = 'page.url()';
            } else {
                [$selector] = argsOf($actual, 1);
                $left = 'page.text('.quoteRs(lit($selector)).').await';
            }
        } else {
            [$type,$left] = rustScalar($actual);
        }
        $call = array_shift($chain);
        $negated = $call instanceof E\PropertyFetch && (string)$call->name==='not';
        if ($negated) $call = array_shift($chain);
        must($call instanceof E\MethodCall, $actual, 'missing expectation');
        $method = (string) $call->name;
        $stringCheck = ['toContain'=>'contains','toStartWith'=>'starts_with','toEndWith'=>'ends_with'][$method] ?? null;
        if ($method === 'toBe') {
            [$want] = argsOf($call, 1);
            [$kind,$right] = rustScalar($want);
            must($kind === $type, $call, 'strict type mismatch');
        } elseif (in_array($method, ['toBeTrue','toBeFalse','toBeNull'], true)) {
            argsOf($call, 0);
            must($type === ($method === 'toBeNull' ? 'null' : 'bool'), $call, 'strict type mismatch');
            $right = ['toBeTrue'=>'true','toBeFalse'=>'false','toBeNull'=>'()'][$method];
        } elseif ($stringCheck!==null && $type==='string') {
            [$needle] = argsOf($call,1);
            $right = quoteRs(lit($needle));
        } else {
            throw new DomainException('line '.$call->getStartLine().' unsupported expectation '.$method);
        }
        $out[] = $stringCheck!==null
            ? 'assert!('.($negated?'!':'').$left.'.'.$stringCheck.'('.$right.'));'
            : ($negated?'assert_ne!':'assert_eq!')."($left, $right);";
        if (!$chain) return $out;
        $next = array_shift($chain);
        must($next instanceof E\MethodCall && (string)$next->name === 'and', $next, 'unsupported expectation chain');
        [$actual] = argsOf($next, 1);
    }
}
