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
    private array $fixtureClasses = [];
    private array $sharedDatasets = [];
    private array $fixtureHashes = [];
    private array $fakeCounters = [];
    private array $traitSources = [];
    private array $activeTraitMethods = [];
    private array $architectureChecks = [];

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

    // A trait declared and installed in one file is a group of typed
    // test helpers. Resolve calls before registration, keeping local imports.
    private function localTestTraits(array $tree): array
    {
        $traits=[];
        foreach ($tree as $i=>$stmt) if ($stmt instanceof T\Trait_ && !$stmt->attrGroups)
            $traits[(string)$stmt->name]=[$i,$stmt];
        if (!$traits) return $tree;
        $methods=[];
        foreach ($tree as $i=>$stmt) {
            if (!$stmt instanceof T\Expression || !called($stmt->expr,['uses']) || count($stmt->expr->args)!==1) continue;
            [$arg]=argsOf($stmt->expr,1);
            if (!$arg instanceof E\ClassConstFetch || !$arg->class instanceof Name || !$arg->class->isUnqualified() ||
                !$arg->name instanceof Identifier || (string)$arg->name!=='class' || !isset($traits[(string)$arg->class])) continue;
            [$index,$trait]=$traits[(string)$arg->class];
            foreach ($trait->stmts as $method) {
                must($method instanceof T\ClassMethod && !$method->isStatic() && !$method->byRef && !$method->attrGroups &&
                    $method->stmts && !isset($methods[(string)$method->name]),$method,'local trait method');
                $methods[(string)$method->name]='@local_'.$trait->name.'_'.$method->name;
            }
            unset($tree[$i],$tree[$index]);
            $visitor=new class($methods) extends PhpParser\NodeVisitorAbstract {
                public function __construct(private array $methods) {}
                public function enterNode(PhpParser\Node $node) {
                    if ($node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                    if ($node instanceof E\MethodCall && $node->var instanceof E\Variable && $node->var->name==='this' &&
                        $node->name instanceof Identifier && isset($this->methods[(string)$node->name]))
                        return new E\FuncCall(new Name($this->methods[(string)$node->name]),$node->args,$node->getAttributes());
                    return null;
                }
            };
            $rewrite=new PhpParser\NodeTraverser($visitor);
            foreach ($trait->stmts as $method)
                $this->helpers[$methods[(string)$method->name]]=[$rewrite->traverse([$method])[0],null,$this->strict];
            return $rewrite->traverse(array_values($tree));
        }
        return $tree;
    }

    // Each function of the plugin only forwards its arguments to the method of the test case with its name.
    private const LARAVEL_FUNCTIONS = '/^Pest\\\\Laravel\\\\[a-zA-Z]+$/D';
    // The same for Livewire: `livewire($name, $parameters)` is `Livewire::test($name, $parameters)`.
    private const LIVEWIRE_FUNCTION = 'Pest\\Livewire\\livewire';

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
                $functions[$alias] = $name;
            }
            if ($keep) $stmt->uses = $keep;
            else unset($tree[$index]);
        }
        $visitor = new class($functions,self::LARAVEL_FUNCTIONS,self::LIVEWIRE_FUNCTION) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $functions, private string $laravel, private string $livewire) {}
            public function leaveNode(PhpParser\Node $node) {
                if (!$node instanceof E\FuncCall || !$node->name instanceof Name) return null;
                if ($node->name instanceof Name\FullyQualified &&
                    (preg_match($this->laravel,(string)$node->name) || (string)$node->name===$this->livewire)) {
                    $name = (string)$node->name;
                } elseif ($node->name->isUnqualified()) {
                    $name = $this->functions[strtolower((string)$node->name)] ?? null;
                } else return null;
                if (!$name) return null;
                // `use function PHPUnit\Framework\assertSame` is the check of the test case. Any other one is itself.
                if (preg_match('/^PHPUnit\\\\Framework\\\\(assert[a-zA-Z]+)$/D',$name,$check) && !$node->isFirstClassCallable())
                    return new E\MethodCall(new E\Variable('this'),$check[1],$node->args,$node->getAttributes());
                if (!preg_match($this->laravel,$name) && $name!==$this->livewire) {
                    $node->name = str_contains($name,'\\') ? new Name\FullyQualified($name) : new Name($name);
                    return $node;
                }
                must(!$node->isFirstClassCallable(),$node,'imported function callable');
                if ($name===$this->livewire)
                    return new E\StaticCall(new Name\FullyQualified('Livewire\\Livewire'),'test',$node->args,$node->getAttributes());
                return new E\MethodCall(new E\FuncCall(new Name('test')), substr($name,strrpos($name,'\\')+1), $node->args, $node->getAttributes());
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
        if ($this->pestVisits) $tree = $this->lowerVisits($tree,$path);
        $file = realpath($path);
        if ($file===false) throw new InvalidArgumentException('Cannot resolve unit source');
        return (new PhpParser\NodeTraverser(new SourcePlace($file,false)))->traverse($tree);
    }

    public function helperHashes(): array
    {
        return $this->fixtureHashes;
    }

    private array $declarationFiles=[];
    private array $helperFiles = []; // path => SHA-256
    private array $declarations = []; // of the helper files: [words of the name, file, words of the code]

    // The names, strings and numbers of some PHP code, without its variables and comments.
    private static function words(string $code): array
    {
        $words = [];
        foreach (PhpToken::tokenize($code) as $token) {
            if (!$token->is([T_VARIABLE,T_COMMENT,T_DOC_COMMENT]) && preg_match_all('/[\w\x80-\xff]+/',$token->text,$found))
                $words += array_fill_keys($found[0],true);
        }
        return $words;
    }

    // Everything of a helper file that a test can use by its name.
    private function indexDeclarations(array $tree, string $source, string $path): void
    {
        $add = function (string $name, PhpParser\Node $node) use ($source,$path): void {
            preg_match_all('/[\w\x80-\xff]+/',$name,$words);
            $this->declarations[] = [$words[0],$path,self::words('<?php '.substr($source,$node->getStartFilePos(),
                $node->getEndFilePos()-$node->getStartFilePos()+1))];
        };
        foreach ($tree as $stmt) {
            $stmt = $this->unwrapGuardedHelper($stmt);
            if ($stmt instanceof T\Namespace_) $this->indexDeclarations($stmt->stmts,$source,$path);
            elseif ($stmt instanceof T\Function_) $add((string)$stmt->name,$stmt);
            elseif ($stmt instanceof T\Const_) foreach ($stmt->consts as $constant) $add((string)$constant->name,$constant);
            elseif ($stmt instanceof T\ClassLike) {
                $add((string)$stmt->name,$stmt);
                // A test calls the method of a fake without the name of its class.
                foreach ($stmt->getMethods() as $method) if (str_starts_with((string)$method->name,'assert')) $add((string)$method->name,$stmt);
            } elseif ($stmt instanceof T\Expression && ($stmt->expr instanceof E\FuncCall || $stmt->expr instanceof E\MethodCall) &&
                (called($stmt->expr,['dataset']) || ($stmt->expr->name instanceof Identifier && (string)$stmt->expr->name==='extend')) &&
                ($stmt->expr->args[0]->value ?? null) instanceof S\String_) $add($stmt->expr->args[0]->value->value,$stmt);
        }
    }

    // The helper files whose declarations some PHP code names, by itself or through other helpers.
    private function namedHelpers(array $words): array
    {
        $files = [];
        $left = $this->declarations;
        do {
            $before = count($left);
            foreach ($left as $i=>[$name,$path,$code]) {
                if (array_diff_key(array_flip($name),$words)) continue;
                $files[$path] = $this->helperFiles[$path];
                $words += $code;
                unset($left[$i]);
            }
        } while (count($left)<$before);
        return $files;
    }

    public function __construct(array $paths = [], private readonly bool $suiteSource = false)
    {
        global $parser;
        $this->browserPage = in_array('--browser-page',$paths,true);
        $this->pestVisits = $this->browserPage || in_array('--pest-visits',$paths,true);
        foreach ($paths as $path) {
            if ($path==='--browser-page' || $path==='--pest-visits') continue;
            if ($path==='--preserve-inactive') { $this->preserveInactive = true; continue; }
            if (str_starts_with($path,'--sources=')) {
                $this->indexSources(substr($path,10));
                continue;
            }
            if (!is_file($path)) throw new InvalidArgumentException('Missing helper source');
            $source = file_get_contents($path);
            $this->fixtureHashes[] = $this->helperFiles[$path] = hash('sha256',$source);
            $tree = $this->sourceTree($source,$path);
            $this->indexDeclarations($tree,$source,$path);
            foreach ($tree as $entry) {
                if (!$entry instanceof T\Use_ || $entry->type!==T\Use_::TYPE_FUNCTION) continue;
                $tree=$this->lowerLaravelImports($tree);
                break;
            }
            if ($tree && !array_filter($tree,static fn($s)=>!($s instanceof T\Function_ ||
                $s instanceof T\Use_ || $s instanceof T\GroupUse || $s instanceof T\Nop ||
                ($s instanceof T\Const_ && !array_filter($s->consts,static fn($c)=>!($c->value instanceof S\Int_ || $c->value instanceof S\String_))) ||
                ($s instanceof T\Declare_ && !$s->stmts && count($s->declares)===1 &&
                    (string)$s->declares[0]->key==='strict_types'))))
                $this->declarationFiles[realpath($path)]=true;
            $imports = [];
            $strict = false;
            foreach ($tree as $stmt) {
                if ($stmt instanceof T\Namespace_) {
                    if ($stmt->name && (string)$stmt->name==='Tests\\Support\\Arch') {
                        $this->indexArchitectureChecks($stmt,hash('sha256',$source));
                        continue;
                    }
                    if ($stmt->name && (string)$stmt->name==='Tests\\Support\\Traits') {
                        $this->indexTraitSource($stmt,$strict,hash('sha256',$source));
                        continue;
                    }
                    if (!$stmt->name || !str_starts_with((string)$stmt->name,'Tests\\Support\\Fakes\\')) {
                        throw new DomainException('Expected global helper file, test trait or test fake');
                    }
                    $this->indexFakeCounters($stmt,hash('sha256',$source));
                    continue;
                }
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
                if ($stmt instanceof T\Expression && called($stmt->expr,['dataset'])) {
                    [$key,$rows] = argsOf($stmt->expr,2);
                    $key = lit($key);
                    must(!isset($this->sharedDatasets[$key]) && $rows instanceof E\Array_ &&
                        $this->literalValue($rows),$stmt,'expected unique literal shared dataset');
                    $this->sharedDatasets[$key] = $rows;
                }
                $this->indexBrowserTimeout($stmt,$imports);
                if ($stmt instanceof T\Expression && $stmt->expr instanceof E\MethodCall) {
                    $this->indexBrowserSettings($stmt->expr);
                    $this->indexCaseClasses($stmt->expr,$imports,$path);
                    $this->indexExtension($stmt->expr,$imports,$strict);
                }
                if ($stmt instanceof T\Class_ && $stmt->name && $stmt->isFinal() && $stmt->implements) {
                    // The bootstrap loads explicitly supplied helper files.
                    $this->fixtureClasses[(string)$stmt->name] = true;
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

    // Keep source inspection in the explicitly supplied PHP service. Only
    // accept a fixed, unconditional suffix of empty-list checks. A runtime
    // count also catches early returns that bypass the suffix.
    private function indexArchitectureChecks(T\Namespace_ $scope, string $hash): void
    {
        $finder = new PhpParser\NodeFinder;
        foreach ($scope->stmts as $stmt) {
            if (!$stmt instanceof T\Class_ || !$stmt->name || !$stmt->isFinal()) continue;
            foreach ($stmt->getMethods() as $method) {
                if (!$method->isStatic() || !$method->isPublic() || $method->byRef ||
                    !$method->returnType instanceof Identifier || (string)$method->returnType!=='void' ||
                    !str_starts_with((string)$method->name,'assert')) continue;
                foreach ($method->params as $param) if ($param->byRef) continue 2;
                $body = $this->functionBody($method->stmts);
                $count = 0;
                foreach (array_reverse($body) as $line) {
                    if (!$line instanceof T\Expression || !$line->expr instanceof E\MethodCall) break;
                    $check = $line->expr;
                    if (!$check->name instanceof Identifier || (string)$check->name!=='toBeEmpty' ||
                        !called($check->var,['expect']) || count($check->var->args)!==1 ||
                        count($check->args)>1 || $check->isFirstClassCallable()) break;
                    ++$count;
                }
                if (!$count || count($finder->find($body,static fn($node)=>called($node,['expect'])))!==$count) continue;
                $symbol = '\\'.$scope->name.'\\'.$stmt->name.'::'.$method->name;
                must(!isset($this->architectureChecks[$symbol]),$method,'duplicate architecture check');
                $this->architectureChecks[$symbol] = [$hash,$count];
            }
        }
    }

    private function architectureCheck(E\StaticCall $call, string $symbol): void
    {
        [$hash,$count] = $this->architectureChecks[$symbol];
        must(!$call->isFirstClassCallable(),$call,'architecture assertion callable');
        $id = '_arch_'.count($this->lines);
        $detail = quoteRs($symbol.' at PHP line '.$call->getStartLine());
        $this->lines[] = "let $id = app.register(|_, args| {";
        $this->lines[] = 'let [Array(rows), Text(message)] = args.as_slice() else { return Err("expected list and diagnostic".into()); };';
        $this->lines[] = 'assert!(rows.is_empty(), "{} - {}", '.$detail.', String::from_utf8_lossy(message));';
        $this->lines[] = 'Ok(Null) });';
        $target = 'ArchitectureChecks::run('.var_export($symbol,true).','.var_export($hash,true).
            ','.$count.',$args[0], static fn() => '.$symbol;
        $arguments = [$id];
        $parts = [];
        foreach ($call->args as $arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->byRef && !$arg->unpack,$call,'architecture argument');
            $parts[] = ($arg->name ? $arg->name.': ' : '').'$args['.count($arguments).']';
            $arguments[] = $this->value($arg->value);
        }
        $this->invoke($target.'('.implode(', ',$parts).'))',$arguments);
        $this->recordCheck($count);
    }

    // Index explicitly supplied trait definitions without importing them into
    // unrelated cases. Only uses(...) in the current file activates a method.
    private function indexTraitSource(T\Namespace_ $scope, bool $strict, string $hash): void
    {
        $imports = [];
        foreach ($scope->stmts as $stmt) {
            if ($stmt instanceof T\Nop) continue;
            if ($stmt instanceof T\Use_ || $stmt instanceof T\GroupUse) {
                foreach ($stmt->uses as $use) {
                    must(($use->type ?: $stmt->type)===T\Use_::TYPE_NORMAL,$use,'trait function import');
                    $alias = strtolower((string)$use->getAlias());
                    must(!isset($imports[$alias]),$use,'duplicate trait import');
                    $imports[$alias] = ($stmt instanceof T\GroupUse ? $stmt->prefix.'\\':'').$use->name;
                }
                continue;
            }
            must($stmt instanceof T\Trait_ && !$stmt->getTraitUses(),$stmt,'expected a standalone test trait');
            $type = $scope->name.'\\'.$stmt->name;
            must(!isset($this->traitSources[$type]),$stmt,'duplicate test trait');
            $this->traitSources[$type] = [$stmt->getMethods(),$imports,$strict,$hash];
        }
    }

    private function activateTraits(): void
    {
        $this->activeTraitMethods = [];
        if (!$this->traitSources) return;
        foreach ($this->required as $requirement) {
            $type = ltrim($this->name($requirement,true),'\\');
            if (!isset($this->traitSources[$type])) continue;
            [$methods,$imports,$strict,$hash] = $this->traitSources[$type];
            foreach ($methods as $method) {
                if ($method->isStatic() || $method->isAbstract()) continue;
                $name = (string)$method->name;
                $key = $type.'::'.$name;
                must(!isset($this->activeTraitMethods[$name]),$method,'ambiguous test trait method');
                $this->helpers[$key] = [$method,$imports,$strict];
                $this->activeTraitMethods[$name] = [$key,$type,$hash,$method->getStartLine()];
            }
        }
    }

    private function traitCall(E\MethodCall $call, string $name): string
    {
        [$key,$type,$hash,$line] = $this->activeTraitMethods[$name];
        must(!$call->isFirstClassCallable(),$call,'trait method callable');
        $this->context = true;
        $this->invoke('requireTraitMethod('.var_export($type,true).','.var_export($name,true).
            ','.var_export($hash,true).','.$line.')',[]);
        return $this->helper(new E\FuncCall(new Name($name),$call->args,$call->getAttributes()),$key);
    }

    // Explicit helper inputs only. Read the fake's call log without running
    // its Pest method. Never substitute a count for a more complex assertion.
    private function indexFakeCounters(T\Namespace_ $scope, string $hash): void
    {
        global $pp;
        $imports = [];
        foreach ($scope->stmts as $stmt) {
            if ($stmt instanceof T\Use_ && $stmt->type===T\Use_::TYPE_NORMAL) {
                foreach ($stmt->uses as $use) $imports[(string)$use->getAlias()] = (string)$use->name;
                continue;
            }
            if (!$stmt instanceof T\Class_ || !$stmt->name) continue;
            $class = $scope->name.'\\'.$stmt->name;
            foreach ($stmt->getMethods() as $method) {
                $name = (string)$method->name;
                if (!$method->isPublic() ||
                    $method->isStatic() || $method->byRef || !$method->returnType instanceof Identifier ||
                    (string)$method->returnType!=='void') continue;
                if ($name==='assertCalledTimes' && count($method->params)===1 &&
                    count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\If_) {
                    $branch = $method->stmts[0];
                    $param = $method->params[0];
                    if ($branch->else || $branch->elseifs || count($branch->stmts)!==1 ||
                        !$branch->cond instanceof E\BinaryOp\NotIdentical ||
                        !$param->type instanceof Identifier || (string)$param->type!=='int' ||
                        $param->byRef || $param->variadic || $param->default) continue;
                    $field = $branch->cond->left;
                    $expected = $param->var->name;
                    $throw = $branch->stmts[0]->expr ?? null;
                    if (!$field instanceof E\PropertyFetch || !$field->var instanceof E\Variable ||
                        $field->var->name!=='this' || !$field->name instanceof Identifier ||
                        !$branch->cond->right instanceof E\Variable || $branch->cond->right->name!==$expected ||
                        !$branch->stmts[0] instanceof T\Expression || !$throw instanceof E\Throw_ ||
                        !$throw->expr instanceof E\New_ || !$throw->expr->class instanceof Name) continue;
                    $type = $throw->expr->class;
                    $className = $type->isFullyQualified() ? (string)$type : ($imports[(string)$type] ?? '');
                    $property = $stmt->getProperty((string)$field->name);
                    if ($className!=='PHPUnit\\Framework\\AssertionFailedError' || !$property ||
                        $property->isStatic() || !$property->type instanceof Identifier ||
                        (string)$property->type!=='int' || !empty($property->hooks)) continue;
                    try {
                        [$format] = argsOf($throw->expr,1);
                        if (!called($format,['sprintf'])) continue;
                        [$template,$want,$seen] = argsOf($format,3);
                    } catch (DomainException) { continue; }
                    if (!$template instanceof S\String_ || !$want instanceof E\Variable ||
                        $want->name!==$expected || !$seen instanceof E\PropertyFetch ||
                        $pp->prettyPrintExpr($seen)!==$pp->prettyPrintExpr($field)) continue;
                    $read = $pp->prettyPrintExpr($field);
                    $closure = 'function (int $'.$expected.') { return ['.$read.', $'.$expected.', '.
                        $read.' !== $'.$expected.' ? \\'.$pp->prettyPrintExpr($format).' : ""]; }';
                    $this->fakeCounters[$name][$class] = [$hash,$closure];
                    continue;
                }
                if ($name==='assertCounterValue' && count($method->params)===1 &&
                    count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Expression) {
                    $check = $method->stmts[0]->expr;
                    $param = $method->params[0];
                    if (!$param->type instanceof Identifier || (string)$param->type!=='int' ||
                        $param->byRef || $param->variadic || $param->default ||
                        !$check instanceof E\MethodCall || !$check->name instanceof Identifier ||
                        (string)$check->name!=='toBe' || !called($check->var,['expect'])) continue;
                    try {
                        [$field] = argsOf($check->var,1);
                        $args = argsOf($check,count($check->args)===2 ? 2 : 1);
                    } catch (DomainException) { continue; }
                    $expected = $param->var->name;
                    if (!$args[0] instanceof E\Variable || $args[0]->name!==$expected ||
                        !$field instanceof E\PropertyFetch || !$field->var instanceof E\Variable ||
                        $field->var->name!=='this' || !$field->name instanceof Identifier) continue;
                    $property = $stmt->getProperty((string)$field->name);
                    if (!$property || $property->isStatic() || !$property->type instanceof Identifier ||
                        (string)$property->type!=='int' || !empty($property->hooks)) continue;
                    $message = $args[1] ?? new S\String_('');
                    if (!$message instanceof S\String_ && !$message instanceof S\InterpolatedString) continue;
                    foreach ($message->parts ?? [] as $part) {
                        if ($part instanceof PhpParser\Node\InterpolatedStringPart ||
                            ($part instanceof E\Variable && $part->name===$expected) ||
                            ($part instanceof E\PropertyFetch && $part->var instanceof E\Variable &&
                            $part->var->name==='this' && $part->name instanceof Identifier &&
                            (string)$part->name===(string)$field->name)) continue;
                        continue 2;
                    }
                    $closure = 'function (int $'.$expected.') { return ['.$pp->prettyPrintExpr($field).
                        ', $'.$expected.', '.$pp->prettyPrintExpr($message).']; }';
                    $this->fakeCounters[$name][$class] = [$hash,$closure];
                    continue;
                }
                if (!preg_match('/^assert(?:[A-Z].*Called(?:For)?|Generated|Notified)$/D',$name) ||
                    (in_array($name,['assertGenerated','assertNotified'],true) && count($method->params)!==1) ||
                    count($method->stmts ?? [])!==2 || !in_array(count($method->params),[1,2],true)) continue;
                [$first,$last] = $method->stmts;
                $set = $first->expr ?? null;
                $check = $last->expr ?? null;
                if (!$first instanceof T\Expression || !$last instanceof T\Expression ||
                    !$set instanceof E\Assign || !$set->var instanceof E\Variable || !is_string($set->var->name) ||
                    !called($set->expr,['count']) || !$check instanceof E\MethodCall ||
                    !$check->name instanceof Identifier || (string)$check->name!=='toBe' ||
                    !called($check->var,['expect'])) continue;
                $params = $method->params;
                $times = $params[count($params)-1];
                if (!$times->type instanceof Identifier || (string)$times->type!=='int' ||
                    $times->byRef || $times->variadic || ($times->default && !$times->default instanceof S\Int_)) continue;
                $actual = $set->var->name;
                $expected = $times->var->name;
                if ($actual===$expected) continue;
                try {
                    [$subject] = argsOf($check->var,1);
                    $args = argsOf($check,count($check->args)===2 ? 2 : 1);
                    [$items] = argsOf($set->expr,1);
                    if (!$subject instanceof E\Variable || $subject->name!==$actual ||
                        !$args[0] instanceof E\Variable || $args[0]->name!==$expected) continue;
                    $signature = '';
                    $allowed = [$actual,$expected];
                    if (count($params)===2) {
                        $key = $params[0];
                        if (!$key->type instanceof Name || !$key->type->isUnqualified() ||
                            $key->byRef || $key->variadic || $key->default ||
                            !called($items,['array_filter'])) continue;
                        $type = $imports[(string)$key->type] ?? '';
                        if (!str_starts_with($type,'App\\') || in_array($key->var->name,$allowed,true)) continue;
                        $allowed[] = $key->var->name;
                        $signature = '\\'.$type.' $'.$key->var->name.', ';
                        [$items,$filter] = argsOf($items,2);
                        if (!$filter instanceof E\ArrowFunction || count($filter->params)!==1 ||
                            $filter->byRef || $filter->returnType || $filter->attrGroups ||
                            !$filter->expr instanceof E\BinaryOp\Identical) continue;
                        $row = $filter->params[0];
                        $left = $filter->expr->left;
                        $right = $filter->expr->right;
                        if (!$row->type instanceof Identifier || (string)$row->type!=='array' ||
                            $row->byRef || $row->variadic || $row->default || $row->attrGroups ||
                            $row->var->name===$key->var->name ||
                            !$left instanceof E\ArrayDimFetch || !$left->dim instanceof S\String_ ||
                            !$left->var instanceof E\Variable || $left->var->name!==$row->var->name ||
                            !$right instanceof E\PropertyFetch || !$right->var instanceof E\Variable ||
                            $right->var->name!==$key->var->name || !$right->name instanceof Identifier ||
                            (string)$right->name!=='value') continue;
                    }
                } catch (DomainException) { continue; }
                if (!$items instanceof E\PropertyFetch || !$items->var instanceof E\Variable ||
                    $items->var->name!=='this' || !$items->name instanceof Identifier) continue;
                $message = $args[1] ?? new S\String_('');
                if (!$message instanceof S\String_ && !$message instanceof S\InterpolatedString) continue;
                foreach ($message->parts ?? [] as $part) {
                    if ($part instanceof PhpParser\Node\InterpolatedStringPart) continue;
                    if ($part instanceof E\PropertyFetch && $part->name instanceof Identifier &&
                        (string)$part->name==='value' && count($params)===2 &&
                        $part->var instanceof E\Variable && $part->var->name===$key->var->name) continue;
                    if (!$part instanceof E\Variable || !in_array($part->name,$allowed,true)) continue 2;
                }
                $signature .= 'int $'.$expected.($times->default ? ' = '.$times->default->value : '');
                $closure = 'function ('.$signature.') { '.$pp->prettyPrint([$first]).
                    ' return [$'.$actual.', $'.$expected.', '.$pp->prettyPrintExpr($message).']; }';
                $this->fakeCounters[$name][$class] = [$hash,$closure];
            }
            // Resolve a zero-call wrapper only after validating its target in this class.
            $wrapper = $stmt->getMethod('assertNotGenerated');
            $target = $this->fakeCounters['assertGenerated'][$class] ?? null;
            if (!$target || $target[0]!==$hash || !$wrapper || !$wrapper->isPublic() ||
                $wrapper->isStatic() || $wrapper->byRef || $wrapper->params ||
                !$wrapper->returnType instanceof Identifier || (string)$wrapper->returnType!=='void' ||
                count($wrapper->stmts ?? [])!==1 || !$wrapper->stmts[0] instanceof T\Expression) continue;
            $call = $wrapper->stmts[0]->expr;
            if (!$call instanceof E\MethodCall || !$call->var instanceof E\Variable ||
                $call->var->name!=='this' || !$call->name instanceof Identifier ||
                (string)$call->name!=='assertGenerated') continue;
            try { [$zero] = argsOf($call,1); } catch (DomainException) { continue; }
            if (!$zero instanceof S\Int_ || $zero->value!==0) continue;
            $this->fakeCounters['assertNotGenerated'][$class] = [
                $hash,'function () { return ('.$target[1].')(0); }',
            ];
        }
    }

    private function fakeCounterCheck(E $expr): bool
    {
        if (!$expr instanceof E\MethodCall || !$expr->name instanceof Identifier ||
            !isset($this->fakeCounters[(string)$expr->name])) return false;
        $name = (string)$expr->name;
        if ($name==='assertNotGenerated') argsOf($expr,0);
        must(!$expr->isFirstClassCallable(),$expr,'fake counter callable');
        $branches = [];
        foreach ($this->fakeCounters[$name] as $class=>[$hash,$closure]) {
            $branches[] = var_export($class,true).' => checkedCounter($args[0],'.var_export($hash,true).','.$closure.')';
        }
        $target = '(match ($args[0]::class) { '.implode(', ',$branches).
            ', default => throw new \\PestRustUnit\\Stopped("Unexpected counter receiver") })';
        $result = $this->call($target,$expr,[$this->value($expr->var)]);
        $this->lines[] = 'let Text(_diagnostic) = '.$result.'.get(&Int(2))? else { return Err("invalid counter message".into()); };';
        $this->lines[] = 'assert_eq!('.$result.'.get(&Int(0))?, '.$result.'.get(&Int(1))?, "'.
            $name.' at PHP line '.$expr->getStartLine().' - {}", String::from_utf8_lossy(&_diagnostic));';
        $this->recordCheck();
        return true;
    }

    // Keep every check in a fluent extension. Only a single predicate can
    // use the existing "not" rewrite; negating the final check alone is unsafe.
    private function extensionChecks(array $body, bool $inLoop = false): ?bool
    {
        $checks = 0;
        $compound = false;
        foreach ($body as $stmt) {
            if ($stmt instanceof T\Expression && $stmt->expr instanceof E\Assign &&
                $stmt->expr->var instanceof E\Variable) {
                // A local computation may depend on an earlier assertion.
                // Keep it in order and require a subsequent check.
                if ($checks && $stmt === $body[array_key_last($body)]) return null;
                continue;
            }
            if (!$inLoop && $stmt instanceof T\Foreach_ && !$stmt->byRef &&
                $stmt->expr instanceof E\Variable && $stmt->valueVar instanceof E\Variable &&
                $this->extensionChecks($this->functionBody($stmt->stmts),true)!==null) {
                $compound = true;
                ++$checks;
                continue;
            }
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\MethodCall) return null;
            $base = $stmt->expr;
            while ($base instanceof E\MethodCall) {
                if (!$base->name instanceof Identifier || $base->isFirstClassCallable()) return null;
                ++$checks;
                $base = $base->var;
                if ($base instanceof E\PropertyFetch && $base->name instanceof Identifier &&
                    (string)$base->name==='not') $base = $base->var;
            }
            if (!called($base,['expect']) || count($base->args)!==1) return null;
        }
        return $checks ? !$compound && $checks===1 : null;
    }

    private function indexExtension(E\MethodCall $call, array $imports, bool $strict): void
    {
        if (!$call->name instanceof Identifier || (string)$call->name!=='extend' ||
            !called($call->var,['expect']) || $call->var->args || count($call->args)!==2) return;
        $method = $call->args[0]->value ?? null;
        $fn = $call->args[1]->value ?? null;
        if (!$method instanceof S\String_ || !($fn instanceof E\Closure || $fn instanceof E\ArrowFunction) ||
            !empty($fn->uses) ||
            $fn->static || $fn->byRef || $fn->attrGroups ||
            ($fn->returnType && !($fn->returnType instanceof Identifier &&
                in_array((string)$fn->returnType,['void','object'],true)))) return;
        foreach ($call->args as $arg) if ($arg->name || $arg->unpack || $arg->byRef) return;
        $body = $fn instanceof E\ArrowFunction ? [new T\Return_($fn->expr)] : $this->functionBody($fn->stmts);
        $return = end($body);
        if ($return instanceof T\Return_) {
            array_pop($body);
            if ($return->expr instanceof E\MethodCall) {
                $body[] = new T\Expression($return->expr);
            } elseif ($return->expr && !($return->expr instanceof E\Variable && $return->expr->name==='this')) return;
        } elseif ((string)$fn->returnType==='object') return;
        if (!$body) return;
        $visitor = new class extends PhpParser\NodeVisitorAbstract {
            public bool $valid = true;
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof E\PropertyFetch && $node->var instanceof E\Variable &&
                    $node->var->name==='this' && $node->name instanceof Identifier && (string)$node->name==='value') {
                    return new E\Variable('@subject');
                }
                // Pest binds the extension to the current expectation. A direct
                // fluent check starts at its subject, including $this->not.
                if (($node instanceof E\MethodCall || ($node instanceof E\PropertyFetch &&
                    $node->name instanceof Identifier && (string)$node->name==='not')) &&
                    $node->var instanceof E\Variable && $node->var->name==='this') {
                    $node->var = new E\FuncCall(new Name('expect'),[
                        new PhpParser\Node\Arg(new E\Variable('@subject')),
                    ]);
                }
                if (($node instanceof E\Variable && $node->name==='this') || $node instanceof PhpParser\Node\FunctionLike) {
                    $this->valid = false;
                }
                return null;
            }
        };
        $body = (new PhpParser\NodeTraverser($visitor))->traverse($body);
        if (!$visitor->valid) return;
        $single = $this->extensionChecks($body);
        if ($single===null) return;
        $name = $method->value;
        if (isset($this->extensions[$name])) throw new DomainException("Duplicate expectation $name");
        $helper = new T\Function_('extension',[
            'params'=>[new PhpParser\Node\Param(new E\Variable('@subject')),...$fn->params],
            'stmts'=>$body,
        ]);
        $this->extensions[$name] = [$helper,$imports,$strict,$single];
    }

    // Only explicit predicates in the extension may satisfy its negation.
    // Errors evaluating arguments, callbacks or application code still propagate.
    private array $oppositeChecks = [];

    private function extension(E\MethodCall $call, string $actual, bool $negated): void
    {
        $name = '@'.(string)$call->name;
        [$fn,$imports,$strict,$single] = $this->extensions[(string)$call->name];
        must(!isset($this->expanding[$name]),$call,'recursive extension');
        $label = null;
        $guards = [];
        if ($negated && !$single) {
            $label = 'opposite_'.count($this->lines);
            $predicates = [];
            foreach ($fn->stmts as $stmt) {
                if ($stmt instanceof T\Foreach_) array_push($predicates,...$this->functionBody($stmt->stmts));
                else $predicates[] = $stmt;
            }
            foreach ($predicates as $stmt) {
                if ($stmt instanceof T\Expression && $stmt->expr instanceof E\Assign) continue;
                must($stmt instanceof T\Expression && $stmt->expr instanceof E\MethodCall,$call,'negated compound extension');
                $node = $stmt->expr;
                while ($node instanceof E\MethodCall) {
                    $guards[spl_object_id($node)] = $label;
                    $node = $node->var;
                    if ($node instanceof E\PropertyFetch) $node = $node->var;
                }
            }
            $this->oppositeChecks += $guards;
            $this->lines[] = "let _$label = '$label: {";
        } elseif ($negated) {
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
            if ($label!==null) {
                must(!array_intersect_key($guards,$this->oppositeChecks),$call,'negated compound extension');
                $this->lines[] = 'false };';
                $this->lines[] = 'assert!(_'.$label.', "unexpected match for '.(string)$call->name.'");';
            }
        } finally {
            $this->oppositeChecks = array_diff_key($this->oppositeChecks,$guards);
            unset($this->helpers[$name],$this->variables[$name]);
        }
    }

    private function helperClosure(E\FuncCall $call, string $name): string
    {
        [$fn] = $this->helpers[$name];
        $args = $params = [];
        foreach ($fn->params as $param) {
            must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'helper callable parameter');
            $params[] = new PhpParser\Node\Param($param->var,$param->default);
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

    // A standalone browser helper can poll a refreshed model and return a
    // projection of the first matching row. Keep the read inside the loop.
    private function browserHelperPoll($fn, array $stmts): ?string
    {
        if (count($stmts)!==3 || !$stmts[1] instanceof T\Do_) return null;
        [$start,$loop,$failure]=$stmts;
        $clock=static function ($call): bool {
            if (!called($call,['microtime'])) return false;
            [$flag]=argsOf($call,1);
            return $flag instanceof E\ConstFetch && strtolower((string)$flag->name)==='true';
        };
        $deadline=$start->expr ?? null;
        must($start instanceof T\Expression && $deadline instanceof E\Assign &&
            $deadline->var instanceof E\Variable && is_string($deadline->var->name) &&
            $deadline->expr instanceof E\BinaryOp\Plus && $clock($deadline->expr->left) &&
            $loop->cond instanceof E\BinaryOp\Smaller && $clock($loop->cond->left) &&
            $loop->cond->right instanceof E\Variable && $loop->cond->right->name===$deadline->var->name &&
            count($loop->stmts)===3,$loop,'expected bounded helper poll');
        [$read,$test,$pause]=$loop->stmts;
        $wait=$pause->expr ?? null;
        must($read instanceof T\Expression && $read->expr instanceof E\Assign &&
            $read->expr->var instanceof E\Variable && is_string($read->expr->var->name) &&
            $test instanceof T\If_ && !$test->else && !$test->elseifs && count($test->stmts)===1 &&
            $test->stmts[0] instanceof T\Return_ && $test->stmts[0]->expr &&
            $pause instanceof T\Expression && $wait instanceof E\MethodCall && $wait->name instanceof Identifier &&
            (string)$wait->name==='wait' && isset($this->browser->browserArgument($wait->var)['Pest\Browser\Api\PendingAwaitablePage']),
            $loop,'expected helper poll read and wait');
        [$delay]=argsOf($wait,1);
        $error=$failure->expr->expr ?? null;
        must(($delay instanceof S\Float_ || $delay instanceof S\Int_) && $delay->value>=0.001 && $delay->value<=3600 &&
            $failure instanceof T\Expression && $failure->expr instanceof E\Throw_ && $error instanceof E\New_ &&
            $error->class instanceof Name && $this->name($error->class)==='\RuntimeException',
            $failure,'expected helper timeout exception');
        [$message]=argsOf($error,1);
        $observed=$read->expr->var->name;
        must($observed!==$deadline->var->name && !isset($this->variables[$observed]) &&
            !isset($this->variables[$deadline->var->name]),$loop,'expected fresh helper locals');
        $budget=$this->value($deadline->expr->right);
        $id='_helper_poll_'.count($this->lines);
        $this->lines[]="let $id = { let seconds=($budget).number()?;";
        $this->lines[]='if !(0.001..=3600.0).contains(&seconds) { return Err("invalid helper timeout".into()); }';
        $this->lines[]='let deadline=std::time::Instant::now()+std::time::Duration::from_secs_f64(seconds); loop {';
        $this->statement($read);
        $condition=$this->value($test->cond);
        $this->lines[]="if ($condition).truthy() {";
        $result=$this->functionResult($fn,$test->stmts[0]->expr);
        $this->lines[]="break $result; }";
        $this->lines[]='tokio::time::sleep(std::time::Duration::from_secs_f64('.(float)$delay->value.'f64)).await;';
        $this->lines[]='if std::time::Instant::now() >= deadline {';
        $reason=$this->value($message);
        $this->lines[]='return Err(String::from_utf8(('.$reason.').concat_bytes()?)?.into()); } } };';
        return $id;
    }

    // A captured forwarding arrow must execute in the browser task. PHP
    // callbacks cannot receive a live tab. Keep both parameter lists so the
    // usual argument evaluation, defaults and return checks still apply.
    private function browserForwarders(E\Closure $body, array $locals): E\Closure
    {
        $finder=new PhpParser\NodeFinder();
        foreach ($body->uses as $index=>$use) {
            $name=$use->var->name;
            $decl=$locals[$name] ?? null;
            $target=$decl?->getAttribute('capturedCallee');
            if (!$target instanceof E\Closure || !$target->static || $target->uses) continue;
            $arrow=$decl->expr->expr;
            $inner=$arrow->expr;
            $first=$inner->args[0]->value ?? null;
            if (!$first instanceof E\Variable || $first->name!==($arrow->params[0]->var->name ?? null)) continue;
            $reads=$finder->findInstanceOf($target->stmts,E\MethodCall::class);
            if (!array_filter($reads,static fn($read)=>$read->var instanceof E\Variable &&
                $read->var->name===($target->params[0]->var->name ?? null) &&
                $read->name instanceof Identifier && in_array((string)$read->name,['script','text','url'],true))) continue;
            must(!$use->byRef && !$arrow->attrGroups && !$arrow->byRef && !$target->attrGroups && !$target->byRef,
                $use,'invalid browser forwarder');
            foreach ($arrow->params as $param) must($param->var->name!==$inner->name->name,$param,'shadowed browser helper');
            foreach ($finder->findInstanceOf($body->stmts,PhpParser\Node\FunctionLike::class) as $nested) {
                must(!$finder->findFirst([$nested],static fn($node)=>$node instanceof E\Variable && $node->name===$name),
                    $nested,'nested browser forwarder');
            }
            must(!$finder->findFirst([$target,$arrow],static fn($node)=>$node instanceof E\Variable && $node->name==='this'),
                $use,'static browser helper cannot access this');
            $body=clone $body;
            $body->stmts=(new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor()))->traverse($body->stmts);
            $inner=clone $inner;
            $inner->setAttribute('pageClosure',$target);
            $wrapper=new E\Closure(['static'=>true,'params'=>$arrow->params,'returnType'=>$arrow->returnType,
                'stmts'=>[new T\Return_($inner,$inner->getAttributes())]],$arrow->getAttributes());
            $calls=[];
            foreach ($finder->findInstanceOf($body->stmts,E\FuncCall::class) as $call) {
                if (!$call->name instanceof E\Variable || $call->name->name!==$name) continue;
                $calls[]=$call->name;
                $call->setAttribute('pageClosure',$wrapper);
            }
            foreach ($finder->findInstanceOf($body->stmts,E\Variable::class) as $var) {
                must($var->name!==$name || in_array($var,$calls,true),$var,'browser forwarder must be called directly');
            }
            unset($body->uses[$index]);
        }
        return $body;
    }

    // Keep an immediately bound, single-method array mutator on its
    // original application scope. Transfer its resulting array back to
    // the same Rust local, including when that local is a helper alias.
    private function boundMutators(array $body, $fn, E\FuncCall $call): array
    {
        foreach ($body as $i=>$stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                !$stmt->expr->var instanceof E\Variable || !$stmt->expr->expr instanceof E\Closure) continue;
            $invoke = $body[$i+1]->expr ?? null;
            if (!$invoke instanceof E\FuncCall || !$invoke->name instanceof E\StaticCall ||
                !$invoke->name->class instanceof Name || !$invoke->name->name instanceof Identifier ||
                (string)$invoke->name->name!=='bind' || $this->name($invoke->name->class,true)!=='\\Closure') continue;
            [$local,$instance,$scope] = argsOf($invoke->name,3);
            $closure = $stmt->expr->expr;
            if (!$local instanceof E\Variable || $local->name!==$stmt->expr->var->name ||
                !$scope instanceof E\ClassConstFetch || !$scope->class instanceof Name ||
                !$scope->name instanceof Identifier || (string)$scope->name!=='class' ||
                $closure->static || $closure->uses || $closure->byRef || $closure->attrGroups ||
                !pestVoid($closure) || count($closure->stmts)!==1 ||
                !$closure->stmts[0] instanceof T\Expression) continue;
            $method = $closure->stmts[0]->expr;
            if (!$method instanceof E\MethodCall || !$method->var instanceof E\Variable ||
                $method->var->name!=='this' || !in_array(count($closure->params),[1,2],true)) continue;
            $args = argsOf($invoke,count($closure->params));
            $array = array_pop($args);
            $param = $closure->params[array_key_last($closure->params)];
            [$input] = argsOf($method,1);
            if (!$array instanceof E\Variable || !is_string($array->name) ||
                !$param->byRef || $param->variadic || $param->default || $param->attrGroups ||
                !$param->type instanceof Identifier || (string)$param->type!=='array' ||
                !$input instanceof E\Variable || $input->name!==$param->var->name) continue;
            if ($args) {
                $selector = $closure->params[0];
                if (!$method->name instanceof E\Variable || $method->name->name!==$selector->var->name ||
                    !$selector->type instanceof Identifier || (string)$selector->type!=='string' ||
                    $selector->byRef || $selector->variadic || $selector->default || $selector->attrGroups ||
                    !$args[0] instanceof E\Variable || !isset($fn->params[0]) ||
                    $args[0]->name!==$fn->params[0]->var->name || $i!==0 ||
                    !isset($call->args[0]) || $call->args[0]->name || !$call->args[0]->value instanceof S\String_) continue;
                $name = $call->args[0]->value->value;
            } elseif ($method->name instanceof Identifier) $name = (string)$method->name;
            else continue;
            $class = $this->name($scope->class);
            must(str_starts_with($class,'\\App\\') && preg_match('/^configure[A-Z][a-zA-Z0-9_]*$/D',$name),
                $invoke,'unsupported bound method');
            $refs = (new PhpParser\NodeFinder)->find($body,static fn($node)=>
                $node instanceof E\Variable && $node->name===$local->name);
            must(count($refs)===2,$invoke,'bound callback escapes');
            $copy = clone $stmt;
            $copy->setAttribute('boundMutation',[$instance,$array,$name,$class]);
            $body[$i] = $copy;
            unset($body[$i+1]);
        }
        return array_values($body);
    }

    // Direct recursion needs a Rust function boundary rather than infinite
    // expansion at discovery. Keep the same argument and result checks.
    private array $recursiveHelpers = [];
    private array $sharedFunctions = [];

    private function recursiveCall(E\FuncCall $call,string $name,T\Function_|T\ClassMethod $fn): string
    {
        $inputs = [];
        foreach ($fn->params as $i=>$param) {
            must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'recursive parameter');
            $arg = $call->args[$i] ?? null;
            must($arg instanceof PhpParser\Node\Arg && !$arg->name && !$arg->byRef && !$arg->unpack ||
                !$arg && $param->default && $this->literalValue($param->default),$call,'recursive argument');
            $input = $this->value($arg ? $arg->value : $param->default);
            $local = '_input_'.count($this->lines);
            $this->lines[] = "let $local = $input;";
            $inputs[] = $local;
        }
        must(count($call->args)<=count($fn->params),$call,'recursive arity');
        $nested = isset($this->recursiveHelpers[$name]);
        if (!$nested) {
            $share=$fn instanceof T\ClassMethod && !$this->recursiveHelpers;
            if ($share) {
                $savedLines=$this->lines;
                $savedCalls=$this->calls;
                $this->calls=0;
                $this->lines=[];
            }
            $id = count($this->lines);
            $function = $this->recursiveHelpers[$name] = '_recursive_'.$id;
            $params = $args = [];
            foreach ($fn->params as $i=>$param) {
                $params[] = "_in_$i: Value";
                $args[] = new PhpParser\Node\Arg(new E\Variable('input',['rustReceiver'=>"_in_$i"]));
            }
            $this->lines[] = "fn $function(app: &mut Application, _checks: std::rc::Rc<std::cell::Cell<usize>>, _depth: usize, ".implode(', ',$params).') -> Result<Value> {';
            $this->lines[] = 'if _depth >= 32 { return Err("helper recursion limit exceeded".into()); }';
            $calls = $this->calls;
            try {
                $body = new E\FuncCall($call->name,$args,['recursiveBody'=>true]);
                $result = $this->helper($body,$name);
                must($this->calls>$calls,$call,'recursive helper requires an application');
                $this->lines[] = "Ok($result) }";
            } finally {
                unset($this->recursiveHelpers[$name]);
                if ($share) {
                    $definition=implode("\n    ",$this->lines);
                    $this->lines=$savedLines;
                    $this->calls+=$savedCalls;
                }
            }
            if ($share) {
                // Share identical emitted bodies only. Binding ids and call
                // signatures participate in the hash, not the case label.
                $symbol='_trait_fn_'.substr(hash('sha256',$definition),0,24);
                // As outline.php writes its own, for the files that have it too.
                if ($this->browser?->portable) {
                    $symbol='project_'.strtolower(preg_replace('/(?<=[a-z0-9])(?=[A-Z])/','_',(string)$fn->name)).'_'.substr(hash('sha256',$definition),0,8);
                    $definition="#[allow(unused_labels, unused_variables)]\n".preg_replace('/Ok\(([^\n]*)\) \}\z/',"let _out = \$1;\n    Ok(_out)\n}\n",$definition);
                }
                $this->sharedFunctions[$symbol]=str_replace($function.'(',$symbol.'(',$definition);
                $function=$symbol;
            }
        } else $function = $this->recursiveHelpers[$name];
        $depth = $nested ? '_depth + 1' : '0';
        $out = '_result_'.count($this->lines);
        $this->lines[] = "let $out = $function(app.helper_context(), _checks.clone(), $depth, ".implode(', ',$inputs).')?;';
        return $out;
    }

    // Lower a bounded PostgreSQL lock race as one application operation.
    // The Rust callback controls the child. Only the child uses the bridge
    // while the parent polls its own transaction and waits for completion.
    private function lockRaceStatements(array $stmts): array
    {
        if (count($stmts)<8 || !$stmts[2] instanceof T\Expression ||
            !$stmts[2]->expr instanceof E\Assign || !called($stmts[2]->expr->expr,['pcntl_fork'])) return $stmts;
        $printer=new PhpParser\PrettyPrinter\Standard;
        $text=static function($stmt) use ($printer) {
            $src=$printer->prettyPrint([$stmt]);
            return implode('',array_map(static fn($t)=>is_array($t)
                ? (in_array($t[0],[T_WHITESPACE,T_COMMENT,T_DOC_COMMENT,T_OPEN_TAG],true)?'':$t[1]) : $t,
                token_get_all('<?php '.$src)));
        };
        $branch=$stmts[3];
        $loop=$stmts[5];
        must($text($stmts[2])==='$rivalPid=pcntl_fork();' && $branch instanceof T\If_ && !$branch->else &&
            !$branch->elseifs && $printer->prettyPrintExpr($branch->cond)==='$rivalPid === 0' &&
            $text($stmts[4])==='$rivalWaited=false;' && $loop instanceof T\Foreach_ &&
            preg_match('~^foreach\(range\(1,([A-Z_]+)\)as\$poll\)\{~',$text($loop),$parts) &&
            preg_match('~usleep\(([A-Z_]+)\);\}$~D',$text($loop),$delay) &&
            $text($loop)==='foreach(range(1,'.$parts[1].')as$poll){$holder->statement(\'SELECT pg_stat_clear_snapshot()\');'.
                '$rivalWaited=$holder->table(\'pg_stat_activity\')->where(\'application_name\',$rivalApplicationName)'.
                '->where(\'wait_event_type\',\'Lock\')->exists();if($rivalWaited){break;}usleep('.$delay[1].');}' &&
            $text($stmts[6])==='$holder->commit();' && $text($stmts[7])==='pcntl_waitpid($rivalPid,$rivalExitStatus);',
            $stmts[2],'bounded lock race');
        $visitor=new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor());
        $body=$visitor->traverse($branch->stmts);
        $tail=end($body);
        if ($tail instanceof T\TryCatch && $tail->finally) $exit=array_pop($tail->finally->stmts);
        else $exit=array_pop($body);
        must($exit && $text($exit)==='posix_kill(getmypid(),SIGKILL);',$branch,'terminal child boundary');
        $uses=[];
        $names=$this->variables;
        foreach (array_slice($stmts,0,2) as $init) {
            must($init instanceof T\Expression && $init->expr instanceof E\Assign &&
                $init->expr->var instanceof E\Variable,$init,'local race setup');
            $names[$init->expr->var->name]=true;
        }
        foreach ($names as $name=>$value) {
            if ($name==='this' || !(new PhpParser\NodeFinder)->findFirst($body,static fn($n)=>
                $n instanceof E\Variable && $n->name===$name)) continue;
            $uses[]=new PhpParser\Node\ClosureUse(new E\Variable($name));
        }
        $work=new E\Closure(['uses'=>$uses,'stmts'=>$body],$branch->getAttributes());
        $work->setAttribute('lockRace',[new E\Variable('holder'),new E\Variable('rivalApplicationName'),
            new E\ConstFetch(new Name($parts[1])),new E\ConstFetch(new Name($delay[1]))]);
        array_splice($stmts,2,6,[new T\Expression(new E\Assign(new E\Variable('rivalWaited'),$work))]);
        return $stmts;
    }

    // Recognize a recursive whitelist of dotted array paths. Keep empty
    // branches and original keys. PHP compares leaves using loose in_array.
    private function nestedWhitelist(E\FuncCall $call,string $name,T\ClassMethod $fn): ?string
    {
        if (count($fn->params)!==3 || count($call->args)!==2 || !$fn->params[0]->byRef ||
            !$fn->params[2]->default instanceof S\String_ || $fn->params[2]->default->value!=='' ||
            count($fn->stmts)!==1 || !($loop=$fn->stmts[0]) instanceof T\Foreach_ ||
            !$loop->byRef || !$loop->keyVar instanceof E\Variable || !$loop->valueVar instanceof E\Variable ||
            !(($path=$loop->stmts[0]->expr->var ?? null) instanceof E\Variable)) return null;
        $vars=[$fn->params[0]->var,$fn->params[1]->var,$fn->params[2]->var,$loop->keyVar,$loop->valueVar,$path];
        $roles=['$input','$allowed','$prefix','$key','$val','$path'];
        $names=[];
        foreach ($vars as $i=>$var) {
            if (!is_string($var->name) || isset($names['$'.$var->name])) return null;
            $names['$'.$var->name]=$roles[$i];
        }
        $source=(new PhpParser\PrettyPrinter\Standard)->prettyPrint($fn->stmts);
        $tokens=token_get_all('<?php '.str_replace($name.'(','recurse(',$source));
        $shape='';
        foreach ($tokens as $token) {
            if (!is_array($token)) { $shape.=$token; continue; }
            if (in_array($token[0],[T_OPEN_TAG,T_COMMENT,T_DOC_COMMENT,T_WHITESPACE],true)) continue;
            $shape.=$names[$token[1]] ?? $token[1];
        }
        if ($shape!=='foreach($inputas$key=>&$val){$path=$prefix===\'\'?$key:"{$prefix}.{$key}";if(is_array($val)){recurse($val,$allowed,$path);if(empty($val)){}}elseif(!in_array($path,$allowed)){unset($input[$key]);}}') return null;
        [$input,$allowed]=argsOf($call,2);
        must($input instanceof E\Variable && is_string($input->name),$call,'nested whitelist target');
        $rows=$this->value($input);
        $keys=$this->value($allowed);
        $result='_filtered_'.count($this->lines);
        $this->lines[]="let $result = {";
        $this->lines[]='fn filtered(app: &mut Application, input: Value, allowed: &Value, prefix: Value, depth: usize) -> Result<Value> {';
        $this->lines[]='if depth>128 {return Err("nested filter depth".into());}';
        $this->lines[]='let Array(rows)=input else {return Err("expected array".into())}; let mut out=vec![];';
        $this->lines[]='for (key,value) in rows {';
        $path=$this->invoke('($args[0]==="" ? $args[1] : $args[0].".".$args[1])',['prefix.clone()','key.clone()']);
        $this->lines[]="if matches!(value,Array(_)) { out.push((key,filtered(app,value,allowed,$path,depth+1)?)); } else {";
        $keep=$this->invoke('\in_array($args[0],$args[1])',[$path,'allowed.clone()']);
        $this->lines[]="if $keep.truthy() { out.push((key,value)); } } } Ok(Array(out)) }";
        $this->lines[]='filtered(app.helper_context(),'.$rows.',&'.$keys.',text(""),0)? };';
        $this->assignLocal($input->name,$result);
        return 'Null';
    }

    // parent::seesTitle() in seesTitle() is the method of another class. $name: `Class::method` of the one that has the call.
    private function callsParent(PhpParser\Node $node, string $name): bool
    {
        return $node instanceof E\MethodCall && $node->getAttribute('projectParent') && ($entry=$this->entryOf($node)) &&
            $entry['class']!==explode('::',$name,2)[0];
    }

    private function helper(E\FuncCall $call, string $name): string
    {
        if ($local=$call->getAttribute('pageClosure')) {
            must($this->browser && ($call->args[0] ?? null) instanceof PhpParser\Node\Arg &&
                $this->browser->browserArgument($call->args[0]->value),$call,'expected a live browser argument');
            [$fn,$imports,$strict]=[$local,null,$this->strict];
        } else [$fn,$imports,$strict] = $this->helpers[$name];
        // Written where the test calls it, with the page of the test.
        $own = $this->drivesPage() && !empty($this->helpers[$name]['page']);
        $closure = $own ? $this->helpers[$name]['closure'] ?? null : null;
        if ($fn instanceof T\ClassMethod && ($filter=$this->nestedWhitelist($call,$name,$fn))!==null)
            return $filter;
        if (!$call->getAttribute('recursiveBody') && ($fn instanceof T\Function_ || $fn instanceof T\ClassMethod) && $fn->params &&
            !$fn->attrGroups && !$fn->byRef && count($this->expanding)<($this->drivesPage() ? 24 : 8) &&
            !array_any($call->args,fn($arg)=>$arg instanceof PhpParser\Node\Arg && $this->browser?->browserArgument($arg->value)) &&
            (isset($this->recursiveHelpers[$name]) || (new PhpParser\NodeFinder)->findFirst($fn->stmts,
                fn($node)=>$node instanceof E\FuncCall && $node->name instanceof Name &&
                    $node->name->isUnqualified() && (string)$node->name===$name ||
                    $own && $fn instanceof T\ClassMethod && ($node instanceof E\MethodCall && $node->var instanceof E\Variable && $node->var->name==='this' || $node instanceof E\StaticCall && $node->getAttribute('projectStatic')) &&
                    $node->name instanceof Identifier && (string)$node->name===(string)$fn->name && !$this->callsParent($node,$name))))
            return $this->recursiveCall($call,$name,$fn);
        if ($slots = $call->getAttribute('discardRows')) $fn = $this->markTupleResults($fn,$slots,true);
        if ($slots = $call->getAttribute('discardSlots')) $fn = $this->markTupleResults($fn,$slots);
        must(!$fn->byRef && !$fn->attrGroups && !isset($this->expanding[$name]) && count($this->expanding)<($this->drivesPage() ? 24 : 8),
            $call,'recursive or attributed helper');
        $variadic = $fn->params && $fn->params[array_key_last($fn->params)]->variadic;
        $fixed = count($fn->params)-(int)$variadic;
        // PHP accepts surplus positional inputs for user functions. Only
        // discard literal extras in helpers that cannot inspect the argument list.
        if (!$variadic && count($call->args)>$fixed) {
            must(($fn instanceof T\Function_ || $own && $fn instanceof E\Closure) && !(new PhpParser\NodeFinder)->findFirst($fn->stmts,
                static fn($n)=>called($n,['func_get_arg','func_get_args','func_num_args'])),$call,'helper argument count');
            foreach ($call->args as $i=>$arg) {
                must($arg instanceof PhpParser\Node\Arg && !$arg->name && !$arg->byRef && !$arg->unpack &&
                    ($i<$fixed || $this->literalValue($arg->value) || $own && $arg->value instanceof E\Variable),$call,'helper argument count');
            }
            $call = clone $call;
            $call->args = array_slice($call->args,0,$fixed);
        }
        // f($user, ...$some, ...['more']) is f($user, ...[...$some, ...['more']]).
        $rest = array_slice($call->args,$fixed);
        if ($variadic && count($rest)>1 && array_any($rest,static fn($arg)=>$arg->unpack) && !array_any($call->args,static fn($arg)=>$arg->name) &&
            !array_any(array_slice($call->args,0,$fixed),static fn($arg)=>$arg->unpack)) {
            $call = clone $call;
            $list = new E\Array_(array_map(static fn($arg)=>new PhpParser\Node\ArrayItem($arg->value,unpack:$arg->unpack,attributes:$arg->getAttributes()),$rest),['kind'=>E\Array_::KIND_SHORT]+$rest[0]->getAttributes());
            // A name that two of them have is an error for PHP in a call, and the last value in an array.
            $named = array_filter($rest,static fn($arg)=>$arg->unpack && !($arg->value instanceof E\Array_ && array_all($arg->value->items,static fn($item)=>$item && !$item->key && !$item->unpack)));
            $call->args = [...array_slice($call->args,0,$fixed),new PhpParser\Node\Arg($list,unpack:true,attributes:['parts'=>count($named)>1 ? $rest : null]+$rest[0]->getAttributes())];
        }
        $actuals = $aliases = $handles = $handleTypes = $closures = $tables = $objects = $nulls = [];
        $positions = [];
        foreach ($fn->params as $i=>$param) if (!$param->variadic) $positions[$param->var->name] = $i;
        $named = false;
        $spread = false;
        foreach ($call->args as $i=>$arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->byRef,$arg,'helper argument modifier');
            if ($arg->unpack) {
                if (!$variadic && !$named && $i===0 && count($call->args)===1 && $fixed>0) {
                    $names = [];
                    foreach ($fn->params as $p) {
                        must(!$p->byRef && !$p->default,$p,'fixed spread requires mandatory inputs');
                        $names[] = '$'.$p->var->name;
                    }
                    $list = implode(',',$names);
                    $args = $this->invoke('(static fn('.$list.') => ['.$list.'])(...$args[0])',[$this->value($arg->value)]);
                    foreach ($names as $offset=>$_) $actuals[$offset] = $args.'.get(&Int('.$offset.'))?';
                    break;
                }
                must($variadic && !$named && $i===$fixed && $i===count($call->args)-1,$arg,'helper spread position');
                $spread = true;
            }
            if ($arg->name) {
                $named = true;
                $i = $positions[(string)$arg->name] ?? ($variadic ? (string)$arg->name : null);
            } else must(!$named,$arg,'positional argument after named argument');
            must($i !== null && !isset($actuals[$i]),$arg,'unknown or duplicate helper argument');
            if (($fn->params[$i]->byRef ?? false)) {
                $local = $arg->value;
                must($local instanceof E\Variable && is_string($local->name) && isset($this->references[$local->name]) &&
                    $this->references[$local->name]===($this->variables[$local->name] ?? null),$arg,'expected shared helper argument');
                $aliases[$i] = $this->references[$local->name];
            }
            if ($this->drivesPage() && is_int($i) && $i<$fixed && !$arg->unpack && !$fn->params[$i]->byRef) {
                if (!$fn->params[$i]->byRef && ($table=$this->closureTable($arg->value,$this->takesTable($fn,$fn->params[$i])))) {
                    $actuals[$i] = '';
                    $tables[$fn->params[$i]->var->name] = $table;
                    continue;
                }
                if ($bound=$this->boundClosure($arg->value,$own && $this->isWaiter($fn,$fn->params[$i],$arg->value))) {
                    $type = $fn->params[$i]->type;
                    $type = $type instanceof NullableType ? $type->type : $type;
                    must(!$type || in_array(strtolower($type instanceof Name ? $type->getLast() : ($type instanceof Identifier ? (string)$type : '')),['closure','callable','mixed'],true),
                        $arg,'the type of a closure that takes the page');
                    $actuals[$i] = '';
                    $closures[$fn->params[$i]->var->name] = $bound;
                    continue;
                }
                if ($this->objectClass($arg->value)!==null) {
                    $objects[$fn->params[$i]->var->name] = $this->runObject($arg->value);
                    $actuals[$i] = '';
                    continue;
                }
                if ($this->givesPage($arg->value,$this->pageNames())) {
                    $arg = clone $arg;
                    $arg->value = $this->runPage($arg->value);
                }
                if ($own && $arg->value instanceof E\ConstFetch && strtolower((string)$arg->value->name)==='null') $nulls[$fn->params[$i]->var->name] = true;
            }
            if ($types=$this->browser?->browserArgument($arg->value)) {
                must(is_int($i) && $i<$fixed && !$arg->unpack && !$fn->params[$i]->byRef,
                    $arg,'expected a fixed browser parameter');
                must($own || !in_array($arg->value->name,$handles,true),$arg,'duplicate browser handle');
                if ($own) {
                    $types = ['kind'=>$arg->value->getAttribute('pageKind') ?? $this->browser->pageKind];
                    // Rust has one page at a time: the names are all of the last one.
                    must(!$handles || end($handles)===$arg->value->name,$arg,'two pages for one function');
                    $openedAt = $this->browser->visits;
                }
                $actuals[$i]=$arg->value;
                $handles[$fn->params[$i]->var->name]=$arg->value->name;
                $handleTypes[$i]=$types;
                continue;
            }
            // Evaluate in call order before binding to the declaration's parameter order.
            $input = $arg->value;
            if ($input instanceof E\ArrowFunction && !$input->returnType && isset($fn->params[$i]) &&
                $this->discardedCallback($fn,$fn->params[$i]->var->name)) {
                $input = clone $input;
                $input->setAttribute('discardExpectation',true);
            }
            if ($parts=$arg->getAttribute('parts')) {
                $given = implode(',',array_map(static fn($at)=>($parts[$at]->unpack ? '...' : '').'$args['.$at.']',array_keys($parts)));
                $value = $this->invoke('(static fn(...$rest) => $rest)('.$given.')',array_map(fn($part)=>$this->value($part->value),$parts));
            } else $value = $this->value($input);
            $id = '_actual_'.count($this->lines);
            $this->lines[] = "let $id = $value;";
            $actuals[$i] = $id;
        }
        must(!isset($openedAt) || $openedAt===$this->browser->visits,$call,'another page that opens for the arguments');
        if ($this->drivesPage()) foreach ($fn->params as $i=>$param)
            if (!isset($actuals[$i]) && $param->default && $this->takesTable($fn,$param) && ($table=$this->closureTable($param->default,true))) $tables[$param->var->name] = $table;
        must(!($closure['pages'] ?? []) || $closure['visits']===$this->browser->visits,$call,'a closure with a page that the test left');
        $saved = [$this->variables,$this->imports,$this->namespaced,$this->constants,$this->strict,$this->references];
        $receivers = $this->fixtureReceivers;
        $pageScope = [$this->pageObjects,$this->pageAliases,$this->inlineClosures,$this->knownNull,$this->pageReturn,$this->inlineTables,$this->tableChoices,$this->ownScope,$this->pageDrivers];
        $visits = $this->browser?->visits;
        $browserScope=$this->browser?->enterHelper($own ? [] : $handles);
        if ($this->drivesPage()) {
            // The page has one name for the compiler, and the others of the function lead to it.
            $this->pageAliases = $this->pageDrivers = [];
            $this->pageObjects = $objects+($closure['objects'] ?? []);
            // Those of the test case are for all its functions.
            $this->inlineClosures = $closures+($closure['closures'] ?? [])+array_filter($this->inlineClosures,static fn($name)=>str_starts_with($name,'@this->'),ARRAY_FILTER_USE_KEY);
            $this->inlineTables = $tables;
            $this->tableChoices = [];
            $this->ownScope = $fn;
            foreach ($tables as $name=>$_) $this->writtenOnce($name,null,$call);
            $this->knownNull = $nulls;
            $this->pageReturn = null;
            if ($own) {
                $given = [];
                foreach ($handleTypes as $i=>$types) $given[$fn->params[$i]->var->name] = $types['kind'];
                $given += array_fill_keys(array_keys($closure['pages'] ?? []),$closure['kind'] ?? null);
                $this->browser->namePage($first=array_key_first($given),$first===null ? null : $given[$first]);
                foreach (array_slice($given,1,null,true) as $other=>$kind) $this->pageAliases[$other] = [$first,$kind];
            }
        }
        $this->expanding[$name] = true;
        try {
            $this->references = $this->variables = [];
            if ($imports !== null) {
                $this->imports = $imports;
                $this->namespaced = $fn instanceof T\ClassMethod;
                $this->constants = $this->fixtureConstants;
            }
            if ($closure) {
                $this->variables = $closure['variables'];
                [$this->imports,$this->namespaced,$this->constants] = $closure['scope'];
            }
            foreach ($fn->params as $i=>$param) {
                must(!$param->attrGroups && (!$param->byRef || (!$param->variadic &&
                    (!$param->type || ($param->type instanceof Identifier && in_array((string)$param->type,['array','int'],true))))),$param,'helper reference or attribute');
                if (isset($closures[$param->var->name]) || isset($tables[$param->var->name]) || isset($objects[$param->var->name])) continue;
                if ($own && isset($handleTypes[$i])) {
                    must(!$param->type || $this->acceptsPage($param->type,$handleTypes[$i]['kind']),$param,'the type of a parameter that takes the page');
                    continue;
                }
                if ($own && !isset($actuals[$i]) && $param->default instanceof E\ConstFetch && strtolower((string)$param->default->name)==='null')
                    $this->knownNull[$param->var->name] = true;
                if (isset($handleTypes[$i])) {
                    $types=$param->type instanceof PhpParser\Node\UnionType ? $param->type->types : [$param->type];
                    $matches=!$param->type;
                    foreach ($types as $type) {
                        if ($type instanceof Name && isset($handleTypes[$i][ltrim($this->name($type,true),'\\')])) $matches=true;
                    }
                    must($matches,$param,'unexpected browser helper type');
                    continue;
                }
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
                if ($param->byRef) {
                    if (!isset($aliases[$i])) {
                        $aliases[$i] = '_default_ref_'.count($this->lines);
                        $this->lines[] = 'let '.$aliases[$i]." = Shared::new($id);";
                    }
                    $id = $aliases[$i];
                }
                $this->variables[$param->var->name] = $id;
                // The declared class tells which of its methods write to their arguments.
                unset($this->fixtureReceivers['$'.$param->var->name]);
                if ($param->type instanceof Name && !$param->type->isSpecialClassName())
                    $this->fixtureReceivers['$'.$param->var->name] = ltrim($this->name($param->type,true),'\\');
            }
            $this->strict = $strict;
            $stmts = $this->boundMutators($this->functionBody($fn->stmts),$fn,$call);
            // A typed round-trip helper can only restore payloads recorded in this case.
            if (count($fn->params)===1 && $fn->returnType instanceof Name && !$fn->returnType->isSpecialClassName() && count($stmts)===3 &&
                str_starts_with($this->name($fn->returnType,true),'\App\Jobs\\') &&
                ($load=$stmts[0]->expr->expr ?? null) instanceof E\FuncCall && called($load,['unserialize']) &&
                count($load->args)===1 && ($input=$load->args[0]->value) instanceof E\Variable &&
                $input->name===$fn->params[0]->var->name) {
                $input->setAttribute('localJobClass',new E\ClassConstFetch($fn->returnType,'class'));
            }
            // One cell per helper and test, shared by every inlined call.
            $cells = $closure['shared'] ?? [];
            foreach ($aliases as $index=>$cell) $cells[$fn->params[$index]->var->name] = $cell;
            if (($stmts[0] ?? null) instanceof T\Static_ && count($stmts[0]->vars)===1) {
                $decl = $stmts[0]->vars[0];
                $counter = $decl->var->name;
                must(!isset($this->variables[$counter]) && (($decl->default instanceof E\Array_ && !$decl->default->items) || $decl->default instanceof S\Int_ ||
                    ($decl->default instanceof E\ConstFetch && in_array(strtolower((string)$decl->default->name),
                        ['null','true','false'],true))),$decl,'expected a scalar static local');
                $this->usesHelperCells = true;
                $key = hash('sha256',$name.':'.$counter);
                $initial = $this->value($decl->default);
                $slot = '_counter_'.count($this->lines);
                $this->lines[] = "let $slot = app.helper_locals.entry(\"$key\")"
                    .".or_insert_with(|| Shared::new($initial)).clone();";
                $cells[$counter] = $this->variables[$counter] = $slot;
                array_shift($stmts);
            }
            if ($own) {
                if ($this->knownNull) $this->knownNull = array_diff_key($this->knownNull,$this->written($stmts));
                $this->prepareReferences($stmts,$cells);
                return $this->ownBody($fn,$stmts);
            }
            if ($handles) {
                $finder=new PhpParser\NodeFinder();
                foreach ($finder->findInstanceOf($stmts,E\Assign::class) as $assignment) {
                    must(!$assignment->var instanceof E\Variable || !is_string($assignment->var->name) ||
                        !isset($handles[$assignment->var->name]),$assignment,'reassigned browser parameter');
                }
                must(!$finder->findFirstInstanceOf($stmts,T\TryCatch::class),$fn,'browser helper with exception handling');
            }
            // A static literal list read only by pure membership / formatting calls
            // can be materialized at its declaration even within a loop.
            $finder=new PhpParser\NodeFinder;
            foreach ($finder->findInstanceOf($stmts,T\Static_::class) as $static) {
                if (count($static->vars)!==1 || !($decl=$static->vars[0])->default instanceof E\Array_ ||
                    !$this->literalValue($decl->default) || !is_string($key=$decl->var->name)) continue;
                $reads=[spl_object_id($decl->var)=>true];
                foreach ($finder->findInstanceOf($stmts,E\FuncCall::class) as $read) {
                    if (called($read,['in_array','implode']) && ($arg=$read->args[1]->value ?? null) instanceof E\Variable &&
                        $arg->name===$key) $reads[spl_object_id($arg)]=true;
                }
                if (!$finder->findFirst($stmts,static fn($n)=>$n instanceof E\Variable && $n->name===$key &&
                    !isset($reads[spl_object_id($n)]))) $static->setAttribute('literalList',true);
            }
            $stmts=$this->lockRaceStatements($stmts);
            if ($fn instanceof T\ClassMethod) foreach ($stmts as $loop) {
                if (!$loop instanceof T\While_) continue;
                $assignments=[];
                foreach ($loop->stmts as $branch) if ($branch instanceof T\If_) foreach ($branch->stmts as $stmt) {
                    if ($stmt instanceof T\Expression && ($write=$stmt->expr) instanceof E\Assign &&
                        $write->var instanceof E\Variable && is_string($key=$write->var->name) &&
                        ($write->expr instanceof E\Array_ || $write->expr instanceof E\MethodCall)) $assignments[$key]=1+($assignments[$key] ?? 0);
                }
                foreach ($loop->stmts as $stmt) {
                    if ($stmt instanceof T\Expression && ($write=$stmt->expr) instanceof E\Assign &&
                        $write->var instanceof E\Variable && is_string($key=$write->var->name) &&
                        $write->expr instanceof E\MethodCall) $assignments[$key]=2;
                }
                foreach ($assignments as $key=>$count) if ($count>=2 && !isset($this->variables[$key]))
                    $this->variables[$key]='Null';
            }
            $this->prepareReferences($stmts,$cells);
            if ($handles && ($result=$this->browserHelperPoll($fn,$stmts))!==null) return $result;
            if ($fn instanceof T\Function_ && ($mutation=$this->traitMutation($stmts,$fn))!==null) return $mutation;
            $last = array_pop($stmts);
            if ($last instanceof T\TryCatch && $this->terminalTry($last,[]) &&
                !$this->terminalTry($last,$stmts)) {
                $local='_guarded_helper_'.count($this->lines);
                $this->lines[]="let $local = (|| -> Result<Value> {";
                foreach ($stmts as $stmt) $this->statement($stmt,$fn);
                $result=$this->guardedReturn($last,$fn);
                $this->lines[]="Ok($result) })()?;";
                return $local;
            }
            if ($this->terminalTry($last,$stmts)) {
                foreach ($stmts as $stmt) $this->statement($stmt);
                return $this->guardedReturn($last,$fn);
            }
            if (!$last instanceof T\Return_) {
                if ($last) $stmts[] = $last;
                $last = null;
            }
            // Inlined helpers must not return from the enclosing test or its caller.
            if ((new PhpParser\NodeFinder)->findFirstInstanceOf($stmts,T\Return_::class)) {
                must(!$handles,$fn,'early return from browser helper');
                $local = '_helper_'.count($this->lines);
                $this->lines[] = "let $local = (|| -> Result<Value> {";
                foreach ($stmts as $stmt) $this->statement($stmt,$fn);
                $result = $this->functionResult($fn,$last?->expr);
                $this->lines[] = "Ok($result) })()?;";
                return $local;
            }
            // These statements have lines in this test file. External helpers
            // keep their call site, since their line numbers belong to another file.
            $inline=$this->helpers[$name]['testFile'] ?? false;
            foreach ($stmts as $stmt) {
                if ($inline && ($marker=$this->sourceMarker($stmt))!==null) $this->lines[]=$marker;
                if ($handles && $stmt instanceof T\Expression && $stmt->expr instanceof E\MethodCall) {
                    $this->caseStatement($stmt);
                } else $this->statement($stmt);
            }
            if ($inline && $last && ($marker=$this->sourceMarker($last))!==null) $this->lines[]=$marker;
            if ($handles && $last?->expr && $this->browser->poll($last->expr)) {
                $target=new E\Variable('@helperPoll:'.count($this->lines));
                $this->caseStatement(new T\Expression(new E\Assign($target,$last->expr)));
                return $this->checkedType($fn->returnType,$this->localValue($target->name));
            }
            if ((string)($fn->returnType instanceof Identifier ? $fn->returnType : '') === 'void') return 'Null';
            return $this->checkedType($fn->returnType,$last?->expr ? $this->value($last->expr) : 'Null');
        } finally {
            if (!empty($inline) && ($marker=$this->sourceMarker($call))!==null) $this->lines[]=$marker;
            if ($browserScope!==null) $this->browser->leaveHelper($browserScope);
            if ($this->drivesPage()) {
                [$this->pageObjects,$this->pageAliases,$this->inlineClosures,$this->knownNull,$this->pageReturn,$this->inlineTables,$this->tableChoices,$this->ownScope,$this->pageDrivers] = $pageScope;
                if ($own) $this->afterHelper($visits,$call);
            }
            unset($this->expanding[$name]);
            [$this->variables,$this->imports,$this->namespaced,$this->constants,$this->strict,$this->references] = $saved;
            $this->fixtureReceivers = $receivers;
        }
    }
}
