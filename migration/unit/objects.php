<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Name, Identifier, Scalar as S};

// Keep application doubles in PHP. Only the constructor inputs cross the bridge.
trait UnitObjects
{
    // Bound access to application objects. Only typed parameter writes,
    // service injection and direct method forwarding are admitted.
    // Keep application-private access on the PHP side of the bridge.
    // The returned value is still checked by the generated Rust case.
    private function boundService(E $fn,E $object,E $scope,bool $immediate=false): string
    {
        must(($fn instanceof E\ArrowFunction || $fn instanceof E\Closure) && !$fn->attrGroups &&
            !$fn->byRef && $scope instanceof E\ClassConstFetch && $scope->class instanceof Name &&
            $scope->name instanceof Identifier && (string)$scope->name==='class' &&
            str_starts_with($class=$this->name($scope->class),'\\App\\'),$fn,'bound service scope');
        $params=['$__subject'];
        $values=[$this->value($object)];
        $inputs=[];
        foreach ($fn->params as $p) {
            must((!$p->byRef || $fn->getAttribute('outputParameters')) && !$p->variadic && !$p->attrGroups && is_string($p->var->name),$p,'bound input');
            if ($p->byRef) $p->setAttribute('boundOutput',true);
            $inputs[]=$p->var->name;
        }
        $finder=new PhpParser\NodeFinder;
        $body=$fn instanceof E\Closure ? $fn->stmts : [$fn->expr];
        must(!$finder->findFirst($body,static fn($node)=>$node instanceof E\Closure || $node instanceof E\ArrowFunction ||
            ($node instanceof E\FuncCall && !((called($node,['collect']) && !$node->args) || called($node,['count','compact']))) || $node instanceof E\StaticPropertyFetch ||
            $node instanceof E\AssignRef || $node instanceof E\StaticCall && (!$node->class instanceof Name ||
                !str_starts_with((string)$node->class,'\\') && $node->class->isSpecialClassName())),
            $fn,'bound application expression');
        foreach ($finder->findInstanceOf($body,E\New_::class) as $new)
            must($new->class instanceof Name && (str_starts_with($type=$this->name($new->class),'\\App\\') ||
                in_array($type,['\\Illuminate\\Support\\Collection','\\Illuminate\\Database\\Eloquent\\Collection'],true)),$new,'bound object');
        foreach ($finder->findInstanceOf($body,E\StaticCall::class) as $call)
            must(str_starts_with($type=$this->name($call->class),'\\App\\') ||
                (in_array($type,['\\Carbon\\Carbon','\\Illuminate\\Support\\Carbon'],true) &&
                    $call->name instanceof Identifier && (string)$call->name==='parse'),$call,'bound application class');
        $outputs=[];
        foreach ($finder->findInstanceOf($body,E\Variable::class) as $var)
            must(is_string($var->name) && !in_array($var->name,['__subject','GLOBALS','_SERVER','_ENV','_SESSION','_POST','_GET','_REQUEST','_COOKIE','_FILES'],true),
                $var,'bound variable');
        if ($fn instanceof E\Closure) {
            $captures=[];
            foreach ($fn->uses as $use) {
                if ($use->byRef) {
                    must($immediate && is_string($use->var->name),$use,'bound shared capture');
                    $outputs[]='$'.$use->var->name;
                }
                $captures[]=$use->var;
            }
        } else $captures=$finder->findInstanceOf($body,E\Variable::class);
        foreach ($captures as $var) {
            if ($var->name==='this' || in_array($var->name,$inputs,true)) continue;
            $inputs[]=$var->name;
            $params[]='$'.$var->name;
            $values[]=$this->value($var);
        }
        $printed=(new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($this->doubleNode($fn));
        $bound='\Closure::bind('.$printed.',$__subject,'.$class.'::class)';
        if (!$immediate) return $this->invoke('(static fn('.implode(',',$params).')=>'.$bound.')(...$args)',$values);
        $pair=$this->invoke('(static function('.implode(',',$params).'){return ['.
            implode(',',[$bound.'()',...$outputs]).'];})(...$args)',$values);
        foreach ($outputs as $i=>$output)
            $this->assignLocal(substr($output,1),$this->invoke('$args[0]['.($i+1).']',[$pair.'.clone()']));
        return $pair.'.get(&Int(0))?';
    }

    private function boundAccess(E\StaticCall $call): string
    {
        [$fn,$object,$scope] = argsOf($call,3);
        must($scope instanceof E\ClassConstFetch && $scope->class instanceof Name &&
            $scope->name instanceof Identifier && (string)$scope->name==='class' &&
            str_starts_with($class=$this->name($scope->class),'\\App\\'),$call,'application scope required');
        if ($fn instanceof E\Closure && ($fn->getAttribute('outputParameters') || (!$fn->static && $fn->params))) return $this->boundService($fn,$object,$scope);
        if ($fn instanceof E\ArrowFunction && $fn->static && $object instanceof E\ConstFetch &&
            (string)$object->name==='null' && $fn->expr instanceof E\StaticCall)
            return $this->boundService($fn,$object,$scope);
        must(($fn instanceof E\ArrowFunction || ($fn instanceof E\Closure && !$fn->uses)) &&
            !$fn->attrGroups && !$fn->static && !$fn->byRef,$fn,'bound access callback');
        $params = $writes = [];
        foreach ($fn->params as $p) {
            must($p->type && !$p->attrGroups && !$p->default && !$p->variadic && !$p->byRef &&
                $p->var instanceof E\Variable && is_string($p->var->name) &&
                !in_array($p->var->name,['this','GLOBALS'],true),$p,'bound parameter');
            $params[$p->var->name] = $this->typeSignature($p->type).' $'.$p->var->name;
        }
        $thisMember = static fn($e)=>$e->var instanceof E\Variable &&
            $e->var->name==='this' && $e->name instanceof Identifier;
        $result = null;
        if ($fn instanceof E\ArrowFunction) $result = $fn->expr;
        else foreach ($fn->stmts as $i=>$stmt) {
            if ($stmt instanceof T\Return_ && $stmt->expr && $i===count($fn->stmts)-1) {
                $result = $stmt->expr;
                break;
            }
            must($stmt instanceof T\Expression && ($set=$stmt->expr) instanceof E\Assign &&
                $set->var instanceof E\PropertyFetch && $thisMember($set->var),$stmt,'bound assignment');
            $rhs = $set->expr;
            if (called($rhs,['app'])) {
                [$type] = argsOf($rhs,1);
                must($type instanceof E\ClassConstFetch && $type->class instanceof Name &&
                    $type->name instanceof Identifier && (string)$type->name==='class' &&
                    str_starts_with($service=$this->name($type->class),'\\App\\'),$rhs,'bound application service');
                $value = '\\app('.$service.'::class)';
            } else {
                must($rhs instanceof E\Variable && is_string($rhs->name) && isset($params[$rhs->name]),$rhs,'bound input');
                $value = '$'.$rhs->name;
            }
            $writes[] = '$this->'.$set->var->name.'='.$value.';';
        }
        if ($result) {
            must($result instanceof E\MethodCall && $thisMember($result) &&
                !preg_match('/^(assert|expect|mock|should|__)/i',(string)$result->name),$result,'bound method');
            $args = [];
            foreach (argsOf($result,count($result->args)) as $arg) {
                must($arg instanceof E\Variable && is_string($arg->name) && isset($params[$arg->name]),$arg,'bound argument');
                $args[] = '$'.$arg->name;
            }
            $writes[] = 'return $this->'.$result->name.'('.implode(',',$args).');';
        }
        must($writes && ($result || ($fn->returnType instanceof Identifier && (string)$fn->returnType==='void')),
            $fn,'bound return');
        $type = !$result ? ': void' : ($fn->returnType ? ': '.$this->typeSignature($fn->returnType) : '');
        $body = 'function('.implode(',',$params).')'.$type.'{'.implode('',$writes).'}';
        return $this->invoke('\\Closure::bind('.$body.',$args[0],'.$class.'::class)',[$this->value($object)]);
    }

    private SplObjectStorage $objectSites;
    private array $namedDoubles = [];
    private array $doubleLoaders = [];
    private ?string $doubleLoader = null;
    private string $doubleNamespace = '';

    // A batch can include unrelated application interfaces. Declare each
    // file's doubles lazily, after bootstrap, preserving their PHP names.
    private function registerDoubles(): void
    {
        global $pp;
        $body = $reset = '';
        $prefix = $this->doubleNamespace === '' ? '' : $this->doubleNamespace.'\\';
        foreach ($this->namedDoubles as $key=>$class) {
            $stream = $class->isFinal() && $class->getMethod('stream_open') &&
                $class->getMethod('stream_read') && $class->getMethod('stream_eof');
            $probe = $class->isFinal() && $class->getTraitUses();
            $stateful = $class->isFinal() && $class->getProperties() &&
                !array_filter($class->getProperties(),static fn($p)=>!$p->isStatic());
            must(!isset($this->imports[$key]) && ($class->implements || $class->extends || ($class->isFinal() && $class->getMethods()) || $stream || $probe || $stateful) &&
                !$class->isAbstract(),$class,'expected a concrete named double');
            $name = $prefix.$class->name;
            foreach ($class->getProperties() as $property) {
                if (!$property->isStatic()) continue;
                foreach ($property->props as $prop) {
                    must($prop->default && $this->constantValue($prop->default),$property,'static double default');
                    $reset .= "(new \\ReflectionProperty('$name', '$prop->name'))->setValue(null, "
                        .$pp->prettyPrintExpr($this->doubleNode($prop->default)).");\n";
                }
            }
            $body .= "if (class_exists('$name',false) || interface_exists('$name',false) || trait_exists('$name',false)) "
                ."throw new \\Error('Named double already loaded: $name');\n";
            $body .= $pp->prettyPrint([$this->doubleNode($class)])."\n";
        }
        $mode = (int)$this->strict;
        $id = 'pestRustDouble_'.hash('sha256',$mode.$prefix.$body);
        $this->doubleLoaders[$mode][$id] = "namespace $this->doubleNamespace {\nfunction $id(): void {\n"
            ."static \$loaded = false;\nif (\$loaded) {\n".$reset."return;\n}\n".$body."\$loaded = true;\n}\n}";
        $this->doubleLoader = '\\'.$prefix.$id;
    }

    private function doubleProperty(E\StaticPropertyFetch $property): string
    {
        must($property->class instanceof Name && $property->class->isUnqualified() &&
            $property->name instanceof PhpParser\Node\VarLikeIdentifier,$property,'literal static property');
        if ($this->name($property->class)==='\\Laravel\\Telescope\\Telescope' &&
            in_array((string)$property->name,['entriesQueue','hiddenRequestParameters','tagUsing'],true)) {
            return $this->name($property->class).'::$'.$property->name;
        }
        $owner=ltrim($this->name($property->class),'\\');
        $field=(string)$property->name;
        $hash=$this->publicFixtureProperties[$owner][$field] ?? null;
        if ($hash || ($owner==='Laravel\\Telescope\\Telescope' && $field==='filterUsing') || ($owner==='Stancl\\Tenancy\\Bootstrappers\\TenantConfigBootstrapper' && $field==='storageToConfigMap') ||
            ($owner==='Stancl\\Tenancy\\Resolvers\\DomainTenantResolver' && $field==='currentDomain') ||
            (str_starts_with($owner,'App\\') && in_array($field,['storageToConfigMap','databaseNameGenerator'],true))) {
            if ($hash) $this->sourceHashes[$owner]=$hash;
            $this->privateTemp=true;
            return '\\'.$owner.'::$'.$field;
        }
        $class = $this->namedDoubles[strtolower((string)$property->class)] ?? null;
        $member = $class?->getProperty((string)$property->name);
        must($member && $member->isStatic() && $member->isPublic(),$property,'public double property');
        return $this->name($property->class).'::$'.$property->name;
    }

    private function variableConstructor(E\New_ $new): string
    {
        $allowed = [];
        foreach ($this->imports as $name) {
            if (str_starts_with($name,'App\\') || str_starts_with($name,'Tests\\Support\\')) $allowed[] = '\\'.$name.'::class';
            elseif (!$new->args && $this->applicationRoot!==null) {
                // A zero-argument constructor cannot write back through a parameter.
                // Match only the imported application classes, never a vendor prefix.
                [$own] = $this->composer[$this->applicationRoot] ??= self::composerNamespaces($this->applicationRoot);
                if (($entry=$this->packageClass($name,$own)) && $entry[1] instanceof T\Class_) {
                    $this->sourceHashes[$name] = $entry[0];
                    $allowed[] = '\\'.$name.'::class';
                }
            }
        }
        if (!$allowed && !$new->args && $new->class instanceof E\Variable && $new->class->name==='modelClass') {
            $model = $this->invoke('modelClass($args[0])',[$this->value($new->class)]);
            return $this->invoke('new $args[0]()',[$model]);
        }
        must($allowed,$new,'no imported application or test support classes');
        $classes = implode(',',$allowed);
        $target = "new (match (\$args[0]) { $classes => \$args[0], default => applicationClass(\$args[0]) })";
        return $this->call($target,$new,[$this->value($new->class)]);
    }

    // Keep an array reference inside the adapter when a helper creates
    // a trait wrapper, mutates its only input and returns that array.
    private function traitMutation(array $body, T\Function_ $fn): ?string
    {
        if (count($body)!==3 || count($fn->params)!==1 || $fn->params[0]->byRef ||
            !$body[0] instanceof T\Expression || !$body[1] instanceof T\Expression ||
            !$body[2] instanceof T\Return_) return null;
        $input = $fn->params[0]->var->name;
        $init = $body[0]->expr;
        $call = $body[1]->expr;
        if (!$init instanceof E\Assign || !$init->var instanceof E\Variable || !is_string($init->var->name) ||
            $init->var->name===$input || !$init->expr instanceof E\New_ || $init->expr->args ||
            !($class=$init->expr->class) instanceof T\Class_ || $class->extends || $class->implements ||
            count($class->getTraitUses())!==1 || count($class->getMethods())!==1 ||
            !$call instanceof E\MethodCall || !$call->name instanceof Identifier ||
            !$call->var instanceof E\Variable || $call->var->name!==$init->var->name ||
            !$body[2]->expr instanceof E\Variable || $body[2]->expr->name!==$input) return null;
        $method = $class->getMethod((string)$call->name);
        if (!$method || !$method->isPublic() || $method->isStatic() || count($method->params)!==1 ||
            !$method->params[0]->byRef || $method->params[0]->variadic ||
            !$method->params[0]->type instanceof Identifier || (string)$method->params[0]->type!=='array' ||
            !$method->returnType instanceof Identifier || (string)$method->returnType!=='void') return null;
        [$arg] = argsOf($call,1);
        if (!$arg instanceof E\Variable || $arg->name!==$input) return null;
        $tree = new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor());
        [$new] = $tree->traverse([$init->expr]);
        $new->class->getMethod((string)$call->name)->params[0]->setAttribute('localArrayOutput',true);
        $object = $this->anonymousConstructor($new);
        $value = $this->invoke('(static function($object,$items){ $object->'.$call->name.'($items); return $items; })(...$args)',
            [$object,$this->localValue($input)]);
        return $this->checkedType($fn->returnType,$value);
    }

