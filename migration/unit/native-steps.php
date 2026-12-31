<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, Identifier, Name};
use PhpParser\Node\Expr as E;
use PhpParser\Node\Scalar as S;
use PhpParser\Node\Stmt as T;
use PhpParser\Modifiers;

// Writes the PHP of a step as Rust with testing.rs's expressions: a call, a property, a class or
// an operator has the same place in both. It reads the steps that RustTidy joined, so each one is
// a whole PHP expression; one with syntax that has no words in Rust stays in php!(...).
final class RustSteps
{
    private const array KEYWORDS = ['as','async','await','box','break','const','continue','crate','do','dyn','else','enum','extern','false','final',
        'fn','for','gen','if','impl','in','let','loop','macro','match','mod','move','mut','override','priv','pub','ref','return','self','Self',
        'static','struct','super','trait','true','try','type','typeof','unsafe','unsized','use','virtual','where','while','yield','abstract','become'];
    // They read or change the variables of the function that calls them.
    private const array SCOPED = ['compact','extract','func_get_args','func_num_args','func_get_arg','get_defined_vars','native_check'];
    private const array CASTS = [E\Cast\String_::class=>'string',E\Cast\Int_::class=>'int',E\Cast\Double::class=>'float',
        E\Cast\Bool_::class=>'bool',E\Cast\Array_::class=>'array',E\Cast\Object_::class=>'object'];
    private const string EFFECT = '~\b(?:php|scalar|text)(?:_strict)?!|\?|\.now\(|\.result\(|\bcatching\b~';

    private static ?PhpParser\Parser $parser = null;
    // Whether the file declares strict types.
    private bool $strict = false;
    // Variables of the step: name => its Rust expression, or null for the Rust variable of that name.
    private array $args = [];
    private array $read = [];
    private bool $own = false;
    // Parameters and variables of the PHP closures around what is being written.
    private array $locals = [];
    // A function of PHP cannot have the name of a variable around its call.
    private array $bound = [];
    // In a method, `$this` is its first parameter.
    private bool $method = false;
    // Whether what is being written is a statement of a function of PHP, and not one expression.
    private bool $statements = false;
    // The body of each anonymous class => its places in the file.
    private array $sites = [];
    // What the file declares, by a number that the text has until every use is known.
    private array $methods = [];
    private array $functions = [];
    private array $classes = [];
    private array $enums = [];
    private int $steps = 0;

    // $class: a name in a snippet => PHP class. $enum: class, case => whether Rust has the enum.
    public function __construct(private Closure $class, private Closure $enum) {}

    public function apply(string $code): string
    {
        $mask = RustSource::mask($code);
        $this->strict = preg_match_all('~\b(?:php|scalar)_strict!~',$mask)>preg_match_all('~\b(?:php|scalar)!~',$mask);
        return $this->steps($code);
    }

    private function steps(string $code): string
    {
        $mask = RustSource::mask($code);
        $out = '';
        $at = 0;
        while (preg_match('~\b((php|scalar)(_strict)?!)\(app, ~',$mask,$m,PREG_OFFSET_CAPTURE,$at)) {
            $start = $m[0][1];
            $open = $start+strlen($m[1][0]);
            $end = RustSource::close($mask,$open);
            $inner = substr($code,$open+1,$end-$open-1);
            $out .= substr($code,$at,$start-$at);
            $at = $end+1;
            $fails = ($mask[$at] ?? '')==='?';
            $saved = [$this->methods,$this->functions,$this->classes,$this->enums];
            $new = $this->step($inner,$m[2][0]==='scalar');
            if ($new===null) {
                [$this->methods,$this->functions,$this->classes,$this->enums] = $saved;
                // The values that the step takes can have steps of their own.
                $out .= $m[1][0].'('.$this->steps($inner).')';
                continue;
            }
            ++$this->steps;
            // A shared helper can be of a file with the other mode.
            if ((($m[3][1] ?? -1)>=0)!==$this->strict) $new .= $this->strict ? '.weak_types()' : '.strict_types()';
            $at += (int)$fails;
            // An expectation takes the expression itself.
            $given = $fails && preg_match('~\.(?:expect|to_\w+)\(\z~',substr($out,-80)) && ($mask[$at] ?? '')===')';
            $out .= $new.($given ? '' : ($fails ? '.now()' : '.result()'));
        }
        return $out.substr($code,$at);
    }

    private function step(string $inner, bool $scalar): ?string
    {
        $parts = RustSource::split($inner);
        $php = self::text($parts[$scalar ? 2 : 1] ?? '');
        if ($php===null) return null;
        // `$this` is that of the closures of the step, and not the test's.
        $this->own = str_starts_with($php,'/* own $this */ ');
        if ($this->own) $php = substr($php,16);
        $php = preg_replace('~/\* double (\d+) \*/ new ~','new #[Site($1)] ',$php);
        if (str_contains($php,'/*') && array_filter(PhpToken::tokenize("<?php $php"),static fn($token)=>$token->is([T_COMMENT,T_DOC_COMMENT]))) return null;
        if (($tree=self::parsed($php))===null) return null;
        $args = [];
        foreach (array_slice($parts,$scalar ? 3 : 2) as $part) {
            if (!preg_match('~\A([a-z_]\w*)(?:\s*=\s*(.+))?\z~s',$part,$m)) return null;
            $args[$m[1]] = isset($m[2]) ? $this->steps($m[2]) : null;
        }
        $rust = $this->expression($tree,$args);
        // Every value that the step was given has its place in the Rust one.
        $args = $this->args;
        if ($rust===null || array_diff_key($args,$this->read)) return null;
        // Rust evaluates them where they are, which must be the order that the step had.
        $effects = array_keys(array_filter($args,static fn($code)=>$code!==null && preg_match(self::EFFECT,RustSource::mask($code))));
        if ($effects!==array_values(array_filter(array_keys($this->read),static fn($name)=>in_array($name,$effects,true)))) return null;
        foreach ($effects as $name) if ($this->read[$name]>1) return null;
        return match ($rust[0]) { 'app'=>'app.this()', 'const','enum','name'=>$rust[1].'.as_php()', default=>$this->receiver($rust) };
    }

    private static function parsed(string $php): ?E
    {
        self::$parser ??= (new PhpParser\ParserFactory)->createForHostVersion();
        try {
            $tree = self::$parser->parse("<?php $php;");
        } catch (PhpParser\Error) {
            return null;
        }
        return count($tree)===1 && $tree[0] instanceof T\Expression ? $tree[0]->expr : null;
    }

    private function expression(E $x, array $args): ?array
    {
        $this->args = $args;
        $this->read = $this->locals = [];
        $this->method = $this->statements = false;
        if (!array_key_exists('args',$args) && self::reads($x,'args')) {
            $x = self::renamed($x);
            // The compiler joins the parts of a text.
            if ($x instanceof E\FuncCall && $x->name instanceof Name && $x->name->toLowerString()==='implode' && count($x->args)===2 && $x->args[0] instanceof Arg &&
                $x->args[0]->value instanceof S\String_ && $x->args[0]->value->value==='' && $x->args[1] instanceof Arg && $x->args[1]->value instanceof E\Variable && $x->args[1]->value->name==='args') {
                $parts = array_map(fn($name)=>$this->argument(new E\Variable($name)),array_keys($args));
                return ['php','php_text!('.implode(', ',[self::quote(str_repeat('{}',count($parts))),...$parts]).')'];
            }
            $x = $this->captures($x);
        }
        return $x===null ? null : $this->value($x);
    }

    private static function reads(PhpParser\Node|array $x, string $name): bool
    {
        return (bool)(new PhpParser\NodeFinder)->findFirst($x,static fn($node)=>$node instanceof E\Variable && $node->name===$name);
    }

    // A closure with a parameter `$args` of its own calls it otherwise, because a step has its values in `$args`.
    private static function renamed(E $x): E
    {
        $rename = static function (PhpParser\Node $fn): void {
            foreach ((new PhpParser\NodeFinder)->findInstanceOf([$fn],E\Variable::class) as $variable) if ($variable->name==='args') $variable->name = 'own_args';
        };
        foreach ((new PhpParser\NodeFinder)->find([$x],static fn($node)=>$node instanceof E\ArrowFunction || $node instanceof E\Closure) as $i=>$fn) {
            // The function around the whole step takes the values themselves.
            if ($x instanceof E\FuncCall && $x->name===$fn) continue;
            if (array_filter($fn->params,static fn($param)=>($param->var->name ?? '')==='args')) $rename($fn);
        }
        return $x;
    }

