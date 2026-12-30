<?php
declare(strict_types=1);

use Illuminate\Database\Eloquent\Model;
use PhpParser\Node;
use PhpParser\Node\{Expr as E, Scalar as S, Stmt as T};

// Which other columns of its row the set() of a cast reads, or the model's own setAttribute(). They can only come from
// $attributes and $model, or from $this in a model: those are followed, and nothing else that has a column's name is a read.
trait Reads
{
    private array $asked = [];

    private array $ordinary = [];    // class => column => whether the model's own setAttribute() does nothing of its own to it

    // The columns that setting this one reads, [] when nothing of the application is asked for it.
    private function reading(array $m, string $name): ?array
    {
        $own = !self::laravels($m['class'], 'setAttribute'); $field = $m['fields'][$name];
        $apart = $this->mutates($m, $name) || str_starts_with($field['type'], 'Encrypted') || $field['enum'];
        $class = explode(':', (string)($m['model']->getCasts()[$name] ?? ''))[0];
        $cast = !$apart && ucfirst($class)===$class && class_exists($class);
        if (!$cast && !$own) return [];
        $reads = $this->siblings($m, $name, $cast, $own);
        // Its own setAttribute() is for other columns: this one is stored as any would be.
        if ($reads===null && !$cast && ($this->ordinary[$m['class']][$name] ??= !$this->rewrites($m, $name) && array_all(self::samples($field), fn($value): bool => $this->alone($m, $name, $value)))) return [];
        return $reads;
    }

    // The columns, or null when it gives the row to something that is not followed, and may read any.
    private function siblings(array $m, string $name, bool $cast, bool $own): ?array
    {
        if (array_key_exists($name, $this->asked[$m['class']] ?? [])) return $this->asked[$m['class']][$name];
        $found = [];
        try {
            if ($cast) $found = $this->follow($m, $name, (new ReflectionMethod(Model::class, 'resolveCasterClass'))->invoke($m['model'], $name), 'set', ['row','key',null,'columns']);
            if ($own) $found += $this->follow($m, $name, $m['model'], 'setAttribute', ['key']);
        } catch (Throwable) { $found = null; }
        return $this->asked[$m['class']][$name] = $found===null ? null : array_values(array_diff(array_keys($found), [$name]));
    }

