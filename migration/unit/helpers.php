<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Name, Identifier, NullableType, Scalar as S};

// Index declarations only. Never include a test suite or execute its registration code.
trait UnitHelpers
{
    private array $fixtures = [];
    private array $extensions = [];
    private array $fixtureConstants = [];
    private array $helpers = [];
    private array $expanding = [];
    private array $fixtureHashes = [];

    private function unwrapGuardedHelper(T $stmt): T
    {
        if ($stmt instanceof T\If_ && !$stmt->else && !$stmt->elseifs && count($stmt->stmts)===1 &&
            $stmt->stmts[0] instanceof T\Function_ && $stmt->cond instanceof E\BooleanNot &&
            called($stmt->cond->expr,['function_exists']) && count($stmt->cond->expr->args)===1 &&
            !($stmt->cond->expr->args[0]->unpack ?? true) && !($stmt->cond->expr->args[0]->name ?? null) &&
            ($stmt->cond->expr->args[0]->value ?? null) instanceof S\String_ &&
            $stmt->cond->expr->args[0]->value->value===(string)$stmt->stmts[0]->name) {
            return $stmt->stmts[0];
        }
        return $stmt;
    }

    // Resolve only the plugin functions which directly forward to the active
    // test case. Apply the aliases to this file before shared helpers enter scope.
    private function lowerLaravelImports(array $tree): array
    {
        $functions = [];
        foreach ($tree as $index=>$stmt) {
            if (!$stmt instanceof T\Use_ && !$stmt instanceof T\GroupUse) continue;
            $keep = [];
            foreach ($stmt->uses as $use) {
                if (($use->type ?: $stmt->type)!==T\Use_::TYPE_FUNCTION) {
                    $keep[] = $use;
                    continue;
                }
                $name = ($stmt instanceof T\GroupUse ? $stmt->prefix.'\\':'').$use->name;
                $alias = strtolower((string)$use->getAlias());
                must(!in_array($alias,['test','it','expect','visit','describe','beforeeach','aftereach','getenv'],true),
                    $use,'import shadows a test or lifecycle function');
                must(!isset($functions[$alias]),$use,'duplicate function import');
                if ($name==='collect' && $alias==='collect') continue;
                must(in_array($name,['Pest\\Laravel\\getJson','Pest\\Laravel\\postJson',
                    'Pest\\Laravel\\actingAs','Pest\\Laravel\\seed'],true),$use,'non-class import');
                $functions[$alias] = substr($name,strrpos($name,'\\')+1);
            }
            if ($keep) $stmt->uses = $keep;
            else unset($tree[$index]);
        }
        if (!$functions) return array_values($tree);
        $visitor = new class($functions) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $functions) {}
            public function leaveNode(PhpParser\Node $node) {
                if (!$node instanceof E\FuncCall || !$node->name instanceof Name ||
                    !$node->name->isUnqualified()) return null;
                $method = $this->functions[strtolower((string)$node->name)] ?? null;
                if (!$method) return null;
                must(!$node->isFirstClassCallable(),$node,'imported function callable');
                return new E\MethodCall(new E\FuncCall(new Name('test')), $method, $node->args, $node->getAttributes());
            }
        };
        return (new PhpParser\NodeTraverser($visitor))->traverse(array_values($tree));
    }

    // Resolve magic paths at the declaration site, including helper files.
    // The source is parsed but never included.
    private function sourceTree(string $source, ?string $path): array
    {
        global $parser;
        $tree = $parser->parse($source) ?? [];
        if ($path===null) return $tree;
        $file = realpath($path);
        if ($file===false) throw new InvalidArgumentException('Cannot resolve unit source');
        $visitor = new class($file) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private string $file) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                if ($node instanceof S\MagicConst\Dir) return new S\String_(dirname($this->file),$node->getAttributes());
                if ($node instanceof S\MagicConst\File) return new S\String_($this->file,$node->getAttributes());
                return null;
            }
        };
        return (new PhpParser\NodeTraverser($visitor))->traverse($tree);
    }

    public function __construct(array $paths = [])
    {
        global $parser;
        foreach ($paths as $path) {
            if (!is_file($path)) throw new InvalidArgumentException('Missing helper source');
            $source = file_get_contents($path);
            $this->fixtureHashes[] = hash('sha256',$source);
            $tree = $this->sourceTree($source,$path);
            $imports = [];
            $strict = false;
            foreach ($tree as $stmt) {
                if ($stmt instanceof T\Namespace_) throw new DomainException('Expected global helper file');
                if ($stmt instanceof T\Declare_ && (string)$stmt->declares[0]->key==='strict_types') {
                    $strict = $stmt->declares[0]->value->value===1;
                }
                if ($stmt instanceof T\Use_ || $stmt instanceof T\GroupUse) {
                    foreach ($stmt->uses as $use) {
                        if (($use->type ?: $stmt->type)!==T\Use_::TYPE_NORMAL) continue;
                        $imports[strtolower((string)$use->getAlias())] = ($stmt instanceof T\GroupUse ? $stmt->prefix.'\\':'').$use->name;
                    }
                }
            }
            foreach ($tree as $stmt) {
                if ($stmt instanceof T\Expression && $stmt->expr instanceof E\MethodCall) {
                    $this->indexExtension($stmt->expr,$imports,$strict);
                }
                if ($stmt instanceof T\Const_) {
                    foreach ($stmt->consts as $constant) {
                        $name = (string)$constant->name;
                        if (isset($this->fixtureConstants[$name])) throw new DomainException("Duplicate shared constant $name");
                        // Only values independent of imports and caller context.
                        if ($this->literalValue($constant->value)) $this->fixtureConstants[$name] = $constant->value;
                    }
                }
                $stmt = $this->unwrapGuardedHelper($stmt);
                if (!$stmt instanceof T\Function_) continue;
                $name = (string)$stmt->name;
                if (isset($this->fixtures[$name])) throw new DomainException("Duplicate helper $name");
                $this->fixtures[$name] = [$stmt,$imports,$strict];
            }
        }
    }

    // Only inline extensions whose entire body is a sequence of local
    // projections followed by one expectation and a fluent return.
    private function indexExtension(E\MethodCall $call, array $imports, bool $strict): void
    {
        if (!$call->name instanceof Identifier || (string)$call->name!=='extend' ||
            !called($call->var,['expect']) || $call->var->args || count($call->args)!==2) return;
        $method = $call->args[0]->value ?? null;
        $fn = $call->args[1]->value ?? null;
        if (!$method instanceof S\String_ || !$fn instanceof E\Closure || $fn->uses ||
            $fn->static || $fn->byRef || $fn->attrGroups ||
            ($fn->returnType && !($fn->returnType instanceof Identifier && (string)$fn->returnType==='object'))) return;
        foreach ($call->args as $arg) if ($arg->name || $arg->unpack || $arg->byRef) return;
        $body = $this->functionBody($fn->stmts);
        $return = array_pop($body);
        if (!$return instanceof T\Return_ || !$return->expr instanceof E\Variable || $return->expr->name!=='this' || !$body) return;
        $check = end($body);
        if (!$check instanceof T\Expression || !$check->expr instanceof E\MethodCall) return;
        $base = $check->expr->var;
        if ($base instanceof E\PropertyFetch && $base->name instanceof Identifier && (string)$base->name==='not') $base = $base->var;
        if (!called($base,['expect']) || count($base->args)!==1) return;
        foreach (array_slice($body,0,-1) as $stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                !$stmt->expr->var instanceof E\Variable) return;
        }
        $visitor = new class extends PhpParser\NodeVisitorAbstract {
            public bool $valid = true;
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof E\PropertyFetch && $node->var instanceof E\Variable &&
                    $node->var->name==='this' && $node->name instanceof Identifier && (string)$node->name==='value') {
                    return new E\Variable('@subject');
                }
                if (($node instanceof E\Variable && $node->name==='this') || $node instanceof PhpParser\Node\FunctionLike) {
                    $this->valid = false;
                }
                return null;
            }
        };
        $body = (new PhpParser\NodeTraverser($visitor))->traverse($body);
        if (!$visitor->valid) return;
        $name = $method->value;
        if (isset($this->extensions[$name])) throw new DomainException("Duplicate expectation $name");
        $helper = new T\Function_('extension',[
            'params'=>[new PhpParser\Node\Param(new E\Variable('@subject')),...$fn->params],
            'stmts'=>$body,
        ]);
        $this->extensions[$name] = [$helper,$imports,$strict];
    }

    private function extension(E\MethodCall $call, string $actual, bool $negated): void
    {
        $name = '@'.(string)$call->name;
        [$fn,$imports,$strict] = $this->extensions[(string)$call->name];
        must(!isset($this->expanding[$name]),$call,'recursive extension');
        if ($negated) {
            $fn = clone $fn;
            $index = array_key_last($fn->stmts);
            $inner = clone $fn->stmts[$index]->expr;
            $inner->var = $inner->var instanceof E\PropertyFetch ? $inner->var->var : new E\PropertyFetch($inner->var,'not');
            $fn->stmts[$index] = new T\Expression($inner);
        }
        $this->helpers[$name] = [$fn,$imports,$strict];
        $this->variables[$name] = $actual;
        $checks = $this->checks;
        try {
            $subject = new PhpParser\Node\Arg(new E\Variable($name));
            $this->helper(new E\FuncCall(new Name('extension'),[$subject,...$call->args]),$name);
            must($this->checks>$checks,$call,'extension without checks');
        } finally {
            unset($this->helpers[$name],$this->variables[$name]);
        }
    }

    private function helperClosure(E\FuncCall $call, string $name): string
    {
        [$fn] = $this->helpers[$name];
        $args = $params = [];
        foreach ($fn->params as $param) {
            must(!$param->byRef && !$param->variadic && !$param->default && !$param->attrGroups,$param,'helper callable parameter');
            $params[] = new PhpParser\Node\Param($param->var);
            $args[] = new PhpParser\Node\Arg($param->var);
        }
        $forward = new E\FuncCall($call->name,$args);
        return $this->callback(new E\Closure(['params'=>$params,'stmts'=>[new T\Return_($forward)]]));
    }

    private function typeSignature($type): string
    {
        if ($type instanceof NullableType) return '?'.$this->typeSignature($type->type);
        if ($type instanceof PhpParser\Node\UnionType || $type instanceof PhpParser\Node\IntersectionType) {
            $union = $type instanceof PhpParser\Node\UnionType;
            $members = [];
            foreach ($type->types as $member) {
                $part = $this->typeSignature($member);
                $members[] = $member instanceof PhpParser\Node\IntersectionType ? '('.$part.')' : $part;
            }
            return implode($union?'|':'&',$members);
        }
        must($type instanceof Name || $type instanceof Identifier,$type,'unsupported helper type');
        $name = $type instanceof Name ? $this->name($type,true) : (string)$type;
        must(!in_array($name,['void','never'],true),$type,'unsupported helper type');
        return $name;
    }

    private function checkedType($type, string $value): string
    {
        if (!$type) return $value;
        $signature = $this->typeSignature($type);
        return $this->invoke('(static fn('.$signature.' $v) => $v)($args[0])',[$value]);
    }

    private function helper(E\FuncCall $call, string $name): string
    {
        [$fn,$imports,$strict] = $this->helpers[$name];
        must(!$fn->byRef && !$fn->attrGroups && !isset($this->expanding[$name]) && count($this->expanding)<8,
            $call,'recursive or attributed helper');
        $variadic = $fn->params && $fn->params[array_key_last($fn->params)]->variadic;
        $fixed = count($fn->params)-(int)$variadic;
        must($variadic || count($call->args)<=$fixed,$call,'helper argument count');
        $actuals = [];
        $positions = [];
        foreach ($fn->params as $i=>$param) if (!$param->variadic) $positions[$param->var->name] = $i;
        $named = false;
        $spread = false;
        foreach ($call->args as $i=>$arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->byRef,$arg,'helper argument modifier');
            if ($arg->unpack) {
                must($variadic && !$named && $i===$fixed && $i===count($call->args)-1,$arg,'helper spread position');
                $spread = true;
            }
            if ($arg->name) {
                $named = true;
                $i = $positions[(string)$arg->name] ?? ($variadic ? (string)$arg->name : null);
            } else must(!$named,$arg,'positional argument after named argument');
            must($i !== null && !isset($actuals[$i]),$arg,'unknown or duplicate helper argument');
            // Evaluate in call order before binding to the declaration's parameter order.
            $value = $this->value($arg->value);
            $id = '_actual_'.count($this->lines);
            $this->lines[] = "let $id = $value;";
            $actuals[$i] = $id;
        }
        $saved = [$this->variables,$this->imports,$this->namespaced,$this->constants,$this->strict,$this->references];
        $this->expanding[$name] = true;
        try {
            $this->references = $this->variables = [];
            if ($imports !== null) {
                $this->imports = $imports;
                $this->namespaced = false;
                $this->constants = $this->fixtureConstants;
            }
            foreach ($fn->params as $i=>$param) {
                must(!$param->byRef && !$param->attrGroups,$param,'helper reference or attribute');
                if ($param->variadic && $spread) {
                    // Let PHP enforce the variadic type and reject duplicate named inputs.
                    $prefix = [];
                    foreach (array_keys($positions) as $key) $prefix[] = '$'.$key;
                    $type = $param->type ? $this->typeSignature($param->type).' ' : '';
                    $rest = '$'.$param->var->name;
                    $prefix[] = $type.'...'.$rest;
                    $inputs = str_repeat('null,',$fixed).'...$args[0]';
                    $val = $this->invoke('(static fn('.implode(',',$prefix).') => '.$rest.')('.$inputs.')',[$actuals[$fixed]]);
                } elseif ($param->variadic) {
                    $items = [];
                    foreach ($actuals as $key=>$value) {
                        if (is_int($key) && $key<$fixed) continue;
                        $index = is_int($key) ? 'Int('.($key-$fixed).')' : 'text('.quoteRs($key).')';
                        $items[] = '('.$index.', '.$this->checkedType($param->type,$value).')';
                    }
                    $val = 'Array(vec!['.implode(', ',$items).'])';
                } else {
                    must(isset($actuals[$i]) || $param->default,$param,'missing helper argument');
                    $val = $actuals[$i] ?? $this->value($param->default);
                    $val = $this->checkedType($param->type,$val);
                }
                $id = '_param_'.count($this->lines);
                $this->lines[] = "let $id = $val;";
                $this->variables[$param->var->name] = $id;
            }
            $this->strict = $strict;
            $stmts = $this->functionBody($fn->stmts);
            // One cell per helper and test, shared by every inlined call.
            $cells = [];
            if (($stmts[0] ?? null) instanceof T\Static_ && count($stmts[0]->vars)===1) {
                $decl = $stmts[0]->vars[0];
                $counter = $decl->var->name;
                must(!isset($this->variables[$counter]) && ($decl->default instanceof S\Int_ ||
                    ($decl->default instanceof E\ConstFetch && in_array(strtolower((string)$decl->default->name),
                        ['null','true','false'],true))),$decl,'expected a scalar static local');
                $this->usesHelperCells = true;
                $key = hash('sha256',$name.':'.$counter);
                $initial = $this->value($decl->default);
                $slot = '_counter_'.count($this->lines);
                $this->lines[] = "let $slot = app.helper_locals.entry(\"$key\")"
                    .".or_insert_with(|| std::rc::Rc::new(std::cell::RefCell::new($initial))).clone();";
                $cells[$counter] = $this->variables[$counter] = $slot;
                array_shift($stmts);
            }
            $this->prepareReferences($stmts,$cells);
            $last = array_pop($stmts);
            if ($last instanceof T\TryCatch && !$last->catches && $last->finally &&
                count($last->stmts)===1 && $last->stmts[0] instanceof T\Return_ &&
                !(new PhpParser\NodeFinder)->findFirstInstanceOf($stmts,T\Return_::class)) {
                foreach ($stmts as $stmt) $this->statement($stmt);
                $id = count($this->lines);
                $savedLocals = $this->variables;
                $this->lines[] = "let _pending_$id = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Value> {";
                $result = $this->functionResult($fn,$last->stmts[0]->expr);
                $this->lines[] = "Ok($result) }));";
                $this->variables = $savedLocals;
                $this->forgetWrites($last->stmts);
                foreach ($last->finally->stmts as $stmt) $this->statement($stmt);
                $this->lines[] = "let _returned_$id = match _pending_$id { Ok(result) => result?, Err(error) => std::panic::resume_unwind(error) };";
                return "_returned_$id";
            }
            if (!$last instanceof T\Return_) {
                if ($last) $stmts[] = $last;
                $last = null;
            }
            // Inlined helpers must not return from the enclosing test or its caller.
            if ((new PhpParser\NodeFinder)->findFirstInstanceOf($stmts,T\Return_::class)) {
                $local = '_helper_'.count($this->lines);
                $this->lines[] = "let $local = (|| -> Result<Value> {";
                foreach ($stmts as $stmt) $this->statement($stmt,$fn);
                $result = $this->functionResult($fn,$last?->expr);
                $this->lines[] = "Ok($result) })()?;";
                return $local;
            }
            foreach ($stmts as $stmt) $this->statement($stmt);
            if ((string)($fn->returnType instanceof Identifier ? $fn->returnType : '') === 'void') return 'Null';
            return $this->checkedType($fn->returnType,$last?->expr ? $this->value($last->expr) : 'Null');
        } finally {
            unset($this->expanding[$name]);
            [$this->variables,$this->imports,$this->namespaced,$this->constants,$this->strict,$this->references] = $saved;
        }
    }
}