    // The expression with other ones in the place of its variables.
    private static function placed(E $x, array $values): E
    {
        return (new PhpParser\NodeTraverser(new class($values) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $values) {}
            // A method has its own variables.
            public function enterNode(PhpParser\Node $node) {
                return $node instanceof T\ClassLike ? PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN : null;
            }
            public function leaveNode(PhpParser\Node $node) {
                return $node instanceof E\Variable && is_string($node->name) ? $this->values[$node->name] ?? null : null;
            }
        }))->traverse([$x])[0];
    }

    // Whether Rust has words for a PHP expression that takes this many values.
    public static function expresses(string $php, int $values, bool $own): bool
    {
        static $steps = null, $known = [];
        $steps ??= new self(static fn($name)=>ltrim($name,'\\'),static fn()=>false);
        if (isset($known[$key="$values $own $php"])) return $known[$key];
        if (($tree=self::parsed($php))===null) return $known[$key] = false;
        $steps->own = $own;
        return $known[$key] = $steps->expression($tree,array_fill_keys(array_map(static fn($i)=>"given$i",$values ? range(0,$values-1) : []),null))!==null;
    }

    // The compiler gives values to a closure or a statement in a function that runs at once, as in
    // (static function(array $args) { $user = $args[0]; return fn() => $user; })($args). Here each
    // value has its place in the expression.
    private function captures(E $x): ?E
    {
        $finder = new PhpParser\NodeFinder;
        $names = array_keys($this->args);
        $entry = static fn($node)=>$node instanceof E\ArrayDimFetch && $node->var instanceof E\Variable && $node->var->name==='args' && $node->dim instanceof S\Int_ &&
            isset($names[$node->dim->value]) ? $names[$node->dim->value] : null;
        // valuePredicate('toBeBetween',...$args) takes all of them.
        foreach ($finder->findInstanceOf($x,E\CallLike::class) as $call) {
            if ($call->isFirstClassCallable()) continue;
            $last = end($call->args);
            if (!$last instanceof Arg || !$last->unpack) continue;
            // array_slice($args,2) are the ones after the first two.
            $slice = $last->value instanceof E\FuncCall && $last->value->name instanceof Name && $last->value->name->toLowerString()==='array_slice' &&
                count($last->value->args)===2 && $last->value->args[1]->value instanceof S\Int_ ? $last->value->args[1]->value->value : 0;
            $all = $slice ? $last->value->args[0]->value : $last->value;
            if ($all instanceof E\Variable && $all->name==='args') {
                array_pop($call->args);
                foreach (array_slice($names,$slice) as $name) $call->args[] = new Arg(new E\Variable($name,['given'=>true]));
            }
        }
        // sort($args[0],$args[1] ?? SORT_REGULAR), without a second value.
        $given = new PhpParser\NodeTraverser(new class(count($names)) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private int $count) {}
            public function leaveNode(PhpParser\Node $node) {
                if (!$node instanceof E\BinaryOp\Coalesce || !($of=$node->left) instanceof E\ArrayDimFetch || !$of->var instanceof E\Variable || $of->var->name!=='args' ||
                    !$of->dim instanceof S\Int_ || $of->dim->value<$this->count) return null;
                return $node->right;
            }
        });
        $x = $given->traverse([$x])[0];
        if (!$finder->findFirst($x,static fn($node)=>$node instanceof E\Variable && $node->name==='args')) return $x;
        // (static fn($callback) => fn(User $user) => $callback($user))($args[0])
        if ($x instanceof E\FuncCall && ($fn=$x->name) instanceof E\ArrowFunction && !$fn->byRef && !$fn->returnType && $fn->params) {
            $values = [];
            foreach ($fn->params as $i=>$param) {
                $arg = $x->args[$i] ?? null;
                if ($param->type || $param->byRef || $param->variadic || $param->default || !is_string($param->var->name ?? null) || !$arg instanceof Arg || $arg->unpack || $arg->name) return null;
                $name = $entry($arg->value) ?? ($arg->value instanceof E\Variable && $arg->value->getAttribute('given') ? $arg->value->name : null);
                if ($name===null) return null;
                $values[$param->var->name] = new E\Variable($name);
            }
            if (count($x->args)!==count($fn->params)) return null;
            foreach ($finder->findInstanceOf([$fn->expr],PhpParser\Node\Param::class) as $param) if (isset($values[$param->var->name ?? ''])) return null;
            foreach ($finder->findInstanceOf([$fn->expr],PhpParser\Node\ClosureUse::class) as $use) if (isset($values[$use->var->name])) return null;
            return self::reads($fn->expr,'args') ? null : self::placed($fn->expr,$values);
        }
        if (!$x instanceof E\FuncCall || !$x->name instanceof E\Closure || $x->name->byRef || !$x->name->stmts) {
            // Without a function around it, each value goes to its place.
            $x = (new PhpParser\NodeTraverser(new class($entry) extends PhpParser\NodeVisitorAbstract {
                public function __construct(private Closure $entry) {}
                public function leaveNode(PhpParser\Node $node) {
                    return ($name=($this->entry)($node))===null ? null : new E\Variable($name);
                }
            }))->traverse([$x])[0];
            // FixtureCertificates::run('openssl_sign',$args) takes them all.
            $all = new E\Array_(array_map(static fn($name)=>new PhpParser\Node\ArrayItem(new E\Variable($name)),$names),['kind'=>E\Array_::KIND_SHORT]);
            return $finder->findFirst([$x],static fn($node)=>$node instanceof E\FuncCall && $node->name instanceof Name && in_array($node->name->toLowerString(),self::SCOPED,true)) ||
                $finder->findFirst([$x],static fn($node)=>$node instanceof E\ArrayDimFetch && $node->var instanceof E\Variable && $node->var->name==='args') ||
                $finder->findFirst([$x],static fn($node)=>$node instanceof Arg && $node->unpack && $node->value instanceof E\Variable && $node->value->name==='args') ? null : self::placed($x,['args'=>$all]);
        }
        $given = $x->args ? count($x->args)===1 && $x->args[0] instanceof Arg && !$x->args[0]->unpack && $x->args[0]->value instanceof E\Variable &&
            $x->args[0]->value->name==='args' && !$x->name->uses : count($x->name->uses)===1 && !$x->name->uses[0]->byRef && $x->name->uses[0]->var->name==='args';
        if (!$given) return null;
        $aliases = [];
        $stmts = $x->name->stmts;
        while ($stmts && $stmts[0] instanceof T\Expression && ($set=$stmts[0]->expr) instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && ($name=$entry($set->expr))!==null) {
            $aliases[$set->var->name] = $name;
            array_shift($stmts);
        }
        // What a function changes by reference is a variable of the expression.
        $own = [];
        foreach ($finder->findInstanceOf($stmts,E\FuncCall::class) as $call) {
            if (!$call->name instanceof Name || !RustTidy::byReference((string)$call->name)) continue;
            // data_set($target,$key,$value) changes its first one.
            foreach (function_exists((string)$call->name) ? $call->args : array_slice($call->args,0,1) as $arg) {
                $name = $arg instanceof Arg ? $entry($arg->value) : null;
                if ($arg instanceof Arg && $arg->value instanceof E\Variable) $name = $arg->value->getAttribute('given') ? $arg->value->name : $aliases[$arg->value->name] ?? null;
                if ($name!==null) $own[$name] = 'own'.(count($own)+1);
            }
        }
        foreach ($finder->findInstanceOf($stmts,E\StaticCall::class) as $call) {
            // Arr::set() too.
            if ($call->class instanceof Name && $call->class->getLast()==='Arr' && $call->name instanceof Identifier &&
                in_array((string)$call->name,['set','forget','pull','push'],true) && $call->args && $call->args[0] instanceof Arg &&
                ($name=$entry($call->args[0]->value))!==null) $own[$name] ??= 'own'.(count($own)+1);
        }
        // Without changing them, or giving their names to something else.
        foreach ($finder->findInstanceOf($stmts,PhpParser\Node\Param::class) as $param) if (isset($aliases[$param->var->name ?? ''])) return null;
        foreach ([E\Assign::class,E\AssignOp::class,E\AssignRef::class,E\PreInc::class,E\PostInc::class,E\PreDec::class,E\PostDec::class,T\Foreach_::class,T\Unset_::class] as $kind) {
            foreach ($finder->findInstanceOf($stmts,$kind) as $change) {
                foreach ([$change->var ?? null,$change->keyVar ?? null,$change->valueVar ?? null,...($change->vars ?? [])] as $target) {
                    while ($target instanceof E\ArrayDimFetch && $entry($target)===null) $target = $target->var;
                    if ($target instanceof E\Variable && isset($aliases[$target->name])) return null;
                }
            }
        }
        if (array_filter($finder->findInstanceOf($stmts,PhpParser\Node\ClosureUse::class),static fn($use)=>$use->byRef)) return null;
        $traverser = new PhpParser\NodeTraverser(new class($aliases,$entry,$own) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $aliases, private Closure $entry, private array $own) {}
            public function leaveNode(PhpParser\Node $node) {
                if (($name=($this->entry)($node))!==null) return new E\Variable($this->own[$name] ?? $name);
                if ($node instanceof E\Variable && $node->getAttribute('given')) return new E\Variable($this->own[$node->name] ?? $node->name);
                if (!$node instanceof E\Variable || !isset($this->aliases[$node->name])) return;
                $node->name = $this->own[$this->aliases[$node->name]] ?? $this->aliases[$node->name];
            }
        });
        $stmts = $traverser->traverse($stmts);
        foreach (array_reverse($own) as $name=>$variable) array_unshift($stmts,new T\Expression(new E\Assign(new E\Variable($variable),new E\Variable($name))));
        if ($finder->findFirst($stmts,static fn($node)=>$node instanceof E\Variable && $node->name==='args')) return null;
        if (count($stmts)===1 && $stmts[0] instanceof T\Return_ && $stmts[0]->expr) return $stmts[0]->expr;
        // The statements run at once, with nothing of their own outside.
        return new E\FuncCall(new E\Closure(['static'=>true,'stmts'=>$stmts]));
    }

    private static function text(string $literal): ?string
    {
        if (preg_match('~\Ar(#*)"(.*)"\1\z~s',$literal,$m)) return $m[2];
        return preg_match('~\A"[^"\\\\]*"\z~s',$literal) ? substr($literal,1,-1) : null;
    }

    // JSON's escapes, but for the control characters.
    private static function quote(string $text): string
    {
        return preg_replace_callback('~\\\\(?:u([0-9a-f]{4})|.)~s',static fn($m)=>match (true) {
            isset($m[1])=>'\u{'.$m[1].'}', $m[0]==='\b'=>'\u{8}', $m[0]==='\f'=>'\u{c}', default=>$m[0] },quoteRs($text));
    }

    // --- Expressions --------------------------------------------------------

    // [kind, Rust]: `name` is a Rust variable, `local` a parameter of a PHP closure, `text` converts to
    // a value, `php` is an expression, `const` a constant, `enum` a case of one, and `app` the test.
    private function value($x): ?array
    {
        if ($x instanceof E\Variable) return $this->variable($x);
        if ($x instanceof S\String_) return mb_check_encoding($x->value,'UTF-8') ? ['text',self::quote($x->value)] : null;
        if ($x instanceof S\Int_) return ['text',(string)$x->value];
        if ($x instanceof S\Float_) return is_finite($x->value) ? ['text',var_export($x->value,true)] : null;
        if ($x instanceof E\UnaryMinus && $x->expr instanceof S\Int_) return ['text','-'.$x->expr->value];
        if ($x instanceof E\UnaryMinus && $x->expr instanceof S\Float_) return ['text','-'.var_export($x->expr->value,true)];
        if ($x instanceof E\ConstFetch) return match (strtolower((string)$x->name)) {
            'null'=>['text','Null'], 'true'=>['text','true'], 'false'=>['text','false'],
            default=>['php','Php::constant('.self::quote($x->name->toCodeString()).')'],
        };
        if ($x instanceof E\Array_) return $this->items($x);
        if ($x instanceof S\InterpolatedString || $x instanceof E\BinaryOp\Concat) return $this->joined($x);
        if ($x instanceof E\PropertyFetch || $x instanceof E\NullsafePropertyFetch) {
            $method = $x instanceof E\PropertyFetch ? 'attr' : 'attr_if_any';
            if ($x->name instanceof Identifier) return $this->on($x->var,$method,self::quote((string)$x->name));
            return $method==='attr' && ($name=$this->argument($x->name))!==null ? $this->on($x->var,'attr_named',$name) : null;
        }
        if ($x instanceof E\StaticPropertyFetch) {
            if ($x->class instanceof Name && $x->class->isSpecialClassName() && $x->name instanceof PhpParser\Node\VarLikeIdentifier)
                return ['php','Php::constant('.self::quote($x->class.'::$'.$x->name).')'];
            if (!$x->class instanceof Name && $x->name instanceof PhpParser\Node\VarLikeIdentifier) return $this->on($x->class,'static_attr',self::quote((string)$x->name));
            if (!$x->class instanceof Name || !$x->name instanceof PhpParser\Node\VarLikeIdentifier || ($class=$this->classOf($x->class))===null) return null;
            return ['php',$this->classItem($class).'::property('.self::quote((string)$x->name).')'];
        }
        if ($x instanceof E\ArrayDimFetch) return $x->dim && ($key=$this->argument($x->dim))!==null ? $this->on($x->var,'entry',$key) : null;
        if ($x instanceof E\Assign) {
            $local = $x->var instanceof E\Variable && isset($this->locals[$x->var->name]);
            if (!$local && !$x->var instanceof E\PropertyFetch && !$x->var instanceof E\ArrayDimFetch && !$x->var instanceof E\StaticPropertyFetch) return null;
            if ($x->var instanceof E\ArrayDimFetch && !$x->var->dim) return ($value=$this->argument($x->expr))===null ? null : $this->on($x->var->var,'append',$value);
            if ($x->var instanceof E\PropertyFetch && $x->var->name instanceof Identifier) {
                $on = $this->value($x->var->var);
                $value = $on===null ? null : $this->argument($x->expr);
                return $value===null ? null : ['php',$this->receiver($on).'.set_attr('.self::quote((string)$x->var->name).", $value)"];
            }
            $on = $this->value($x->var);
            return $on===null || ($value=$this->argument($x->expr))===null ? null : ['php',$on[1].".assign($value)"];
        }
        if ($x instanceof E\MethodCall || $x instanceof E\NullsafeMethodCall) return $this->method($x);
        if ($x instanceof E\StaticCall) return $this->staticMethod($x);
        if ($x instanceof E\New_) {
            if ($x->class instanceof T\Class_) return $this->object($x);
            if (!$x->class instanceof Name) {
                if (($args=$this->plainArguments($x->args))===null) return null;
                return $this->on($x->class,'construct',$args);
            }
            if ($x->class->isSpecialClassName()) return ($args=$this->plainArguments($x->args))===null ? null : ['php','Php::scoped('.self::quote((string)$x->class).", \"new\", $args)"];
            $class = $this->classOf($x->class);
            $args = $class===null ? null : $this->arguments($x->args);
            return $args===null ? null : ['php',$this->classItem($class).'::'.$this->staticName($class,'new',$args).'('.$args['list'].')'];
        }
        if ($x instanceof E\FuncCall) return $this->func($x);
        if ($x instanceof E\ClassConstFetch) return $this->constant($x);
        if ($x instanceof E\Instanceof_) {
            if (!$x->class instanceof Name) return ($class=$this->argument($x->class))===null ? null : $this->on($x->expr,'op','"instanceof", '.$class);
            $class = $this->classOf($x->class);
            return $class===null ? null : $this->on($x->expr,'instance_of',$this->classItem($class));
        }
        if ($x instanceof E\Isset_) {
            $all = null;
            foreach ($x->vars as $var) {
                if (($set=$this->on($var,'is_set'))===null) return null;
                $all = $all===null ? $set[1] : "$all.op(\"&&\", $set[1])";
            }
            return ['php',$all];
        }
        if ($x instanceof E\Empty_) return $this->on($x->expr,'is_blank');
        $step = match (true) { $x instanceof E\PostInc=>'add_after', $x instanceof E\PreInc=>'add_before', $x instanceof E\PostDec=>'subtract_after', $x instanceof E\PreDec=>'subtract_before', default=>null };
        if ($step) return $x->var instanceof E\Variable && !isset($this->locals[$x->var->name]) ? null : $this->on($x->var,$step);
        if ($x instanceof E\UnaryMinus) return $this->on($x->expr,'negated');
        if ($x instanceof E\BooleanNot) return $this->on($x->expr,'is_not');
        if ($x instanceof E\Clone_) return $this->on($x->expr,'cloned');
        if (isset(self::CASTS[$x::class])) return $this->on($x->expr,'cast',self::quote(self::CASTS[$x::class]));
        if ($x instanceof E\Ternary) {
            $if = $this->value($x->cond);
            if ($if===null) return null;
            if (!$x->if) return ($else=$this->argument($x->else))===null ? null : ['php',$this->receiver($if).".op(\"?:\", $else)"];
            if (($then=$this->argument($x->if))===null || ($else=$this->argument($x->else))===null) return null;
            return ['php',$this->receiver($if).".choose($then, $else)"];
        }
        if ($x instanceof E\BinaryOp || $x instanceof E\AssignOp) {
            if ($x instanceof E\AssignOp && !$x->var instanceof E\PropertyFetch && !$x->var instanceof E\StaticPropertyFetch && !$x->var instanceof E\ArrayDimFetch &&
                (!$x->var instanceof E\Variable || !isset($this->locals[$x->var->name]))) return null;
            $left = $this->value($x instanceof E\AssignOp ? $x->var : $x->left);
            $right = $left===null ? null : $this->argument($x instanceof E\AssignOp ? $x->expr : $x->right);
            if ($right===null) return null;
            if ($x instanceof E\BinaryOp\Coalesce) return ['php',$this->receiver($left).".or($right)"];
            $sign = $x instanceof E\BinaryOp ? $x->getOperatorSigil() : self::assignment($x);
            return $sign===null ? null : ['php',$this->receiver($left).'.op('.self::quote($sign).", $right)"];
        }
        if ($x instanceof E\ArrowFunction || $x instanceof E\Closure) return $this->closure($x);
        if ($x instanceof E\Throw_) return $this->on($x->expr,'throw');
        if ($x instanceof E\ErrorSuppress) return $this->on($x->expr,'quietly');
        if ($x instanceof E\Include_) return ($file=$this->argument($x->expr))===null || $x->type!==E\Include_::TYPE_REQUIRE ? null : ['php',"Php::required($file)"];
        if ($x instanceof E\Match_) return $this->choice($x);
        return null;
    }

    // match ($role) { 'admin','owner' => 1, default => 2 }
    private function choice(E\Match_ $x): ?array
    {
        if (($subject=$this->argument($x->cond))===null) return null;
        $arms = [];
        foreach ($x->arms as $arm) {
            $of = [];
            foreach ($arm->conds ?? [] as $cond) {
                if (($value=$this->argument($cond))===null) return null;
                $of[] = $value;
            }
            if (($body=$this->argument($arm->body))===null) return null;
            $arms[] = ($of ? '['.implode(', ',$of).']' : '_')." => $body";
        }
        return ['php',"php_match!($subject; ".implode(', ',$arms).')'];
    }

    private static function assignment(E\AssignOp $x): ?string
    {
        return match (true) {
            $x instanceof E\AssignOp\Plus=>'+=', $x instanceof E\AssignOp\Minus=>'-=', $x instanceof E\AssignOp\Mul=>'*=',
            $x instanceof E\AssignOp\Concat=>'.=', $x instanceof E\AssignOp\Coalesce=>'??=', default=>null,
        };
    }

    private function variable(E\Variable $x): ?array
    {
        if (!is_string($x->name)) return null;
        if (isset($this->locals[$x->name])) return ['local',$this->locals[$x->name]];
        // In (fn() => $this->total())->call($invoice) it is the invoice.
        if (in_array($x->name,['_SERVER','_ENV','GLOBALS'],true)) return ['php','Php::constant("$'.$x->name.'")'];
        if ($x->name==='this' && $this->method) return ['local','this'];
        if ($x->name==='this') return $this->own ? ['php','Php::this()'] : ['app','app'];
        if (!array_key_exists($x->name,$this->args)) return null;
        $this->read[$x->name] = ($this->read[$x->name] ?? 0)+1;
        $rust = $this->args[$x->name];
        if ($rust===null) return ['name',$x->name];
        if (preg_match('~\A&?([a-z_]\w*)(?:\.clone\(\))?\z~',$rust,$m) && !in_array($m[1],['true','false'],true)) return ['name',$m[1]];
        return ['text',$rust];
    }

    // A value with a method after it.
    private function receiver(array $value): string
    {
        return $value[0]==='text' ? "Php::from($value[1])" : $value[1];
    }

    private function on($x, string $method, string $args = ''): ?array
    {
        $on = $this->value($x);
        return $on===null ? null : ['php',$this->receiver($on).".$method($args)"];
    }

    private function argument($x): ?string
    {
        $value = $this->value($x);
        return $value===null ? null : self::given($value);
    }

    private static function given(array $value): string
    {
        return match ($value[0]) { 'name','local'=>'&'.$value[1], 'app'=>'app.this()', default=>$value[1] };
    }

    // 'a'.$b.'c' and "a{$b}c"
    private function joined($x): ?array
    {
        $parts = [];
        $collect = static function ($x) use (&$collect,&$parts): void {
            if ($x instanceof E\BinaryOp\Concat) { $collect($x->left); $collect($x->right); }
            elseif ($x instanceof S\InterpolatedString) foreach ($x->parts as $part) $parts[] = $part;
            else $parts[] = $x;
        };
        $collect($x);
        $format = '';
        $values = [];
        foreach ($parts as $part) {
            if ($part instanceof S\String_ || $part instanceof PhpParser\Node\InterpolatedStringPart) {
                if (!mb_check_encoding($part->value,'UTF-8')) return null;
                $format .= strtr($part->value,['{'=>'{{','}'=>'}}']);
                continue;
            }
            if (($value=$this->argument($part))===null) return null;
            $format .= '{}';
            $values[] = $value;
        }
        return ['php','php_text!('.implode(', ',[self::quote($format),...$values]).')'];
    }

    private function items(E\Array_ $x): ?array
    {
        $list = $keys = $values = $names = [];
        $plain = true;
        $spread = false;
        foreach ($x->items as $item) {
            if (!$item || $item->byRef) return null;
            $key = null;
            if ($item->key) {
                if (($key=$this->value($item->key))===null) return null;
                $plain = $plain && in_array($key[0],['name','text'],true);
                $keys[] = $key = self::given($key);
                $names[] = $item->key instanceof S\String_ && !is_numeric($item->key->value);
            }
            if (($value=$this->value($item->value))===null) return null;
            $plain = $plain && in_array($value[0],['name','text'],true);
            $spread = $spread || $item->unpack;
            $values[] = $value = self::given($value);
            $list[] = $item->unpack ? "..$value" : ($key===null ? $value : "$key => $value");
        }
        $list = implode(', ',$list);
        if ($spread || ($keys && count($keys)!==count($values))) return ['php',"php_merge![$list]"];
        if (!$keys) return $plain ? ['text',"list![$list]"] : ['php',"php_list![$list]"];
        // PHP turns numeric keys into integers.
        if (!$plain || in_array(false,$names,true)) return ['php',"php_array![$list]"];
        if (count(array_unique($keys))!==count($keys)) return ['php',"php_array![$list]"];
        return ['text','json!({ '.implode(', ',array_map(static fn($key,$value)=>"$key: ".self::member($value),$keys,$values)).' })'];
    }

    // A value inside json!({ ... }), whose macro takes one token tree.
    private static function member(string $rust): string
    {
        if ($rust==='Null') return 'null';
        if (preg_match('~\A&([a-z_]\w*)\z~',$rust,$m)) return $m[1];
        if (preg_match('~\A(?:json!\((\{.*\})\)|list!(\[\]))\z~s',$rust,$m) && ($m[1]==='' || RustSource::close(RustSource::mask($rust),5)===strlen($rust)-1)) return $m[1] ?: $m[2];
        return preg_match('~\A(?:\d+|true|false|"(?:\\\\.|[^"\\\\])*")\z~s',$rust) ? $rust : "($rust)";
    }

    // --- Calls --------------------------------------------------------------

    // {list: Rust, parameters: [[name, PHP's named argument or ''], ...]}
    private function arguments(array $args): ?array
    {
        $list = $parameters = $names = [];
        foreach ($args as $arg) {
            if (!$arg instanceof Arg || $arg->byRef || ($value=$this->argument($arg->value))===null) return null;
            $list[] = $value;
            $on = $arg->value;
            $base = match (true) {
                $arg->name!==null=>(string)$arg->name,
                $arg->unpack=>'values',
                $on instanceof E\Variable && is_string($on->name)=>$on->name,
                $on instanceof E\PropertyFetch && $on->name instanceof Identifier=>(string)$on->name,
                default=>'value',
            };
            $base = self::snake($base);
            if (!preg_match('/^[a-z][a-z0-9_]*$/D',$base) || preg_match('/^(?:arg|param|actual|result|choice|item|value)[\d_]*$/D',$base) || in_array($base,self::KEYWORDS,true)) $base = 'value';
            for ($parameter=$base,$i=2;in_array($parameter,$names,true);++$i) $parameter = $base.'_'.$i;
            $names[] = $parameter;
            $parameters[] = [$parameter,$arg->unpack ? '...' : (string)$arg->name];
        }
        return ['list'=>implode(', ',$list),'parameters'=>$parameters];
    }

    // The same for call(), whose method the file does not declare.
    private function plainArguments(array $args): ?string
    {
        $list = [];
        foreach ($args as $arg) {
            if (!$arg instanceof Arg || $arg->byRef || ($value=$this->argument($arg->value))===null) return null;
            $name = $arg->unpack ? '...' : (string)$arg->name;
            $list[] = $name==='' ? $value : self::quote($name)." => $value";
        }
        return 'args!['.implode(', ',$list).']';
    }

    private function method(E\MethodCall|E\NullsafeMethodCall $x): ?array
    {
        if (!$x->name instanceof Identifier) {
            if (!$x instanceof E\MethodCall || $x->isFirstClassCallable() || ($on=$this->value($x->var))===null || ($name=$this->argument($x->name))===null) return null;
            return ($args=$this->plainArguments($x->args))===null ? null : ['php',$this->receiver($on).".call_named($name, $args)"];
        }
        // $this->sync(...)
        if ($x->isFirstClassCallable()) return $x instanceof E\MethodCall ? $this->on($x->var,'callable',self::quote((string)$x->name)) : null;
        // (fn() => $this->client)->call($service) reads what only the object itself can.
        if ((string)$x->name==='call' && $x->var instanceof E\ArrowFunction && !$x->var->static && !$x->var->params && !$x->var->returnType && count($x->args)===1 &&
            $x->args[0] instanceof Arg && !$x->args[0]->unpack && !$x->args[0]->name && $x->var->expr instanceof E\PropertyFetch && $x->var->expr->name instanceof Identifier &&
            $x->var->expr->var instanceof E\Variable && $x->var->expr->var->name==='this')
            return $this->on($x->args[0]->value,'hidden_attr',self::quote((string)$x->var->expr->name));
        [$own,$method] = [$this->own,$this->method];
        // call() gives the closure another `$this`.
        $closure = $x->var;
        if ((string)$x->name==='call' && $closure instanceof E\FuncCall && $closure->name instanceof Name && (string)$closure->name==='bindContext' &&
            count($closure->args)===1 && $closure->args[0] instanceof Arg && $closure->args[0]->value instanceof PhpParser\Node\FunctionLike) $closure = $closure->args[0]->value;
        if ((string)$x->name==='call' && ($closure instanceof E\ArrowFunction || $closure instanceof E\Closure)) [$this->own,$this->method] = [true,false];
        $on = $this->value($closure);
        [$this->own,$this->method] = [$own,$method];
        if ($on===null) return null;
        $name = (string)$x->name;
        if ($x instanceof E\NullsafeMethodCall) {
            return ($args=$this->plainArguments($x->args))===null ? null : ['php',$this->receiver($on).'.call_if_any('.self::quote($name).", $args)"];
        }
        // create!(Tag::factory().item() { title: "X" })
        if ($name==='create' && count($x->args)===1 && ($row=$this->row($x,$on))!==null) return $row;
        if ($name==='getRouteKey' && !$x->args) return ['php',$this->receiver($on).'.route_key()'];
        if (($args=$this->arguments($x->args))===null) return null;
        $id = $this->declared($this->methods,$name,$args['parameters']);
        // A type of Rust with a method of the same name goes through its expression.
        $through = match ($on[0]) { 'name'=>"\1V$id\1", 'app'=>"\1A$id\1", 'enum'=>"\1N$id\1", default=>'' };
        return ['php',$this->receiver($on)."$through.\1M$id\1($args[list])"];
    }

    private function row(E\MethodCall $x, array $on): ?array
    {
        $arg = $x->args[0];
        for ($base=$x->var;$base instanceof E\MethodCall;$base=$base->var);
        if (!$arg instanceof Arg || $arg->name || $arg->unpack || !$arg->value instanceof E\Array_ || !$arg->value->items || !$base instanceof E\StaticCall ||
            !$base->name instanceof Identifier || (string)$base->name!=='factory' || $base->args || $on[0]!=='php' || $on[1][0]!=="\1") return null;
        $columns = [];
        $read = $this->read;
        foreach ($arg->value->items as $item) {
            if (!$item || !$item->key instanceof S\String_ || !preg_match('/^[a-z_][a-z0-9_]*$/D',$item->key->value) || in_array($item->key->value,['self','super','crate'],true) ||
                $item->unpack || $item->byRef || isset($columns[$item->key->value]) || ($value=$this->argument($item->value))===null) {
                $this->read = $read;
                return null;
            }
            $columns[$item->key->value] = (in_array($item->key->value,self::KEYWORDS,true) ? 'r#' : '').$item->key->value.": $value";
        }
        return ['php',"create!($on[1] { ".implode(', ',$columns).' })'];
    }

    // `new` alone is the constructor: UserFactory::new() is a method of the class.
    private static function staticPhp(Identifier $name): string
    {
        return strtolower((string)$name)==='new' ? '::new' : (string)$name;
    }

    private function staticMethod(E\StaticCall $x): ?array
    {
        if (!$x->name instanceof Identifier) return null;
        // Str::upper(...)
        if ($x->isFirstClassCallable()) return !$x->class instanceof Name || ($class=$this->classOf($x->class))===null ? null
            : ['php','Php::callable_of('.$this->classItem($class).'::class(), '.self::quote((string)$x->name).')'];
        if (!$x->class instanceof Name) {
            $on = $this->value($x->class);
            return $on===null || ($args=$this->plainArguments($x->args))===null ? null
                : ['php',$this->receiver($on).'.call_static('.self::quote((string)$x->name).", $args)"];
        }
        // parent::total()
        if ($x->class->isSpecialClassName()) return ($args=$this->plainArguments($x->args))===null ? null
            : ['php','Php::scoped('.self::quote((string)$x->class).', '.self::quote(self::staticPhp($x->name)).", $args)"];
        $class = $this->classOf($x->class);
        [$own,$method] = [$this->own,$this->method];
        if ($class==='Closure' && (string)$x->name==='bind') [$this->own,$this->method] = [true,false];
        $args = $class===null ? null : $this->arguments($x->args);
        [$this->own,$this->method] = [$own,$method];
        return $args===null ? null : ['php',$this->classItem($class).'::'.$this->staticName($class,self::staticPhp($x->name),$args)."($args[list])"];
    }

    private function func(E\FuncCall $x): ?array
    {
        // is_array(...)
        if ($x->isFirstClassCallable()) return $x->name instanceof Name && !in_array($x->name->toLowerString(),self::SCOPED,true) ?
            ['php','Php::callable('.self::quote($x->name->toCodeString()).')'] : null;
        if (!$x->name instanceof Name) {
            // (static fn(User $v) => $v)($user) only checks a type.
            $f = $x->name;
            if ($f instanceof E\ArrowFunction && $f->static && count($f->params)===1 && $f->params[0]->type && !$f->returnType && $f->expr instanceof E\Variable &&
                $f->expr->name==='v' && $f->params[0]->var->name==='v' && count($x->args)===1 && $x->args[0] instanceof Arg && !$x->args[0]->unpack && !$x->args[0]->name) {
                $type = $this->type($f->params[0]->type);
                return $type===null ? null : $this->on($x->args[0]->value,'typed',$type);
            }
            if ($f instanceof E\Closure && !$f->params && !$f->uses && !$x->args && !$f->returnType && !$f->byRef) {
                $body = $this->block($f->stmts);
                return $body===null ? null : ['php',"Php::from($body)"];
            }
            $on = $this->value($f);
            return $on===null || ($args=$this->plainArguments($x->args))===null ? null : ['php',$this->receiver($on).".apply($args)"];
        }
        $name = $x->name->toCodeString();
        // In a function with statements of its own they are about it.
        if (in_array(strtolower(ltrim($name,'\\')),$this->statements ? ['native_check'] : self::SCOPED,true)) return null;
        // asClosure($callback)(...) calls what the test keeps in a variable.
        if ($name==='asClosure' && count($x->args)===1) return $this->on($x->args[0]->value,'closure');
        if ($name==='bindContext' && count($x->args)===1 && $x->args[0] instanceof Arg && !$x->args[0]->unpack) {
            // In this closure `$this` is the test, with access to what is private to it.
            [$own,$method] = [$this->own,$this->method];
            $this->own = $this->method = false;
            $closure = $this->argument($x->args[0]->value);
            [$this->own,$this->method] = [$own,$method];
            return $closure===null ? null : ['php',"app.bound($closure)"];
        }
        if (($args=$this->arguments($x->args))===null) return null;
        return ['php',"\1F".$this->declared($this->functions,$name,$args['parameters'])."\1($args[list])"];
    }

    private function constant(E\ClassConstFetch $x): ?array
    {
        if (!$x->name instanceof Identifier) return null;
        $name = (string)$x->name;
        if (!$x->class instanceof Name) return $name==='class' ? $this->on($x->class,'class_of') : null;
        if ($x->class->isSpecialClassName()) return ['const','Php::constant('.self::quote($x->class.'::'.$name).')'];
        if (($class=$this->classOf($x->class))===null) return null;
        if ($name==='class') return ['text',$this->classItem($class).'::class()'];
        if (in_array($name,self::KEYWORDS,true)) return null;
        if (($this->enum)($class,$name)) {
            $this->enums[$class] = true;
            return ['enum',"\1E$class\1::$name"];
        }
        $item = $this->classItem($class);
        $this->classes[$class]['constants'][$name] = true;
        return ['const',"$item::$name"];
    }

    private function closure(E\ArrowFunction|E\Closure $x): ?array
    {
        if ($x->byRef || $x->attrGroups) return null;
        [$outer,$read] = [$this->locals,$this->read];
        if ($x instanceof E\ArrowFunction || !array_filter($x->uses,static fn($use)=>$use->byRef)) {
            $list = $this->parameters($x->params);
            $rust = $list===null ? null : ($x instanceof E\ArrowFunction ? $this->argument($x->expr) : $this->block($x->stmts));
            if ($rust!==null && $x->returnType && !in_array($type=$this->type($x->returnType),['"void"','"never"'],true)) {
                $rust = $type===null || in_array($type,['"static"','"self"'],true) ? null : "Php::from($rust).typed($type)";
            }
            $this->locals = $outer;
            if ($rust!==null) return ['php','php_fn!('.($x->static ? 'static ' : '')."($list) => $rust)"];
            $this->read = $read;
        }
        return $x instanceof E\Closure ? $this->native($x) : null;
    }

    // A closure whose statements are not one expression.
    private function native(E\Closure $x): ?array
    {
        $outer = $this->locals;
        $uses = $inner = [];
        foreach ($x->uses as $use) {
            $php = $use->var->name;
            if (isset($outer[$php])) {
                $uses[] = ($use->byRef ? '&' : '').$outer[$php];
                $inner[$php] = $outer[$php];
            } elseif ($use->byRef || !array_key_exists($php,$this->args)) return null;
        }
        $this->locals = $inner;
        $list = $this->parameters($x->params);
        $body = $list===null || !$this->declares($x->stmts,array_filter(array_keys($this->args),is_string(...))) ? null : $this->body($x->stmts);
        $type = $x->returnType ? $this->signature($x->returnType) : '';
        $this->locals = $outer;
        return $body===null || $type===null ? null : ['php','php_fn!('.($x->static ? 'static ' : '')."($list) ".($uses ? 'use ('.implode(', ',$uses).') ' : '').
            ($type==='' ? '' : "-> $type ").$body.')'];
    }

    // A value of the step is not a variable of the function: it cannot change it.
    private function declares(array $stmts, array $values): bool
    {
        foreach ([E\Assign::class,E\AssignOp::class,E\AssignRef::class,E\PreInc::class,E\PostInc::class,E\PreDec::class,E\PostDec::class] as $kind) {
            foreach ((new PhpParser\NodeFinder)->findInstanceOf($stmts,$kind) as $change) {
                for ($target=$change->var;$target instanceof E\ArrayDimFetch;$target=$target->var);
                if ($target instanceof E\Variable && in_array($target->name,$values,true) && !isset($this->locals[$target->name])) return false;
            }
        }
        return true;
    }

    // `user: User, &total, limit "maxItems": ?"int" = Null`
    private function parameters(array $params, bool $method = false): ?string
    {
        $list = $method ? ['this'] : [];
        foreach ($params as $param) {
            if ($param->attrGroups || $param->hooks || !is_string($param->var->name ?? null) || !preg_match('/^_*[a-z][A-Za-z0-9_]*$/D',$php=$param->var->name)) return null;
            if ($param->type && ($type=$this->signature($param->type))===null) return null;
            $local = $this->local($php);
            if (!in_array(array_search($local,$this->locals,true),[false,$php],true)) return null;
            $default = '';
            if ($param->default && ($default=$this->fixed($param->default))===null) return null;
            if (($flags=self::flags($param->flags))===null) return null;
            // `$args` holds what the step was given.
            $as = $php==='args' && !$method ? 'own_args' : $php;
            $list[] = $flags.($param->byRef ? '&' : '').$local.($param->variadic ? ' '.self::quote('...'.$as) : ($local===$as ? '' : ' '.self::quote($as))).
                ($param->type ? ": $type" : '').($default==='' ? '' : " = $default");
            $this->locals[$php] = $local;
        }
        return implode(', ',$list);
    }

    // A value that a declaration can have.
    private function fixed(E $x): ?string
    {
        $args = $this->args;
        $locals = $this->locals;
        $this->args = $this->locals = [];
        $value = $this->value($x);
        [$this->args,$this->locals] = [$args,$locals];
        return $value===null ? null : self::given($value);
    }

    private static function flags(int $flags): ?string
    {
        $known = [Modifiers::PUBLIC=>'pub',Modifiers::PROTECTED=>'protected',Modifiers::PRIVATE=>'private',Modifiers::STATIC=>'static',Modifiers::READONLY=>'readonly'];
        return $flags & ~array_sum(array_keys($known)) ? null : implode('',array_map(static fn($word)=>"$word ",array_filter($known,static fn($flag)=>(bool)($flags & $flag),ARRAY_FILTER_USE_KEY)));
    }

    // A type in a signature is one word: User, ?User, "int" or ?"int".
    private function signature($type): ?string
    {
        if (!$type instanceof PhpParser\Node\NullableType) return $this->type($type);
        return ($inner=$this->type($type->type))===null ? null : "?$inner";
    }

    // new class($user) extends Catalog { ... }
    private function object(E\New_ $x): ?array
    {
        $class = $x->class;
        if (($args=$this->plainArguments($x->args))===null) return null;
        $flags = self::flags($class->flags);
        if ($flags===null) return null;
        $site = null;
        foreach ($class->attrGroups as $group) foreach ($group->attrs as $attribute) {
            if ((string)$attribute->name!=='Site') return null;
            $site = $attribute->args[0]->value->value;
        }
        $head = '';
        if ($class->extends) {
            if (($parent=$this->classOf($class->extends))===null) return null;
            $head .= ' extends '.$this->classItem($parent);
        }
        foreach ($class->implements as $i=>$name) {
            if (($contract=$this->classOf($name))===null) return null;
            $head .= ($i ? ', ' : ' implements ').$this->classItem($contract);
        }
        $state = [$this->args,$this->locals,$this->own,$this->method];
        $this->args = $this->locals = [];
        [$this->own,$this->method] = [true,true];
        $members = [];
        foreach ($class->stmts as $stmt) {
            $member = $this->classMember($stmt);
            if ($member===null) break;
            $members[] = $member;
        }
        [$this->args,$this->locals,$this->own,$this->method] = $state;
        if (count($members)!==count($class->stmts)) return null;
        $body = self::lines($members);
        // Two classes with the same body are two classes for PHP.
        $places = &$this->sites[$head.$body];
        $places[$site ?? -1] ??= count($places ?? []);
        $place = $places[$site ?? -1];
        return ['php','php_class!('.($place ? '#'.($place+1).' ' : '').$flags.'('.substr($args,6,-1).")$head $body)"];
    }

    private function classMember(T $stmt): ?string
    {
        if ($stmt instanceof T\TraitUse) {
            $names = [];
            foreach ($stmt->traits as $trait) {
                if (($name=$this->classOf($trait))===null) return null;
                $names[] = $this->classItem($name);
            }
            $aliases = [];
            foreach ($stmt->adaptations as $rule) {
                if (!$rule instanceof T\TraitUseAdaptation\Alias || $rule->trait) return null;
                $words = [];
                if ($rule->newModifier) $words[] = trim(self::flags($rule->newModifier) ?? '');
                if ($rule->newName) $words[] = self::snake((string)$rule->newName);
                $method = self::snake((string)$rule->method);
                if (in_array('',$words,true) || self::camel($method)!==(string)$rule->method || ($rule->newName && self::camel(end($words))!==(string)$rule->newName)) return null;
                $aliases[] = "$method as ".implode(' ',$words).',';
            }
            return 'use '.implode(', ',$names).($aliases ? ' '.self::lines($aliases) : '').';';
        }
        if ($stmt instanceof T\Property) {
            if ($stmt->attrGroups || $stmt->hooks || ($flags=self::flags($stmt->flags))===null) return null;
            $type = $stmt->type ? $this->signature($stmt->type) : '';
            if ($type===null) return null;
            $all = [];
            foreach ($stmt->props as $prop) {
                $value = $prop->default ? $this->fixed($prop->default) : '';
                if ($value===null || ($name=$this->named((string)$prop->name))===null) return null;
                $all[] = $flags.$name.($type==='' ? '' : ": $type").($value==='' ? '' : " = $value").';';
            }
            return implode("\n",$all);
        }
        if ($stmt instanceof T\ClassConst) {
            $type = $stmt->type ? $this->signature($stmt->type) : '';
            if ($stmt->attrGroups || $type===null || ($flags=self::flags($stmt->flags))===null) return null;
            $all = [];
            foreach ($stmt->consts as $const) {
                if (($value=$this->fixed($const->value))===null) return null;
                $all[] = "{$flags}const $const->name".($type==='' ? '' : ": $type")." = $value;";
            }
            return implode("\n",$all);
        }
        if (!$stmt instanceof T\ClassMethod || $stmt->byRef || $stmt->attrGroups || $stmt->stmts===null || ($flags=self::flags($stmt->flags))===null) return null;
        $php = (string)$stmt->name;
        $name = strtolower($php)==='__construct' ? 'new' : ($php==='new' ? null : $this->named($php));
        if ($name===null) return null;
        $this->locals = [];
        $this->method = !$stmt->isStatic();
        $list = $this->parameters($stmt->params,$this->method);
        $body = $list===null ? null : $this->body($stmt->stmts);
        $type = $stmt->returnType ? $this->signature($stmt->returnType) : '';
        $this->locals = [];
        $this->method = true;
        return $body===null || $type===null ? null : "{$flags}fn $name($list)".($type==='' ? '' : " -> $type")." $body";
    }

    // The name of a member in Rust, with PHP's after it when it says something else.
    private function named(string $php): ?string
    {
        if (!preg_match('/^\w+$/D',$php)) return null;
        $name = self::snake($php);
        if (in_array($name,self::KEYWORDS,true) || in_array($name,['protected','private','readonly','_'],true)) $name .= '_';
        return $name.(self::camel($name)===$php ? '' : ' '.self::quote($php));
    }

    // Braces around lines that have their own depth.
    private static function lines(array $lines): string
    {
        return $lines ? "{\n    ".implode("\n    ",array_map(static fn($line)=>str_replace("\n","\n    ",$line),$lines))."\n}" : '{}';
    }

    // The statements of a function or a method, each one in Rust.
    private function body(array $stmts, bool $last = true): ?string
    {
        $outer = $this->statements;
        $this->statements = true;
        $body = $this->written($stmts,$last);
        $this->statements = $outer;
        return $body;
    }

    private function written(array $stmts, bool $last): ?string
    {
        // for ($i = 0; $i < 3; $i++) { ... } is a while when nothing in it goes to the next turn.
        for ($i=0;$i<count($stmts);++$i) {
            if (!$stmts[$i] instanceof T\For_ || !$stmts[$i]->cond || (new PhpParser\NodeFinder)->findFirst($stmts[$i]->stmts,static fn($node)=>$node instanceof T\Continue_)) continue;
            $for = $stmts[$i];
            $each = static fn(array $all)=>array_map(static fn($x)=>new T\Expression($x),$all);
            if (count($for->cond)!==1) return null;
            array_splice($stmts,$i,1,[...$each($for->init),new T\While_($for->cond[0],[...$for->stmts,...$each($for->loop)])]);
        }
        $lines = [];
        foreach ($stmts as $i=>$stmt) {
            if ($stmt instanceof T\Nop) continue;
            // PHP keeps a variable that only a block sets, or a part of an expression.
            $parts = match (true) {
                $stmt instanceof T\Expression=>[$stmt->expr instanceof E\Assign && $stmt->expr->var instanceof E\Variable ? $stmt->expr->expr : $stmt->expr],
                $stmt instanceof T\If_ || $stmt instanceof T\While_=>[$stmt->cond], $stmt instanceof T\Return_=>array_filter([$stmt->expr]), default=>[] };
            $needed = $this->assigned($parts);
            if (!$stmt instanceof T\Expression || $needed) {
                foreach ($this->assigned([$stmt]) as $php) {
                    if (isset($this->locals[$php]) || (!in_array($php,$needed,true) && !self::reads(array_slice($stmts,$i+1),$php)) || ($name=$this->variableOf($php))===null) continue;
                    $lines[] = "let $name;";
                }
            }
            $line = $this->line($stmt,$last && $i===array_key_last($stmts));
            if ($line===null) return null;
            $lines[] = $line;
        }
        return self::lines($lines);
    }

    // The variables that the statements set, but for those of a closure.
    private function assigned(array $stmts): array
    {
        $names = [];
        $visitor = new class($names) extends PhpParser\NodeVisitorAbstract {
            public function __construct(public array &$names) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof PhpParser\Node\FunctionLike || $node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                foreach ([$node instanceof E\Assign ? $node->var : null,...($node instanceof T\Foreach_ ? [$node->keyVar,$node->valueVar] : [])] as $var)
                    if ($var instanceof E\Variable && is_string($var->name)) $this->names[$var->name] = $var->name;
                return null;
            }
        };
        (new PhpParser\NodeTraverser($visitor))->traverse($stmts);
        return array_values($names);
    }

    // A new variable: its name in Rust, with PHP's.
    private function variableOf(string $php): ?string
    {
        if (!preg_match('/^_*[a-z][A-Za-z0-9_]*$/D',$php) || $php==='this' || $php==='args' ||
            !in_array(array_search($name=$this->local($php),$this->locals,true),[false,$php],true)) return null;
        $this->locals[$php] = $name;
        return $name.($name===$php ? '' : ' '.self::quote($php));
    }

    // A block with the variables of the statements around it.
    private function inside(array $stmts, array $names = []): ?array
    {
        $outer = $this->locals;
        $declared = [];
        foreach ($names as $php) {
            // PHP gives the value to the same variable.
            if (($declared[]=$this->variableOf($php))===null) return null;
        }
        $body = $this->body($stmts,false);
        $this->locals = $outer;
        return $body===null ? null : [$body,...$declared];
    }

    private function line(T $stmt, bool $last): ?string
    {
        if ($stmt instanceof T\Return_) {
            if (!$stmt->expr) return 'return;';
            $value = $this->argument($stmt->expr);
            return $value===null ? null : ($last ? $value : "return $value;");
        }
        if ($stmt instanceof T\Continue_ || $stmt instanceof T\Break_) return $stmt->num ? null : ($stmt instanceof T\Break_ ? 'break;' : 'continue;');
        if ($stmt instanceof T\If_) {
            if (($test=$this->argument($stmt->cond))===null || ($body=$this->inside($stmt->stmts))===null) return null;
            $line = "if ($test) $body[0]";
            foreach ($stmt->elseifs as $else) {
                if (($test=$this->argument($else->cond))===null || ($body=$this->inside($else->stmts))===null) return null;
                $line .= " else if ($test) $body[0]";
            }
            if (!$stmt->else) return $line;
            return ($body=$this->inside($stmt->else->stmts))===null ? null : "$line else $body[0]";
        }
        if ($stmt instanceof T\While_) {
            return ($test=$this->argument($stmt->cond))===null || ($body=$this->inside($stmt->stmts))===null ? null : "while ($test) $body[0]";
        }
        if ($stmt instanceof T\Foreach_) {
            if ($stmt->byRef || !$stmt->valueVar instanceof E\Variable || !is_string($stmt->valueVar->name) || ($list=$this->argument($stmt->expr))===null) return null;
            if ($stmt->keyVar && (!$stmt->keyVar instanceof E\Variable || !is_string($stmt->keyVar->name))) return null;
            $names = [...($stmt->keyVar ? [$stmt->keyVar->name] : []),$stmt->valueVar->name];
            if (($body=$this->inside($stmt->stmts,$names))===null) return null;
            $as = count($body)>2 ? "($body[1], $body[2])" : $body[1];
            return "for $as in ($list) $body[0]";
        }
        if ($stmt instanceof T\TryCatch) {
            if (($body=$this->inside($stmt->stmts))===null) return null;
            $line = "try $body[0]";
            foreach ($stmt->catches as $catch) {
                $type = count($catch->types)===1 ? $this->type($catch->types[0]) : $this->type(new PhpParser\Node\UnionType($catch->types));
                $php = $catch->var->name ?? 'error';
                if ($type===null || !is_string($php) || ($body=$this->inside($catch->stmts,[$php]))===null) return null;
                $line .= " catch ($body[1]: $type) $body[0]";
            }
            if (!$stmt->finally) return $line;
            return ($body=$this->inside($stmt->finally->stmts))===null ? null : "$line finally $body[0]";
        }
        if ($stmt instanceof T\Unset_) {
            $lines = [];
            foreach ($stmt->vars as $var) {
                if (($value=$this->value($var))===null || !in_array($value[0],['php','local'],true)) return null;
                $lines[] = "unset($value[1]);";
            }
            return implode("\n",$lines);
        }
        if ($stmt instanceof T\Echo_) {
            return count($stmt->exprs)!==1 || ($value=$this->argument($stmt->exprs[0]))===null ? null : "echo $value;";
        }
        if ($stmt instanceof T\Static_) {
            $lines = [];
            foreach ($stmt->vars as $var) {
                if (!is_string($var->var->name) || ($value=$var->default ? $this->fixed($var->default) : 'Null')===null || ($name=$this->variableOf($var->var->name))===null) return null;
                $lines[] = "static $name = $value;";
            }
            return implode("\n",$lines);
        }
        if (!$stmt instanceof T\Expression) return null;
        $x = $stmt->expr;
        if ($x instanceof E\PostInc || $x instanceof E\PreInc) $x = new E\AssignOp\Plus($x->var,new S\Int_(1));
        if ($x instanceof E\PostDec || $x instanceof E\PreDec) $x = new E\AssignOp\Minus($x->var,new S\Int_(1));
        if ($x instanceof E\Assign && $x->var instanceof E\Variable) {
            if (!is_string($php=$x->var->name) || ($value=$this->argument($x->expr))===null) return null;
            if (isset($this->locals[$php])) return $this->locals[$php]." = $value;";
            return ($name=$this->variableOf($php))===null ? null : "let $name = $value;";
        }
        if (($x instanceof E\AssignOp\Plus || $x instanceof E\AssignOp\Minus) && $x->var instanceof E\Variable) {
            if (!isset($this->locals[$x->var->name]) || ($value=$this->argument($x->expr))===null) return null;
            return $this->locals[$x->var->name].' '.self::assignment($x)." $value;";
        }
        // preg_match($pattern,$text,$found) gives a value to a variable that had none.
        $lines = [];
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($x,E\FuncCall::class) as $call) {
            if (!$call->name instanceof Name || !RustTidy::byReference((string)$call->name)) continue;
            foreach ($call->args as $arg) {
                $php = $arg instanceof Arg && $arg->value instanceof E\Variable ? $arg->value->name : null;
                if (!is_string($php) || isset($this->locals[$php]) || array_key_exists($php,$this->args)) continue;
                if (($name=$this->variableOf($php))===null) return null;
                $lines[] = "let $name;";
            }
        }
        if (($value=$this->argument($x))===null) return null;
        $lines[] = "$value;";
        return implode("\n",$lines);
    }

    // The statements of a closure as one expression: php_do! { let user = find(&id); user.save(); user }
    private function block(array $stmts): ?string
    {
        $lines = [];
        $result = 'Null';
        foreach ($stmts as $i=>$stmt) {
            if ($stmt instanceof T\Nop) continue;
            if ($stmt instanceof T\Return_) {
                if ($stmt->expr && ($result=$this->argument($stmt->expr))===null) return null;
                break;
            }
            if ($stmt instanceof T\If_) {
                if ($stmt->elseifs) {
                    $stmt = clone $stmt;
                    $next = array_shift($stmt->elseifs);
                    $stmt->else = new T\Else_([new T\If_($next->cond,['stmts'=>$next->stmts,'elseifs'=>$stmt->elseifs,'else'=>$stmt->else])]);
                    $stmt->elseifs = [];
                }
                if (($if=$this->value($stmt->cond))===null) return null;
                $last = end($stmt->stmts);
                $leaves = $last instanceof T\Return_ || ($last instanceof T\Expression && $last->expr instanceof E\Throw_);
                $locals = $this->locals;
                if (($then=$this->block($stmt->stmts))===null) return null;
                if ($leaves && !$stmt->else) {
                    $this->locals = $locals;
                    if (($result=$this->block(array_slice($stmts,$i+1)))===null) return null;
                    $result = $this->receiver($if).".choose($then, $result)";
                    break;
                }
                // Only the end of the closure can return.
                $returns = static function (array $stmts) use (&$returns): bool {
                    foreach ($stmts as $stmt) if ($stmt instanceof T\Return_ || ($stmt instanceof T\If_ && $returns([...$stmt->stmts,...($stmt->else?->stmts ?? [])]))) return true;
                    return false;
                };
                $all = $i===array_key_last($stmts);
                if (!$all && ($returns($stmt->stmts) || $returns($stmt->else?->stmts ?? []))) return null;
                $this->locals = $locals;
                if (($else=$this->block($stmt->else?->stmts ?? []))===null) return null;
                // A variable that only one side sets is not one after it.
                $this->locals = $locals;
                $choice = $this->receiver($if).".choose($then, $else)";
                if ($all) $result = $choice;
                else $lines[] = "$choice;";
                continue;
            }
            if (!$stmt instanceof T\Expression) return null;
            $x = $stmt->expr;
            // preg_match($pattern,$text,$found) gives a value to a variable that had none.
            foreach ((new PhpParser\NodeFinder)->findInstanceOf($x,E\FuncCall::class) as $call) {
                if (!$call->name instanceof Name || !RustTidy::byReference((string)$call->name)) continue;
                foreach ($call->args as $arg) {
                    $php = $arg instanceof Arg && $arg->value instanceof E\Variable ? $arg->value->name : null;
                    if (!is_string($php) || isset($this->locals[$php]) || array_key_exists($php,$this->args) || !preg_match('/^[a-z][a-z0-9_]*$/D',$php) || $this->local($php)!==$php) continue;
                    $this->locals[$php] = $php;
                    $lines[] = "let $php = Null;";
                }
            }
            // $total += $price; is $total = $total + $price;
            if ($x instanceof E\PostInc || $x instanceof E\PreInc) $x = new E\AssignOp\Plus($x->var,new S\Int_(1));
            if ($x instanceof E\PostDec || $x instanceof E\PreDec) $x = new E\AssignOp\Minus($x->var,new S\Int_(1));
            if ($x instanceof E\AssignOp && $x->var instanceof E\Variable) {
                if (!is_string($x->var->name) || !isset($this->locals[$x->var->name]) || !str_starts_with($kind=$x::class,E\AssignOp::class)) return null;
                $kind = str_replace('\\AssignOp\\','\\BinaryOp\\',$kind);
                $x = new E\Assign($x->var,new $kind($x->var,$x->expr));
            }
            if ($x instanceof E\Assign && $x->var instanceof E\Variable) {
                $php = $x->var->name;
                if (!is_string($php) || !preg_match('/^[a-z][A-Za-z0-9_]*$/D',$php) || $php==='this' || $php==='args' ||
                    !in_array(array_search($name=$this->local($php),$this->locals,true),[false,$php],true) || ($value=$this->argument($x->expr))===null) return null;
                $this->locals[$php] = $name;
                $lines[] = "let $name".($name===$php ? '' : ' '.self::quote($php))." = $value;";
                continue;
            }
            if (($value=$this->argument($x))===null) return null;
            if ($x instanceof E\Throw_) { $result = $value; break; }
            $lines[] = "$value;";
        }
        return $lines ? 'php_do! { '.implode(' ',$lines)." $result }" : $result;
    }

    // A class by its name in Rust, or PHP's own way to write any other type.
    // The Rust name of a variable of PHP, apart from those of the values that the step was given.
    private function local(string $php): string
    {
        $name = self::snake($php);
        $this->bound[$name] = true;
        $given = array_map(static fn($value,$name)=>$value===null ? $name : (preg_match('~\A&?([a-z_]\w*)\b~',$value,$m) ? $m[1] : ''),$this->args,array_keys($this->args));
        return in_array($name,[...self::KEYWORDS,'app','checks',...$given],true) ? $name.'_' : $name;
    }

    private function type($type): ?string
    {
        if ($type instanceof Identifier) return self::quote((string)$type);
        if ($type instanceof Name) return $type->isSpecialClassName() ? self::quote((string)$type) : $this->classItem($this->classOf($type));
        if ($type instanceof PhpParser\Node\NullableType) {
            $inner = $this->type($type->type);
            return $inner===null ? null : ($inner[0]==='"' ? '"?'.substr($inner,1) : "Nullable($inner)");
        }
        if (!$type instanceof PhpParser\Node\UnionType && !$type instanceof PhpParser\Node\IntersectionType) return null;
        $parts = [];
        foreach ($type->types as $part) {
            if (!$part instanceof Identifier && !$part instanceof Name) return null;
            $parts[] = $part instanceof Name ? '\\'.$this->classOf($part) : (string)$part;
        }
        return self::quote(implode($type instanceof PhpParser\Node\UnionType ? '|' : '&',$parts));
    }

    // --- Declarations -------------------------------------------------------

    private function classOf(Name $name): ?string
    {
        if ($name->isSpecialClassName()) return null;
        $class = ($this->class)($name->toCodeString());
        return preg_match('~\A[A-Za-z_]\w*(?:\\\\[A-Za-z_]\w*)*\z~',$class) && !array_intersect(explode('\\',$class),self::KEYWORDS) ? $class : null;
    }

    private function classItem(string $class): string
    {
        $this->classes[$class] ??= ['constants'=>[],'methods'=>[]];
        return "\1C$class\1";
    }

    private function staticName(string $class, string $name, array $args): string
    {
        return "\1S$class ".$this->declared($this->classes[$class]['methods'],$name,$args['parameters'])."\1";
    }

    private function declared(array &$all, string $php, array $parameters): int
    {
        $key = $php.' '.count($parameters).' '.implode(' ',array_column($parameters,1));
        foreach ($all as $id=>&$item) if ($item['key']===$key) {
            ++$item['uses'];
            return $id;
        }
        unset($item);
        $all[] = ['key'=>$key,'php'=>$php,'parameters'=>$parameters,'uses'=>1];
        return array_key_last($all);
    }

    private static function snake(string $name): string
    {
        return strtolower(preg_replace('/(?<=[a-z0-9])(?=[A-Z])/','_',$name));
    }

    // The names of testing.rs and runtime.rs, by the type that has them.
    private static function taken(): array
    {
        static $taken = null;
        if ($taken!==null) return $taken;
        $code = file_get_contents(__DIR__.'/runtime.rs')."\n".file_get_contents(__DIR__.'/testing.rs');
        $mask = RustSource::mask($code);
        $taken = ['Value'=>['eq','ne'],'Application'=>[],'Php'=>[],'Subject'=>['clone','clone_from','into','try_into','to_owned','from','try_from','default','to_string','into_iter'],'items'=>[]];
        preg_match_all('~^(?:pub )?(?:impl|trait) (Value|Application|Php|Subject)\b[^{\n]*\{~m',$mask,$blocks,PREG_SET_ORDER|PREG_OFFSET_CAPTURE);
        foreach ($blocks as $block) {
            $open = $block[0][1]+strlen($block[0][0])-1;
            $body = substr($mask,$open,RustSource::close($mask,$open)-$open);
            preg_match_all('~\bfn (\w+)~',$body,$names);
            // Rust would try a method that only borrows before one that changes its value.
            preg_match_all('~\bfn (\w+)(?:<[^(]*>)?\(\s*&mut self~',$body,$changes);
            array_push($taken['Subject'],...$changes[1]);
            array_push($taken[$block[1][0]],...$names[1]);
        }
        // The matchers of a document are methods of Value, which a macro writes.
        preg_match_all('~^        (assert_\w+) "~m',$code,$names);
        array_push($taken['Value'],...$names[1]);
        // The HTTP status assertions are also inherent methods of Value.
        if (preg_match('~\bassert_statuses!\s*\{([^}]*)\}~',$mask,$statuses)) {
            preg_match_all('~\b(assert_\w+)\s*=>~',$statuses[1],$names);
            array_push($taken['Value'],...$names[1]);
        }
        preg_match_all('~^(?:pub(?:\(crate\))? )?(?:const )?fn (\w+)~m',$mask,$names);
        $taken['items'] = $names[1];
        return $taken;
    }

    // The names of the declarations: the most used form of a call has its plain name.
    private static function names(array $items, array $reserved, bool $functions = false): array
    {
        $order = array_keys($items);
        usort($order,static fn($a,$b)=>[$items[$b]['uses'],$items[$a]['key']]<=>[$items[$a]['uses'],$items[$b]['key']]);
        $names = [];
        $used = array_fill_keys($reserved,true);
        foreach ($order as $id) {
            $php = $items[$id]['php'];
            $short = ltrim(substr(strrchr('\\'.$php,'\\'),1),':');
            // Functions that translated files share end in a hash.
            if ($functions) $short = preg_replace('~_[0-9a-f]{8}$~D','',$short);
            $base = trim(self::snake($short),'_') ?: 'call';
            if (ctype_digit($base[0])) $base = "call_$base";
            if (in_array($base,self::KEYWORDS,true) || in_array($base,$reserved,true)) $base .= '_';
            $name = $base;
            for ($i=1;isset($used[$name]);++$i) $name = rtrim($base,'_').'_with'.($i>1 ? "_$i" : '');
            $used[$name] = true;
            $names[$id] = $name;
        }
        return $names;
    }

    private static function camel(string $name): string
    {
        // __call() keeps its underscores.
        $start = strspn($name,'_');
        $words = explode('_',substr($name,$start));
        return substr($name,0,$start).array_shift($words).implode('',array_map(ucfirst(...),$words));
    }

    private static function declaration(string $name, array $item, bool $same): string
    {
        $parameters = array_map(static fn($parameter)=>$parameter[0].($parameter[1]==='' ? '' : ': '.self::quote($parameter[1])),$item['parameters']);
        return "$name(".implode(', ',$parameters).')'.($same ? '' : ' = '.self::quote($item['php'])).';';
    }

    // Puts the names in the code. $class: PHP class => its name in the file. $enum: the same for an enum.
    // Returns the code and the declarations that go before it.
    public function finish(string $code, Closure $class, Closure $enum): array
    {
        $taken = self::taken();
        $mask = RustSource::mask($code);
        preg_match_all('~\bfn (\w+)|\blet (?:mut )?(\w+)|\bfor (\w+) in\b|\b(\w+): (?:&|Value)|[|(,] *(?:mut )?([a-z_]\w*) *(?=[|,)])~',$mask,$found);
        $bound = array_filter(array_merge(...array_slice($found,1)));
        $methods = self::names($this->methods,[...$taken['Php'],...$taken['Subject']]);
        $functions = self::names($this->functions,[...$taken['items'],...$bound,...array_keys($this->bound),'app','checks'],true);
        // The enums first: a class of the same name gives way.
        ksort($this->enums,SORT_STRING);
        ksort($this->classes,SORT_STRING);
        $enums = $classes = $static = [];
        foreach ($this->enums as $name=>$_) $enums[$name] = $enum($name);
        foreach ($this->classes as $name=>$item) {
            $classes[$name] = $class($name);
            $static[$name] = self::names($item['methods'],['class','property',...array_keys($item['constants'])]);
        }
        $code = preg_replace_callback('~\x01([MVANFCES])([^\x01]*)\x01~',static function ($m) use ($methods,$functions,$enums,$classes,$static,$taken): string {
            [,$kind,$id] = $m;
            if ($kind==='S') {
                [$class,$id] = explode(' ',$id);
                return $static[$class][(int)$id];
            }
            return match ($kind) {
                'M'=>$methods[(int)$id], 'F'=>$functions[(int)$id], 'C'=>$classes[$id], 'E'=>$enums[$id],
                'V'=>in_array($methods[(int)$id],$taken['Value'],true) ? '.as_php()' : '',
                'N'=>in_array($methods[(int)$id],['name','value'],true) ? '.as_php()' : '',
                'A'=>in_array($methods[(int)$id],$taken['Application'],true) ? '.this()' : '',
            };
        },$code);
        $head = '';
        if ($this->strict && $this->steps) $head .= "strict_types!();\n";
        if ($classes) {
            $head .= "classes! {\n";
            foreach ($classes as $php=>$name) {
                $path = str_replace('\\','::',$php);
                $body = [];
                foreach ($static[$php] as $id=>$method) {
                    $item = $this->classes[$php]['methods'][$id];
                    $body[] = self::declaration($method,$item,self::camel($method)===$item['php']);
                }
                sort($body,SORT_STRING);
                $constants = array_keys($this->classes[$php]['constants']);
                sort($constants,SORT_STRING);
                if ($constants) array_unshift($body,'const '.implode(', ',$constants).';');
                $head .= "    $path".(str_ends_with("::$path","::$name") ? '' : " as $name").($body ? ' { '.implode(' ',$body).' }' : ' {}')."\n";
            }
            $head .= "}\n";
        }
        foreach (['methods'=>[$this->methods,$methods],'functions'=>[$this->functions,$functions]] as $macro=>[$items,$names]) {
            if (!$names) continue;
            asort($names,SORT_STRING);
            $head .= "$macro! {\n";
            foreach ($names as $id=>$name) $head .= '    '.self::declaration($name,$items[$id],($macro==='methods' ? self::camel($name) : $name)===$items[$id]['php'])."\n";
            $head .= "}\n";
        }
        return [$code,$head];
    }
}
