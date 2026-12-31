<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// Additional declarations are opt-in. Never include the application's files.
trait UnitSources
{
    private array $serviceOutputs = [];
    public ?string $applicationRoot = null;
    private array $applicationMethods = [];

    // The checks on calls use class kinds, parents, trait adaptations and parameter
    // signatures. Keep those, without retaining every method body until translation ends.
    private static function signatures(T\ClassLike $node): T\ClassLike
    {
        $methods = $node->getMethods();
        $node = clone $node;
        $node->stmts = $node->getTraitUses();
        foreach ($methods as $method) {
            $method = clone $method;
            $method->stmts = null;
            $method->attrGroups = [];
            $method->returnType = null;
            foreach ($method->params as $i=>$param) {
                $method->params[$i] = new PhpParser\Node\Param($param->var, byRef:$param->byRef, variadic:$param->variadic);
            }
            $node->stmts[] = $method;
        }
        return $node;
    }

    // By-reference parameters of an application method, read on demand through
    // its PSR-4 path. Calls that pass something other than a local stay as they are.
    private function applicationOutputs(string $owner,string $method): ?array
    {
        return $this->applicationRoot!==null && str_starts_with($owner,'App\\') ? $this->applicationMethod($owner,strtolower($method)) : null;
    }

    private function applicationMethod(string $owner,string $method): ?array
    {
        $key=$this->applicationRoot.'|'.$owner;
        if (!array_key_exists($key,$this->applicationMethods)) {
            $this->applicationMethods[$key]=null;
            $path=$this->applicationRoot.'/app/'.str_replace('\\','/',substr($owner,4)).'.php';
            if (is_file($path)) {
                $source=$this->readSource($path,$path);
                $tree=(new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\NameResolver))->traverse($this->sourceTree($source,$path));
                $node=(new PhpParser\NodeFinder)->findFirst($tree,static fn($n)=>$n instanceof T\ClassLike &&
                    (string)($n->namespacedName ?? '')===$owner);
                if ($node) $this->applicationMethods[$key]=[hash('sha256',$source),self::signatures($node)];
            }
        }
        if (!$entry=$this->applicationMethods[$key]) return null;
        [$hash,$node]=$entry;
        if ($found=$node->getMethod($method)) {
            $positions=[];
            foreach ($found->params as $i=>$param) if ($param->byRef) $positions[$i]=$param->variadic;
            return $positions && $found->isPublic() ?
                ['hash'=>$hash,'names'=>array_map(static fn($p)=>$p->var->name,$found->params),'positions'=>$positions] : null;
        }
        $parents=[];
        foreach ($node->getTraitUses() as $use) $parents=[...$parents,...$use->traits];
        if ($node instanceof T\Class_ && $node->extends) $parents[]=$node->extends;
        foreach ($parents as $parent) if (str_starts_with((string)$parent,'App\\') &&
            ($signature=$this->applicationMethod((string)$parent,$method))) {
            // The signature is of both files: the caller records the owner's.
            $this->sourceHashes[(string)$parent]=$signature['hash'];
            return ['hash'=>$hash]+$signature;
        }
        return null;
    }
    private array $enumSources = [];
    private array $datasetModels = [];
    private array $indexedTrees = [];
    private array $treeNames = []; // their folders, as configured
    private array $dataFactories = [];
    private array $valueTraits = [];
    private array $fakeSources = [];
    private array $fluentChecks = [];
    private array $traitChecks = [];
    private array $commandMethods = [];
    private array $staticAssertions = [];
    private array $fakeActions = [];
    private array $connectionGuards = [];

    // A read-only connection guard throws a domain error. Never treat a
    // helper that delegates to a testing API as an application guard.
    private function connectionGuard(T\Class_ $class,array $imports): bool
    {
        $names=projectNames('connection_guard');
        if (count($names)!==3) return false;
        $guard=$class->getMethod($names[0]);
        $read=$class->getMethod($names[1]);
        $check=$class->getMethod($names[2]);
        if (!$guard || !$read || !$check || !$guard->isPublic() || !$guard->isStatic() || $guard->params ||
            !$read->isStatic() || $read->params || !$check->isStatic() || count($check->params)!==1 ||
            $check->params[0]->var->name!=='database' || count($guard->stmts ?? [])!==2 ||
            ($imports['db'] ?? null)!=='Illuminate\\Support\\Facades\\DB' ||
            ($imports['runtimeexception'] ?? null)!=='RuntimeException') return false;
        $printer=new PhpParser\PrettyPrinter\Standard;
        [$first,$if]=$guard->stmts;
        if ($printer->prettyPrint($read->stmts ?? [])!=='return (string) DB::connection()->getDatabaseName();' ||
            $printer->prettyPrint($check->stmts ?? [])!=="return str_contains(\$database, 'testing');" ||
            $printer->prettyPrint([$first])!=='$database = self::'.$names[1].'();' ||
            !$if instanceof T\If_ || $if->else || $if->elseifs || count($if->stmts)!==1 ||
            $printer->prettyPrintExpr($if->cond)!=='!self::'.$names[2].'($database)' ||
            !$if->stmts[0] instanceof T\Expression || !($throw=$if->stmts[0]->expr) instanceof E\Throw_ ||
            !($new=$throw->expr) instanceof E\New_ || !$new->class instanceof Name ||
            (string)$new->class!=='RuntimeException' || count($new->args)!==1) return false;
        $message=$new->args[0]->value;
        return !(new PhpParser\NodeFinder)->findFirst([$message],static fn($n)=>$n instanceof E &&
            !$n instanceof E\BinaryOp\Concat && !$n instanceof S\String_ &&
            !($n instanceof E\Variable && $n->name==='database'));
    }

    private array $sourceHashes = [];
    private array $sourcePaths = []; // SHA-256 => the source files with that content
    private array $listedSources = []; // the folders whose files are rows of a dataset
    private array $lookups = []; // what was asked for and may be there or not, with its SHA-256 or null

    private function readSource(string $path, string $name): string
    {
        $source = file_get_contents($path);
        $this->sourcePaths[hash('sha256',$source)][$name] = true;
        return $source;
    }

    // The sources and helpers that the last file compiled took something from, relative to the
    // application, with their SHA-256, or null for one that was asked for and is not there; all the
    // helpers for a file with cases that were not translated, because a change to any of them can be what it needs. A folder ends in a slash and stands for
    // all its PHP files: src/suite.rs hashes it in the same way.
    public function usedSources(string $root, bool $incomplete): array
    {
        $words = self::words(implode("\n",$this->sourceText));
        // The code of a test class can call a helper too.
        foreach ($this->sourceHashes as $class=>$hash) if (str_starts_with($class,'Tests\\')) {
            foreach ($this->sourcePaths[$hash] ?? [] as $path=>$_) $words += self::words(file_get_contents($path));
        }
        $files = $incomplete ? $this->helperFiles : $this->namedHelpers($words);
        foreach ($this->sourceHashes as $hash) $files += array_fill_keys(array_keys($this->sourcePaths[$hash] ?? []),$hash);
        foreach ($this->listedSources as $name=>$paths) {
            $hashes = [];
            foreach ($paths as $path) $hashes[$path] = hash_file('sha256',$path);
            $files[$name.'/'] = self::folderDigest(realpath($name),$hashes);
        }
        $files += $this->lookups;
        ksort($files,SORT_STRING);
        $used = [];
        foreach ($files as $name=>$hash) $used[str_starts_with($name,$root.'/') ? substr($name,strlen($root)+1) : $name] = $hash;
        return $used;
    }

    /** @param array<string, string> $hashes of its PHP files, by path */
    private static function folderDigest(string $folder, array $hashes): string
    {
        $lines = [];
        foreach ($hashes as $path=>$hash) $lines[] = substr($path,strlen($folder)+1)."\0$hash\n";
        sort($lines,SORT_STRING);
        return hash('sha256',implode('',$lines));
    }

    private array $publicFixtureProperties = [];
    private array $concurrencyProbes = [];

    private array $applicationFunctions = [];
    private array $assertionHelpers = [];

    private array $applicationReturnTypes = [];

    // Composer and Pest boot files may expose global functions.
    // Only inspect declarations, including the usual function_exists guard.
    private function indexFunctions(string $path): void
    {
        $source = $this->readSource($path,$path);
        $hash = hash('sha256',$source);
        $imports = [];
        foreach ($this->sourceTree($source,$path) as $stmt) {
            if ($stmt instanceof T\Use_ && $stmt->type===T\Use_::TYPE_NORMAL)
                foreach ($stmt->uses as $use) $imports[strtolower((string)$use->getAlias())] = (string)$use->name;
            if ($stmt instanceof T\If_ && !$stmt->else && !$stmt->elseifs && count($stmt->stmts)===1 &&
                $stmt->cond instanceof E\BooleanNot && called($stmt->cond->expr,['function_exists']) &&
                count($stmt->cond->expr->args)===1 && ($stmt->cond->expr->args[0]->value ?? null) instanceof S\String_ &&
                $stmt->stmts[0] instanceof T\Function_ &&
                $stmt->cond->expr->args[0]->value->value===(string)$stmt->stmts[0]->name) $stmt = $stmt->stmts[0];
            if (!$stmt instanceof T\Function_ || $stmt->byRef) continue;
            foreach ($stmt->params as $param) if ($param->byRef) continue 2;
            $name = (string)$stmt->name;
            if (isset($this->applicationFunctions[$name])) throw new DomainException("Duplicate function $name");
            $this->applicationFunctions[$name] = $hash;
            // A candidate only. A conditional assertion may never run.
            if (preg_match('~/tests/Helpers(?:/|\.php$)~',$path) &&
                (new PhpParser\NodeFinder)->findFirst($stmt->stmts,static fn($node)=>
                    called($node,['expect']) || (($node instanceof E\MethodCall || $node instanceof E\StaticCall) && $node->name instanceof Identifier &&
                    preg_match('/^assert[A-Z]/',(string)$node->name)))) $this->assertionHelpers[$name] = true;
            // A Livewire Testable and an HTTP response share assertion names.
            if (($type=$stmt->returnType) instanceof Name) {
                $parts=$type->getParts();
                if (!$type->isFullyQualified()) $parts[0]=$imports[strtolower($parts[0])] ?? $parts[0];
                $this->applicationReturnTypes[$name]=implode('\\',$parts);
            }
        }
    }

    private function indexSources(string $directory): void
    {
        if (is_file($directory) && !is_link($directory) && str_ends_with($directory,'.json')) {
            $source = $this->readSource($directory,$directory);
            $table = json_decode($source,true,512,JSON_THROW_ON_ERROR);
            if (!is_array($table)) throw new InvalidArgumentException('Expected JSON dataset');
            $this->jsonSources[realpath($directory)] = [hash('sha256',$source),$table];
            return;
        }
        if (is_file($directory) && str_ends_with($directory,'.php')) {
            $this->indexFunctions($directory);
            return;
        }
        if (!is_dir($directory)) throw new InvalidArgumentException('Missing source directory');
        $paths = [];
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($directory)) as $path) {
            if ($path->isFile() && !$path->isLink() && $path->getExtension()==='php') $paths[] = $path->getRealPath();
        }
        $base = realpath($directory);
        $this->indexedTrees[$base]=$paths;
        $this->treeNames[$base]=rtrim($directory,'/');
        sort($paths,SORT_STRING);
        foreach ($paths as $path) {
            $source = $this->readSource($path,rtrim($directory,'/').substr($path,strlen($base)));
            if (preg_match('~/(tests/Support/[A-Za-z0-9_/]+/concurrency_probe\.php)$~D',$path,$m) &&
                !preg_match('/\b(?:Pest|PHPUnit|test|describe|it)\s*[\\\\(]/i',$source))
                $this->concurrencyProbes[$m[1]]=hash('sha256',$source);
            $tree = $this->sourceTree($source,$path);
            $strict = false;
            foreach ($tree as $stmt) {
                if ($stmt instanceof T\Declare_ && (string)$stmt->declares[0]->key==='strict_types')
                    $strict = $stmt->declares[0]->value->value===1;
                if (!$stmt instanceof T\Namespace_ || !$stmt->name) continue;
                $imports = [];
                foreach ($stmt->stmts as $node) {
                    if ($node instanceof T\Use_ && $node->type===T\Use_::TYPE_NORMAL) {
                        foreach ($node->uses as $use) $imports[strtolower((string)$use->getAlias())] = (string)$use->name;
                    }
                    if (!$node instanceof T\ClassLike || !$node->name) continue;
                    $name = $stmt->name.'\\'.$node->name;
                    $hash = hash('sha256',$source);
                    if ($node instanceof T\Class_ && (str_starts_with($name,'App\\') || str_starts_with($name,'Tests\\Support\\'))) {
                        foreach ($node->getMethods() as $method) {
                            if (!$method->isPublic() || $method->isStatic()) continue;
                            foreach ($method->params as $i=>$param) if ($param->byRef) {
                                $key=strtolower((string)$method->name);
                                $this->serviceOutputs[$name][$key]['hash']=$hash;
                                $this->serviceOutputs[$name][$key]['names']=array_map(static fn($p)=>$p->var->name,$method->params);
                                $this->serviceOutputs[$name][$key]['positions'][$i]=$param->variadic;
                            }
                        }
                    }
                    if ($node instanceof T\Class_ && str_starts_with($name,'Tests\\Browser\\'))
                        $this->browserSources[$name]=[$hash,$node,$imports,$strict];
                    if ($node instanceof T\Class_ && str_starts_with($name,'Tests\\Support\\')) {
                        foreach ($node->getProperties() as $property) if ($property->isPublic() && $property->isStatic())
                            foreach ($property->props as $prop) $this->publicFixtureProperties[$name][(string)$prop->name]=$hash;
                    }
                    if ($node instanceof T\Class_ && ($node->getMethod('getKind') || array_filter($node->getMethods(),static fn($m)=>!$m->params && count($m->stmts ?? [])===1 &&
                            $m->stmts[0] instanceof T\Return_ && $m->stmts[0]->expr instanceof E\ClassConstFetch) ||
                        ($node->getMethod('kinds') && $node->getMethod('load'))))
                        $this->definitionSources[$name]=[$hash,$node,$imports];
                    if ($node instanceof T\Class_ && str_starts_with($name,'Tests\\Support\\') &&
                        $this->connectionGuard($node,$imports)) $this->connectionGuards[$name]=$hash;
                    if ($node instanceof T\Class_ && str_starts_with($name,'Tests\\') && $node->getMethod('all'))
                        $this->jsonProviders[$name] = [$node,dirname($path),$hash];
                    if ($node instanceof T\Class_ && (string)$stmt->name==='Pest\\ArchPresets' &&
                        in_array((string)$node->name,['Php','Security','Laravel'],true) && ($entry=$node->getMethod('execute')) &&
                        $entry->stmts && !$entry->params) $this->presetSources[strtolower((string)$node->name)] = [$hash,$entry];
                    if ($node instanceof T\Class_ && str_starts_with($name,'App\\Models\\'))
                        $this->datasetModels[$name]=[$hash,$node,$imports];
                    if ($node instanceof T\Class_) $this->indexLiterals($node,$name,$hash);
                    if ($node instanceof T\Class_ && str_starts_with($name,'Tests\\')) $this->indexCatalogues($node,$name,$hash);
                    if ($node instanceof T\Class_ && str_starts_with($name,'App\\Data\\') &&
                        ($ctor=$node->getMethod('__construct')) && $ctor->isPublic() && $ctor->stmts===[]) {
                        $this->dataFactories[$name]['__construct'] = $hash;
                        foreach ($node->getMethods() as $method) {
                            if (!$method->isStatic() || !$method->isPublic() || $method->params || $method->byRef ||
                                count($method->stmts ?? [])!==1 || !$method->stmts[0] instanceof T\Return_ ||
                                !($new=$method->stmts[0]->expr) instanceof E\New_ ||
                                !$new->class instanceof Name || (string)$new->class!=='self') continue;
                            foreach ($new->args as $arg) {
                                if ($arg->unpack || $arg->byRef || !($arg->value instanceof S\String_ ||
                                    $arg->value instanceof S\Int_ || ($arg->value instanceof E\ClassConstFetch &&
                                    $arg->value->class instanceof Name && $arg->value->name instanceof Identifier))) continue 2;
                            }
                            $this->dataFactories[$name][(string)$method->name] = $hash;
                        }
                    }
                    if ($node instanceof T\Trait_ && ($method=$node->getMethod('values')) &&
                        $method->isStatic() && $method->isPublic() && !$method->params && !$method->byRef &&
                        $method->returnType instanceof Identifier && (string)$method->returnType==='array' &&
                        count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Return_ &&
                        ($body=$method->stmts[0]->expr) instanceof E\FuncCall &&
                        (new PhpParser\PrettyPrinter\Standard())->prettyPrintExpr($body)==="array_column(self::cases(), 'value')") {
                        $this->valueTraits[$name] = $hash;
                    }
                    if ($node instanceof T\Enum_) {
                        if (isset($this->enumSources[$name])) throw new DomainException("Duplicate enum $name");
                        $this->enumSources[$name] = [$hash,$node,$imports];
                    }
                    if ($node instanceof T\Trait_ && str_starts_with($name,'Tests\\')) {
                        foreach ($node->getMethods() as $method) {
                            if ($method->isPublic() && !$method->isStatic() && !$method->returnType && $method->stmts &&
                                str_starts_with((string)$method->name,'run') && ($last=end($method->stmts)) instanceof T\Return_ &&
                                $last->expr instanceof E\MethodCall && $last->expr->var instanceof E\Variable &&
                                $last->expr->var->name==='this' && $last->expr->name instanceof Identifier &&
                                ($nested=$node->getMethod((string)$last->expr->name)) &&
                                (new PhpParser\NodeFinder)->findFirst($nested->stmts,static fn($n)=>called($n,['expect'])))
                                $this->traitChecks[(string)$method->name][$name]=[$hash,$node,$imports,$strict];
                            if (!$method->isStatic() && !$method->isPrivate() &&
                                $this->returnsCommand($method->returnType,$imports)) {
                                $this->commandMethods[$name][(string)$method->name] = true;
                            }
                            if (!$method->isStatic() && !$method->isPrivate() && $method->stmts &&
                                (str_contains((string)$method->name,'Assert') || str_starts_with((string)$method->name,'assert')) &&
                                (($method->returnType instanceof Identifier && in_array((string)$method->returnType,['void','array'],true)) ||
                                ($method->returnType instanceof Name && (string)$method->returnType==='TestResponse')))
                                $this->traitChecks[(string)$method->name][$name] = [$hash,$node,$imports,$strict];
                        }
                    }
                    if (!$node instanceof T\Class_ || !str_starts_with($name,'Tests\\')) continue;
                    foreach ($node->getMethods() as $method) {
                        if ($method->isPublic() && !$method->isStatic() && $method->returnType instanceof Name &&
                            (string)$method->returnType==='self' && preg_match('/^should(Fail|Reject)/',(string)$method->name))
                            $this->fakeActions[(string)$method->name][$name] = $hash;
                        if ($method->isPublic() && !$method->isStatic() && $method->stmts &&
                            str_starts_with((string)$method->name,'assert') && $method->returnType instanceof Name &&
                            (string)$method->returnType==='static' && ($last=$method->stmts[array_key_last($method->stmts)]) instanceof T\Return_ &&
                            $last->expr instanceof E\Variable && $last->expr->name==='this' &&
                            count((new PhpParser\NodeFinder)->findInstanceOf($method->stmts,T\Return_::class))===1) {
                            $copy=clone $method;
                            array_pop($copy->stmts);
                            $copy->returnType=new Identifier('void');
                            $this->fakeSources[(string)$method->name][$name]=[$hash,$copy,$imports,$strict];
                            $this->fluentChecks[(string)$method->name]=true;
                            continue;
                        }
                        if (!$method->isPublic() || !$method->stmts ||
                            !str_starts_with((string)$method->name,'assert') ||
                            !$method->returnType instanceof Identifier || (string)$method->returnType!=='void') continue;
                        if ($method->isStatic()) {
                            $constants = [];
                            foreach ($node->getConstants() as $declaration) {
                                foreach ($declaration->consts as $constant) {
                                    if ($constant->value instanceof S\String_ || $constant->value instanceof S\Int_)
                                        $constants[(string)$constant->name] = $constant->value;
                                }
                            }
                            $this->staticAssertions[$name.'::'.$method->name] = [$hash,$method,$imports,$strict,$constants];
                            continue;
                        }
                        $this->fakeSources[(string)$method->name][$name] = [$hash,$method,$imports,$strict];
                    }
                }
            }
        }
    }

    // Only ignore an expectation's return when all references to the
    // callback parameter are direct, discarded invocations.
    private function discardedCallback(T\ClassMethod|T\Function_ $method, string $param, ?T\Trait_ $scope = null, int $depth = 0): bool
    {
        $finder = new PhpParser\NodeFinder;
        $refs = $finder->find($method->stmts,static fn($node) =>
            $node instanceof E\Variable && $node->name===$param);
        $calls = $finder->find($method->stmts,static fn($node) =>
            $node instanceof T\Expression && $node->expr instanceof E\FuncCall &&
            $node->expr->name instanceof E\Variable && $node->expr->name->name===$param);
        if (!$refs || $depth>6) return false;
        foreach ($calls as $stmt) {
            $index = array_search($stmt->expr->name,$refs,true);
            if ($index!==false) unset($refs[$index]);
        }
        if ($scope && $refs) {
            foreach ($finder->findInstanceOf($method->stmts,E\MethodCall::class) as $call) {
                if (!$call->var instanceof E\Variable || $call->var->name!=='this' ||
                    !$call->name instanceof Identifier || !($callee=$scope->getMethod((string)$call->name)) ||
                    !$callee->isPrivate() || !$callee->stmts) continue;
                foreach ($call->args as $i=>$arg) {
                    if (!$arg instanceof PhpParser\Node\Arg || $arg->name || $arg->unpack || !isset($callee->params[$i])) continue;
                    $index = array_search($arg->value,$refs,true);
                    if ($index!==false && $this->discardedCallback($callee,$callee->params[$i]->var->name,$scope,$depth+1))
                        unset($refs[$index]);
                }
            }
        }
        return !$refs;
    }

    // A function that stays in PHP calls `fn() => expect(…)` and drops what it gives, so Rust can keep the check.
    private function discardingChecks(T\ClassMethod|T\Function_ $fn, E\FuncCall $call): E\FuncCall
    {
        $args = $call->args;
        foreach ($args as $i=>$arg) {
            if (!$arg instanceof PhpParser\Node\Arg || $arg->unpack || !$arg->value instanceof E\ArrowFunction || $arg->value->returnType) continue;
            $param = array_find($fn->params,static fn($param,$at)=>$arg->name ? $param->var->name===(string)$arg->name : $at===$i);
            if (!$param || $param->variadic || !$this->discardedCallback($fn,$param->var->name)) continue;
            $args[$i] = clone $arg;
            $args[$i]->value = clone $arg->value;
            $args[$i]->value->setAttribute('discardExpectation',true);
        }
        if ($args===$call->args) return $call;
        $call = clone $call;
        $call->args = $args;
        return $call;
    }

    // A closure supplied by a dataset can be an assertion callback.
    // Only discard the expectation object when both the test and the
    // indexed trait prove that nobody consumes the callback's result.
    private function discardedTraitInput(E\Closure $body,string $name,?E\Variable $assignment = null): bool
    {
        $finder = new PhpParser\NodeFinder;
        $refs = $finder->find($body->stmts,static fn($node) =>
            $node instanceof E\Variable && $node!==$assignment && $node->name===$name);
        if (!$refs) return false;
        foreach ($body->stmts as $stmt) {
            if ($stmt instanceof T\Expression && $stmt->expr instanceof E\FuncCall &&
                $stmt->expr->name instanceof E\Variable) {
                $index = array_search($stmt->expr->name,$refs,true);
                if ($index!==false) unset($refs[$index]);
            }
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\MethodCall) continue;
            $call = $stmt->expr;
            if (!$call->var instanceof E\Variable || $call->var->name!=='this' ||
                !$call->name instanceof Identifier) continue;
            $choices = $this->traitChecks[(string)$call->name] ?? [];
            if (count($choices)!==1) continue;
            $method = reset($choices)[1]->getMethod((string)$call->name);
            foreach ($call->args as $i=>$arg) {
                if (!$arg instanceof PhpParser\Node\Arg || $arg->name || $arg->unpack || !isset($method->params[$i])) continue;
                $forwarded = $arg->value;
                if ($forwarded instanceof E\ArrowFunction && !$forwarded->returnType &&
                    !$forwarded->byRef && $forwarded->expr instanceof E\FuncCall &&
                    $forwarded->expr->name instanceof E\Variable && !$forwarded->expr->isFirstClassCallable())
                    $forwarded = $forwarded->expr->name;
                $index = array_search($forwarded,$refs,true);
                if ($index!==false && $this->discardedCallback($method,$method->params[$i]->var->name,reset($choices)[1])) unset($refs[$index]);
            }
        }
        return !$refs;
    }

    // A helper can return a positional tuple of callbacks. Prove that the
    // selected slot is only used by a trait that discards its return value.
    private function tupleCallbacks(T\Expression $stmt, E\Closure $body): T\Expression
    {
        $assign = $stmt->expr;
        if ($assign instanceof E\Assign && $assign->var instanceof E\Variable && is_string($assign->var->name) &&
            $assign->expr instanceof E\FuncCall && $assign->expr->name instanceof Name &&
            isset($this->helpers[(string)$assign->expr->name])) {
            $refs = (new PhpParser\NodeFinder)->find($body->stmts,static fn($node)=>
                $node instanceof E\Variable && $node!==$assign->var && $node->name===$assign->var->name);
            $slots = $used = [];
            foreach ($body->stmts as $line) {
                if (!$line instanceof T\Expression || !($call=$line->expr) instanceof E\MethodCall ||
                    !$call->var instanceof E\Variable || $call->var->name!=='this' ||
                    !$call->name instanceof Identifier) continue;
                $choices = $this->traitChecks[(string)$call->name] ?? [];
                if (count($choices)!==1) continue;
                $scope = reset($choices)[1];
                $method = $scope->getMethod((string)$call->name);
                foreach ($call->args as $i=>$arg) {
                    if (!$arg instanceof PhpParser\Node\Arg || $arg->name || $arg->unpack || !isset($method->params[$i]) ||
                        !($cell=$arg->value) instanceof E\ArrayDimFetch || !$cell->dim instanceof S\Int_ ||
                        !$cell->var instanceof E\ArrayDimFetch || !$cell->var->dim instanceof S\String_) continue;
                    $index = array_search($cell->var->var,$refs,true);
                    if ($index===false) continue;
                    unset($refs[$index]);
                    if ($this->discardedCallback($method,$method->params[$i]->var->name,$scope)) $slots[]=$cell->dim->value;
                    else $used[]=$cell->dim->value;
                }
            }
            if ($refs || !($slots=array_diff($slots,$used))) return $stmt;
            $stmt = clone $stmt;
            $stmt->expr = clone $assign;
            $stmt->expr->expr = clone $assign->expr;
            $stmt->expr->expr->setAttribute('discardRows',$slots);
            return $stmt;
        }
        if (!$assign instanceof E\Assign || !$assign->var instanceof E\List_ ||
            !$assign->expr instanceof E\FuncCall || !$assign->expr->name instanceof Name ||
            !isset($this->helpers[(string)$assign->expr->name])) return $stmt;
        $slots = [];
        foreach ($assign->var->items as $index=>$item) {
            if (!$item) continue;
            if ($item->key || $item->byRef || !$item->value instanceof E\Variable ||
                !is_string($item->value->name)) return $stmt;
            if ($this->discardedTraitInput($body,$item->value->name,$item->value)) $slots[] = $index;
        }
        if (!$slots) return $stmt;
        $stmt = clone $stmt;
        $stmt->expr = clone $assign;
        $stmt->expr->expr = clone $assign->expr;
        $stmt->expr->expr->setAttribute('discardSlots',$slots);
        return $stmt;
    }

    // Forward discarded callback slots only through a selection by the
    // first scalar column. The predicate must not call or expose the slot.
    private function markSelection(E $selection,array $slots): void
    {
        if (!$selection instanceof E\MethodCall || !$selection->name instanceof Identifier ||
            (string)$selection->name!=='firstOrFail' || count($selection->args)!==1 ||
            !called($selection->var,['collect']) || count($selection->var->args)!==1 ||
            !($source=$selection->var->args[0]->value ?? null) instanceof E\FuncCall ||
            !$source->name instanceof Name || !isset($this->helpers[(string)$source->name]) ||
            !($fn=$selection->args[0]->value ?? null) instanceof E\ArrowFunction || count($fn->params)!==1 ||
            !$fn->expr instanceof E\BinaryOp\Identical || !$fn->expr->right instanceof E\Variable ||
            !($column=$fn->expr->left) instanceof E\ArrayDimFetch || !$column->var instanceof E\Variable ||
            $column->var->name!==$fn->params[0]->var->name || !$column->dim instanceof S\Int_ ||
            $column->dim->value!==0 || in_array(0,$slots,true)) return;
        $source->setAttribute('discardRows',$slots);
    }

    private function markTupleResults(T\Function_ $fn, array $slots, bool $table = false): T\Function_
    {
        $tree = new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor());
        [$fn] = $tree->traverse([$fn]);
        $last = end($fn->stmts);
        if (!$last instanceof T\Return_) return $fn;
        if (!$last->expr) return $fn;
        if (!$table) $this->markSelection($last->expr,$slots);
        $arrays = $last->expr instanceof E\Match_
            ? array_map(static fn($arm)=>$arm->body,$last->expr->arms) : [$last->expr];
        if ($table && $last->expr instanceof E\Array_) {
            $arrays = [];
            foreach ($last->expr->items as $item) {
                if (!$item || $item->unpack || $item->byRef) return $fn;
                $arrays[] = $item->value;
            }
        }
        foreach ($arrays as $tuple) {
            if (!$tuple instanceof E\Array_) continue;
            foreach ($tuple->items as $item) if (!$item || $item->unpack || $item->key || $item->byRef) continue 2;
            foreach ($slots as $i) {
                $expr = $tuple->items[$i]->value ?? null;
                if ($expr instanceof E\ArrowFunction && !$expr->returnType) $expr->setAttribute('discardExpectation',true);
                if ($table || !$expr instanceof E\Variable) continue;
                $refs = (new PhpParser\NodeFinder)->find($fn->stmts,static fn($node)=>
                    $node instanceof E\Variable && $node->name===$expr->name);
                if (count($refs)!==2) continue;
                foreach ($fn->stmts as $stmt) {
                    if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                        !$stmt->expr->var instanceof E\List_) continue;
                    foreach ($stmt->expr->var->items as $slot=>$target) {
                        if ($target && !$target->key && !$target->byRef && $target->value instanceof E\Variable &&
                            $target->value->name===$expr->name) $this->markSelection($stmt->expr->expr,[$slot]);
                    }
                }
            }
        }
        return $fn;
    }

    private function traitAssertion(E\MethodCall $call): bool
    {
        $method = (string)$call->name;
        $choices = $this->traitChecks[$method] ?? [];
        if (count($choices)!==1 || !$call->var instanceof E\Variable || $call->var->name!=='this') return false;
        $class = array_key_first($choices);
        [$hash,$node,$imports,$strict] = $choices[$class];
        $fn = $node->getMethod($method);
        $this->sourceHashes[$class] = $hash;
        $this->context = true;
        $this->invoke('requireContext('.var_export($class,true).')',[]);
        $visitor = new class($node,$class) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private T\Trait_ $node,private string $class) {}
            public function leaveNode(PhpParser\Node $expr) {
                if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Name &&
                    (string)$expr->class==='self' && $expr->name instanceof Identifier) {
                    foreach ($this->node->getConstants() as $decl) foreach ($decl->consts as $constant)
                        if ($decl->isPrivate() && (string)$constant->name===(string)$expr->name &&
                            $constant->value instanceof E\Array_) return clone $constant->value;
                }
                if ($expr instanceof E\MethodCall && $expr->var instanceof E\Variable &&
                    $expr->var->name==='this' && $expr->name instanceof Identifier &&
                    $this->node->getMethod((string)$expr->name)) {
                    return new E\FuncCall(new Name('@'.str_replace('\\','_',$this->class).'_'.$expr->name),
                        $expr->args,$expr->getAttributes());
                }
                return null;
            }
        };
        $prefix = '@'.str_replace('\\','_',$class).'_';
        $added = [];
        foreach ($node->getMethods() as $item) {
            if (!$item->stmts || $item->isStatic()) continue;
            $copy = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse([$item])[0];
            $added[$prefix.$item->name] = [$copy,$imports,$strict];
        }
        $this->helpers += $added;
        $checks = $this->checks;
        try {
            $args = $call->args;
            foreach ($args as $i=>$arg) {
                if (!$arg instanceof PhpParser\Node\Arg || $arg->name || $arg->unpack || !$arg->value instanceof E\ArrowFunction ||
                    !isset($fn->params[$i]) || !$this->discardedCallback($fn,$fn->params[$i]->var->name,$node)) continue;
                $args[$i] = clone $arg;
                $args[$i]->value = clone $arg->value;
                $args[$i]->value->setAttribute('discardExpectation',true);
            }
            $this->helper(new E\FuncCall(new Name('traitAssertion'),$args),$prefix.$method);
            must($this->checks>$checks,$call,'trait helper without checks');
        } finally {
            $this->helpers = array_diff_key($this->helpers,$added);
        }
        return true;
    }

    private function staticAssertion(E\StaticCall $call): bool
    {
        $class = ltrim($this->name($call->class,true),'\\');
        $key = $class.'::'.$call->name;
        if (!isset($this->staticAssertions[$key]) || self::isKept("$key@$class",$class)) return false;
        [$hash,$fn,$imports,$strict,$constants] = $this->staticAssertions[$key];
        $this->sourceHashes[$class] = $hash;
        $visitor = new class($constants) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $constants) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof E\ClassConstFetch && $node->class instanceof Name &&
                    (string)$node->class==='self' && $node->name instanceof Identifier &&
                    isset($this->constants[(string)$node->name])) return clone $this->constants[(string)$node->name];
                return null;
            }
        };
        $copy = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse([$fn])[0];
        $this->helpers[$key] = [$copy,$imports,$strict];
        $checks = $this->checks;
        try {
            $this->helper(new E\FuncCall(new Name('staticAssertion'),$call->args),$key);
            // Guard methods may be covered by throws()/throwsNoExceptions().
            // Keep the enclosing case's check count unchanged for these.
            $guard = count($copy->stmts)===1 && ($if=$copy->stmts[0]) instanceof T\If_ &&
                !$if->else && !$if->elseifs && count($if->stmts)===1 &&
                $if->stmts[0] instanceof T\Expression && $if->stmts[0]->expr instanceof E\Throw_;
            must($this->checks>$checks || $guard,$call,'static helper without checks');
        } finally {
            unset($this->helpers[$key]);
        }
        return true;
    }

    private function enumRows(E $expr): E
    {
        if (!$expr instanceof E\StaticCall || !$expr->class instanceof Name ||
            !$expr->name instanceof Identifier || (string)$expr->name!=='cases' || $expr->args) return $expr;
        $class = ltrim($this->name($expr->class,true),'\\');
        if (!isset($this->enumSources[$class])) return $expr;
        [$hash,$node] = $this->enumSources[$class];
        $this->sourceHashes[$class] = $hash;
        $items = [];
        foreach ($node->stmts as $case) {
            if (!$case instanceof T\EnumCase) continue;
            $value = new E\ClassConstFetch($expr->class,$case->name,$expr->getAttributes());
            if ($case->expr instanceof E\UnaryMinus && $case->expr->expr instanceof S\Int_) {
                $case=clone $case;
                $case->expr=new S\Int_(-$case->expr->expr->value);
            }
            $label = $class.' Enum ('.$case->name;
            if ($case->expr instanceof S\String_) {
                must(!preg_match('/[\x00-\x1f\x7f]/',$case->expr->value),$expr,'complex enum string');
                $label .= ", '".$case->expr->value."'";
            } elseif ($case->expr instanceof S\Int_) $label .= ', '.$case->expr->value;
            else must(!$case->expr,$expr,'computed enum value');
            $value->setAttribute('backingScalar',$case->expr);
            $value->setAttribute('enumLabel',str_replace('...','…',$label.')'));
            $items[] = new PhpParser\Node\ArrayItem($value);
        }
        return new E\Array_($items,$expr->getAttributes());
    }

    // Lower an explicitly indexed fake's assertion as an ordinary inlined
    // helper. The runtime verifies both the receiver and its source revision.
    private function fakeAssertion(E\MethodCall $call, string $receiver): bool
    {
        $method = (string)$call->name;
        $choices = $this->fakeSources[$method] ?? [];
        if (count($choices)!==1) return false;
        $class = array_key_first($choices);
        [$hash,$fn,$imports,$strict] = $choices[$class];
        $this->sourceHashes[$class] = $hash;
        $target = $this->invoke('verifiedFake($args[0],'.var_export($class,true).','.var_export($hash,true).')',[$receiver.'.clone()']);
        $visitor = new class extends PhpParser\NodeVisitorAbstract {
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof E\Variable && $node->name==='this') {
                    return new E\Variable('@fake',['fakeReceiver'=>true]);
                }
                return null;
            }
        };
        $copy = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse([$fn])[0];
        array_unshift($copy->params,new PhpParser\Node\Param(new E\Variable('@fake')));
        $arg = new PhpParser\Node\Arg(new E\Variable('receiver',['rustReceiver'=>$target]));
        $key = '@'.$class.'::'.$method;
        $this->helpers[$key] = [$copy,$imports,$strict];
        $checks = $this->checks;
        try {
            $this->helper(new E\FuncCall(new Name('fakeAssertion'),[$arg,...$call->args]),$key);
            // The helper has already emitted the conditional and the original
            // failure path. Reaching here at runtime means the guard passed.
            $guard = $fn->stmts[0] ?? null;
            if ($this->checks===$checks && count($fn->stmts)===1 && $guard instanceof T\If_ &&
                !$guard->else && !$guard->elseifs && $guard->stmts &&
                !(new PhpParser\NodeFinder)->findFirstInstanceOf($guard->stmts,T\Return_::class)) {
                $last = $guard->stmts[array_key_last($guard->stmts)];
                if ($last instanceof T\Expression && $last->expr instanceof E\Throw_ &&
                    $last->expr->expr instanceof E\New_ && $last->expr->expr->class instanceof Name) {
                    $type = $last->expr->expr->class;
                    $name = $type->isFullyQualified() ? (string)$type : ($imports[strtolower((string)$type)] ?? null);
                    if ($name==='PHPUnit\\Framework\\AssertionFailedError') $this->recordCheck();
                }
            }
            must($this->checks>$checks,$call,'fake without checks');
        } finally {
            unset($this->helpers[$key]);
        }
        return true;
    }
}
