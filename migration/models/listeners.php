<?php
// What the listeners of a model return. The first one that returns something ends an event that comes before a write, and `false` ends the write.
use Illuminate\Support\Str;
use PhpParser\Node;
use PhpParser\Node\Expr as E;
use PhpParser\Node\Scalar as S;
use PhpParser\Node\Stmt as T;

trait Listeners
{
    // The events whose listeners may stop what comes after them.
    private const array HALTING = ['saving','creating','updating','deleting','forceDeleting','restoring'];
    private const array ANSWERS = [
        'null'=>['attach','notify','notifyNow','info','debug','warning','error','critical'],
        'bool'=>['exists','doesntExist','is','isNot','wasChanged','isDirty','isClean','forget','flush','put','contains','has','trashed','isForceDeleting'],
        'value'=>['update','updateQuietly','save','saveQuietly','push','delete','deleteQuietly','forceDelete','restore','restoreQuietly','touch','touchQuietly','increment','decrement','incrementQuietly','decrementQuietly','create','createQuietly','createMany','firstOrCreate','updateOrCreate','insert',
            'detach','sync','each','get','count','sum','fill','forceFill','associate','dissociate','loadMissing','load','loadCount','unsetRelation','setRelation','refresh','setAttribute','toDateString','toString','firstOrFail','findOrFail','query'],
    ];

    // Whether a listener always ends its event, so that PHP never reaches the later ones.
    private function stops(array $m, Closure|string $listener, string $event, bool $later): bool
    {
        $self = $this->self;
        try {
            if (is_string($listener)) {
                [$class, $name] = [...explode('@', $listener),$event];
                if (!class_exists($class) || !$this->mine($class) || !($function=$this->methods($class)[$name] ?? null)) return false;
                $this->self = $class;
            } else {
                try { $function = $this->closure(new ReflectionFunction($listener)); } catch (NoRust) { return false; }
                $this->self = $m['class'];
            }
            $gives = $this->gives($function, $m['class'], $function->params[0]->var->name ?? '');
        } finally { $this->self = $self; }
        $halts = in_array($event, self::HALTING, true);
        if (($halts || $later) && array_intersect($gives, ['false','bool'])) throw new NoRust($halts ? 'it may return false, which stops the write' : 'it may return false, which stops the later listeners');
        if (!$halts) return false;
        if ($later && $gives!==['value'] && $gives!==['null']) throw new NoRust('what it returns, which is not always the same, stops the later listeners');
        if (in_array('maybe', $gives, true)) $this->skip($m['class'], 'difference', $event, 'nothing here knows what '.(is_string($listener) ? $listener : 'a closure').' returns: in PHP a false stops the write');
        return $gives===['value'];
    }

    // What a function may return: some of `null`, `false`, `bool`, `value` (neither of them) and `maybe` (nobody knows).
    private function gives(Node\FunctionLike $function, string $model, string $row, int $depth = 0): array
    {
        if ($function instanceof E\ArrowFunction) return $this->answer_($function->expr, $model, $row, $depth);
        $statements = $function->getStmts() ?? []; $found = [];
        $walk = function (mixed $node) use (&$walk, &$found): void {
            if (is_array($node)) { array_map($walk, $node); return; }
            if (!$node instanceof Node || $node instanceof Node\FunctionLike || $node instanceof T\ClassLike) return;
            if ($node instanceof T\Return_) $found[] = $node->expr;
            foreach ($node->getSubNodeNames() as $name) $walk($node->$name);
        };
        $walk($statements);
        $last = end($statements);
        $all = $last instanceof T\Return_ || $last instanceof T\Expression && $last->expr instanceof E\Throw_ ? [] : ['null'];
        foreach ($found as $x) $all = [...$all,...($x ? $this->answer_($x, $model, $row, $depth) : ['null'])];
        $all = array_values(array_unique($all)); sort($all);
        return $all;
    }

