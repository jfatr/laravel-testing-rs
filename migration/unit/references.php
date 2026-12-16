<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T};

trait UnitReferences
{
    /** Shared Rust cells in the current PHP function, indexed by local variable name. */
    private array $references = [];

    // Scan only this lexical scope. A nested closure owns its own locals.
    private function referenceNames($node): iterable
    {
        if (is_array($node)) {
            foreach ($node as $child) yield from $this->referenceNames($child);
        } elseif ($node instanceof E\Closure) {
            foreach ($node->uses as $use) {
                if ($use->byRef) yield $use->var->name;
            }
        } elseif ($node instanceof PhpParser\Node && !$node instanceof PhpParser\Node\FunctionLike && !$node instanceof T\Class_) {
            if ($node instanceof E\FuncCall && $node->name instanceof PhpParser\Node\Name &&
                isset($this->helpers[(string)$node->name])) {
                $fn = $this->helpers[(string)$node->name][0];
                foreach ($node->args as $i=>$arg) {
                    if (!$arg instanceof PhpParser\Node\Arg || !$arg->value instanceof E\Variable ||
                        !is_string($arg->value->name)) continue;
                    foreach ($fn->params as $j=>$param) {
                        if ($param->byRef && ($arg->name ? (string)$arg->name===$param->var->name : $i===$j))
                            yield $arg->value->name;
                    }
                }
            }
            if ($node instanceof T\TryCatch) yield from $this->tryWrites($node->stmts);
            // A write in a catch can outlive the Rust branch that handled
            // the exception. Keep the prior value on a successful call.
            if ($node instanceof T\Catch_) {
                foreach ($node->stmts as $stmt) {
                    if ($stmt instanceof T\Expression && $stmt->expr instanceof E\Assign &&
                        $stmt->expr->var instanceof E\Variable && is_string($stmt->expr->var->name) &&
                        $stmt->expr->var->name!==$node->var?->name) yield $stmt->expr->var->name;
                }
            }
            // Match output can be written inside a short-circuited Rust
            // expression and consumed after its block has gone out of scope.
            if ($node instanceof E\FuncCall && called($node,['preg_match','preg_match_all']) &&
                ($node->args[2]->value ?? null) instanceof E\Variable && is_string($node->args[2]->value->name)) {
                yield $node->args[2]->value->name;
            }
            foreach ($node->getSubNodeNames() as $key) yield from $this->referenceNames($node->$key);
        }
    }

    private function tryWrites(array $body): iterable
    {
        foreach ($body as $inner) {
            if ($inner instanceof T\Foreach_) yield from $this->tryWrites($inner->stmts);
            if (!$inner instanceof T\Expression || !$inner->expr instanceof E\Assign) continue;
            $target = $inner->expr->var;
            while ($target instanceof E\ArrayDimFetch) $target = $target->var;
            if ($target instanceof E\Variable && is_string($target->name)) yield $target->name;
        }
    }

    private function prepareReferences(array $body, array $inherited = []): void
    {
        $this->references = $inherited;
        foreach ($this->referenceNames($body) as $name) {
            if (isset($this->references[$name])) continue;
            $slot = '_shared_'.count($this->lines);
            $initial = 'Null';
            if (isset($this->variables[$name])) {
                $initial = $this->variables[$name].'.clone()';
                $this->variables[$name] = $slot;
            }
            // Allocation alone must not make an uninitialized local available.
            $this->lines[] = "let $slot = std::rc::Rc::new(std::cell::RefCell::new($initial));";
            $this->references[$name] = $slot;
        }
    }

    private function assignLocal(string $name, string $value): void
    {
        if (isset($this->references[$name])) {
            $slot = $this->references[$name];
            $this->lines[] = "$slot.replace($value);";
            $value = $slot;
        }
        $this->variables[$name] = $value;
    }

    private function localValue(string $name): string
    {
        $local = $this->variables[$name];
        if (($this->references[$name] ?? null) !== $local) return $local.'.clone()';
        // End the borrow before the next PHP call can re-enter a callback.
        $temp = '_snapshot_'.count($this->lines);
        $this->lines[] = "let $temp = $local.borrow().clone();";
        return $temp;
    }
}
