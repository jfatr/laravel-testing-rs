<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier, ArrayItem};

trait UnitJsonDatasets
{
    private array $jsonSources = [];

    // Registration reads only explicitly indexed JSON, never a provider's PHP.
    private function jsonTable(T\Function_|T\ClassMethod $fn,?string $directory=null,array $constants=[]): ?array
    {
        if ($fn->params || $fn->byRef || count($fn->stmts ?? [])!==3 ||
            !$fn->returnType instanceof Identifier || (string)$fn->returnType!=='array') return null;
        [$start,$guard,$end] = $fn->stmts;
        if (!$start instanceof T\Expression || !($assign=$start->expr) instanceof E\Assign ||
            !$assign->var instanceof E\Variable || !is_string($key=$assign->var->name) ||
            !($path=$assign->expr) instanceof E\BinaryOp\Concat || !called($path->left,['dirname']) ||
            !$guard instanceof T\If_ || $guard->else || $guard->elseifs || count($guard->stmts)!==1 ||
            !$guard->stmts[0] instanceof T\Expression || !$guard->stmts[0]->expr instanceof E\Throw_ ||
            !$guard->cond instanceof E\BooleanNot || !called($guard->cond->expr,['file_exists']) ||
            !$end instanceof T\Return_) return null;
        [$file] = argsOf($guard->cond->expr,1);
        [$dir,$depth] = argsOf($path->left,2);
        if (!$file instanceof E\Variable || $file->name!==$key ||
            !$depth instanceof S\Int_ || $depth->value<1 || $depth->value>8) return null;
        if ($dir instanceof S\String_ && $dir->getAttribute('sourceDirectory')) $directory = $dir->value;
        elseif (!$directory || !$dir instanceof S\MagicConst\Dir) return null;
        $tail = $path->right;
        if ($tail instanceof E\ClassConstFetch && $tail->class instanceof Name && (string)$tail->class==='self' &&
            $tail->name instanceof Identifier) $tail = $constants[(string)$tail->name] ?? null;
        if (!$tail instanceof S\String_ || !str_ends_with($tail->value,'.json')) return null;
        $target = realpath(dirname($directory,$depth->value).$tail->value);
        if (!$target || !isset($this->jsonSources[$target])) return null;
        $return = $end->expr;
        $field = null;
        if ($return instanceof E\ArrayDimFetch && $return->dim instanceof S\String_) {
            $field = $return->dim->value;
            $return = $return->var;
        }
        if (!called($return,['json_decode'])) return null;
        [$read,$assoc,$limit,$flags] = argsOf($return,4);
        if ($read instanceof E\Cast\String_) $read = $read->expr;
        if (!called($read,['file_get_contents']) || !$assoc instanceof E\ConstFetch || (string)$assoc->name!=='true' ||
            !$limit instanceof S\Int_ || $limit->value!==512 ||
            !$flags instanceof E\ConstFetch || (string)$flags->name!=='JSON_THROW_ON_ERROR') return null;
        [$arg] = argsOf($read,1);
        if (!$arg instanceof E\Variable || $arg->name!==$key) return null;
        [$hash,$table] = $this->jsonSources[$target];
        $this->sourceHashes['json:'.basename($target)] = $hash;
        return $field===null ? $table : (is_array($table[$field] ?? null) ? $table[$field] : null);
    }

    private array $jsonProviders = [];