    private function answer_(E $x, string $model, string $row, int $depth): array
    {
        if ($known=$this->quietly($x)) return [$known[0]===null ? 'null' : ($known[0]===false ? 'false' : 'value')];
        $of = fn(E ...$all)=>array_values(array_unique(array_merge(...array_map(fn($one)=>$this->answer_($one, $model, $row, $depth), $all))));
        if ($x instanceof E\Assign) return $of($x->expr);
        if ($x instanceof E\Ternary) return $x->if ? $of($x->if, $x->else) : array_values(array_unique([...array_diff($of($x->cond), ['null','false','bool']),...(in_array('bool', $of($x->cond), true) ? ['value'] : []),...$of($x->else)]));
        if ($x instanceof E\BinaryOp\Coalesce || $x instanceof E\AssignOp\Coalesce) {
            // What is there already, a column of the row, is no answer that the code tells.
            $left = $x instanceof E\AssignOp\Coalesce ? ['value'] : array_diff($of($x->left), ['null']);
            return array_values(array_unique([...$left,...$of($x instanceof E\AssignOp ? $x->expr : $x->right)]));
        }
        if ($x instanceof E\Match_) return $of(...array_map(static fn($arm)=>$arm->body, $x->arms));
        if ($x instanceof E\Throw_) return [];
        if ($x instanceof E\BooleanNot || $x instanceof E\Isset_ || $x instanceof E\Empty_ || $x instanceof E\Instanceof_ || $x instanceof E\Cast\Bool_ || $x instanceof E\BinaryOp && in_array($x->getOperatorSigil(), ['&&','||','and','or','xor','===','!==','==','!=','<','<=','>','>='], true)) return ['bool'];
        if ($x instanceof E\Cast || $x instanceof E\BinaryOp || $x instanceof E\AssignOp || $x instanceof S || $x instanceof E\Array_ || $x instanceof E\New_ || $x instanceof E\Clone_ || $x instanceof E\Closure || $x instanceof E\ArrowFunction || $x instanceof E\PostInc || $x instanceof E\PostDec || $x instanceof E\UnaryMinus) return ['value'];
        if ($x instanceof E\Variable) return $x->name===$row || $x->name==='this' ? ['value'] : ['maybe'];
        if ($x instanceof E\NullsafeMethodCall) return array_values(array_unique(['null',...$of(new E\MethodCall($x->var, $x->name, $x->args))]));
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name) return match (class_basename((string)$x->name)) {
            'now','today','event','dispatch','auth','collect','str','trim','strtolower','strtoupper','ucfirst','md5','sha1','sprintf','implode','bin2hex','random_int','json_encode','bcrypt'=>['value'], 'abort_if','abort_unless','report','info'=>['null'],
            'is_null','blank','filled','in_array','is_string'=>['bool'], default=>['maybe'],
        };
        if (!$x instanceof E\MethodCall && !$x instanceof E\StaticCall || !$x->name instanceof Node\Identifier) return ['maybe'];
        $name = (string)$x->name;
        $class = $x instanceof E\StaticCall ? ($x->class instanceof Node\Name ? (in_array(strtolower((string)$x->class), ['self','static'], true) ? $this->self : (string)$x->class) : null)
            : ($x->var instanceof E\Variable && $x->var->name===$row ? $model : $this->service($x->var));
        if ($x instanceof E\StaticCall && in_array(class_basename((string)$class), ['Str','Uuid'], true)) return ['value'];
        if ($x instanceof E\StaticCall && $name==='dispatch') return ['value'];
        // A method of the application says it itself, or its body does.
        if ($class && class_exists($class) && method_exists($class, $name) && ($file=(string)($method=new ReflectionMethod($class, $name))->getFileName()) && $this->own($file)) {
            $type = $method->getReturnType();
            $says = $type instanceof ReflectionNamedType ? $type->getName() : 'mixed';
            if (in_array($says, ['void','never'], true)) return ['null'];
            if (!in_array($says, ['bool','mixed','false'], true) && !$type->allowsNull()) return ['value'];
            $node = $this->methods($class)[$name] ?? null;
            if ($node && $depth<4) {
                $self = $this->self; $this->self = $class;
                try { return $this->gives($node, $model, $class===$model ? '' : ($node->params[0]->var->name ?? ''), $depth+1); } finally { $this->self = $self; }
            }
            return [$says==='bool' ? 'bool' : 'maybe'];
        }
        foreach (self::ANSWERS as $kind=>$names) if (in_array($name, $names, true)) return [$kind];
        return ['maybe'];
    }
}