    private array $forwardOutputs=[];

    private function anonymousConstructor(E\New_ $new): string
    {
        global $pp;
        $arguments = [];
        $values = [];
        $ctor = $new->class->getMethod('__construct');
        $promoted = [];
        foreach ($new->args as $index=>$arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->unpack && !$arg->byRef,$arg,'constructor argument');
            $input = new E\ArrayDimFetch(new E\Variable('args'),new S\Int_(count($values)));
            $param = $ctor->params[$index] ?? null;
            if ($param && $param->byRef && $param->flags && !$param->variadic && !$arg->name &&
                $arg->value instanceof E\PropertyFetch && $arg->value->var instanceof E\Variable &&
                $arg->value->var->name==='this' && $arg->value->name instanceof Identifier &&
                !array_filter($new->args,static fn($a)=>$a->name!==null)) {
                // A reference to a context property stays inside PHP.
                $values[]=$this->value($arg->value->var);
                $arguments[]=new PhpParser\Node\Arg(new E\PropertyFetch($input,$arg->value->name));
                $promoted[$index]=true;
                continue;
            }
            if ($param && $param->byRef) {
                must(!$arg->name && $param->flags && !$param->variadic && !$param->default &&
                    $arg->value instanceof E\Variable && is_string($key=$arg->value->name) &&
                    isset($this->variables[$key]) && !isset($this->references[$key]) &&
                    !array_filter($new->args,static fn($a)=>$a->name!==null),$arg,'promoted constructor input');
                // Retain a PHP object handle so an application callback can
                // mutate the promoted property after the constructor returns.
                $cell = $this->variables[$key];
                if (!str_starts_with($cell,'_promoted_')) {
                    $boxed = $this->invoke('(object)["value"=>$args[0]]',[$this->value($arg->value)]);
                    $cell = '_promoted_'.count($this->lines);
                    $this->lines[] = "let $cell = $boxed;";
                    $this->variables[$key] = $cell;
                }
                $input = new E\PropertyFetch($input,'value');
                $values[] = $cell.'.clone()';
                $promoted[$index] = true;
            } else $values[] = $this->value($arg->value);
            $arguments[] = new PhpParser\Node\Arg($input,name:$arg->name);
        }
        // Identical class bodies at distinct source sites have different PHP identities.
        $site = $this->objectSites[$new] ??= count($this->objectSites);
        $source = $new->class;
        if ($promoted) {
            $source = clone $source;
            foreach ($source->stmts as $index=>$member) if ($member===$ctor) {
                $copy = clone $member;
                foreach ($promoted as $position=>$_) {
                    $copy->params[$position] = clone $member->params[$position];
                    $copy->params[$position]->setAttribute('promotedCell',true);
                }
                $source->stmts[$index] = $copy;
            }
        }
        // A wrapper around an application trait may invoke its own domain
        // guards. These calls do not count as assertions in the Rust test.
        $uses = $source->getTraitUses();
        if (!$source->extends && count($uses)===1 && count($uses[0]->traits)===1 &&
            !$uses[0]->adaptations && str_starts_with($this->name($uses[0]->traits[0]),'\\App\\')) {
            $visitor = new class($source) extends PhpParser\NodeVisitorAbstract {
                public function __construct(private T\Class_ $source) {}
                public function enterNode(PhpParser\Node $node) {
                    if ($node instanceof T\Class_) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                    if ($node instanceof E\MethodCall && $node->var instanceof E\Variable &&
                        $node->var->name==='this' && $node->name instanceof Identifier &&
                        str_starts_with((string)$node->name,'assert') && !$this->source->getMethod((string)$node->name))
                        $node->setAttribute('domainGuard',true);
                    return null;
                }
            };
            $source = clone $source;
            $source->stmts = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse($source->stmts);
        }
        $class = $this->doubleNode($source);
        $body = $pp->prettyPrintExpr(new E\New_($class,$arguments));
        return $this->invoke("/* double $site */ ".$body,$values);
    }

    private function doubleNode(mixed $node, bool $type = false): mixed
    {
        if (is_array($node)) return array_map(fn($item)=>$this->doubleNode($item,$type),$node);
        if (!$node instanceof PhpParser\Node) return $node;
        if ($node instanceof E\ArrayDimFetch && $node->var instanceof E\Variable && $node->var->name==='GLOBALS' &&
            $node->dim instanceof S\String_ && preg_match('/^__[a-z][a-z0-9_]+$/D',$node->dim->value))
            return new E\ArrayDimFetch(new E\StaticPropertyFetch(new Name\FullyQualified('PestRustUnit\Registry'),'testGlobals'),$node->dim);
        if ($node instanceof E\New_ && $node->class instanceof T\Class_ &&
            $node->class->extends && $this->name($node->class->extends,true)==='\PDO' && count($node->args)===1 &&
            $node->args[0]->value instanceof S\String_ && $node->args[0]->value->value==='sqlite::memory:' &&
            !$node->class->getMethod('__construct')) {
            $node=clone $node;
            $node->class=clone $node->class;
            $node->class->extends=clone $node->class->extends;
            $node->class->extends->setAttribute('inMemoryParent',true);
        }
        if ($node instanceof T\ClassMethod && (string)$node->name==='stream_open' && count($node->params)===4 &&
            $node->params[3]->byRef) {
            // The stream wrapper protocol keeps this output argument inside PHP.
            $node = clone $node;
            $node->params[3] = clone $node->params[3];
            $node->params[3]->setAttribute('streamOutput',true);
        }
        // A method can keep an unused reference required by its interface.
        // Parameter names referenced indirectly via compact are excluded.
        if ($node instanceof T\ClassMethod && !$node->byRef && $node->stmts) {
            $node=clone $node;
            foreach ($node->params as $i=>$param) {
                if (!$param->byRef || $param->flags || $param->variadic || !is_string($name=$param->var->name)) continue;
                if (count($node->stmts)===1 && $node->stmts[0] instanceof T\Return_ &&
                    (($forward=$node->stmts[0]->expr) instanceof E\MethodCall || $forward instanceof E\StaticCall) &&
                    $forward->name instanceof Identifier && !$node->isStatic() &&
                    (($forward instanceof E\MethodCall && $forward->var instanceof E\Variable && $forward->var->name==='this') ||
                    ($forward instanceof E\StaticCall && $forward->class instanceof Name && (string)$forward->class==='parent')) &&
                    ($forward->args[$i]->value ?? null) instanceof E\Variable && $forward->args[$i]->value->name===$name) {
                    $this->forwardOutputs[(string)$node->name][$i]=true;
                    $node->params[$i]=clone $param;
                    $node->params[$i]->setAttribute('boundOutput',true);
                    continue;
                }
                if ((new PhpParser\NodeFinder)->findFirst($node->stmts,static fn($n)=>
                    ($n instanceof E\Variable && (!is_string($n->name) || $n->name===$name)) ||
                    ($n instanceof S\String_ && $n->value===$name) ||
                    called($n,['func_get_args','func_get_arg','get_defined_vars']))) continue;
                $node->params[$i]=clone $param;
                $node->params[$i]->setAttribute('unusedReference',true);
            }
        }
        // A no-op implementation can keep the interface's array reference.
        // No write can escape into a copy held by Rust.
        if ($node instanceof T\ClassMethod && $node->stmts===[] && !$node->byRef &&
            $node->returnType instanceof Identifier && (string)$node->returnType==='void' &&
            count($node->params)===1 && !$node->params[0]->flags && !$node->params[0]->variadic &&
            $node->params[0]->byRef && $node->params[0]->type instanceof Identifier &&
            (string)$node->params[0]->type==='array') {
            $node = clone $node;
            $node->params[0] = clone $node->params[0];
            $node->params[0]->setAttribute('localArrayOutput',true);
        }
        if ($node instanceof PhpParser\Node\Param) must(!$node->byRef || $node->getAttribute('unusedReference') || $node->getAttribute('streamOutput') ||
            $node->getAttribute('boundOutput') || $node->getAttribute('localArrayOutput') || $node->getAttribute('promotedCell'),
            $node,'reference parameter in double');
        if ($node instanceof Name) {
            if ($node->getAttribute('inMemoryParent')) return new Name\FullyQualified('PDO');
            if ($node->isSpecialClassName()) return clone $node;
            return new Name\FullyQualified(ltrim($this->name($node,$type),'\\'));
        }
        if ($node instanceof E\ConstFetch) {
            $name = (string)$node->name;
            if ($node->name->isUnqualified() && isset($this->constants[$name])) {
                return $this->doubleNode($this->constants[$name]);
            }
            if (in_array($name,self::BUILTIN_CONSTANTS,true)) return new E\ConstFetch(new Name\FullyQualified($name));
            must(in_array(strtolower((string)$node->name),['true','false','null'],true),$node,'external constant in double');
            return clone $node;
        }
        if (called($node,['file_put_contents'])) {
            argsOf($node,2);
            $this->privateTemp = true;
            return new E\StaticCall(new Name\FullyQualified('PestRustUnit\\TemporaryFiles'),'write',
                $this->doubleNode($node->args));
        }
        if ($node instanceof E\FuncCall && $node->name instanceof Name && $node->name->isUnqualified() &&
            isset($this->helpers[(string)$node->name])) {
            // Inline a file-local factory only if its entire body constructs a
            // double. Visit the body with the same checks as its caller.
            $name = (string)$node->name;
            [$factory,$imports] = $this->helpers[$name];
            // Imported scalar and record helpers may be inlined after checking
            // their complete body. Keep class resolution local to the helper.
            if ($imports!==null && $factory instanceof T\Function_ && !$factory->byRef && !$factory->attrGroups &&
                count($factory->params)===1 && !$factory->params[0]->byRef && !$factory->params[0]->variadic &&
                !$factory->params[0]->default && !$factory->params[0]->attrGroups &&
                count($factory->stmts)>=1 && count($factory->stmts)<=2 &&
                $factory->stmts[count($factory->stmts)-1] instanceof T\Return_ &&
                ($factory->stmts[count($factory->stmts)-1]->expr instanceof E\Ternary ||
                    (called($factory->stmts[count($factory->stmts)-1]->expr,['array_map','array_slice']) &&
                        (count($factory->stmts)===1 || called($factory->stmts[0]->expr ?? null,['preg_match_all'])))) && !isset($this->expanding[$name])) {
                argsOf($node,1);
                $previous=$this->imports;
                $this->expanding[$name]=true;
                try {
                    $this->imports=$imports;
                    $fn=new E\Closure(['static'=>true,'params'=>$factory->params,
                        'returnType'=>$factory->returnType,'stmts'=>$factory->stmts]);
                    $closure=$this->doubleNode($fn);
                } finally {
                    $this->imports=$previous;
                    unset($this->expanding[$name]);
                }
                return new E\FuncCall($closure,$this->doubleNode($node->args));
            }
            if ($imports===null && $factory instanceof T\Function_ && !$factory->byRef && !$factory->attrGroups &&
                count($factory->params)<=1 && $factory->returnType && count($factory->stmts)===1 &&
                $factory->stmts[0] instanceof T\Return_ && ($factory->stmts[0]->expr instanceof E\MethodCall ||
                    $factory->stmts[0]->expr instanceof E\PropertyFetch) && !isset($this->expanding[$name]) &&
                !array_filter($factory->params,fn($p)=>$p->byRef || $p->variadic || $p->attrGroups || $p->default)) {
                argsOf($node,count($factory->params));
                $this->expanding[$name]=true;
                try {
                    $fn=new E\Closure(['static'=>true,'params'=>$factory->params,
                        'returnType'=>$factory->returnType,'stmts'=>$factory->stmts]);
                    $closure=$this->doubleNode($fn);
                } finally { unset($this->expanding[$name]); }
                return new E\FuncCall($closure,$this->doubleNode($node->args));
            }
            must($imports===null && $factory instanceof T\Function_ && !$factory->byRef && !$factory->attrGroups &&
                count($factory->params)===1 && !$factory->params[0]->byRef && !$factory->params[0]->variadic &&
                $factory->params[0]->type instanceof Identifier && (string)$factory->params[0]->type==='array' &&
                !$factory->params[0]->default && !$factory->params[0]->attrGroups &&
                $factory->returnType instanceof Name && count($factory->stmts)===1 &&
                $factory->stmts[0] instanceof T\Return_ && $factory->stmts[0]->expr instanceof E\New_ &&
                $factory->stmts[0]->expr->class instanceof T\Class_ && !isset($this->expanding[$name]),
                $node,'unsupported double factory');
            argsOf($node,1);
            $this->expanding[$name] = true;
            try {
                $fn = new E\Closure(['static'=>true,'params'=>$factory->params,
                    'returnType'=>$factory->returnType,'stmts'=>$factory->stmts]);
                return new E\FuncCall($this->doubleNode($fn),$this->doubleNode($node->args));
            } finally {
                unset($this->expanding[$name]);
            }
        }
        if ($node instanceof E\FuncCall) {
            if ($node->name instanceof E\Variable || $node->name instanceof E\PropertyFetch) {
                $closure = new E\FuncCall(new Name\FullyQualified('PestRustUnit\\asClosure'),[
                    new PhpParser\Node\Arg($this->doubleNode($node->name)),
                ]);
                return new E\FuncCall($closure,$this->doubleNode($node->args));
            }
            if (called($node,['fopen'])) {
                [$path,$mode]=argsOf($node,2);
                must($path instanceof S\String_ && preg_match('~^[a-z][a-z0-9]{2,40}://[a-zA-Z0-9_-]+$~D',$path->value) &&
                    $mode instanceof S\String_ && $mode->value==='rb',$node,'fixture stream read');
                return new E\StaticCall(new Name\FullyQualified('PestRustUnit\\FixtureStreams'),'readFixture',
                    [new PhpParser\Node\Arg($path)]);
            }
            must(called($node,[...self::FUNCTIONS,'sort','preg_match','preg_match_all','assert','hash_init','hash_update','hash_final','array_shift','abort','compact','end','reset']) &&
                !isset($this->helpers[(string)$node->name]),$node,'unsupported function in double');
            $copy = clone $node;
            $copy->name = new Name\FullyQualified((string)$node->name);
            $copy->args = $this->doubleNode($node->args);
            return $copy;
        }
        // Keep the command status assertion inside the double's control flow.
        if ($node instanceof E\MethodCall && $node->name instanceof Identifier && (string)$node->name==='toBe' &&
            called($node->var,['expect']) && count($node->var->args)===1 &&
            ($cmd=$node->var->args[0]->value) instanceof E\StaticCall && $cmd->class instanceof Name &&
            $cmd->name instanceof Identifier && (string)$cmd->name==='call' &&
            $this->name($cmd->class)==='\Illuminate\Support\Facades\Artisan') {
            [$status]=argsOf($node,1);
            must($status instanceof S\Int_,$node,'expected command exit code');
            return new E\StaticCall(new Name\FullyQualified('PHPUnit\Framework\Assert'),'assertSame',
                [new PhpParser\Node\Arg($status),new PhpParser\Node\Arg($this->doubleNode($cmd))]);
        }
        if ($node instanceof E\MethodCall || $node instanceof E\NullsafeMethodCall || $node instanceof E\StaticCall) {
            must($node->name instanceof Identifier &&
                ($node->getAttribute('domainGuard') || ($node instanceof E\MethodCall && !$node->args &&
                    in_array((string)$node->name,['assertOk','assertCreated'],true) && $node->var instanceof E\MethodCall &&
                    $node->var->name instanceof Identifier && in_array((string)$node->var->name,['jsonApi','postJson','patchJson'],true)) || !preg_match('/^(assert|expect|mock|should|markTest|fail$|toHave|toBe|toContain|toMatch)/i',(string)$node->name)),
                $node,'test operation in double');
        }
        if ($node instanceof E\New_ || $node instanceof E\StaticCall || $node instanceof E\ClassConstFetch ||
            $node instanceof E\StaticPropertyFetch || $node instanceof E\Instanceof_) {
            must($node->class instanceof Name ||
                ($node instanceof E\ClassConstFetch && $node->name instanceof Identifier && (string)$node->name==='class' &&
                    $node->class instanceof E\StaticCall) ||
                ($node instanceof E\New_ && $node->class instanceof T\Class_ && !$node->class->name),
                $node,'dynamic class in double');
        }
        if ($node instanceof T\Static_ && count($node->vars)===1 && $node->vars[0]->default instanceof S\Int_) {
            // Method-local statics must start fresh for every test.
            $this->privateTemp = true;
            return clone $node;
        }
        if ($node instanceof PhpParser\Node\Stmt) {
            must($node instanceof T\Class_ || $node instanceof T\ClassMethod || $node instanceof T\Property ||
                $node instanceof T\ClassConst || $node instanceof T\TraitUse || $node instanceof T\TraitUseAdaptation ||
                $node instanceof T\Return_ || $node instanceof T\Expression || $node instanceof T\If_ ||
                $node instanceof T\For_ || $node instanceof T\Else_ || $node instanceof T\ElseIf_ || $node instanceof T\Foreach_ ||
                $node instanceof T\TryCatch || $node instanceof T\Catch_ || $node instanceof T\Finally_ ||
                $node instanceof T\Continue_ || $node instanceof T\Break_ || $node instanceof T\While_ || $node instanceof T\Unset_ || $node instanceof T\Nop,$node,'unsupported statement in double');
        }
        must(!($node instanceof S\MagicConst || $node instanceof E\Eval_ || $node instanceof E\Include_ ||
            $node instanceof E\Exit_ || $node instanceof E\ShellExec || $node instanceof E\Print_ ||
            $node instanceof PhpParser\Node\AttributeGroup),$node,'unsupported expression in double');
        $copy = clone $node;
        $copy->setAttribute('comments',[]);
        foreach ($node->getSubNodeNames() as $key) {
            $copy->$key = $this->doubleNode($node->$key,in_array($key,['type','types','returnType'],true));
        }
        return $copy;
    }
}