    // A named projection over a JSON list, partitioned by a negative
    // numeric field in any of its child records.
    private function partitionRows(E $expr): ?E\Array_
    {
        if (!$this->jsonSources || !$expr instanceof E\FuncCall || !$expr->name instanceof Name ||
            !$expr->name->isUnqualified() || count($expr->args)!==1 ||
            !($filter=$expr->args[0]->value ?? null) instanceof E\ArrowFunction) return null;
        [$helper,$imports] = $this->helpers[(string)$expr->name] ?? [null,null];
        if (!$helper instanceof T\Function_ || $imports!==null || count($helper->params)!==1 ||
            $helper->params[0]->byRef || $helper->params[0]->variadic || count($helper->stmts)!==1 ||
            !$helper->stmts[0] instanceof T\Return_ || !$helper->stmts[0]->expr) return null;
        $negative = $filter->expr instanceof E\BooleanNot;
        $check = $negative ? $filter->expr->expr : $filter->expr;
        if (!$check instanceof E\StaticCall || !$check->class instanceof Name ||
            !$check->name instanceof Identifier || count($filter->params)!==1) return null;
        $name = ltrim($this->name($check->class,true),'\\');
        if (!isset($this->jsonProviders[$name])) return null;
        [$node,$directory,$hash] = $this->jsonProviders[$name];
        $pp = new PhpParser\PrettyPrinter\Standard;
        $key = $filter->params[0]->var->name;
        $signature = 'fn(array $'.$key.'): bool => '.($negative?'!':'').$check->class.'::'.$check->name.'($'.$key.')';
        $compact = static fn(string $text)=>str_replace(' ','',$text);
        if ($compact($pp->prettyPrintExpr($filter))!==$compact($signature)) return null;
        $body = $pp->prettyPrintExpr($helper->stmts[0]->expr);
        $prefix = 'collect('.$check->class.'::all())->filter($'.$helper->params[0]->var->name.')->mapWithKeys(';
        if (!str_starts_with($body,$prefix)) return null;
        $map = substr($body,strlen($prefix));
        $projection = <<<'PATTERN'
~^fn\(array \$(\w+)\): array => \[\$\1\['(\w+)'\] => \[\$\1\]\]\)->all\(\)$~D
PATTERN;
        if (!preg_match($projection,$map,$m)) return null;
        $label = $m[2];
        $method = $node->getMethod((string)$check->name);
        $loader = $node->getMethod('all');
        if (!$loader || !$loader->isPublic() || !$loader->isStatic() || !$method || !$method->isStatic() ||
            !$method->isPublic() || count($method->params)!==1 || $method->params[0]->byRef ||
            count($method->stmts ?? [])!==1 || !$method->stmts[0] instanceof T\Return_ || !$method->stmts[0]->expr) return null;
        $predicate = $pp->prettyPrintExpr($method->stmts[0]->expr);
        $contains = <<<'PATTERN'
~^collect\(\$(\w+)\['(\w+)'\]\)->contains\(fn\(array \$(\w+)\): bool => \$\3\['(\w+)'\] < 0\)$~D
PATTERN;
        if (!preg_match($contains,$predicate,$m) || $m[1]!==$method->params[0]->var->name) return null;
        [,,$children,,$number] = $m;
        $constants = [];
        foreach ($node->getConstants() as $decl) foreach ($decl->consts as $c) $constants[(string)$c->name]=$c->value;
        $rows = $this->jsonTable($loader,$directory,$constants);
        if (!$rows || !array_is_list($rows)) return null;
        $items = [];
        foreach ($rows as $record) {
            must(is_array($record) && is_array($record[$children] ?? null) && is_string($record[$label] ?? null),
                $expr,'JSON partition record');
            $found = false;
            foreach ($record[$children] as $line) {
                must(is_numeric($line[$number] ?? null),$expr,'JSON partition number');
                if ($line[$number]<0) $found = true;
            }
            if ($found!==$negative) $items[] = new ArrayItem(PhpParser\BuilderHelpers::normalizeValue([$record]),new S\String_($record[$label]));
        }
        $this->sourceHashes[$name] = $hash;
        return new E\Array_($items,$expr->getAttributes());
    }

    private function jsonRows(E $expr): ?E\Array_
    {
        if (!called($expr,['array_combine']) || count($expr->args)!==2) return null;
        [$keys,$map] = argsOf($expr,2);
        if (!called($keys,['array_column']) || !called($map,['array_map'])) return null;
        [$list,$label] = argsOf($keys,2);
        [$fn,$values] = argsOf($map,2);
        if (!$list instanceof E\ArrayDimFetch || !$list->dim instanceof S\String_ || !$label instanceof S\String_ ||
            !$list->var instanceof E\FuncCall || $list->var->args || !$list->var->name instanceof Name ||
            !$list->var->name->isUnqualified()) return null;
        $pp = new PhpParser\PrettyPrinter\Standard;
        if ($pp->prettyPrintExpr($list)!==$pp->prettyPrintExpr($values)) return null;
        [$helper,$imports] = $this->helpers[(string)$list->var->name] ?? [null,null];
        if (!$helper instanceof T\Function_ || $imports!==null || !($data=$this->jsonTable($helper))) return null;
        $rows = $data[$list->dim->value] ?? null;
        must(is_array($rows) && array_is_list($rows),$expr,'JSON dataset list');
        $items = [];
        foreach ($rows as $record) {
            must(is_array($record) && is_string($key=$record[$label->value] ?? null),$expr,'JSON dataset key');
            $row = $this->projectRow($fn,[PhpParser\BuilderHelpers::normalizeValue($record)]);
            $items[] = new ArrayItem($row,new S\String_($key));
        }
        return new E\Array_($items,$expr->getAttributes());
    }
}
