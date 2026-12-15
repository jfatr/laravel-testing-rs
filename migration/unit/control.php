<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Identifier};

trait UnitControl
{
    // Build an expression block so PHP calls in unselected arms never run.
    private function block($expr): string
    {
        $offset = count($this->lines);
        $value = $this->value($expr);
        $body = array_splice($this->lines,$offset);
        return "{\n".implode("\n",$body)."\n".$value."\n}";
    }

    private function selection(E\Match_ $expr): string
    {
        $var = '_subject_'.count($this->lines);
        $subject = $this->value($expr->cond);
        $this->lines[] = "let $var = $subject;";
        $arms = [];
        $fallback = null;
        foreach ($expr->arms as $arm) {
            if ($arm->conds === null) {
                must($fallback === null,$arm,'multiple defaults');
                $fallback = $arm->body;
                continue;
            }
            $tests = [];
            foreach ($arm->conds as $cond) $tests[] = $var.' == '.$this->block($cond);
            $arms[] = 'if '.implode(' || ',$tests).' '.$this->block($arm->body);
        }
        must($arms && $fallback,$expr,'match requires a default');
        $arms[] = $this->block($fallback);
        $name = '_match_'.count($this->lines);
        $this->lines[] = "let $name = ".implode(' else ',$arms).';';
        return $name;
    }

    private function branch(T\If_ $stmt): void
    {
        $saved = $this->variables;
        $checks = $this->checks;
        foreach ([$stmt,...$stmt->elseifs] as $i=>$branch) {
            $cond = $this->block($branch->cond);
            $this->lines[] = ($i ? 'else ' : '').'if ('.$cond.').truthy() {';
            foreach ($branch->stmts as $inner) $this->statement($inner);
            $this->lines[] = '}';
            $this->variables = $saved;
        }
        if ($stmt->else) {
            $this->lines[] = 'else {';
            foreach ($stmt->else->stmts as $inner) $this->statement($inner);
            $this->lines[] = '}';
            $this->variables = $saved;
        }
        // Do not guess which value survives a branch or count conditional checks as unconditional.
        $finder = new PhpParser\NodeFinder;
        foreach ($finder->findInstanceOf([$stmt],E\Assign::class) as $assign) {
            if ($assign->var instanceof E\Variable && is_string($assign->var->name)) unset($this->variables[$assign->var->name]);
        }
        must($this->checks===$checks,$stmt,'conditional assertions');
    }

    private function callback(E\ArrowFunction|E\Closure $callback): string
    {
        must(!$callback->byRef && !$callback->attrGroups,$callback,'callback signature');
        $outer = $this->variables;
        $captures = [];
        if ($callback instanceof E\Closure) {
            foreach ($callback->uses as $use) {
                must(!$use->byRef && isset($outer[$use->var->name]),$use,'reference or unavailable capture');
                $captures[$use->var->name] = $outer[$use->var->name];
            }
        } else {
            $captures = $outer;
        }
        $parameters = $arguments = [];
        $this->variables = [];
        $name = '_callback_'.count($this->lines);
        $this->lines[] = "let $name = {";
        foreach ($captures as $var=>$id) {
            $local = '_capture_'.count($this->lines);
            $this->lines[] = "let $local = $id.clone();";
            $this->variables[$var] = $local;
        }
        $this->lines[] = 'app.register(move |app, _args| {';
        $this->lines[] = 'let _ = &app;';
        foreach ($callback->params as $i=>$param) {
            must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'callback parameter');
            $default = '';
            if ($param->default) {
                $node = $param->default;
                must(($node instanceof E\Array_ && !$node->items) ||
                    $node instanceof PhpParser\Node\Scalar\String_ || $node instanceof PhpParser\Node\Scalar\Int_ ||
                    ($node instanceof E\ConstFetch && in_array(strtolower((string)$node->name),['true','false','null'],true)),
                    $node,'dynamic callback default');
                $default = ' = '.(new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($node);
            }
            $arg = '$'.$param->var->name;
            must($arg !== '$args',$param,'reserved callback parameter');
            $parameters[] = $arg.$default;
            $arguments[] = $arg;
            $value = $this->checkedType($param->type,'_args.get('.$i.').ok_or("missing callback argument")?.clone()');
            $local = '_arg_'.count($this->lines);
            $this->lines[] = "let $local = $value;";
            $this->variables[$param->var->name] = $local;
        }
        $checks = $this->checks;
        if ($callback instanceof E\Closure) {
            $stmts = $callback->stmts;
            $last = end($stmts);
            $expr = $last instanceof T\Return_ ? array_pop($stmts)->expr : null;
            foreach ($stmts as $stmt) $this->statement($stmt);
        } else {
            $expr = $callback->expr;
        }
        $value = $expr ? $this->value($expr) : 'Null';
        if ($callback->returnType instanceof Identifier && (string)$callback->returnType==='void') {
            must(!$expr,$callback,'void callback with value');
        } else $value = $this->checkedType($callback->returnType,$value);
        must($checks===$this->checks,$callback,'callback assertions');
        $this->lines[] = "Ok($value) }) };";
        $this->variables = $outer;
        // A PHP signature preserves named arguments and fills omitted defaults.
        $wrapper = 'static fn('.implode(',',$parameters).') => $args[0]('.implode(',',$arguments).')';
        return $this->invoke($wrapper,[$name]);
    }
}