    // Follows a method of $on that is given the row in some of its parameters. Throws at a use that it does not know.
    private function follow(array $m, string $name, object $on, string $method, array $given, ?string $from = null, array &$seen = []): array
    {
        $made = new ReflectionMethod($from ?? $on, $method);
        if (str_contains(str_replace('\\', '/', (string)$made->getFileName()), 'laravel/framework/')) return [];
        $class = $made->getDeclaringClass()->name;
        if (isset($seen[$mark="$class::$method ".json_encode($given)])) return [];
        $seen[$mark] = true;
        $finder = new PhpParser\NodeFinder;
        $node = $finder->findFirst($this->tree((string)$made->getFileName()), static fn(Node $one): bool => $one instanceof T\ClassMethod && (string)$one->name===$made->name && $one->getStartLine()<=$made->getStartLine() && $one->getEndLine()===$made->getEndLine())
            ?? throw new NoRust("$method() is not found");
        $found = [];
        $read = static function (string $column) use (&$found, $m): void { if (isset($m['fields'][$column])) $found[$column] = true; };
        // An accessor of that column, or its cast, is given the row too.
        $shown = fn(string $column): bool => isset($m['fields'][$column]) && $column!==$name && ($m['model']->hasGetMutator($column) || $m['model']->hasAttributeGetMutator($column) || ucfirst($cast=explode(':', (string)($m['model']->getCasts()[$column] ?? ''))[0])===$cast && class_exists($cast) && !str_starts_with($cast, 'Illuminate\\') && !$m['fields'][$column]['enum']);
        // A package knows the columns of the application only by what it is told: Cast:kind. What it gives to others may read those.
        $told = $this->own((string)$made->getFileName()) ? null : array_slice(preg_split('/[:,]/', (string)($m['model']->getCasts()[$name] ?? '')), 1);
        $doubt = static function (string $why) use ($told, $read): void { if ($told===null) throw new NoRust($why); foreach ($told as $column) $read($column); };
        $holds = $on instanceof Model ? ['this'=>'row'] : [];
        foreach ($node->params as $at=>$param) if ($role=$given[$param->var->name] ?? $given[$at] ?? null) {
            if ($param->variadic) throw new NoRust('a row among others');
            $holds[$param->var->name] = $role;
        }
        // What gives the row or its columns.
        $source = static function (?Node $x) use (&$holds): ?string {
            while ($x instanceof E\Assign) $x = $x->expr;
            $role = $x instanceof E\Variable && is_string($x->name) ? $holds[$x->name] ?? null : null;
            if ($role) return $role==='key' ? null : $role;
            $row = $x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier && (string)$x->name==='attributes' || $x instanceof E\MethodCall && $x->name instanceof Node\Identifier && (string)$x->name==='getAttributes';
            return $row && $x->var instanceof E\Variable && is_string($x->var->name) && ($holds[$x->var->name] ?? null)==='row' ? 'columns' : null;
        };
        do {
            $before = count($holds);
            foreach ($finder->findInstanceOf($node->stmts ?? [], E\Assign::class) as $set) if ($set->var instanceof E\Variable && is_string($set->var->name) && !isset($holds[$set->var->name])) {
                $role = $source($set->expr) ?? ($set->expr instanceof E\Variable && is_string($set->expr->name) ? $holds[$set->expr->name] ?? null : null);
                if ($role) $holds[$set->var->name] = $role;
            }
        } while (count($holds)>$before);
        // The name of the column takes another value: it says nothing any more.
        foreach ($finder->findInstanceOf($node->stmts ?? [], E\Assign::class) as $set) if ($set->var instanceof E\Variable && is_string($set->var->name) && ($holds[$set->var->name] ?? null)==='key' && !($set->expr instanceof E\Variable && ($holds[$set->expr->name] ?? null)==='key')) unset($holds[$set->var->name]);
        $text = static function (?Node $x) use (&$text, &$holds, $on, $class, $name): string {
            $found = match (true) {
                $x instanceof S\String_=>$x->value,
                $x instanceof E\Variable && is_string($x->name) && ($holds[$x->name] ?? null)==='key'=>$name,
                $x instanceof E\BinaryOp\Concat=>$text($x->left).$text($x->right),
                $x instanceof S\InterpolatedString=>implode('', array_map(static fn($part)=>$part instanceof Node\InterpolatedStringPart ? $part->value : $text($part), $x->parts)),
                $x instanceof E\ClassConstFetch && $x->class instanceof Node\Name && $x->name instanceof Node\Identifier=>(new ReflectionClassConstant(match ((string)$x->class) { 'self'=>$class, 'static'=>$on::class, 'parent'=>(string)get_parent_class($class), default=>(string)$x->class }, (string)$x->name))->getValue(),
                $x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier && $x->var instanceof E\ClassConstFetch=>constant($x->var->class.'::'.$x->var->name)->{(string)$x->name},
                // What the model told the cast: KindCast::class.':kind'.
                $x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier && $x->var instanceof E\Variable && $x->var->name==='this' && !$on instanceof Model=>(new ReflectionProperty($on, (string)$x->name))->getValue($on),
                default=>null,
            };
            return is_string($found) ? $found : throw new NoRust('a name that is computed');
        };
        $visit = function (mixed $x) use (&$visit, &$found, &$holds, &$seen, $source, $text, $read, $shown, $doubt, $m, $name, $on, $class, $method): void {
            if (is_array($x)) { foreach ($x as $one) $visit($one); return; }
            if (!$x instanceof Node) return;
            $each = static function (Node $x) use (&$visit): void { foreach ($x->getSubNodeNames() as $part) $visit($x->$part); };
            // $own = $row = $attributes; and ['kind'=>$kind] = $attributes;
            if ($x instanceof T\Expression && $x->expr instanceof E\Assign && $from=$source($x->expr)) {
                for ($set = $x->expr; $set instanceof E\Assign; $set = $set->expr) {
                    if ($from==='columns' && ($set->var instanceof E\List_ || $set->var instanceof E\Array_)) foreach ($set->var->items as $item) $item?->key ? $read($text($item->key)) : throw new NoRust('a row taken apart by its order');
                    elseif (!$set->var instanceof E\Variable) $doubt('it keeps the row');
                }
                return;
            }
            if ($source($x)) { $doubt('it gives the row to something else'); return; }
            if ($x instanceof E\Variable && !is_string($x->name)) $doubt('a name that is computed');
            if ($x instanceof Node\ClosureUse || $x instanceof Node\Param) return;
            if ($x instanceof E\Assign) {
                if ($x->var instanceof E\Variable) { $visit($x->expr); return; }
                // A write is no read.
                if ($x->var instanceof E\ArrayDimFetch && $source($x->var->var)) { $visit([$x->var->dim,$x->expr]); return; }
                if ($x->var instanceof E\PropertyFetch && $source($x->var->var)==='row' && $x->var->name instanceof Node\Identifier && (string)$x->var->name!=='attributes') { $visit($x->expr); return; }
                $each($x); return;
            }
            // $row['kind'] and data_get($row, 'kind') ask the row as $row->kind does.
            $asks = static function (Node $of, string $column) use ($m, $source, $shown, $doubt, $read): void { if ($source($of)==='row' && ($shown($column) || !isset($m['fields'][$column]))) $doubt("it asks the row for $column"); $read($column); };
            if ($x instanceof E\ArrayDimFetch && $source($x->var)) { $asks($x->var, $text($x->dim)); $visit($x->dim); return; }
            if (($x instanceof E\PropertyFetch || $x instanceof E\NullsafePropertyFetch) && $source($x->var)==='row') {
                $column = $x->name instanceof Node\Identifier ? (string)$x->name : $text($x->name);
                if (!isset($m['fields'][$column]) && (!property_exists($m['class'], $column) || $column==='attributes' || $column==='original')) $doubt("it asks the row for $column");
                if ($shown($column)) $doubt("it asks the row for $column");
                $read($column); return;
            }
            // Whether there is a row, and of which class.
            if ($x instanceof E\Instanceof_ && $source($x->expr) || $x instanceof E\ClassConstFetch && $source($x->class)) return;
            if (($x instanceof E\BinaryOp\Identical || $x instanceof E\BinaryOp\NotIdentical) && $source($x->left) && $x->right instanceof E\ConstFetch) return;
            // return $this, which is what setAttribute() returns.
            if ($x instanceof T\Return_ && $method==='setAttribute' && $x->expr instanceof E\Variable && $x->expr->name==='this') return;
            if ($x instanceof E\FuncCall && $x->name instanceof Node\Name) {
                $called = strtolower((string)$x->name);
                if (in_array($called, ['compact','extract','get_defined_vars','func_get_args','func_get_arg','eval'], true)) $doubt("it calls $called()");
                [$row, $key] = $called==='data_get' ? [0,1] : [1,0];
                if (in_array($called, ['array_key_exists','data_get'], true) && !$x->isFirstClassCallable() && $source($x->args[$row]->value ?? null) && !array_filter($x->args, static fn($arg)=>$arg->name)) { $asks($x->args[$row]->value, explode('.', $text($x->args[$key]->value))[0]); $visit(array_slice($x->args, 2)); return; }
                if ($called==='get_class' && $source($x->args[0]->value ?? null)) return;
            }
            if ($x instanceof E\StaticCall && $x->class instanceof Node\Name && (string)$x->class===Illuminate\Support\Arr::class && $x->name instanceof Node\Identifier && in_array((string)$x->name, ['get','has'], true) && !$x->isFirstClassCallable() && $source($x->args[0]->value ?? null)) { $asks($x->args[0]->value, explode('.', $text($x->args[1]->value))[0]); $visit(array_slice($x->args, 2)); return; }
            $calls = $x instanceof E\MethodCall || $x instanceof E\NullsafeMethodCall ? $x->var : null;
            $here = $calls instanceof E\Variable && $calls->name==='this' || $x instanceof E\StaticCall && $x->class instanceof Node\Name && in_array((string)$x->class, ['self','static','parent'], true);
            if ($here || $calls && $source($calls)==='row') {
                if (!$x->name instanceof Node\Identifier || $x->isFirstClassCallable()) { $doubt('a method that is computed'); if (!$x->isFirstClassCallable()) $visit($x->args); return; }
                $called = (string)$x->name; $to = $here ? $on : $m['model'];
                if (!$here && ($m['class']!==$m['model']::class)) throw new NoRust('another model');
                if ($to instanceof Model && in_array($called, ['getAttribute','getAttributeValue','getRawOriginal','getOriginal','offsetGet','offsetExists','hasAttribute'], true) && self::laravels($to::class, $called)) {
                    $column = $text($x->args[0]->value ?? null); if ($called!=='getRawOriginal' && $shown($column)) $doubt("it asks the row for $column");
                    $read($column); $visit(array_slice($x->args, 1)); return;
                }
                $from = $x instanceof E\StaticCall ? match ((string)$x->class) { 'parent'=>(string)get_parent_class($class), 'self'=>$class, default=>null } : null;
                if (!method_exists($from ?? $to, $called)) { $doubt("it calls $called()"); $visit($x->args); return; }
                $theirs = str_contains(str_replace('\\', '/', (string)(new ReflectionMethod($from ?? $to, $called))->getFileName()), 'laravel/framework/');
                // Of Laravel's, those that write or ask something of the class.
                if ($theirs && $to instanceof Model && !preg_match('/^(set[A-Z]|has[A-Z]|is[A-Z](?!irty|lean)|as[A-Z]|from[A-Z]|freshTimestamp|get(Table|KeyName|KeyType|Casts|Connection|ConnectionName|DateFormat|Fillable|Guarded|Hidden|Visible|MorphClass|ForeignKey|MutatedAttributes|QualifiedKeyName)$)/', $called)) $doubt("it calls $called()");
                $roles = [];
                foreach ($x->args as $at=>$arg) {
                    if ($arg->unpack && $source($arg->value)) throw new NoRust('a row among others');
                    $role = $source($arg->value) ?? ($arg->value instanceof E\Variable && is_string($arg->value->name) && ($holds[$arg->value->name] ?? null)==='key' ? 'key' : null);
                    if ($role) $roles[$arg->name ? (string)$arg->name : $at] = $role; else $visit($arg->value);
                }
                $found += $this->follow($m, $name, $to, $called, $roles, $from, $seen);
                return;
            }
            $each($x);
        };
        $visit($node->stmts ?? []);
        return $found;
    }
}
