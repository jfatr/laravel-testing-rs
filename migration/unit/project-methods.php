<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// The code of the project that takes the page of a browser test, or that opens it: methods of the test case, of its
// traits and parents, static methods of its classes, and closures. Rust drives the page, so their body is written
// where the test calls them, with a scope of its own. Only for the cases that serve their own application.
//
// Which method PHP calls is read from the sources here, and asked again to PHP when the test runs (Project::check).
trait UnitProjectMethods
{
    private array $caseTargets = []; // of pest()->extend(X::class)->in('Browser'): [classes, folder, targets]
    private array $methodTables = []; // class => [small name => entry of contextMethod()]
    private static array $scannedClasses = []; // for every file of the project: tests folder => [small name => file]
    private array $loweredMethods = [];
    private static array $keptMethods = []; // Class::name of those that a test without PHP leaves to the application.
    public static array $givenHelpers = []; // The names that the helpers of the project in Rust have: `TestCase::name`, `Class::name`.
    private bool $keepsMore = false; // Whether this case found another one.
    private array $inlinedMethods = []; // [class or null, name, SHA-256, line]
    private array $inlineClosures = []; // variable => the closure that it holds, with what it captured
    private array $inlineTables = []; // variable => ['entries'=>[key => closure], 'when'=>the Rust that says whether it has them]
    private array $tableChoices = []; // variable => the entries of the table that its value, a key or null, is of; false after the block that chose
    private ?PhpParser\Node\FunctionLike $ownScope = null; // the function whose statements Rust has now
    private array $pageAliases = []; // variable => [the name of its page, its kind]
    private array $pageDrivers = []; // variable => the page whose `->page()` it has
    private array $knownNull = []; // parameters without a value here
    private ?array $pageReturn = null; // [label, or null inside of a try, function, what each return gave]
    private ?array $returnedPage = null; // [variable, kind] of the last helper
    private const NOT_A_PAGE = [...BrowserCompiler::READS,'url','page','context','locator','title','unstrict','wait_for'];

    private function drivesPage(): bool
    {
        return $this->browser!==null && $this->browser->served;
    }

    // The recorders of the fakes are here, and not in the process of another server.
    private function otherProcess(): bool
    {
        return $this->browser!==null && !$this->browser->served && $this->browser->visited();
    }

    private bool $inFolders = false; // whether the case has hooks of its folder

    // PHP runs the hooks that Pest.php gives to the folder of this file, before the application of the case is served.
    private function folderHooks(): void
    {
        if ($this->browser?->portable) return;
        $hooks = ProjectFunctions::given()->hooksOf($this->sourcePath);
        $this->inFolders = $hooks!==[];
        if ($hooks) $this->invoke('Project::enter(['.implode(',',$hooks).'])',[]);
    }

    // A test without PHP has the code of those hooks as its own: before the hooks of its file, and after them at the
    // end. One that Rust could not write is a step for the application, Pest::beforeEach() with the number of the group.
    private function withFolderHooks(array $hooks, array $cleanup): array
    {
        $given = ProjectFunctions::given();
        $before = $after = [];
        // The class of the test case comes before any hook.
        if (isset($this->caseTable()['setup'])) $before[] = [new T\Expression(new E\MethodCall(new E\Variable('this'),'setUp'),['folderHook'=>'setUp'])];
        foreach ($given->hooksOf($this->sourcePath) as $id) foreach ($given->hookCode[$id] as $i=>[$when,$hook]) {
            $key = "$id.$i";
            $code = $hook instanceof E\ArrowFunction ? [new T\Expression($hook->expr,$hook->getAttributes())] : $hook->stmts;
            if (isset(self::$keptMethods[$key]) || $hook instanceof E\Closure && $hook->uses) {
                $code = [new T\Expression(new E\StaticCall(new Name\FullyQualified('Pest'),$when,[new Arg(new S\Int_($id))],$hook->getAttributes()),$hook->getAttributes())];
            }
            $code = self::withoutProcess($this->cloned(new T\Block($code,$hook->getAttributes()))->stmts);
            foreach ($code as $stmt) $stmt->setAttribute('folderHook',$key);
            if ($when==='beforeEach') $before[] = $code; else array_push($after,...$code);
        }
        if ($after) $cleanup = [[...$after,...($cleanup[0] ?? [])],...array_slice($cleanup,1)];
        return [[...$before,...$hooks],$cleanup];
    }

    // pest()->extend(A::class)->use(B::class)->in('Browser') and uses(A::class, B::class)->in('Browser').
    private function indexCaseClasses(E $x, array $imports, string $path): void
    {
        $classes = $targets = [];
        $given = false;
        for (; $x instanceof E\MethodCall || $x instanceof E\FuncCall; $x = $x->var) {
            $name = $x->name instanceof Identifier || $x->name instanceof Name ? (string)$x->name : '';
            if (in_array($name,['extend','extends','use','uses'],true)) foreach ($x->args as $arg) {
                $class = $arg instanceof Arg ? $arg->value : null;
                if (!$class instanceof E\ClassConstFetch || !$class->class instanceof Name) continue;
                $parts = $class->class->getParts();
                if (!$class->class->isFullyQualified()) $parts[0] = $imports[strtolower($parts[0])] ?? $parts[0];
                $classes[] = implode('\\',$parts);
            }
            if ($name==='in') {
                $given = true;
                foreach ($x->args as $arg) {
                    $value = $arg instanceof Arg ? $arg->value : null;
                    $targets[] = $value ? self::literalPath($value,dirname(realpath($path) ?: $path)) : null;
                }
            }
            if ($x instanceof E\FuncCall) break;
        }
        if ($classes && $given) $this->caseTargets[] = [$classes,dirname(realpath($path) ?: $path),$targets];
    }

    // The class and the traits of the test case of this file, the traits first, as Pest declares it.
    private function caseClasses(): array
    {
        $key = $this->sourcePath."\0".implode('|',$this->required)."\0".count($this->caseTargets);
        return $this->foundClasses[$key] ??= $this->findsClasses();
    }

    private array $foundClasses = [];
    private function findsClasses(): array
    {
        $file = $this->sourcePath===null ? false : realpath($this->sourcePath);
        if ($file===false || $this->applicationRoot===null) return [];
        $found = array_map(static fn($class)=>ltrim((string)$class,'\\'),$this->required);
        foreach ($this->caseTargets as [$classes,$folder,$targets]) if (self::isOf($file,$folder,$targets)) array_push($found,...$classes);
        return array_values(array_unique($found));
    }

    // Whether a test file is of what in() says, in a file of this folder.
    public static function isOf(string $file, string $folder, array $targets): bool
    {
        foreach ($targets as $target) {
            if ($target===null) continue;
            $target = str_starts_with($target,'/') ? $target : "$folder/$target";
            $target = rtrim(str_replace('/./','/',$target),'/');
            if (str_ends_with($target,'/.')) $target = substr($target,0,-2);
            if ($file===$target || str_starts_with($file,$target.'/') || fnmatch($target,$file) || fnmatch($target.'/*',$file)) return true;
        }
        return false;
    }

    // [file, digest, syntax with whole names] of a class of the project, by Composer or in the folder of its tests.
    private function ownClass(string $class): ?array
    {
        $class = ltrim($class,'\\');
        $entry = $this->projectClass($class);
        if (!$entry && $this->applicationRoot!==null) {
            $root = $this->applicationRoot.'/tests';
            if (!isset(self::$scannedClasses[$root])) {
                self::$scannedClasses[$root] = [];
                if (is_dir($root)) foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root,FilesystemIterator::SKIP_DOTS)) as $file) {
                    if (!$file->isFile() || $file->isLink() || $file->getExtension()!=='php' || str_ends_with($file->getFilename(),'Test.php')) continue;
                    $source = (string)file_get_contents($file->getPathname());
                    $space = preg_match('/^\s*namespace\s+([\w\\\\]+)\s*[;{]/m',$source,$m) ? $m[1].'\\' : '';
                    preg_match_all('/^\s*(?:(?:abstract|final|readonly)\s+)*(?:class|trait)\s+(\w+)/m',$source,$names);
                    foreach ($names[1] as $name) self::$scannedClasses[$root][strtolower($space.$name)] = $file->getPathname();
                }
            }
            if ($path=self::$scannedClasses[$root][strtolower($class)] ?? null) {
                global $parser;
                $source = $this->readSource($path,$path);
                try {
                    $tree = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\NameResolver,new CaseAliases))->traverse($parser->parse($source) ?? []);
                    $node = (new PhpParser\NodeFinder)->findFirst($tree,static fn($node)=>$node instanceof T\ClassLike && strtolower((string)($node->namespacedName ?? ''))===strtolower($class));
                    if ($node) $entry = $this->classFiles[$class] = [$path,hash('sha256',$source),$node];
                } catch (PhpParser\Error) {}
            }
        }
        // What a package gives stays in PHP.
        $root = realpath((string)$this->applicationRoot).'/';
        $path = $entry ? realpath($entry[0]) : false;
        return $path && str_starts_with($path,$root) && !str_starts_with($path,$root.'vendor/') ? $entry : null;
    }

    // The methods of a class as PHP resolves them: its own, those of its traits, and those that it inherits.
    private function methodTable(string $class, array $seen = []): array
    {
        $key = strtolower(ltrim($class,'\\'));
        if (isset($this->methodTables[$key])) return $this->methodTables[$key];
        if (isset($seen[$key]) || !($declared=$this->ownClass($class))) return [];
        [$path,$hash,$node] = $declared;
        $seen[$key] = true;
        $strict = preg_match('/^\s*declare\s*\(\s*strict_types\s*=\s*1\s*\)/m',(string)file_get_contents($path))===1;
        $table = $given = [];
        foreach ($node->getMethods() as $method)
            $table[strtolower((string)$method->name)] = ['method'=>$method,'class'=>ltrim($class,'\\'),'source'=>ltrim($class,'\\'),'hash'=>$hash,'strict'=>$strict];
        foreach ($node->getTraitUses() as $use) {
            foreach ($use->traits as $trait) foreach ($this->methodTable((string)$trait,$seen) as $name=>$entry) {
                // Two traits with one name, or a name that the class changes: PHP knows which one it is.
                $given[$name] = isset($given[$name]) || !$entry ? null : ['class'=>ltrim($class,'\\')]+$entry;
            }
            foreach ($use->adaptations as $rule) {
                $given[strtolower((string)$rule->method)] = null;
                if ($rule instanceof T\TraitUseAdaptation\Alias && $rule->newName) $given[strtolower((string)$rule->newName)] = null;
            }
        }
        $table += $given;
        if ($node instanceof T\Class_ && $node->extends) $table += $this->methodTable((string)$node->extends,$seen);
        return $this->methodTables[$key] = $table;
    }

    // A closure of the test that makes an assertion, given to a method of the project that catches what it throws.
    // In Pest the project's code takes the failed assertion, and the test can go on. One of Rust fails the case.
    private function swallowedAssertions(array $nodes): void
    {
        $finder = new PhpParser\NodeFinder;
        $given = [];
        foreach ($finder->findInstanceOf($nodes,E\Assign::class) as $assign)
            if ($assign->var instanceof E\Variable && is_string($assign->var->name)) $given[$assign->var->name][] = $assign->expr;
        foreach ($finder->find($nodes,static fn($node)=>$node instanceof E\CallLike && !$node->isFirstClassCallable()) as $call) {
            $closures = array_map(static fn($arg)=>$arg->value instanceof E\Variable && is_string($arg->value->name) && count($given[$arg->value->name] ?? [])===1
                ? $given[$arg->value->name][0] : $arg->value,$call->getArgs());
            $closures = array_filter($closures,static fn($value)=>$value instanceof E\Closure || $value instanceof E\ArrowFunction);
            if (!$closures || !$finder->findFirst($closures,static fn($node)=>called($node,['expect']) ||
                ($node instanceof E\MethodCall || $node instanceof E\StaticCall) && $node->name instanceof Identifier && str_starts_with((string)$node->name,'assert'))) continue;
            if (called($call,['rescue'])) must(false,$call,'rescue() of an assertion');
            if ($call instanceof E\New_) [$class,$method] = [$this->classOf($call,$given),'__construct'];
            elseif ($call instanceof E\StaticCall && $call->class instanceof Name && $call->name instanceof Identifier)
                [$class,$method] = [in_array(strtolower((string)$call->class),['self','static','parent'],true) ? null : $this->name($call->class,true),(string)$call->name];
            elseif ($call instanceof E\MethodCall && $call->name instanceof Identifier) [$class,$method] = [$this->classOf($call->var,$given),(string)$call->name];
            else continue;
            must($class===null || !$this->catchesFailure($class,strtolower($method)),$call,"$method() catches the assertions of its closure");
        }
    }

    // The class of an object that the test makes or resolves by its name, or null.
    private function classOf(E $x, array $given, int $depth = 0): ?string
    {
        if ($x instanceof E\New_) return $x->class instanceof Name ? $this->name($x->class,true) : null;
        if (called($x,['app','resolve']) && ($x->args[0]->value ?? null) instanceof E\ClassConstFetch && $x->args[0]->value->class instanceof Name)
            return $this->name($x->args[0]->value->class,true);
        if ($x instanceof E\Variable && is_string($x->name) && count($given[$x->name] ?? [])===1 && $depth<4)
            return $this->classOf($given[$x->name][0],$given,$depth+1);
        return null;
    }

    // Whether a catch ends by throwing what it took: the failed assertion still fails the test.
    private static function throwsAgain(T\Catch_ $catch): bool
    {
        $last = $catch->stmts[array_key_last($catch->stmts) ?? 0] ?? null;
        $thrown = $last instanceof T\Expression && $last->expr instanceof E\Throw_ ? $last->expr->expr : null;
        $finder = new PhpParser\NodeFinder;
        $leaves = static fn($node)=>$node instanceof T\Return_ || $node instanceof T\Break_ || $node instanceof T\Continue_ || $node instanceof T\Goto_ ||
            $node instanceof E\Exit_ || $node instanceof E\Assign && $node->var instanceof E\Variable && $node->var->name===$catch->var?->name;
        return $thrown instanceof E\Variable && $catch->var!==null && $thrown->name===$catch->var->name && !$finder->findFirst($catch->stmts,$leaves) &&
            count($finder->findInstanceOf($catch->stmts,E\Throw_::class))===1;
    }

    // Whether a method of the project, or one of the same class that it calls, catches a failed assertion.
    private function catchesFailure(string $class, string $method, array $seen = []): bool
    {
        if (isset($seen[$method]) || !($entry=$this->methodTable($class)[$method] ?? null) || !($entry['method'] ?? null)) return false;
        $seen[$method] = true;
        $this->sourceHashes[$entry['source']] = $entry['hash'];
        $finder = new PhpParser\NodeFinder;
        $body = $entry['method']->stmts ?? [];
        // What runs once the failure is taken, and before it is thrown again, can't take it.
        $after = [];
        foreach ($finder->findInstanceOf($body,T\Catch_::class) as $catch) if (self::throwsAgain($catch)) {
            foreach ($finder->find($catch->stmts,static fn()=>true) as $node) $after[spl_object_id($node)] = true;
        } else foreach ($catch->types as $type)
            if (in_array(ltrim((string)$type,'\\'),['Throwable','Exception','RuntimeException','Stringable'],true) || str_starts_with(ltrim((string)$type,'\\'),'PHPUnit\\')) return true;
        if ($finder->findFirst($body,static fn($node)=>$node instanceof E\FuncCall && $node->name instanceof Name && strtolower($node->name->getLast())==='rescue')) return true;
        $own = static fn($name)=>$name instanceof Name && (in_array(strtolower((string)$name),['self','static'],true) || strcasecmp(ltrim((string)$name,'\\'),ltrim($class,'\\'))===0);
        foreach ($finder->find($body,static fn($node)=>$node instanceof E\MethodCall && ($node->var instanceof E\Variable && $node->var->name==='this' ||
            $node->var instanceof E\New_ && $own($node->var->class)) || $node instanceof E\StaticCall && $own($node->class)) as $call)
            if (!isset($after[spl_object_id($call)]) && $call->name instanceof Identifier && $this->catchesFailure($class,strtolower((string)$call->name),$seen)) return true;
        return false;
    }

    // The methods of the test case.
    private array $caseTables = [];
    private function caseTable(): array
    {
        $key = implode('|',$this->caseClasses());
        if (isset($this->caseTables[$key])) return $this->caseTables[$key];
        $table = [];
        foreach ($this->caseClasses() as $class) foreach ($this->methodTable($class) as $method=>$entry) {
            // Pest puts the traits into its class, which extends the other one.
            $trait = ($this->ownClass($class)[2] ?? null) instanceof T\Trait_;
            $entry = $entry ? ['level'=>$trait ? 0 : 1]+$entry : ['level'=>$trait ? 0 : 1,'method'=>null];
            $before = $table[$method] ?? null;
            if (!$before || $entry['level']<$before['level']) $table[$method] = $entry;
            elseif ($entry['level']===$before['level'] && ($before['method'] ?? null)!==$entry['method']) $table[$method] = ['method'=>null]+$entry;
        }
        return $this->caseTables[$key] = $table;
    }

    // The method that $this->$name() calls, or null when no source of the project has it. $scope: the class of the
    // code that calls it, whose private methods come first. $from: the only class to look in, for parent:: and self::.
    private function contextMethod(string $name, ?string $scope = null, ?string $from = null): ?array
    {
        $name = strtolower($name);
        $table = [];
        if ($from!==null) $table = $this->methodTable($from);
        else $table = $this->caseTable();
        $found = $table[$name] ?? null;
        if ($scope!==null && $from===null && ($own=$this->methodTable($scope)[$name] ?? null) && $own['class']===$scope && $own['method']->isPrivate())
            return ['private'=>true]+$own;
        if (!$found || !($found['method'] ?? null) || $found['method']->isAbstract()) return null;
        // Out of the class that has it, nobody can call it.
        if ($found['method']->isPrivate() && $found['class']!==$scope && ($found['level'] ?? 1)!==0) return null;
        return $found;
    }

    // Whether Laravel or a package keeps this method of the test case for its own classes, as withoutExceptionHandling().
    private array $protectedMethods = [];
    private function isProtected(string $name): bool
    {
        $classes = $this->caseClasses();
        $key = implode('|',$classes);
        if (!isset($this->protectedMethods[$key])) {
            $this->protectedMethods[$key] = $seen = [];
            for ($pending = $classes; $pending;) {
                $class = strtolower($from = ltrim(array_shift($pending),'\\'));
                if (isset($seen[$class]) || !($node = ($this->ownClass($from) ?? $this->projectClass($from))[2] ?? null)) continue;
                $seen[$class] = true;
                foreach ($node->getMethods() as $method) $this->protectedMethods[$key][strtolower((string)$method->name)] ??= $method->isProtected();
                foreach ($node->getTraitUses() as $use) foreach ($use->traits as $trait) $pending[] = (string)$trait;
                if ($node instanceof T\Class_ && $node->extends) $pending[] = (string)$node->extends;
            }
        }
        return $this->protectedMethods[$key][strtolower($name)] ?? false;
    }

    private function entryOf(E\MethodCall $x, ?array $pages = null, ?array $objects = null, int $depth = 0): ?array
    {
        if (!$this->drivesPage() || !$x->name instanceof Identifier || $x->isFirstClassCallable()) return null;
        if (!self::isTestCase($x->var)) return $this->objectEntry($x,$pages,$objects,$depth);
        if (browserRoleName((string)$x->name)) return null;
        return $this->contextMethod((string)$x->name,$x->getAttribute('projectScope'),$x->getAttribute('projectParent'));
    }

    // X::name(), a static method of a class of the project that is not the test case.
    private function staticEntry($x): ?array
    {
        if (!$this->drivesPage() || !$x instanceof E\StaticCall || !$x->class instanceof Name || !$x->name instanceof Identifier || $x->isFirstClassCallable()) return null;
        try {
            $class = ltrim($this->name($x->class,true),'\\');
        } catch (DomainException) {
            return null;
        }
        $entry = $this->ownClass($class) ? $this->methodTable($class)[strtolower((string)$x->name)] ?? null : null;
        // 'from' is the class of static::, whatever class has the method.
        return $entry && $entry['method']->isStatic() && ($entry['method']->isPublic() || $x->getAttribute('projectStatic')) && $entry['method']->stmts!==null ? ['from'=>$class]+$entry : null;
    }

    // The method out of its class: what it calls self, static and parent has another name in the test.
    private function lowered(array $entry): T\ClassMethod
    {
        $id = $entry['class'].'|'.$entry['source'].'|'.$entry['method']->name.'|'.(isset($entry['from']) ? 'static '.$entry['from'] : '').(isset($entry['bound']) ? 'bound' : '').(isset($entry['object']) ? 'object' : '');
        if (isset($this->loweredMethods[$id])) return $this->cloned($this->loweredMethods[$id]);
        $method = $entry['method'];
        $finder = new PhpParser\NodeFinder;
        $bad = $finder->findFirst($method->stmts,static fn($n)=>called($n,['func_get_arg','func_get_args','func_num_args','compact','extract','get_defined_vars','eval']) ||
            $n instanceof E\Yield_ || $n instanceof E\YieldFrom || $n instanceof E\Eval_ || $n instanceof T\Global_ || $n instanceof T\Goto_ ||
            $n instanceof E\Variable && !is_string($n->name) || $n instanceof E\StaticPropertyFetch && $n->class instanceof Name && $n->class->isSpecialClassName());
        if ($bad) throw new KeptInPhp('line '.$bad->getStartLine().' what '.$method->name.'() does with its scope');
        $visitor = new class($entry,$this->constantOf(...),isset($entry['from']),fn($class)=>$this->parentOf($class),$this->isSameMethod(...),$this->contextMethods($this->sourcePath),isset($entry['bound']),$this->methodTable(...),$this->playwrightMethod(...)) extends PhpParser\NodeVisitorAbstract {
            private int $depth = 0;
            public function __construct(private array $entry, private Closure $constant, private bool $static, private Closure $parent, private Closure $isSame, private array $own, private bool $bound,
                private Closure $table, private Closure $isPlaywright) {}

            // In a method of a page object, $this is that object, and not the test case.
            private function ofObject(PhpParser\Node $node)
            {
                [$class,$from] = [$this->entry['class'],$this->entry['from']];
                if ($node instanceof E\Variable && $node->name==='this') return new E\Variable('@this',['objectClass'=>$from]+$node->getAttributes());
                if ($node instanceof E\MethodCall && $node->name instanceof Identifier && $node->var instanceof E\Variable && $node->var->name==='@this') {
                    if (!$node->args && ($this->isPlaywright)($from,(string)$node->name))
                        return new E\MethodCall(new E\Variable('@object_page',$node->getAttributes()),'page',[],$node->getAttributes());
                    $node->setAttribute('projectScope',$class);
                    $method = ($this->table)($from)[strtolower((string)$node->name)]['method'] ?? null;
                    if ($method?->isStatic()) return new E\StaticCall(new Name\FullyQualified($from),$node->name,$node->args,['projectStatic'=>true]+$node->getAttributes());
                }
                $kind = ($node instanceof E\ClassConstFetch || $node instanceof E\StaticCall || $node instanceof E\New_ || $node instanceof E\Instanceof_) && $node->class instanceof Name ? strtolower((string)$node->class) : '';
                if (!in_array($kind,['self','static','parent'],true)) return null;
                $owner = match ($kind) { 'parent'=>($this->parent)($class), 'static'=>$from, default=>$class };
                if ($node instanceof E\ClassConstFetch) {
                    must($node->name instanceof Identifier,$node,'a constant named as the test runs');
                    return (string)$node->name==='class' ? new S\String_((string)$owner,$node->getAttributes()) : ($this->constant)($node,$owner,(string)$node->name,false);
                }
                if ($node instanceof E\StaticCall) {
                    must($node->name instanceof Identifier,$node,'a method named as the test runs');
                    $method = ($this->table)($owner)[strtolower((string)$node->name)]['method'] ?? null;
                    must($method!==null,$node,'the method '.$node->name.' of a page object');
                    if ($method->isStatic()) return new E\StaticCall(new Name\FullyQualified($owner),$node->name,$node->args,['projectStatic'=>true]+$node->getAttributes());
                    return new E\MethodCall(new E\Variable('@this',['objectClass'=>$from]),$node->name,$node->args,['projectScope'=>$class,'projectParent'=>$owner]+$node->getAttributes());
                }
                $node->class = new Name\FullyQualified((string)$owner,$node->class->getAttributes());
                return $node;
            }

            // In a closure that the test binds to its case, which has the class of the case too.
            private function rebound(): bool
            {
                return $this->bound && $this->depth>0;
            }

            public function enterNode(PhpParser\Node $node)
            {
                if ($node instanceof E\Closure || $node instanceof E\ArrowFunction) ++$this->depth;
                if ($node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                $class = $this->entry['class'];
                if ($node instanceof S\MagicConst\Class_) return new S\String_($class,$node->getAttributes());
                if ($node instanceof S\MagicConst\Function_) return new S\String_((string)$this->entry['method']->name,$node->getAttributes());
                must(!$node instanceof S\MagicConst || $node instanceof S\MagicConst\Line,$node,'the place of a method of the project');
                return $node instanceof S\MagicConst\Line ? new S\Int_($node->getStartLine(),$node->getAttributes()) : null;
            }

            public function leaveNode(PhpParser\Node $node)
            {
                if ($node instanceof E\Closure || $node instanceof E\ArrowFunction) --$this->depth;
                $class = $this->entry['class'];
                if (isset($this->entry['object'])) return $this->ofObject($node);
                // `fn (self $case): static`: the class whose code this is. What a function gives back is said by its body.
                if ($node instanceof PhpParser\Node\Param && $node->type instanceof Name && (string)$node->type==='self') $node->type = new Name\FullyQualified($class);
                if ($node instanceof PhpParser\Node\FunctionLike && $node->getReturnType() instanceof Name && $node->getReturnType()->isSpecialClassName()) $node->returnType = null;
                $special = static fn($name)=>$name instanceof Name && in_array($text=strtolower((string)$name),['self','static','parent'],true) ? $text : null;
                must(!$this->rebound() || !($node instanceof E\ClassConstFetch || $node instanceof E\StaticCall || $node instanceof E\New_) || !$special($node->class),$node,'the class of a closure of the project');
                if ($node instanceof E\ClassConstFetch && ($kind=$special($node->class))) {
                    must($node->name instanceof Identifier,$node,'a constant named as the test runs');
                    // The class of the object is the one that Pest declares.
                    must((string)$node->name!=='class' || $kind!=='static' || $this->static,$node,'the class of the test case');
                    $from = match (true) { $kind==='parent'=>($this->parent)($class), $kind==='static' && $this->static=>$this->entry['from'], default=>$class };
                    if ((string)$node->name==='class') return new S\String_((string)$from,$node->getAttributes());
                    return ($this->constant)($node,$from,(string)$node->name,$kind==='static' && !$this->static);
                }
                if ($node instanceof E\StaticCall && ($kind=$special($node->class)) && $node->name instanceof Identifier) {
                    if ($this->static) {
                        // self:: and parent:: keep the class of static::, so the method is called on that one.
                        $called = $this->entry['from'];
                        must($kind==='static' || ($this->isSame)($kind==='parent' ? ($this->parent)($class) : $class,$called,(string)$node->name),$node,'a method that another class has too');
                        $node->class = new Name\FullyQualified($called,$node->class->getAttributes());
                        $node->setAttribute('projectStatic',true);
                        return $node;
                    }
                    $attributes = ['projectScope'=>$class]+($kind==='static' ? [] : ['projectParent'=>$kind==='self' ? $class : ($this->parent)($class)]);
                    return new E\MethodCall(new E\Variable('this'),$node->name,$node->args,$attributes+$node->getAttributes());
                }
                must(!($node instanceof E\New_ || $node instanceof E\Instanceof_) || !$special($node->class),$node,'the class of a method of the project');
                if ($node instanceof E\MethodCall && $node->name instanceof Identifier &&
                    (($node->var instanceof E\Variable && $node->var->name==='this') || (called($node->var,['test']) && !$node->var->args))) {
                    if ((string)$node->name==='visit' && !isset($this->own['visit']) && !$node->isFirstClassCallable())
                        return new E\FuncCall(new Name('visit'),$node->args,$node->getAttributes());
                    if (!$this->rebound()) $node->setAttribute('projectScope',$class);
                }
                if ($node instanceof E\Variable && $node->name==='this') must(!$this->static || $this->rebound(),$node,'$this in a static method');
                return null;
            }
        };
        try {
            $lowered = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse([$method])[0];
            $lowered = rewrittenForPage($lowered);
            if ($this->browser?->portable && $lowered->stmts) $lowered->stmts = self::withoutProcess($lowered->stmts);
        } catch (DomainException $error) {
            throw new KeptInPhp($error->getMessage());
        }
        // Known from now on: what it calls may call it again.
        $this->loweredMethods[$id] = $lowered;
        try {
            $this->ownPages($lowered->stmts);
        } catch (DomainException $error) {
            unset($this->loweredMethods[$id]);
            throw $error;
        }
        return $this->cloned($lowered);
    }

    private function isSameMethod(string $class, string $other, string $name): bool
    {
        return strcasecmp($class,$other)===0 || ($this->methodTable($class)[strtolower($name)]['method'] ?? null)===($this->methodTable($other)[strtolower($name)]['method'] ?? null);
    }

    private function parentOf(string $class): string
    {
        $node = $this->ownClass($class)[2] ?? null;
        must($node instanceof T\Class_ && $node->extends,$node ?? new T\Nop,'the parent of '.$class);
        return (string)$node->extends;
    }

    // A constant of the class: its value, which only the class may be able to read, or its name when all can.
    private function constantOf(E\ClassConstFetch $x, string $class, string $name, bool $late): E
    {
        // static:: is about the class of the test, which can have its own.
        $from = $class;
        if ($late) foreach ($this->caseClasses() as $case) if (($this->ownClass($case)[2] ?? null) instanceof T\Class_) $from = $case;
        for ($owner=$from, $pending=[]; $owner!==null; $owner=array_shift($pending)) {
            $node = $this->ownClass($owner)[2] ?? null;
            if (!$node) continue;
            foreach ($node->getConstants() as $group) foreach ($group->consts as $constant) {
                if ((string)$constant->name!==$name) continue;
                if ($this->literalValue($constant->value)) return $this->cloned($constant->value);
                if (!$group->isPublic() && ($value=$this->privateConstant($constant->value,$owner))) return $value;
                must($group->isPublic(),$x,'a private constant of the project');
                return new E\ClassConstFetch(new Name\FullyQualified($owner),$name,$x->getAttributes());
            }
            foreach ($node->getTraitUses() as $use) foreach ($use->traits as $trait) $pending[] = (string)$trait;
            if (($node instanceof T\Class_ || $node instanceof T\Enum_) && ($node->extends ?? null)) $pending[] = (string)$node->extends;
            if ($node instanceof T\Class_ || $node instanceof T\Enum_) foreach ($node->implements as $interface) $pending[] = (string)$interface;
        }
        throw new DomainException('line '.$x->getStartLine().' unknown constant '.$name);
    }

    // self::DIALOG.' input', with the constants that it is made of.
    private function privateConstant(E $value, string $class): ?E
    {
        if ($this->literalValue($value)) return $this->cloned($value);
        if ($value instanceof E\BinaryOp\Concat) {
            $left = $this->privateConstant($value->left,$class);
            $right = $left ? $this->privateConstant($value->right,$class) : null;
            if (!$right) return null;
            return $left instanceof S\String_ && $right instanceof S\String_ ? new S\String_($left->value.$right->value,$value->getAttributes()) : new E\BinaryOp\Concat($left,$right,$value->getAttributes());
        }
        if (!$value instanceof E\ClassConstFetch || !$value->class instanceof Name || !$value->name instanceof Identifier) return null;
        $from = match (strtolower((string)$value->class)) {'self'=>$class, 'parent'=>$this->parentOf($class), 'static'=>null, default=>$this->ownClass(ltrim((string)$value->class,'\\')) ? ltrim((string)$value->class,'\\') : null};
        return $from===null ? null : $this->constantOf($value,$from,(string)$value->name,false);
    }

    // Whether this code opens a page, itself or in another method. $seen: the methods that were looked at.
    private function opensPage(array $nodes, array &$seen = []): bool
    {
        foreach ((new PhpParser\NodeFinder)->find($nodes,static fn($n)=>$n instanceof E\CallLike) as $call) {
            if (called($call,['visit'])) return true;
            $entry = $call instanceof E\MethodCall ? $this->entryOf($call) : $this->staticEntry($call);
            if (!$entry) continue;
            $id = strtolower($entry['class'].'|'.$entry['source'].'|'.$entry['method']->name.'|'.($entry['from'] ?? ''));
            if (isset($seen[$id])) continue;
            $seen[$id] = true;
            if ($this->opensPage($this->bodyOf($entry),$seen)) return true;
        }
        return false;
    }

    // The statements of a method, only to look at them. One that PHP has to run has its calls named as `lowered` does.
    private function bodyOf(array $entry): array
    {
        try {
            return $this->lowered($entry)->stmts;
        } catch (KeptInPhp) {
            if (isset($entry['object'])) return [];
        }
        $visitor = new class($entry,fn($class)=>$this->ownClass($class)[2]->extends ?? null) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $entry, private Closure $parent) {}
            public function leaveNode(PhpParser\Node $node)
            {
                $class = $this->entry['class'];
                if ($node instanceof E\MethodCall && $node->name instanceof Identifier && $node->var instanceof E\Variable && $node->var->name==='this') {
                    if ((string)$node->name==='visit') return new E\FuncCall(new Name('visit'),$node->args,$node->getAttributes());
                    $node->setAttribute('projectScope',$class);
                }
                $kind = $node instanceof E\StaticCall && $node->class instanceof Name && $node->name instanceof Identifier ? strtolower((string)$node->class) : '';
                if (!in_array($kind,['self','static','parent'],true)) return null;
                if (isset($this->entry['from'])) return new E\StaticCall(new Name\FullyQualified($this->entry['from']),$node->name,$node->args,$node->getAttributes());
                $from = match ($kind) { 'self'=>$class, 'parent'=>(string)(($this->parent)($class) ?? $class), default=>null };
                return new E\MethodCall(new E\Variable('this'),$node->name,$node->args,['projectScope'=>$class]+($from===null ? [] : ['projectParent'=>$from])+$node->getAttributes());
            }
        };
        $stmts = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse($entry['method']->stmts ?? []);
        $this->ownPages($stmts);
        return $stmts;
    }

    // What a test asks of its own process in PHP, and Rust has none of it: its alarms and signals, its time limit and
    // what Laravel keeps in static properties. A function that Rust has not does not exist there.
    private static function withoutProcess(array $stmts): array
    {
        return (new PhpParser\NodeTraverser(new class extends PhpParser\NodeVisitorAbstract {
            public function leaveNode(PhpParser\Node $node)
            {
                if ($node instanceof E\FuncCall && $node->name instanceof Name) {
                    // The hooks of Pest.php come with the names that PHP resolved.
                    if ($node->name->isFullyQualified() && count($node->name->getParts())===1) $node->name = new Name((string)$node->name,$node->name->getAttributes());
                    if (called($node,['function_exists']) && ($name=$node->args[0]->value ?? null) instanceof S\String_ && str_starts_with($name->value,'pcntl_'))
                        return new E\ConstFetch(new Name('false'),$node->getAttributes());
                }
                if ($node instanceof T\If_ && $node->cond instanceof E\ConstFetch && strtolower((string)$node->cond->name)==='false' && !$node->elseifs) return $node->else?->stmts ?? PhpParser\NodeVisitor::REMOVE_NODE;
                if (!$node instanceof T\Expression) return null;
                $x = $node->expr instanceof E\ErrorSuppress ? $node->expr->expr : $node->expr;
                if (called($x,['set_time_limit','ignore_user_abort','gc_collect_cycles','pcntl_alarm','pcntl_signal','pcntl_async_signals'])) return PhpParser\NodeVisitor::REMOVE_NODE;
                // (static function () { Model::$guardableColumns = []; })->bindTo(null, Model::class)()
                $made = $x instanceof E\FuncCall && $x->name instanceof E\MethodCall && $x->name->name instanceof Identifier && in_array((string)$x->name->name,['bindTo','bind'],true) ? $x->name->var : null;
                if ($made instanceof E\Closure && $made->stmts && array_all($made->stmts,static fn($stmt)=>$stmt instanceof T\Expression && $stmt->expr instanceof E\Assign &&
                    $stmt->expr->var instanceof E\StaticPropertyFetch && $stmt->expr->var->class instanceof Name && str_starts_with(ltrim((string)$stmt->expr->var->class,'\\'),'Illuminate\\'))) return PhpParser\NodeVisitor::REMOVE_NODE;
                return null;
            }
        }))->traverse($stmts);
    }

    // $this->setUp(), of the class of the test case or of its parent. The one of Laravel makes the application, which is
    // there, and calls the setUpName() of each trait. The helper TestCase::setUp has run before the case.
    private function setsUp(T $stmt): bool
    {
        $x = $stmt instanceof T\Expression ? $stmt->expr : null;
        if (!$this->browser?->portable || !$this->drivesPage() || !$x instanceof E\MethodCall || !$x->name instanceof Identifier || (string)$x->name!=='setUp' || !self::isTestCase($x->var)) return false;
        if (!$x->hasAttribute('projectParent')) $this->startProperties($stmt);
        $entry = $this->entryOf($x);
        $short = $entry ? substr((string)strrchr('\\'.$entry['class'],'\\'),1) : null;
        if ($short!==null && isset(self::$givenHelpers["$short::setUp"])) {
            $this->context = true;
            if ($short!=='TestCase') $this->invoke("\\$short::setUp()",[]);
            return true;
        }
        if ($entry) return false;
        // What the project does before the transaction of a test, which Laravel opens first.
        if (($this->caseTable()['begindatabasetransaction']['method'] ?? null) && $this->ownClass($this->caseTable()['begindatabasetransaction']['class']))
            $this->caseStatement(new T\Expression(new E\MethodCall(new E\Variable('this'),'beginDatabaseTransaction'),$stmt->getAttributes()));
        foreach ($this->caseTable() as $name=>$own) {
            $trait = isset($own['source']) ? substr((string)strrchr('\\'.$own['source'],'\\'),1) : '';
            if ($own && $own['method'] && $own['source']!==$own['class'] && $name===strtolower("setUp$trait"))
                $this->caseStatement(new T\Expression(new E\MethodCall(new E\Variable('this'),(string)$own['method']->name),$stmt->getAttributes()));
        }
        return true;
    }

    // `protected $tenant = 'acme';` of the classes of the test case, which PHP gives each test before its setUp().
    private function startProperties(T $stmt): void
    {
        $known = [];
        // The class of a test comes before its parents and their traits.
        foreach ($this->caseClasses() as $class) for ($pending=[$class]; ($owner=array_shift($pending))!==null; ) {
            $node = $this->ownClass($owner)[2] ?? null;
            if (!$node) continue;
            foreach ($node->getProperties() as $group) foreach ($group->isStatic() ? [] : $group->props as $property) {
                $name = (string)$property->name;
                if (isset($known[$name])) continue;
                $known[$name] = true;
                if (!$property->default || !$this->literalValue($property->default)) continue;
                $this->caseStatement(new T\Expression(new E\Assign(new E\PropertyFetch(new E\Variable('this'),$name),$this->cloned($property->default)),$stmt->getAttributes()));
            }
            foreach ($node->getTraitUses() as $use) foreach ($use->traits as $trait) $pending[] = (string)$trait;
            if ($node instanceof T\Class_ && $node->extends) $pending[] = (string)$node->extends;
        }
    }

    private function hookStatement(T $stmt): void
    {
        $x = $stmt instanceof T\Expression ? $stmt->expr : null;
        if ($stmt->hasAttribute('folderHook') && $x instanceof E\StaticCall && (string)$x->class==='Pest') {
            $this->context = true;
            $this->invoke('\Pest::'.$x->name.'('.$x->args[0]->value->value.')',[]);
            return;
        }
        try {
            $this->caseStatement($stmt);
        } catch (DomainException $error) {
            $hook = $stmt->getAttribute('folderHook');
            if ($hook!==null && !$this->keepsMore && !isset(self::$keptMethods[$hook])) self::$keptMethods[$hook] = $this->keepsMore = true;
            throw $error;
        }
    }

    // Whether Rust has the body. A test without PHP has those of all the methods that it calls, but for the ones
    // that Rust could not write: the application answers a step with their name.
    private function needsBody(array $entry, array $args): bool
    {
        $kept = self::isKept(self::methodKey($entry),$entry['from'] ?? 'TestCase');
        return $this->browser?->portable && !$kept || $this->takesPage($entry,$args);
    }

    // $key: what methodKey() gives. $class: the one that a helper of the project in Rust has before the name.
    private static function isKept(string $key, string $class): bool
    {
        $name = explode('@',explode('::',$key,2)[1] ?? '')[0];
        return isset(self::$keptMethods[$key]) || isset(self::$givenHelpers[substr((string)strrchr("\\$class",'\\'),1).'::'.$name]);
    }

    // It takes the page, or opens one: nothing else can run it.
    private function takesPage(array $entry, array $args): bool
    {
        if (isset($entry['object'])) return true;
        foreach ($args as $arg) {
            $value = $arg instanceof Arg ? $arg->value : null;
            if ($value && ($this->givesPage($value,$this->pageNames()) || $this->boundClosure($value) || $this->objectClass($value)!==null)) return true;
        }
        return $this->opensPage($this->bodyOf($entry));
    }

    private static function methodKey(array $entry): string
    {
        return $entry['class'].'::'.$entry['method']->name.(isset($entry['from']) ? '@'.$entry['from'] : '');
    }

    private function pageNames(): array
    {
        return ($this->browser?->page()===null ? [] : [$this->browser->page()=>true])+array_map(static fn()=>true,$this->pageAliases);
    }

    // Whether the expression is a page, and not something that is read from it. $pages: the variables that hold one.
    private function givesPage(E $x, array $pages, int $depth = 0): bool
    {
        if ($depth>16) return false;
        if ($x instanceof E\Variable) return is_string($x->name) && isset($pages[$x->name]);
        if ($x instanceof E\PropertyFetch) return $x->name instanceof Identifier && $x->var instanceof E\Variable && ($class=$x->var->getAttribute('objectClass')) && $this->isPageField($class,(string)$x->name);
        if (called($x,['visit'])) return true;
        if ($x instanceof E\Assign) return $this->givesPage($x->expr,$pages,$depth+1);
        if ($fn=$this->pageFunction($x)) return $this->returnsPage($fn,$this->pageParameters($fn,$x->args,$pages,$depth),$depth+1);
        if ($x instanceof E\StaticCall) return ($entry=$this->staticEntry($x)) && $this->returnsPage($this->bodyOf($entry),$this->pageParameters($entry['method'],$x->args,$pages,$depth),$depth+1);
        if ($x instanceof E\FuncCall && $x->name instanceof E\Variable && is_string($x->name->name) && ($closure=$this->inlineClosures[$x->name->name] ?? null))
            return $this->returnsPage($closure['fn'],$this->pageParameters($closure['fn'],$x->args,$pages,$depth)+$closure['pages'],$depth+1);
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier || $x->isFirstClassCallable()) return false;
        if ($this->isSignIn($x)) return $this->signInGives($x)==='page';
        if ($entry=$this->entryOf($x)) return $this->returnsPage($this->bodyOf($entry),$this->pageParameters($entry['method'],$x->args,$pages,$depth),$depth+1);
        // However many steps the chain of a page has, it is the same page.
        return !in_array((string)$x->name,self::NOT_A_PAGE,true) && $this->givesPage($x->var,$pages,$depth);
    }

    private function pageParameters($fn, array $args, array $pages, int $depth): array
    {
        $names = [];
        foreach ($args as $i=>$arg) {
            if (!$arg instanceof Arg || $arg->unpack || !$this->givesPage($arg->value,$pages,$depth+1)) continue;
            if ($arg->name) $names[(string)$arg->name] = true;
            elseif (isset($fn->params[$i])) $names[$fn->params[$i]->var->name] = true;
        }
        return $names;
    }

    // Whether a function ends with the page on all its paths, when these parameters are pages.
    private function returnsPage($fn, array $pages, int $depth): bool
    {
        $stmts = array_values(array_filter(is_array($fn) ? $fn : $fn->stmts ?? [],static fn($stmt)=>!$stmt instanceof T\Nop));
        [$returns,$sets] = [[],[]];
        $visitor = new class($returns,$sets) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array &$returns, private array &$sets) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof PhpParser\Node\FunctionLike || $node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                if ($node instanceof T\Return_) $this->returns[] = $node;
                if ($node instanceof E\Assign && $node->var instanceof E\Variable && is_string($node->var->name)) $this->sets[] = $node;
                return null;
            }
        };
        (new PhpParser\NodeTraverser($visitor))->traverse($stmts);
        if (!$returns || !$stmts || !end($stmts) instanceof T\Return_) return false;
        foreach ($sets as $set) if ($this->givesPage($set->expr,$pages,$depth)) $pages[$set->var->name] = true;
        foreach ($returns as $return) if (!$return->expr || !$this->givesPage($return->expr,$pages,$depth)) return false;
        return true;
    }

    // What only says how the page will open leaves it as visit() gave it.
    private static function kindAfter(array $chain): string
    {
        return array_all($chain,static fn($step)=>$step->name instanceof Identifier &&
            in_array((string)$step->name,['inDarkMode','inLightMode','withLocale','withUserAgent','withHost','withTimezone','geolocation'],true)) ? 'pending' : 'awaitable';
    }

    // Run what gives a page, and give the variable that has it.
    private function runPage(E $x): E\Variable
    {
        $x = $this->named($x);
        if ($x instanceof E\Variable) return $x;
        $chain = [];
        for ($base=$x; $base instanceof E\MethodCall && !$this->isOwn($base); $base=$base->var) array_unshift($chain,$base);
        if (called($base,['visit'])) {
            $page = '@page:'.count($this->lines).'_'.$this->calls;
            $this->plainStatement(new T\Expression(new E\Assign(new E\Variable($page),$x),$x->getAttributes()));
            return new E\Variable($page,['pageKind'=>$this->browser->pageKind=self::kindAfter($chain)]);
        }
        if ($base instanceof E\Assign) {
            $this->caseStatement(new T\Expression($base,$base->getAttributes()));
            $page = $this->named($base->var);
        } elseif ($base instanceof E\Variable) $page = $base;
        elseif ($this->isSignIn($base)) $page = $this->signIn($base)[0];
        else {
            $this->returnedPage = null;
            $this->inlineCall($base);
            must($this->returnedPage!==null,$x,'a page that PHP opens');
            [$name,$kind] = $this->returnedPage;
            $page = new E\Variable($name,['pageKind'=>$kind]);
        }
        if (!$chain) return $page;
        $steps = $page;
        foreach ($chain as $step) $steps = new E\MethodCall($steps,$step->name,$step->args,$step->getAttributes());
        $this->plainStatement(new T\Expression($steps,$x->getAttributes()));
        return new E\Variable($page->name,['pageKind'=>'awaitable']);
    }

    // The code that Rust has to write of a call to the project, wherever it is.
    private function inlineCall(E $x): string
    {
        if ($x instanceof E\MethodCall && ($entry=$this->entryOf($x))) return $this->inlineMethod($entry,$x);
        if ($entry=$this->staticEntry($x)) return $this->inlineMethod($entry,$x);
        if ($this->pageFunction($x)) {
            $this->helpers[$name=(string)$x->name]['page'] = true;
            return $this->helper($x,$name);
        }
        must($x instanceof E\FuncCall && $x->name instanceof E\Variable && isset($this->inlineClosures[$x->name->name]),$x,'a page that PHP opens');
        return $this->callClosure($this->inlineClosures[$x->name->name],$x->args,$x);
    }

    // A call that Rust can follow into the project, or to a closure of the test.
    private function ownCall($x): bool
    {
        while ($x instanceof E\MethodCall && !$this->isOwn($x) && !$this->closureSource($x->var)) $x = $x->var;
        return $x instanceof E\MethodCall || $this->pageFunction($x) || $x instanceof E\FuncCall && $this->closureSource($x->name) || $x instanceof E\StaticCall && $this->staticEntry($x) || $x instanceof E\FuncCall && $x->name instanceof E\Variable;
    }

    private function remember(array $entry): void
    {
        $this->sourceHashes[$entry['source']] = $entry['hash'];
        // The class that the test calls, which may have a method of its own by then.
        $class = $entry['asked'] ?? $entry['from'] ?? (isset($entry['private']) ? $entry['class'] : null);
        $name = (string)$entry['method']->name;
        $this->inlinedMethods["$class::$name:{$entry['method']->getStartLine()}"] = [$class,$name,$entry['hash'],self::firstLine($entry['method'])];
    }

    // The lines that ask PHP whether the methods that Rust has here are still the ones that it would call.
    private function projectCheck(): array
    {
        if (!$this->inlinedMethods || $this->browser?->portable) return [];
        $written = $this->lines;
        $this->lines = [];
        $this->context = true;
        $this->invoke('Project::check('.var_export(array_values($this->inlinedMethods),true).')',[]);
        [$check, $this->lines] = [$this->lines, $written];
        return $check;
    }

    // Where PHP says that a function begins: after its attributes and its comment.
    private static function firstLine($method): int
    {
        return $method->attrGroups ? -1 : $method->getStartLine();
    }

    private function inlineMethod(array $entry, E $x): string
    {
        if ($this->browser?->portable && !$this->takesPage($entry,$x->args)) {
            try {
                return $this->inlineBody($entry,$x);
            } catch (DomainException $error) {
                // Only the innermost one: the others may do without it. The case is translated again.
                if (!$this->keepsMore) self::$keptMethods[self::methodKey($entry)] = $this->keepsMore = true;
                throw $error;
            }
        }
        return $this->inlineBody($entry,$x);
    }

    private function inlineBody(array $entry, E $x): string
    {
        if (isset($entry['object'])) return $this->objectCall($entry,$x);
        $method = $this->lowered($entry);
        $method->stmts = $this->ownProperties($entry,$method->stmts);
        $name = $entry['class'].'::'.$method->name.(isset($entry['from']) ? '@'.$entry['from'] : '');
        if ($x->getAttribute('projectParent')) $entry['private'] = true;
        $this->remember($entry);
        $this->context = true;
        $this->helpers[$name] = [$method,[],$entry['strict'],'page'=>true];
        return $this->helper(new E\FuncCall(new Name($name),$x->args,$x->getAttributes()),$name);
    }

    // Rust writes the body in the test, whose class can't see what is private in a parent: PHP reads and writes it there.
    private function ownProperties(array $entry, array $stmts): array
    {
        $node = $this->ownClass($entry['class'])[2] ?? null;
        if (isset($entry['from']) || !$node instanceof T\Class_) return $stmts;
        $private = [];
        for ($pending = [$node]; $one = array_shift($pending);) {
            foreach ($one->getProperties() as $group) if ($group->isPrivate() || $group->isPrivateSet()) foreach ($group->props as $prop) $private[(string)$prop->name] = true;
            foreach ($one->getMethod('__construct')?->params ?? [] as $param) if ($param->isPrivate() || $param->isPrivateSet()) $private[$param->var->name] = true;
            foreach ($one->getTraitUses() as $use) foreach ($use->traits as $trait) if ($used=$this->ownClass((string)$trait)[2] ?? null) $pending[] = $used;
        }
        if (!$private) return $stmts;
        $isPrivate = static fn($n)=>($n instanceof E\PropertyFetch || $n instanceof E\NullsafePropertyFetch) &&
            self::isTestCase($n->var) && (!$n->name instanceof Identifier || isset($private[(string)$n->name]));
        $visitor = new class($isPrivate,$entry['class']) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private Closure $isPrivate, private string $class) {}
            private function call(string $method, E\PropertyFetch|E\NullsafePropertyFetch $x, array $args = []): E\StaticCall
            {
                must($x->name instanceof Identifier,$x,'a private property of the project');
                return new E\StaticCall(new Name\FullyQualified('PestRustUnit\\Project'),$method,
                    [new Arg(new S\String_($this->class)),new Arg(new S\String_((string)$x->name)),...$args],['projectProperty'=>true]+$x->getAttributes());
            }
            public function enterNode(PhpParser\Node $node)
            {
                if ($node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                // What changes it in place, or takes a reference to it, needs the property itself.
                $targets = match (true) {
                    $node instanceof E\AssignOp, $node instanceof E\PreInc, $node instanceof E\PreDec, $node instanceof E\PostInc, $node instanceof E\PostDec => [$node->var],
                    $node instanceof E\Assign => ($this->isPrivate)($node->var) ? [] : [$node->var],
                    $node instanceof E\AssignRef => [$node->var,$node->expr],
                    $node instanceof E\Isset_, $node instanceof T\Unset_ => $node->vars,
                    $node instanceof E\Empty_ => [$node->expr],
                    $node instanceof T\Foreach_ => [$node->keyVar,$node->valueVar,...($node->byRef ? [$node->expr] : [])],
                    // A function of PHP may take it by reference.
                    $node instanceof E\CallLike && !$node->isFirstClassCallable() => array_map(static fn($arg)=>$arg->value,$node->getArgs()),
                    default => [],
                };
                foreach (array_filter($targets) as $target) {
                    if ($node instanceof E\CallLike && !$target instanceof E\ArrayDimFetch && !($this->isPrivate)($target)) continue;
                    $inside = (new PhpParser\NodeFinder)->findFirst([$target],$this->isPrivate);
                    must(!$inside,$inside ?? $node,'a private property of the project');
                }
                if ($node instanceof E\Assign && ($this->isPrivate)($node->var)) $node->setAttribute('writesPrivate',true);
                // ?? asks for a property that may have no value yet.
                if ($node instanceof E\BinaryOp\Coalesce) {
                    for ($base=$node->left; $base instanceof E\ArrayDimFetch || $base instanceof E\PropertyFetch && !($this->isPrivate)($base); $base=$base->var);
                    if (($this->isPrivate)($base)) $base->setAttribute('mayBeUnset',true);
                }
                return null;
            }
            public function leaveNode(PhpParser\Node $node)
            {
                if ($node instanceof E\Assign && $node->getAttribute('writesPrivate')) {
                    [$class,$name] = $node->var->args;
                    return new E\StaticCall($node->var->class,'write',[$class,$name,new Arg($node->expr)],['projectProperty'=>true]+$node->getAttributes());
                }
                return ($this->isPrivate)($node) ? $this->call($node->getAttribute('mayBeUnset') ? 'peek' : 'read',$node) : null;
            }
        };
        return (new PhpParser\NodeTraverser($visitor))->traverse($stmts);
    }

    // Whether the test gives its page to a method of the project, which can fail without a check: PHP calls it risky, and
    // without_checks() decides what that is here.
    private function waitsForPage(array $stmts): bool
    {
        return $this->drivesPage() && $this->browser->visits>0 && (new PhpParser\NodeFinder)->findFirst($stmts,fn($n)=>$n instanceof E\MethodCall &&
            $this->entryOf($n) && array_any($n->args,static fn($arg)=>$arg instanceof Arg && $arg->value instanceof E\Variable && $arg->value->name==='page'))!==null;
    }

    // Whether a method that has the page here only calls this closure, which makes checks in a try: a wait until
    // Bus::assertDispatched() is right. Rust makes the checks, so it runs the closure too.
    private function isWaiter($fn, $param, E $closure): bool
    {
        $finder = new PhpParser\NodeFinder;
        if (!$closure instanceof E\Closure || !$finder->findFirstInstanceOf($closure->stmts,T\TryCatch::class)) return false;
        $name = $param->var->name;
        $is = static fn($n)=>$n instanceof E\Variable && $n->name===$name;
        $calls = $finder->find($fn->stmts,static fn($n)=>$n instanceof E\FuncCall && !$n->isFirstClassCallable() && $is($n->name));
        return $calls && count($calls)===count($finder->find($fn->stmts,$is));
    }

    // The closure of an expression, when it does something with a page: what it holds, with the values that it has now.
    private function boundClosure(E $x, bool $isWanted = false): ?array
    {
        if ($x instanceof E\Variable && is_string($x->name)) return $this->inlineClosures[$x->name] ?? null;
        if (!$x instanceof E\Closure && !$x instanceof E\ArrowFunction) return null;
        $own = [];
        foreach ($x->params as $param) $own[$param->var->name] = true;
        $pages = array_diff_key($this->pageNames(),$own);
        if ($x instanceof E\Closure) $pages = array_intersect_key($pages,array_flip(array_map(static fn($use)=>$use->var->name,$x->uses))+[self::PAGE=>true]);
        $touches = (new PhpParser\NodeFinder)->findFirst($x instanceof E\Closure ? $x->stmts : [$x->expr],function ($n) use ($own,$pages): bool {
            if ($n instanceof E\Variable && is_string($n->name) && (isset($pages[$n->name]) || isset($this->pageObjects[$n->name]) && !isset($own[$n->name]))) return true;
            if ($n instanceof E\FuncCall && $n->name instanceof E\Variable && isset($this->inlineClosures[$n->name->name])) return true;
            if (!$n instanceof E\MethodCall || !$n->name instanceof Identifier) return called($n,['visit']);
            if (($this->entryOf($n) || $this->isSignIn($n)) && array_any($n->args,static fn($arg)=>$arg instanceof Arg && $arg->value instanceof E\Variable && isset($own[$arg->value->name]))) return true;
            for ($root=$n->var; $root instanceof E\MethodCall; $root=$root->var);
            return $root instanceof E\Variable && is_string($root->name) && isset($own[$root->name]) &&
                (in_array((string)$n->name,self::PAGE_CHECKS,true) || in_array((string)$n->name,['click','press','fill','type','hover','navigate','script','select','check','screenshot'],true));
        });
        if (!$touches && !$isWanted) return null;
        must(!$x->byRef && !$x->attrGroups,$x,'signature of a closure that takes the page');
        $captured = $closures = $objects = [];
        $names = [];
        if ($x instanceof E\Closure) foreach ($x->uses as $use) {
            must(!$use->byRef,$use,'a closure with the page that changes a variable of the test');
            $names[] = $use->var->name;
        } else foreach ((new PhpParser\NodeFinder)->findInstanceOf([$x->expr],E\Variable::class) as $variable) if (is_string($variable->name)) $names[] = $variable->name;
        // The object that has the method, without a `use`.
        $names[] = '@this';
        foreach (array_unique($names) as $name) {
            if (isset($own[$name]) || $name==='this') continue;
            if (isset($this->inlineClosures[$name])) $closures[$name] = $this->inlineClosures[$name];
            elseif (isset($this->pageObjects[$name])) $objects[$name] = $this->pageObjects[$name];
            elseif (isset($this->variables[$name]) && !isset($pages[$name])) {
                must(!isset($this->references[$name]),$x,'a closure with the page and a shared variable');
                // PHP gives the closure the value of now, whatever the variable has later.
                $local = '_captured_'.count($this->lines).'_'.count($captured);
                $value = $this->localValue($name);
                $this->lines[] = "let $local = $value;";
                $captured[$name] = $local;
            }
        }
        $fn = $x instanceof E\Closure ? $x : new E\Closure(['static'=>$x->static,'params'=>$x->params,'returnType'=>$x->returnType,
            'stmts'=>[new T\Return_($x->expr,$x->getAttributes())]],$x->getAttributes());
        return ['fn'=>$this->cloned($fn),'variables'=>$captured,'closures'=>$closures,'objects'=>$objects,'pages'=>$pages,'visits'=>$this->browser->visits,
            'scope'=>[$this->imports,$this->namespaced,$this->constants,$this->strict]];
    }

    // Whether a function chooses one of the closures of this parameter by its key, and calls it.
    private function takesTable($fn, PhpParser\Node\Param $param): bool
    {
        $finder = new PhpParser\NodeFinder;
        $name = $param->var->name;
        return array_any($finder->findInstanceOf($fn->stmts ?? [],E\Assign::class),static fn($set)=>$set->var instanceof E\Variable && is_string($set->var->name) &&
            $set->expr instanceof E\BinaryOp\Coalesce &&
            $finder->findFirst([$set->expr],static fn($node)=>$node instanceof E\ArrayDimFetch && $node->var instanceof E\Variable && $node->var->name===$name)!==null &&
            $finder->findFirst($fn->stmts,static fn($node)=>$node instanceof E\FuncCall && $node->name instanceof E\Variable && $node->name->name===$set->var->name)!==null);
    }

    // Rust has these closures while it writes the test, and not as values: a second write of the variable, in a branch
    // or in a turn of a loop, would leave the ones of another path.
    private function writtenOnce(string $name, ?E\Assign $assign, $at): void
    {
        $body = $this->ownScope instanceof E\ArrowFunction ? [$this->ownScope->expr] : $this->ownScope?->getStmts() ?? [];
        $indirect = (new PhpParser\NodeFinder)->findFirst($body,static fn($n)=>$n instanceof T\Global_ || $n instanceof E\Variable && !is_string($n->name) ||
            called($n,['compact']) || called($n,['extract']) || called($n,['get_defined_vars']) ||
            $n instanceof T\Unset_ && array_any($n->vars,static fn($var)=>$var instanceof E\Variable && $var->name===$name));
        must($body && !$indirect && !isset($this->written($body,$assign)[$name]),$at,'closures by key that change');
    }

    // The value of a chosen closure is its key in Rust: only a comparison with null and a call know what it is.
    private function onlyCalled(string $name, E\Assign $assign): void
    {
        $this->writtenOnce($name,$assign,$assign);
        $finder = new PhpParser\NodeFinder;
        $body = $this->ownScope instanceof E\ArrowFunction ? [$this->ownScope->expr] : $this->ownScope->getStmts();
        $isNull = static fn($n)=>$n instanceof E\ConstFetch && strtolower((string)$n->name)==='null';
        $known = [];
        foreach ($finder->find($body,static fn($n)=>true) as $node) {
            if ($node instanceof E\Assign) $known[] = $node->var;
            elseif ($node instanceof E\Isset_) array_push($known,...$node->vars);
            elseif ($node instanceof T\Expression && $node->expr instanceof E\FuncCall) $known[] = $node->expr->name;
            elseif ($node instanceof E\BinaryOp\Identical || $node instanceof E\BinaryOp\NotIdentical) {
                if ($isNull($node->right)) $known[] = $node->left;
                if ($isNull($node->left)) $known[] = $node->right;
            }
        }
        foreach ($finder->findInstanceOf($body,E\Variable::class) as $use)
            must($use->name!==$name || in_array($use,$known,true),$use,'a closure of a table as a value');
    }

    // An array of closures that take the page, by names that the test writes. $isWanted: also one without any.
    private function closureTable(E $x, bool $isWanted = false): ?array
    {
        if ($x instanceof E\Variable && is_string($x->name)) return $this->inlineTables[$x->name] ?? null;
        if ($x instanceof E\Ternary && $x->if) {
            // One of the two has the closures, and the other none.
            foreach ([[$x->if,$x->else,false],[$x->else,$x->if,true]] as [$full,$empty,$isElse]) {
                if (!$empty instanceof E\Array_ || $empty->items || !$full instanceof E\Array_ || !($table=$this->closureTable($full))) continue;
                $when = '_has_table_'.count($this->lines);
                $value = $this->value($isElse ? new E\BooleanNot($x->cond) : $x->cond);
                $this->lines[] = "let $when = ($value).truthy();";
                return ['when'=>$when]+$table;
            }
            return null;
        }
        // $handlers + ['cover' => function ($page) { … }]: the first one with a key has it.
        if ($x instanceof E\BinaryOp\Plus) {
            $left = $this->closureTable($x->left,true);
            $right = $left ? $this->closureTable($x->right,true) : null;
            if (!$right) return null;
            must($left['when']===null && $right['when']===null,$x,'a table of closures that only some runs have');
            return ['entries'=>$left['entries']+$right['entries'],'when'=>null];
        }
        if (!$x instanceof E\Array_) return null;
        if (!$x->items) return $isWanted ? ['entries'=>[],'when'=>null] : null;
        $items = [];
        foreach ($x->items as $item) {
            if (!$item || $item->unpack || $item->byRef || !$item->key instanceof S\String_ || is_int(array_key_first([$item->key->value=>1]))) return null;
            if (!$item->value instanceof E\Closure && !$item->value instanceof E\ArrowFunction &&
                !($item->value instanceof E\Variable && isset($this->inlineClosures[$item->value->name]))) return null;
            $items[$item->key->value] = $item->value;
        }
        // Without a page in any of them, PHP can keep the array.
        $lines = count($this->lines);
        if (!$isWanted && !array_any($items,fn($value)=>$this->boundClosure($value)!==null)) return null;
        array_splice($this->lines,$lines);
        return ['entries'=>array_map(fn($value)=>$this->boundClosure($value,true),$items),'when'=>null];
    }

    // $table[$slug] ?? $table[$type] ?? null: the first of these keys that the table has, or null, and its closures.
    private function tableChoice(E $x): ?array
    {
        if (!$x instanceof E\BinaryOp\Coalesce) return null;
        $keys = [];
        for ($rest=$x; $rest instanceof E\BinaryOp\Coalesce; $rest=$rest->right) $keys[] = $rest->left;
        $first = $keys[0];
        if (!$first instanceof E\ArrayDimFetch || !$first->var instanceof E\Variable || !is_string($name=$first->var->name) || !isset($this->inlineTables[$name])) return null;
        must($rest instanceof E\ConstFetch && strtolower((string)$rest->name)==='null',$rest,'a closure for when the table has none');
        ['entries'=>$entries,'when'=>$when] = $this->inlineTables[$name];
        $choice = 'Null';
        $values = [];
        foreach ($keys as $key) {
            must($key instanceof E\ArrayDimFetch && $key->var instanceof E\Variable && $key->var->name===$name &&
                ($key->dim instanceof E\Variable || $key->dim instanceof S\String_),$key,'the key of a table of closures');
            $value = '_key_'.count($this->lines);
            $this->lines[] = "let $value = ".$this->value($key->dim).';';
            $values[] = $value;
        }
        $names = implode(', ',array_map(static fn($key)=>'text('.quoteRs($key).')',array_keys($entries)));
        foreach (array_reverse($values) as $value) $choice = "if ".($when===null ? '' : "$when && ")."[$names].contains(&$value) { $value } else { $choice }";
        if (!$entries) $choice = 'Null';
        $local = '_choice_'.count($this->lines);
        $this->lines[] = "let $local = $choice;";
        return [$local,$entries];
    }

    // A call of the closure that a key chose: one branch for each that it can be.
    private function callChoice(E\FuncCall $x): void
    {
        $name = $x->name->name;
        $id = '@entry:'.count($this->lines).'_'.$this->calls;
        $before = $this->inlineClosures;
        $branch = [new T\Expression(new E\Throw_(new E\New_(new Name\FullyQualified('Error'),[new Arg(new S\String_('Value of type null is not callable'))])),$x->getAttributes())];
        must($this->tableChoices[$name]!==false,$x,'a closure that a branch or a loop chose');
        foreach (array_reverse($this->tableChoices[$name],true) as $key=>$closure) {
            $this->inlineClosures["$id:$key"] = $closure;
            $call = new T\Expression(new E\FuncCall(new E\Variable("$id:$key"),$x->args,$x->getAttributes()),$x->getAttributes());
            $branch = [new T\If_(new E\BinaryOp\Identical(new E\Variable($name),new S\String_($key),$x->getAttributes()),
                ['stmts'=>[$call],'else'=>new T\Else_($branch)],$x->getAttributes())];
        }
        $this->caseStatement($branch[0]);
        $this->inlineClosures = $before;
    }

    private function callClosure(array $closure, array $args, E $x): string
    {
        must(!$closure['pages'] || $closure['visits']===$this->browser->visits,$x,'a closure with a page that the test left');
        $name = '@closure:'.spl_object_id($closure['fn']);
        $this->helpers[$name] = [$closure['fn'],null,$closure['scope'][3],'page'=>true,'closure'=>$closure];
        return $this->helper(new E\FuncCall(new Name('closure'),$args,$x->getAttributes()),$name);
    }

    // The variables that hold the page of the test have the name that the browser compiler knows.
    private function named($node)
    {
        if (!$this->pageAliases && !$this->pageDrivers) return $node;
        $visitor = new class($this->pageAliases,$this->pageDrivers) extends PhpParser\NodeVisitorAbstract {
            private array $hidden = [];
            public function __construct(private array $names, private array $drivers) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof PhpParser\Node\FunctionLike) $this->hidden[] = array_flip(array_map(static fn($param)=>$param->var->name,$node->getParams()));
                // A closure that takes Playwright's page takes the page.
                if ($node instanceof PhpParser\Node\ClosureUse && ($page=$this->drivers[$node->var->name] ?? null)) $node->var = $page;
                return null;
            }
            public function leaveNode(PhpParser\Node $node) {
                if ($node instanceof PhpParser\Node\FunctionLike) array_pop($this->hidden);
                if (!$node instanceof E\Variable || !is_string($node->name) || !isset($this->names[$node->name]) && !isset($this->drivers[$node->name]) ||
                    array_any($this->hidden,static fn($names)=>isset($names[$node->name]))) return null;
                if ($page=$this->drivers[$node->name] ?? null) return new E\MethodCall($page,'page',[],$node->getAttributes());
                [$name,$kind] = $this->names[$node->name];
                return new E\Variable($name,['pageKind'=>$kind]+$node->getAttributes());
            }
        };
        return (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse([$node])[0];
    }

    // The ternaries whose condition Rust knows, such as `$page instanceof Webpage ? null : $page->page()`.
    private function foldedChoices(T $stmt): T
    {
        if (!$this->ownScope || !(new PhpParser\NodeFinder)->findFirst([$stmt],fn($n)=>$n instanceof E\Ternary && $this->knownTruth($n->cond)!==null)) return $stmt;
        $visitor = new class($this->knownTruth(...)) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private Closure $truth) {}
            public function enterNode(PhpParser\Node $node) {
                // Its parameters may have the names of others.
                return $node instanceof PhpParser\Node\FunctionLike && ($node->getParams() || $node instanceof E\Closure) ? PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN : null;
            }
            public function leaveNode(PhpParser\Node $node) {
                if (!$node instanceof E\Ternary || ($truth=($this->truth)($node->cond))===null) return null;
                return $truth ? $node->if ?? $node->cond : $node->else;
            }
        };
        return (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse([$stmt])[0];
    }

    // A try whose every catch throws again only says the failure in another way, when nothing around it reads which one it was.
    private function onlyFails(T\TryCatch $stmt): bool
    {
        if (!$this->ownScope || $this->tries || $stmt->finally || !$stmt->catches) return false;
        $skips = static fn($node)=>$node instanceof E\MethodCall && $node->name instanceof Identifier && in_array((string)$node->name,['markTestSkipped','markTestIncomplete'],true) ||
            $node instanceof Name && preg_match('/Skipped|Incomplete/',$node->getLast());
        return array_all($stmt->catches,fn($catch)=>$catch->stmts && self::isThrow(end($catch->stmts)) && !$this->hasReturn($catch->stmts)) &&
            !(new PhpParser\NodeFinder)->findFirst([$stmt],$skips);
    }

    // Playwright::usingTimeout($milliseconds, fn () => ...), whose function has the page.
    private function limited($x): ?string
    {
        if (!$x instanceof E\StaticCall || !$x->class instanceof Name || !$x->name instanceof Identifier || (string)$x->name!=='usingTimeout' || $x->isFirstClassCallable() ||
            ltrim($this->name($x->class,true),'\\')!=='Pest\\Browser\\Playwright\\Playwright' || count($x->args)!==2) return null;
        $fn = $x->args[1]->value;
        if (!$fn instanceof E\ArrowFunction || $fn->params) return null;
        $limit = $this->value($x->args[0]->value);
        $id = '_limited_'.count($this->lines);
        $began = count($this->lines);
        $given = $this->withinBlock(fn()=>$this->value($this->named($fn->expr)),$x);
        $lines = array_splice($this->lines,$began);
        array_push($this->lines,"let $id = {","let _limit = laravel_testing::limit_waits(($limit).number()? as u64);",...$lines);
        array_push($this->lines,"let given = $given;",'given };');
        return $id;
    }

    private function keepPage(string $name, E\Variable $page): void
    {
        $kind = $page->getAttribute('pageKind') ?? $this->browser->pageKind;
        unset($this->variables[$name],$this->inlineClosures[$name],$this->pageAliases[$name]);
        if ($page->name===$name) $this->browser->pageKind = $kind;
        else $this->pageAliases[$name] = [$page->name,$kind];
    }

    // What a statement of a browser test does with the project's code. Null when it is written already.
    // Whether a function of the project takes the object below the page, as `$page->page()->context()`, which has no Rust.
    // Behind a guard, as a recorder that a variable of the environment turns on, only the runs that get there need it.
    private function usesPlaywrightPage(E\StaticCall $x): bool
    {
        $entry = array_any($x->args,fn($arg)=>$arg instanceof Arg && $this->givesPage($arg->value,$this->pageNames())) ? $this->staticEntry($x) : null;
        $names = $entry ? array_map(static fn($param)=>$param->var->name,$entry['method']->params) : [];
        return $entry && (new PhpParser\NodeFinder)->findFirst($entry['method']->stmts,static fn($n)=>$n instanceof E\MethodCall && $n->name instanceof Identifier &&
            strtolower((string)$n->name)==='page' && $n->var instanceof E\Variable && in_array($n->var->name,$names,true))!==null;
    }

    private function isPageClass(E $x): bool
    {
        if (!$x instanceof E\Instanceof_ || !$x->class instanceof Name || !$x->expr instanceof E\Variable || !is_string($x->expr->name) || !isset($this->pageNames()[$x->expr->name])) return false;
        $class = ['pending'=>'Pest\\Browser\\Api\\PendingAwaitablePage','awaitable'=>'Pest\\Browser\\Api\\AwaitableWebpage'][$this->pageAliases[$x->expr->name][1] ?? $this->browser->pageKind ?? ''] ?? null;
        return ltrim($this->name($x->class,true),'\\')===$class;
    }

    // $page->page()->context()->addInitScript($script): the browser context of a page has no other page.
    private function initScript(E $x): ?E
    {
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier || (string)$x->name!=='addInitScript' || count($x->args)!==1) return null;
        $on = static fn(E $x,string $name)=>$x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name===$name && !$x->args;
        if (!$on($x->var,'context') || !$on($x->var->var,'page') || !$x->var->var->var instanceof E\Variable) return null;
        return new E\MethodCall($x->var->var->var,$x->name,$x->args,$x->getAttributes());
    }

    // expect(fn () => $page->assertSee('x'))->toThrow(ExpectationFailedException::class, $message)
    private function expectedFailure(E $x): bool
    {
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier || (string)$x->name!=='toThrow' || !called($x->var,['expect']) || count($x->var->args)!==1 ||
            !in_array(count($x->args),[1,2],true) || !array_all($x->args,static fn($arg)=>$arg instanceof Arg && !$arg->name && !$arg->unpack)) return false;
        $fn = $x->var->args[0]->value;
        $type = $x->args[0]->value;
        if (!$fn instanceof E\ArrowFunction || $fn->params || !$type instanceof E\ClassConstFetch || !$type->class instanceof Name || !$type->name instanceof Identifier || (string)$type->name!=='class' ||
            !($class=ltrim($this->name($type->class,true),'\\'))) return false;
        $isCheck = in_array($class,['PHPUnit\\Framework\\ExpectationFailedException','PHPUnit\\Framework\\AssertionFailedError'],true);
        if ($isCheck) {
            for ($root=$fn->expr; $root instanceof E\MethodCall; $root=$root->var);
            if ($root===$fn->expr || !$root instanceof E\Variable || !is_string($root->name) || !isset($this->pageNames()[$root->name])) return false;
        } elseif (!$fn->expr instanceof E\MethodCall || !self::isTestCase($fn->expr->var) || !$this->entryOf($fn->expr) ||
            // A method of the test case that takes the page, and throws an exception of its own.
            !array_any($fn->expr->args,fn($arg)=>$arg instanceof Arg && $this->givesPage($arg->value,$this->pageNames()))) return false;
        // PHP computes the text first, and it can read the page too.
        $message = isset($x->args[1]) ? $this->value($this->named($x->args[1]->value)) : null;
        $id = '_failure_'.count($this->lines);
        if ($message!==null) $this->lines[] = "let {$id}_text = Some(browser_string($message)?);";
        $this->lines[] = "let $id = catch_case(async {";
        // The class of what it throws is read below.
        if (!$isCheck) ++$this->tries;
        try {
            $this->withinBlock(function () use ($fn): string { $this->caseStatement(new T\Expression($this->named($fn->expr),$fn->expr->getAttributes())); return ''; },$x);
        } finally { if (!$isCheck) --$this->tries; }
        $this->lines[] = 'Ok(()) }).await;';
        $this->lines[] = $isCheck ? "browser_failed($id, ".($message!==null ? "{$id}_text" : 'None').')?;' :
            "browser_thrown($id, ".quoteRs($class).', '.($message!==null ? "{$id}_text" : 'None').')?;';
        $this->recordCheck(count($x->args));
        return true;
    }

    private function pageStatement(T $stmt): ?T
    {
        if (!$this->drivesPage()) return $stmt;
        $stmt = $this->propertyCalls($stmt);
        if ($stmt instanceof T\Expression || $stmt instanceof T\Return_) $stmt = $this->foldedChoices($stmt);
        if ($stmt instanceof T\TryCatch && $this->onlyFails($stmt)) {
            foreach ($stmt->stmts as $inner) $this->nestedStatement($inner,null);
            return null;
        }
        if ($stmt instanceof T\If_ && ($folded=$this->foldedBranch($stmt))!==null) {
            foreach ($folded as $inner) $this->nestedStatement($inner,null);
            return null;
        }
        if (!$stmt instanceof T\Expression) return $this->named($stmt);
        $x = $stmt->expr;
        if ($x instanceof E\Assign && $x->var instanceof E\PropertyFetch && self::isTestCase($x->var->var) && $x->var->name instanceof Identifier) {
            // A closure that beforeEach() keeps for the tests. Only a call of it knows it: see propertyCalls().
            unset($this->inlineClosures[$name='@this->'.$x->var->name]);
            if ($closure=$this->boundClosure($x->expr)) {
                must(!$this->browser->blocks,$x,'a closure of the test case that only some paths have');
                $this->inlineClosures[$name] = $closure;
                return null;
            }
        }
        if ($x instanceof E\Assign && ($x->var instanceof E\List_ || $x->var instanceof E\Array_) && $this->givesList($x->expr)) {
            $this->assignList($x);
            return null;
        }
        // What only tells a reader, or a tool, the class of the page.
        if (called($x,['assert']) && count($x->args)===1 && $x->args[0] instanceof Arg && $this->isPageClass($x->args[0]->value)) return null;
        if ($this->expectedFailure($x)) return null;
        // $this->waitFor($input)->page->fill($input,$text): the page of the object that a method gives.
        for ($steps=[], $base=$x; $base instanceof E\MethodCall; $base=$base->var) array_unshift($steps,$base);
        if ($steps && $base instanceof E\PropertyFetch && $base->var instanceof E\MethodCall && $base->name instanceof Identifier &&
            ($class=$this->objectClass($base->var))!==null && $this->isPageField($class,(string)$base->name)) {
            $object = $this->runObject($base->var);
            must($object['visits']===$this->browser->visits && ($page=$this->browser->page())!==null,$x,'an object with a page that the test left');
            $x = new E\Variable($page,['pageKind'=>$object['kind']]+$base->getAttributes());
            foreach ($steps as $step) $x = new E\MethodCall($x,$step->name,$step->args,$step->getAttributes());
            $stmt = new T\Expression($x,$stmt->getAttributes());
        }
        if (($script=$this->initScript($x))!==null) $stmt = new T\Expression($x=$script,$stmt->getAttributes());
        // exists() || create(), as a statement.
        if ($x instanceof E\BinaryOp\BooleanOr || $x instanceof E\BinaryOp\LogicalOr || $x instanceof E\BinaryOp\BooleanAnd || $x instanceof E\BinaryOp\LogicalAnd) {
            $or = $x instanceof E\BinaryOp\BooleanOr || $x instanceof E\BinaryOp\LogicalOr;
            $this->caseStatement(new T\If_($or ? new E\BooleanNot($x->left) : $x->left,['stmts'=>[new T\Expression($x->right,$x->right->getAttributes())]],$stmt->getAttributes()));
            return null;
        }
        if ($x instanceof E\Assign && $x->var instanceof E\Variable && is_string($name=$x->var->name)) {
            unset($this->pageDrivers[$name]);
            if ($this->ownScope && $x->expr instanceof E\MethodCall && $x->expr->name instanceof Identifier && (string)$x->expr->name==='page' && !$x->expr->args &&
                $x->expr->var instanceof E\Variable && $this->givesPage($x->expr->var,$this->pageNames())) {
                $this->writtenOnce($name,$x,$x);
                unset($this->variables[$name],$this->pageAliases[$name],$this->inlineClosures[$name]);
                $this->pageDrivers[$name] = $this->named($x->expr->var);
                return null;
            }
            $choice = $this->tableChoice($x->expr);
            unset($this->tableChoices[$name]);
            if ($choice) {
                $this->onlyCalled($name,$x);
                unset($this->pageAliases[$name],$this->inlineClosures[$name],$this->inlineTables[$name]);
                $this->assignLocal($name,$choice[0]);
                $this->tableChoices[$name] = $choice[1];
                return null;
            }
            $table = $this->closureTable($x->expr);
            unset($this->inlineTables[$name]);
            if ($table) {
                $this->writtenOnce($name,$x,$x);
                unset($this->variables[$name],$this->pageAliases[$name],$this->inlineClosures[$name]);
                $this->inlineTables[$name] = $table;
                return null;
            }
            if ($closure=$this->boundClosure($x->expr) ?? $this->givenClosure($x->expr)) {
                unset($this->variables[$name],$this->pageAliases[$name]);
                $this->inlineClosures[$name] = $closure;
                return null;
            }
            if ($this->objectClass($x->expr)!==null) {
                $object = $this->runObject($x->expr);
                unset($this->variables[$name],$this->pageAliases[$name],$this->inlineClosures[$name]);
                $this->pageObjects[$name] = $object;
                return null;
            }
            unset($this->pageObjects[$name]);
            if ($this->givesPage($x->expr,$this->pageNames())) {
                // The first page of a test, which needs nothing of this.
                for ($base=$x->expr; $base instanceof E\MethodCall && !$this->isOwn($base); $base=$base->var);
                if (!called($base,['visit']) || isset($this->pageNames()[$name])) {
                    $this->keepPage($name,$this->runPage($x->expr));
                    return null;
                }
                unset($this->variables[$name],$this->inlineClosures[$name]);
                for ($chain=[], $step=$x->expr; $step instanceof E\MethodCall; $step=$step->var) $chain[] = $step;
                $this->browser->pageKind = self::kindAfter($chain);
                return $this->named($stmt);
            }
            unset($this->pageAliases[$name],$this->inlineClosures[$name]);
            if ($this->isSignIn($x->expr)) {
                $x->expr->setAttribute('signInResult',true);
                $this->assignLocal($name,$this->signIn($x->expr)[1]);
                return null;
            }
            return $this->named($stmt);
        }
        if ($x instanceof E\FuncCall && $x->name instanceof E\Variable && is_string($x->name->name) && isset($this->tableChoices[$x->name->name])) {
            $this->callChoice($x);
            return null;
        }
        // An object that the test case keeps, such as a recorder of the page: only PHP could give it the page.
        if ($x instanceof E\MethodCall && ($x->var instanceof E\StaticCall && $x->var->getAttribute('projectProperty') ||
            $stmt->getAttribute('afterGuard') && $x->var instanceof E\PropertyFetch && self::isTestCase($x->var->var) && $this->objectClass($x->var)===null) &&
            array_any($x->args,fn($arg)=>$arg instanceof Arg && $this->givesPage($arg->value,$this->pageNames()))) {
            $this->lines[] = 'Err::<(), _>('.quoteRs('needs PHP: line '.$x->getStartLine().' gives the page to an object that the test case keeps').')?;';
            return null;
        }
        if ($x instanceof E\StaticCall && $stmt->getAttribute('afterGuard') && $this->usesPlaywrightPage($x)) {
            $this->lines[] = 'Err::<(), _>('.quoteRs('needs PHP: line '.$x->getStartLine().' uses the page of Playwright').')?;';
            return null;
        }
        if ($this->closureStatement($x)) return null;
        if (($x instanceof E\CallLike) && $this->objectClass($x)!==null) {
            $this->runObject($x);
            return null;
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='each' && count($x->args)===1 && $x->args[0] instanceof Arg &&
            ($x->args[0]->value instanceof E\Closure || $x->args[0]->value instanceof E\ArrowFunction)) $x->args[0]->value->setAttribute('runsNow',true);
        for ($base=$x, $depth=0; $base instanceof E\MethodCall && !$this->isOwn($base); $base=$base->var) ++$depth;
        $own = $base instanceof E\MethodCall || $this->pageFunction($base) || $this->staticEntry($base) ||
            $base instanceof E\FuncCall && $base->name instanceof E\Variable && isset($this->inlineClosures[$base->name->name]);
        if ($own && $this->givesPage($x,$this->pageNames())) {
            $this->runPage($x);
            return null;
        }
        // What the last step reads, such as script(), and nobody wants: the steps before it give the page.
        if ($depth>0 && $own && $this->givesPage($x->var,$this->pageNames())) {
            $x = clone $x;
            $x->var = $this->runPage($x->var);
        } else must($depth===0 || !$own || !$this->givesPage($base,$this->pageNames()),$x,'a value that nobody wants, of a page that a method gives');
        $x = $this->named($x);
        if ($depth===0 && $this->isSignIn($x)) {
            $this->signIn($x);
            return null;
        }
        if ($depth===0 && $own && ($value=$this->projectValue($x,false))!==null) {
            $this->drop($value);
            return null;
        }
        $stmt = clone $stmt;
        $stmt->expr = $x;
        return $stmt;
    }

    // ($this->signIn)($page), with a closure that has the page: Rust knows it by the name of its property.
    private function propertyCalls(T $stmt): T
    {
        $known = array_filter($this->inlineClosures,static fn($name)=>str_starts_with($name,'@this->'),ARRAY_FILTER_USE_KEY);
        if (!$known) return $stmt;
        $visitor = new class($known,self::isTestCase(...)) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private array $known, private Closure $isTestCase) {}
            public function leaveNode(PhpParser\Node $node) {
                if (!$node instanceof E\FuncCall || !$node->name instanceof E\PropertyFetch || !$node->name->name instanceof Identifier || !($this->isTestCase)($node->name->var) ||
                    !isset($this->known[$name='@this->'.$node->name->name])) return null;
                $node->name = new E\Variable($name,$node->name->getAttributes());
                return $node;
            }
        };
        return (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse([$stmt])[0];
    }

    // Nobody wants this value, but what makes it runs all the same.
    private function drop(string $value): void
    {
        if (!preg_match('/^\w+$/D',$value)) $this->lines[] = "let _ = $value;";
    }

    private function plainStatement(T $stmt): void
    {
        $stmt->setAttribute('plainPage',true);
        $this->caseStatement($stmt);
    }

    // What a call to the project gives when it is not a page, or null when it is as any other call.
    private function projectValue($x, bool $isUsed = true): ?string
    {
        $this->returnedPage = $this->returnedObject = null;
        $value = $this->projectCall($x);
        // Rust has a page only by its name, and not as the branch of a ternary or an argument.
        must(!$isUsed || $value===null || $this->returnedPage===null,$x,'a page as a value');
        // PHP has no such object: what is called on it there would have null.
        must(!$isUsed || $value===null || $this->returnedObject===null,$x,'an object of the page as a value');
        return $value;
    }

    // Whether Rust may write here the statements of a function that has the page.
    private function mayInline(E $x): bool
    {
        return $this->drivesPage() && (new PhpParser\NodeFinder)->findFirst([$x],fn($n)=>
            $n instanceof E\MethodCall && (self::isTestCase($n->var) || $this->entryOf($n) || $n->name instanceof Identifier && strtolower((string)$n->name)==='map') ||
            $n instanceof E\StaticCall || $n instanceof E\FuncCall && (!$n->name instanceof Name || !function_exists((string)$n->name)))!==null;
    }

    // collect($rows)->map(fn($row) => $this->textOf($page, $row)): the callback has the page, so a loop calls it here.
    private function mappedPage($x): ?string
    {
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier || strtolower((string)$x->name)!=='map' || $x->isFirstClassCallable() || count($x->args)!==1 ||
            !called($x->var,['collect']) || $x->var->isFirstClassCallable() || !($fn=$x->args[0]->value) instanceof E\Closure && !$fn instanceof E\ArrowFunction) return null;
        $known = $this->inlineClosures;
        if (!$closure=$this->boundClosure($fn)) return null;
        must(count($closure['fn']->params)<=2 && !$this->returnsPage($closure['fn'],$closure['pages'],1),$x,'the callback of map() with the page');
        $at = $x->getAttributes();
        $name = static fn(string $what)=>new E\Variable('mapped_'.$what,$at);
        $id = count($this->lines).'_'.$this->calls;
        [$items,$given,$key,$item,$one,$call] = array_map($name,["items_$id","given_$id","key_$id","item_$id","one_$id","call_$id"]);
        $this->caseStatement(new T\Expression(new E\Assign($items,new E\MethodCall($x->var,'all',[],$at),$at),$at));
        $this->caseStatement(new T\Expression(new E\Assign($given,new E\Array_([],$at),$at),$at));
        $this->inlineClosures[$call->name] = $closure;
        try {
            $this->caseStatement(new T\Foreach_($items,$item,['keyVar'=>$key,'stmts'=>[
                new T\Expression(new E\Assign($one,new E\FuncCall($call,array_slice([new Arg($item),new Arg($key)],0,count($closure['fn']->params)),$at),$at),$at),
                new T\Expression(new E\Assign(new E\ArrayDimFetch($given,$key,$at),$one,$at),$at),
            ]],$at));
        } finally { $this->inlineClosures = $known; }
        return $this->value(new E\FuncCall($x->var->name,[new Arg($given)],$at));
    }

    private function projectCall($x): ?string
    {
        if (!$this->drivesPage()) return null;
        if (($limited=$this->limited($x))!==null) return $limited;
        must(!$x instanceof E\PropertyFetch || !self::isTestCase($x->var) || !$x->name instanceof Identifier || !isset($this->inlineClosures['@this->'.$x->name]),
            $x,'a closure with the page as a value');
        if ($x instanceof E\StaticCall && $x->getAttribute('projectProperty')) {
            $this->context = true;
            [$class,$name] = [$x->args[0]->value->value,$x->args[1]->value->value];
            return $this->invoke("Project::$x->name(".var_export($class,true).','.var_export($name,true).(isset($x->args[2]) ? ',$args[0],'.var_export((bool)$this->strict,true) : '').')',
                isset($x->args[2]) ? [$this->value($x->args[2]->value)] : []);
        }
        if ($x instanceof E\FuncCall && $x->name instanceof E\Variable && is_string($x->name->name) && isset($this->inlineClosures[$x->name->name])) return $this->inlineCall($x);
        if ($this->isSignIn($x)) {
            $x->setAttribute('signInResult',true);
            $user = $this->signIn($x)[1];
            $this->returnedPage = null;
            return $user;
        }
        if ($fn=$this->pageFunction($x)) return $this->inlineCall($x);
        if (($mapped=$this->mappedPage($x))!==null) return $mapped;
        if ($entry=$this->staticEntry($x)) {
            if ($this->needsBody($entry,$x->args)) return $this->inlineMethod($entry,$x);
            if ($entry['method']->isPublic() || $this->browser?->portable) return null;
            must(!array_any($entry['method']->params,static fn($param)=>$param->byRef),$x,'a method of the project that changes its arguments');
            $this->context = true;
            $this->remember($entry);
            $values = [];
            $parts = $this->arguments($x,$values);
            return $this->invoke('Project::shared('.var_export($entry['from'],true).','.var_export((string)$entry['method']->name,true).")($parts)",$values);
        }
        if (!$x instanceof E\MethodCall) return null;
        if (!$entry=$this->entryOf($x)) {
            if (self::isTestCase($x->var) && $x->name instanceof Identifier && !$x->isFirstClassCallable() && !browserRoleName((string)$x->name) &&
                !preg_match('/^(?:assert|expect|mark|fail$|visit$)/',(string)$x->name) && $this->isProtected((string)$x->name)) {
                $this->context = true;
                $values = [];
                $parts = $this->arguments($x,$values);
                if ($this->browser?->portable) return $this->invoke("context()->$x->name($parts)",$values);
                return $this->invoke('Project::method(null,'.var_export((string)$x->name,true).")($parts)",$values);
            }
            // $this->open()->text('#total'), a value of a page that the project gives.
            if (!$x->name instanceof Identifier || $x->isFirstClassCallable()) return null;
            for ($base=$x->var; $base instanceof E\MethodCall && !$this->isOwn($base); $base=$base->var);
            if ($base instanceof E\Variable || called($base,['visit']) || !$base instanceof E || !$this->givesPage($x->var,$this->pageNames())) return null;
            $read = clone $x;
            $read->var = $this->runPage($x->var);
            $value = $this->value($read);
            $this->returnedPage = null;
            return $value;
        }
        $parent = $x->getAttribute('projectParent');
        if ($parent) $entry['private'] = true;
        if ($this->needsBody($entry,$x->args)) return $this->inlineMethod($entry,$x);
        $name = (string)$entry['method']->name;
        $checks = $this->contextMethods($this->sourcePath)[$name] ?? false;
        // One that all can call, and that checks nothing, is as any other of the test case.
        if (!$checks && !$parent && $entry['method']->isPublic()) return null;
        if ($this->browser?->portable && !$parent) {
            $values = [];
            $parts = $this->arguments($x,$values);
            return $this->invoke("context()->$name($parts)",$values);
        }
        must(!array_any($entry['method']->params,static fn($param)=>$param->byRef),$x,'a method of the project that changes its arguments');
        $this->context = true;
        $owner = $parent || isset($entry['private']) ? $entry['class'] : null;
        $this->remember($entry);
        if ($checks) $before = $this->invoke('contextAssertions()',[]);
        $target = 'Project::method('.($owner===null ? 'null' : var_export($owner,true)).','.var_export($name,true).')';
        $values = [];
        $parts = $this->arguments($x,$values);
        $result = $this->invoke("$target($parts)",$values);
        if ($checks) {
            // The report counts the call once, and the case what PHP counted.
            $made = $this->invoke('(contextAssertions() - $args[0])',[$before]);
            $this->lines[] = "_checks.set(_checks.get() + $made.number()? as usize);";
            ++$this->checks;
        }
        $this->returnedPage = null;
        return $result;
    }

    // A function of the test file or of its helpers that takes the page or opens it.
    private function pageFunction($x): ?T\Function_
    {
        if (!$this->drivesPage() || !$x instanceof E\FuncCall || !$x->name instanceof Name || $x->isFirstClassCallable()) return null;
        $fn = $this->helpers[(string)$x->name][0] ?? null;
        if (!$fn instanceof T\Function_ || $fn->attrGroups || $fn->byRef) return null;
        // A function that waits has its own Rust, when it says which page it takes.
        if (called($x,['visit']) || array_any($fn->stmts,static fn($stmt)=>$stmt instanceof T\Do_) &&
            !array_any($fn->params,static fn($param)=>$param->type instanceof Identifier && strtolower((string)$param->type)==='object')) return null;
        $pages = $this->pageNames();
        foreach ($x->args as $arg) if ($arg instanceof Arg && !called($arg->value,['visit']) && ($this->givesPage($arg->value,$pages,8) || $this->boundClosure($arg->value) || $this->objectClass($arg->value)!==null)) return $fn;
        foreach ($x->args as $arg) if ($arg instanceof Arg && called($arg->value,['visit'])) return $fn;
        return $this->opensPage($fn->stmts) ? $fn : null;
    }

    private function isOwn(E\MethodCall $x): bool
    {
        return $this->isSignIn($x) || $this->entryOf($x)!==null;
    }

    // A sign-in of the project's role adapter with a user of the test.
    private function isSignIn($x): bool
    {
        return $this->drivesPage() && $x instanceof E\MethodCall && self::isTestCase($x->var) && $x->name instanceof Identifier &&
            !$x->isFirstClassCallable() && browserSignIn((string)$x->name) && browserRoleSource()!==null;
    }

    // What the method of PHP gives: the page, the user, or nothing. The adapter gives nothing.
    private function signInGives(E\MethodCall $x): string
    {
        $entry = $this->contextMethod((string)$x->name,$x->getAttribute('projectScope'),$x->getAttribute('projectParent'));
        if (!$entry) return 'unknown';
        $names = projectNames('sign_in_parameters') ?: ['page','user'];
        $returns = (new PhpParser\NodeFinder)->findInstanceOf($entry['method']->stmts,T\Return_::class);
        if (!array_filter($returns,static fn($return)=>$return->expr!==null)) return 'nothing';
        try {
            if ($this->returnsPage($this->bodyOf($entry),[$names[0]=>true],1)) return 'page';
        } catch (DomainException) {
            return 'unknown';
        }
        return end($entry['method']->stmts) instanceof T\Return_ &&
            array_all($returns,static fn($return)=>$return->expr instanceof E\Variable && $return->expr->name===$names[1]) ? 'user' : 'unknown';
    }

    // Sign in, and give the page and the user. The user that PHP would take when the test gives none is the one of the
    // method that the project names, or what its own method assigns before anything else.
    private function signIn(E\MethodCall $x): array
    {
        $name = (string)$x->name;
        $names = projectNames('sign_in_parameters') ?: ['page','user'];
        $given = [];
        foreach ($x->args as $i=>$arg) {
            must($arg instanceof Arg && !$arg->unpack && !$arg->byRef,$x,'sign-in argument');
            $at = $arg->name ? array_search((string)$arg->name,$names,true) : $i;
            must(is_int($at) && $at<2 && !isset($given[$at]),$x,'sign-in argument');
            $given[$at] = $arg->value;
        }
        must(isset($given[0]) && $this->givesPage($given[0],$this->pageNames()),$x,'a sign-in without the page of the test');
        $page = $this->runPage($given[0]);
        $user = $given[1] ?? null;
        if (!$user || $user instanceof E\ConstFetch && strtolower((string)$user->name)==='null' ||
            $user instanceof E\Variable && is_string($user->name) && isset($this->knownNull[$user->name])) $user = $this->defaultUser($name,$names[1],$x);
        $local = '@user:'.count($this->lines).'_'.$this->calls;
        $value = $this->value($this->named($user));
        $rust = '_user_'.count($this->lines).'_'.$this->calls;
        $this->lines[] = "let $rust = $value;";
        $this->variables[$local] = $rust;
        $call = new E\MethodCall(new E\Variable('this'),$name,[new Arg($page),new Arg(new E\Variable($local))],$x->getAttributes());
        $this->plainStatement(new T\Expression($call,$x->getAttributes()));
        unset($this->variables[$local]);
        return [new E\Variable($page->name,['pageKind'=>'awaitable']),match ($this->signInGives($x)) {
            'user'=>"$rust.clone()", 'nothing'=>'Null',
            // Only a statement, which keeps nothing of it, can go on.
            default=>$x->getAttribute('signInResult') ? throw new DomainException('line '.$x->getStartLine().' what '.$name.'() gives') : 'Null',
        }];
    }

    private function defaultUser(string $name, string $parameter, E $x): E
    {
        $method = projectNames('sign_in_default')[$name] ?? null;
        if ($method!==null) {
            must(is_string($method) && preg_match('/^[A-Za-z_]\w*$/D',$method)===1,$x,'the name of a method in sign_in_default');
            return new E\MethodCall(new E\Variable('this'),$method,[],$x->getAttributes());
        }
        $entry = $this->contextMethod($name,$x->getAttribute('projectScope'),$x->getAttribute('projectParent'));
        $first = $entry ? array_values(array_filter($this->lowered($entry)->stmts,static fn($stmt)=>!$stmt instanceof T\Nop))[0] ?? null : null;
        if ($first instanceof T\If_ && !$first->else && !$first->elseifs && count($first->stmts)===1) {
            // if (!$user) $user = ...; and with === null.
            $test = $first->cond instanceof E\BooleanNot ? $first->cond->expr : ($first->cond instanceof E\BinaryOp\Identical && $first->cond->right instanceof E\ConstFetch &&
                strtolower((string)$first->cond->right->name)==='null' ? $first->cond->left : null);
            $first = $test instanceof E\Variable && $test->name===$parameter ? $first->stmts[0] : null;
            $isGuarded = true;
        }
        $set = $first instanceof T\Expression ? $first->expr : null;
        $user = null;
        if ($set instanceof E\AssignOp\Coalesce || $set instanceof E\Assign && isset($isGuarded)) $user = $set->expr;
        elseif ($set instanceof E\Assign && $set->expr instanceof E\BinaryOp\Coalesce && $set->expr->left instanceof E\Variable && $set->expr->left->name===$parameter) $user = $set->expr->right;
        must($user && $set->var instanceof E\Variable && $set->var->name===$parameter &&
            !(new PhpParser\NodeFinder)->findFirst([$user],static fn($n)=>$n instanceof E\Variable && $n->name!=='this'),
            $x,"the default user of $name(), which sign_in_default of the project names can say");
        $this->remember($entry);
        return $user;
    }

    private bool $wantsClosure = false;
    private ?array $returnedClosure = null;

    // OrderCard::check(), when the method of the project ends with a closure.
    private function closureSource($x, bool $isBound = false): ?array
    {
        $entry = $this->staticEntry($x);
        $stmts = array_values(array_filter($entry['method']->stmts ?? [],static fn($stmt)=>!$stmt instanceof T\Nop));
        $last = $stmts ? end($stmts) : null;
        if (!$last instanceof T\Return_ || !$last->expr instanceof E\Closure && !$last->expr instanceof E\ArrowFunction) return null;
        // PHP does not bind it, and runs nothing.
        if ($isBound && $last->expr->static) return null;
        return ($isBound ? ['bound'=>true] : [])+$entry;
    }

    // `$waits = waiter($page)`: the closure that a function ends with, when it takes the page.
    private function givenClosure(E $x): ?array
    {
        if ($x instanceof E\Variable || !$followed=$this->followed($x,$this->pageNames(),array_map(static fn($object)=>$object['class'],$this->pageObjects),0)) return null;
        [,$body,[$pages,$objects]] = $followed;
        $body = array_values(array_filter($body,static fn($stmt)=>!$stmt instanceof T\Nop));
        $last = $body ? end($body) : null;
        if (!$pages && !$objects || !$last instanceof T\Return_ || !$last->expr instanceof E\Closure && !$last->expr instanceof E\ArrowFunction) return null;
        [$this->wantsClosure,$this->returnedClosure] = [true,null];
        try { $this->drop($this->inlineCall($x)); } finally { $this->wantsClosure = false; }
        $closure = $this->returnedClosure;
        $this->returnedClosure = null;
        must($closure!==null,$x,'a closure of the project');
        return $closure;
    }

    // The closures that run here, with the page inside: what a class of the project gives, tap() and each().
    private function closureStatement(E $x): bool
    {
        $source = $args = null;
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='call' && !$x->isFirstClassCallable() &&
            ($x->args[0] ?? null) instanceof Arg && !$x->args[0]->unpack && self::isTestCase($x->args[0]->value) && ($entry=$this->closureSource($x->var,true))) {
            [$source,$args] = [$x->var,array_slice($x->args,1)];
        } elseif ($x instanceof E\FuncCall && !$x->isFirstClassCallable() && ($entry=$this->closureSource($x->name))) [$source,$args] = [$x->name,$x->args];
        if ($source) {
            $this->returnedClosure = null;
            $this->wantsClosure = true;
            try {
                $this->inlineMethod($entry,$source);
            } finally { $this->wantsClosure = false; }
            $closure = $this->returnedClosure;
            must($closure!==null,$x,'a closure of the project');
            $this->drop($this->callClosure($closure,$args,$x));
            return true;
        }
        if (called($x,['tap']) && count($x->args)===2 && $x->args[1] instanceof Arg && $x->args[0] instanceof Arg && $this->givesPage($x->args[0]->value,$this->pageNames())) {
            $page = $this->runPage($x->args[0]->value);
            $closure = $this->boundClosure($x->args[1]->value,true);
            must($closure!==null,$x,'the callback of tap()');
            $this->drop($this->callClosure($closure,[new Arg($page)],$x));
            return true;
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier && (string)$x->name==='each' && count($x->args)===1 && ($x->args[0] ?? null) instanceof Arg &&
            (called($x->var,['collect']) || ($x->var instanceof E\MethodCall || $x->var instanceof E\StaticCall) && $x->var->name instanceof Identifier &&
                in_array((string)$x->var->name,$x->var instanceof E\StaticCall ? ['all'] : ['get'],true)) && ($closure=$this->boundClosure($x->args[0]->value,
                (new PhpParser\NodeFinder)->findFirst([$x->args[0]->value],static fn($n)=>called($n,['expect']))!==null))) {
            // A callback that gives false stops, and one that gives the page or nothing goes on.
            $returns = (new PhpParser\NodeFinder)->findInstanceOf($closure['fn']->stmts,T\Return_::class);
            $expects = static function ($return): bool {
                for ($base=$return->expr; $base instanceof E\MethodCall || $base instanceof E\PropertyFetch; $base=$base->var);
                return $base===null || called($base,['expect']);
            };
            $isKnown = count($closure['fn']->params)<=2 && (array_all($returns,$expects) || $this->returnsPage($closure['fn'],$closure['pages'],1));
            // One that only makes rows is as any other callback of PHP.
            if (!$isKnown && !$closure['pages'] && !$this->opensPage($closure['fn']->stmts)) return false;
            must($isKnown,$x,'what the callback of each() gives');
            $id = count($this->lines).'_'.$this->calls;
            $this->inlineClosures["@each:$id"] = $closure;
            $row = [new E\Variable("@row:$id"),new E\Variable("@key:$id")];
            $call = new E\FuncCall(new E\Variable("@each:$id"),array_map(static fn($value)=>new Arg($value),array_slice($row,0,count($closure['fn']->params))),$x->getAttributes());
            $this->caseStatement(new T\Foreach_($this->named($x->var),$row[0],['keyVar'=>$row[1],'stmts'=>[new T\Expression($call,$x->getAttributes())]],$x->getAttributes()));
            unset($this->inlineClosures["@each:$id"]);
            return true;
        }
        return false;
    }

    // An if about a closure that Rust has, or about a parameter without a value: only one branch is left.
    private function foldedBranch(T\If_ $stmt): ?array
    {
        $truth = $this->knownTruth($stmt->cond);
        if ($truth===null) return null;
        if ($truth) return $stmt->stmts;
        if (!$stmt->elseifs) return $stmt->else?->stmts ?? [];
        $rest = $stmt->elseifs;
        $first = array_shift($rest);
        return [new T\If_($first->cond,['stmts'=>$first->stmts,'elseifs'=>$rest,'else'=>$stmt->else],$first->getAttributes())];
    }

    // The variables that this code may write, whatever the way.
    private function written(array $stmts, ?E $except = null): array
    {
        $targets = [];
        foreach ((new PhpParser\NodeFinder)->find($stmts,static fn($node)=>true) as $node) {
            if ($except && $node::class===$except::class && $node->getStartFilePos()===$except->getStartFilePos() && $node->getEndFilePos()===$except->getEndFilePos()) continue;
            if ($node instanceof E\Assign || $node instanceof E\AssignOp || $node instanceof E\AssignRef || $node instanceof E\PreInc || $node instanceof E\PostInc ||
                $node instanceof E\PreDec || $node instanceof E\PostDec) $targets[] = $node->var;
            if ($node instanceof E\AssignRef) $targets[] = $node->expr;
            if ($node instanceof T\Foreach_) array_push($targets,$node->valueVar,...($node->keyVar ? [$node->keyVar] : []),...($node->byRef ? [$node->expr] : []));
            if ($node instanceof T\StaticVar || $node instanceof T\Catch_ || $node instanceof PhpParser\Node\ClosureUse && $node->byRef) $targets[] = $node->var;
            if ($node instanceof PhpParser\Node\ArrayItem && $node->byRef) $targets[] = $node->value;
            if (!$node instanceof E\CallLike || $node->isFirstClassCallable()) continue;
            foreach ($node->args as $i=>$arg) if ($arg instanceof Arg && $this->takesReference($node,$arg,$i)) $targets[] = $arg->value;
        }
        $names = [];
        foreach ((new PhpParser\NodeFinder)->findInstanceOf(array_filter($targets),E\Variable::class) as $variable) if (is_string($variable->name)) $names[$variable->name] = true;
        return $names;
    }

    // Whether a call may write to this argument, as preg_match() does.
    private function takesReference(E\CallLike $x, Arg $arg, int $i): bool
    {
        $entry = $x instanceof E\MethodCall ? $this->entryOf($x) : $this->staticEntry($x);
        $fn = $entry['method'] ?? ($x instanceof E\FuncCall && $x->name instanceof Name ? $this->helpers[(string)$x->name][0] ?? null : null);
        if ($fn) {
            $params = $fn->params;
            [$name,$isShared] = [static fn($param)=>$param->var->name,static fn($param)=>$param->byRef];
        } else {
            $function = $x instanceof E\FuncCall && $x->name instanceof Name ? $x->name->getLast() : '';
            if ($function==='' || !function_exists($function)) return false;
            $params = (new ReflectionFunction($function))->getParameters();
            [$name,$isShared] = [static fn($param)=>$param->getName(),static fn($param)=>$param->isPassedByReference()];
        }
        $param = $arg->name ? array_find($params,static fn($one)=>$name($one)===(string)$arg->name) : $params[$i] ?? null;
        $last = end($params);
        if (!$param && $last && ($fn ? $last->variadic : $last->isVariadic())) $param = $last;
        return $param && $isShared($param);
    }

    private function knownTruth(E $x): ?bool
    {
        $null = static fn($x)=>$x instanceof E\ConstFetch && strtolower((string)$x->name)==='null';
        if ($x instanceof E\Variable && is_string($x->name)) return isset($this->inlineClosures[$x->name]) || isset($this->pageDrivers[$x->name]) || isset($this->pageNames()[$x->name]) ? true :
            (isset($this->knownNull[$x->name]) ? false : null);
        // What named() writes for a variable of pageDrivers.
        if ($x instanceof E\MethodCall && $x->var instanceof E\Variable && is_string($x->var->name) && isset($this->pageNames()[$x->var->name]) &&
            $x->name instanceof Identifier && (string)$x->name==='page' && !$x->args) return true;
        // visit() gives one of two classes, and neither is a Webpage.
        if ($x instanceof E\Instanceof_ && $x->expr instanceof E\Variable && is_string($x->expr->name) && isset($this->pageNames()[$x->expr->name]) && $x->class instanceof Name)
            return ltrim($this->name($x->class,true),'\\')==='Pest\\Browser\\Api\\Webpage' ? false : null;
        if ($x instanceof E\BooleanNot) return ($truth=$this->knownTruth($x->expr))===null ? null : !$truth;
        if ($x instanceof E\BinaryOp\Identical || $x instanceof E\BinaryOp\NotIdentical) {
            $value = $null($x->right) ? $x->left : ($null($x->left) ? $x->right : null);
            $truth = $value instanceof E\Variable || $value instanceof E\MethodCall ? $this->knownTruth($value) : null;
            return $truth===null ? null : ($x instanceof E\BinaryOp\Identical ? !$truth : $truth);
        }
        if (called($x,['is_callable']) && count($x->args)===1 || $x instanceof E\Isset_ && count($x->vars)===1) {
            $value = $x instanceof E\Isset_ ? $x->vars[0] : $x->args[0]->value;
            return $value instanceof E\Variable ? $this->knownTruth($value) : null;
        }
        return null;
    }

    // A return of a function that Rust has here, whatever encloses it.
    private function givenBack($fn, ?E $expr): string
    {
        [$wantsList,$this->wantsList] = [$this->wantsList,false];
        if ($this->wantsClosure && ($expr instanceof E\Closure || $expr instanceof E\ArrowFunction)) {
            $this->wantsClosure = false;
            $this->returnedClosure = $this->boundClosure($this->named($expr),true);
            return 'Null';
        }
        if ($wantsList && $expr instanceof E\Array_) {
            $this->returnedList = $this->listedValues($expr);
            $page = array_find($this->returnedList,static fn($one)=>$one[0]==='page');
            $this->pageReturn[2][] = $page ? [$page[1],$page[2]] : null;
            return 'Null';
        }
        if ($expr && $this->givesPage($expr,$this->pageNames())) {
            $page = $this->runPage($expr);
            $kind = $page->getAttribute('pageKind') ?? $this->browser->pageKind;
            $type = $fn->returnType;
            must(!$type || $this->acceptsPage($type,$kind),$fn,'the type of the page that it gives');
            $this->pageReturn[2][] = [$page->name,$kind];
            return 'Null';
        }
        if ($expr && $this->objectClass($expr)!==null) {
            $this->pageReturn[2][] = ['@object',$this->runObject($expr)];
            return 'Null';
        }
        $this->pageReturn[2][] = null;
        for ($base=$expr; $base instanceof E\MethodCall || $base instanceof E\PropertyFetch; $base=$base->var);
        if ($expr && $expr!==$base && !$fn->returnType && called($base,['expect'])) {
            // What an expectation gives has no use here.
            $this->caseStatement(new T\Expression($expr,$expr->getAttributes()));
            return 'Null';
        }
        return $this->functionResult($fn,$expr ? $this->named($expr) : null);
    }

    // Without the branches that these arguments never take, and what is after a return.
    private function knownPath(array $stmts): array
    {
        $written = $this->written($stmts);
        $path = [];
        while ($stmts) {
            $stmt = array_shift($stmts);
            $isKept = $stmt instanceof T\If_ && !(new PhpParser\NodeFinder)->findFirst([$stmt->cond],static fn($n)=>$n instanceof E\Variable && (!is_string($n->name) || isset($written[$n->name])));
            if ($isKept && ($branch=$this->foldedBranch($stmt))!==null) { array_unshift($stmts,...$branch); continue; }
            $path[] = $stmt;
            if ($stmt instanceof T\Return_) break;
        }
        return $path;
    }

    // The statements of a function that Rust has here. One that can end before its last statement is a block with a name.
    private function ownBody($fn, array $stmts): string
    {
        if ($this->drivesPage()) $stmts = $this->knownPath($stmts);
        $last = array_pop($stmts);
        if (!$last instanceof T\Return_) {
            if ($last) $stmts[] = $last;
            $last = null;
        }
        $early = $this->hasReturn($stmts);
        $guarded = false;
        foreach ($stmts as $stmt) {
            if ($guarded) $stmt->setAttribute('afterGuard',true);
            $guarded = $guarded || $stmt instanceof T\If_ && end($stmt->stmts) instanceof T\Return_;
        }
        $began = count($this->lines);
        $id = '_given_'.$began.'_'.$this->calls;
        // The function that SharedFunctions makes of the block has this name.
        $named = $this->browser?->portable && $fn instanceof T\ClassMethod || $this->browser?->portable && $fn instanceof T\Function_ ? "// {$fn->name}()" : '';
        $this->pageReturn = ["'$id",$fn,[]];
        // Of this function, and not of those that it calls.
        [$wantsList,$this->wantsList] = [$this->wantsList,false];
        must(!$wantsList || !$early,$fn,'a list with a page that only some paths give');
        $write = function () use ($fn,$stmts,$last,$wantsList): string {
            foreach ($stmts as $stmt) $this->caseStatement($stmt);
            $this->wantsList = $wantsList;
            // Nothing comes back from the end of this one.
            if (!$last && $stmts && self::isThrow(end($stmts))) return 'Null';
            return $this->givenBack($fn,$last?->expr);
        };
        if ($early) {
            $this->lines[] = "let $id: Value = '$id: {";
            if ($named) $this->lines[] = $named;
            must(!$this->wantsClosure,$fn,'a closure that only some paths give');
            [$visits,$kind] = [$this->browser->visits,$this->browser->pageKind];
            ++$this->browser->blocks;
            try { $result = $write(); } finally { --$this->browser->blocks; }
            // A page that opens here ends here too: nothing after the block can name it.
            must($this->browser->visits===$visits || !array_filter($this->pageReturn[2]),$fn,'a page that opens inside of a branch or a loop');
            if ($this->browser->pageKind!==$kind) $this->browser->pageKind = null;
            $this->lines[] = "$result };";
        } else {
            // A block too, for SharedFunctions, when nothing but its value is of use after it.
            $at = count($this->lines);
            $this->lines[] = '';
            if ($named) $this->lines[] = $named;
            $visits = $this->browser->visits;
            $result = $write();
            $isWhole = $this->browser->visits===$visits && !array_filter($this->pageReturn[2]) && $this->returnedClosure===null && $this->returnedList===null && count($this->lines)>$at+($named ? 4 : 3);
            if ($isWhole && ($result==='Null' || preg_match('/^_result_\d+$/D',$result) && !isset($this->fixtureLiterals[$result]) && !isset($this->literalMethods[$result]))) {
                $this->lines[$at] = "let $id: Value = {";
                $this->lines[] = "$result };";
                if ($result==='Null') $id = 'Null';
            } else $id = $result;
        }
        $given = $this->pageReturn[2];
        $this->givenPage = $this->givenObject = null;
        if (array_any($given,static fn($one)=>$one && $one[0]==='@object')) {
            must(array_all($given,static fn($one)=>$one && $one[0]==='@object' && $one[1]===$given[0][1]) ||
                array_all($given,static fn($one)=>$one && $one[0]==='@object' && array_diff_key($one[1],['at'=>0])===array_diff_key($given[0][1],['at'=>0])),$fn,'an object of the page or another');
            $this->givenObject = $given[0][1];
            // What a block keeps ends with it.
            must(!$early || $this->givenObject['at']<$began || !array_any($this->givenObject['kept'],static fn($value)=>$value[0]!=='page'),$fn,'an object that begins in a branch or a loop');
        } elseif (array_filter($given)) {
            must(!in_array(null,$given,true),$fn,'a page that only some paths give');
            // Of one page: a visit inside of a branch has stopped already.
            must(count(array_unique(array_column($given,0)))===1,$fn,'one page or another');
            $kinds = array_unique(array_column($given,1));
            $this->givenPage = [count($kinds)===1 ? $kinds[0] : null];
        }
        return $id;
    }

    private ?array $givenPage = null; // [kind] of the page that ownBody() gave

    // Back in the caller: the page is the same one, with the name that it had, or another that the function opened.
    private function afterHelper(int $visits, PhpParser\Node $call): void
    {
        $given = $this->givenPage;
        $this->givenPage = null;
        if ($this->browser->visits!==$visits) {
            // The page before has no Rust any more: what uses it later stays in PHP.
            $this->browser->namePage($given ? '@page:'.count($this->lines).'_'.$this->calls : null,$given[0] ?? null);
        } elseif ($given && $this->browser->page()===null) $this->browser->namePage('@page:'.count($this->lines).'_'.$this->calls,$given[0]);
        $this->returnedPage = $given ? [$this->browser->page(),$given[0]] : null;
        [$this->returnedObject,$this->givenObject] = [$this->givenObject,null];
    }

    // Rust forgets at the end of a block what began in it. PHP does not.
    private function withinBlock(Closure $write, $node): mixed
    {
        if (!$this->drivesPage()) return $write();
        $before = [$this->browser->visits,$this->pageAliases,$this->inlineClosures];
        $objects = $this->pageObjects;
        $drivers = $this->pageDrivers;
        [$tables,$choices] = [$this->inlineTables,$this->tableChoices];
        $kind = $this->browser->pageKind;
        $isAlone = $this->browser->page()===null && !$this->pageAliases && !$this->browser->sharedPage();
        ++$this->browser->blocks;
        try { $result = $write(); } finally { --$this->browser->blocks; }
        if ($this->browser->visits!==$before[0]) {
            // Nothing had a page before, and nothing after can name this one.
            must($isAlone,$node,'a page that opens inside of a branch or a loop');
            $this->browser->namePage(null,null);
            $this->pageAliases = [];
            $kind = null;
        }
        must($this->pageAliases===$before[1] && $this->inlineClosures===$before[2],$node,'a page with another name inside of a branch or a loop');
        must(array_intersect_key($this->inlineTables,$tables)===$tables && array_intersect_key($this->tableChoices,$choices)===$choices,$node,
            'closures by key that change inside of a branch or a loop');
        must(array_intersect_key($this->pageObjects,$objects)===$objects,$node,'an object of the page that changes inside of a branch or a loop');
        must(array_intersect_key($this->pageDrivers,$drivers)===$drivers,$node,'a page with another name inside of a branch or a loop');
        [$this->pageObjects,$this->pageDrivers] = [$objects,$drivers];
        // What began here has no closures after it.
        $this->inlineTables = $tables;
        $this->tableChoices = $choices+array_fill_keys(array_keys($this->tableChoices),false);
        if ($this->browser->pageKind!==$kind) $this->browser->pageKind = null;
        return $result;
    }

    // A try with the page. Its parts are futures of their own, so a return in one of them is a value that the
    // function gives back after the last part.
    private function pageTry(T\TryCatch $stmt): void
    {
        must(!$stmt->getAttribute('successFailure'),$stmt,'a failure for a try that throws nothing');
        $finder = new PhpParser\NodeFinder;
        must(!$finder->findFirst([$stmt],static fn($node)=>$node instanceof E\MethodCall && $node->name instanceof Identifier &&
            in_array((string)$node->name,['markTestSkipped','markTestIncomplete'],true)),$stmt,'a test that skips itself in a try');
        $id = count($this->lines).'_'.$this->calls;
        $saved = $this->variables;
        $mark = $stmt->catches && $finder->findFirstInstanceOf($stmt->stmts,T\Foreach_::class) ? $this->invoke('Registry::iterations()',[]) : null;
        if ($stmt->catches) ++$this->tries;
        try { $this->tryPart("let _tried_$id",$stmt->stmts,$stmt); } finally { if ($stmt->catches) --$this->tries; }
        $available = array_intersect_assoc($this->variables,$this->references);
        $this->variables = $saved;
        $this->forgetWrites($stmt->stmts);
        if ($stmt->catches) {
            // What the page or a check says is the exception that PHP would have.
            $this->lines[] = "let (_tried_$id, _said_$id) = page_failure(_tried_$id)?;";
            $this->lines[] = "let _tried_$id = if let Some(message) = _said_$id { page_failure(try_page(async {";
            $this->invoke('(throw Registry::$failure = new \PHPUnit\Framework\ExpectationFailedException($args[0]))',['message']);
            $this->lines[] = "Ok(None) }).await)?.0 } else { _tried_$id };";
            $this->lines[] = "let _threw_$id = matches!(_tried_$id, Ok(Err(_)));";
            $this->lines[] = "let _tried_$id = match _tried_$id { Ok(Err(error)) => {";
            $this->lines[] = 'let error = error.downcast::<ServiceException>()?;';
            if ($mark) $this->invoke('Registry::leaveIterations($args[0])',[$mark]);
            $outer = $this->variables;
            foreach ($stmt->catches as $i=>$catch) {
                $tests = [];
                // Only its name is read: nothing calls the class.
                foreach ($catch->types as $type) $tests[] = 'error.classes.check("toContain",&text('.quoteRs(ltrim($this->name($type,true),'\\')).'))?';
                $this->lines[] = ($i ? 'else ' : '').'if '.implode(' || ',$tests).' {';
                if ($catch->var) {
                    $local = '_caught_'.count($this->lines);
                    $this->lines[] = "let $local = error.exception.clone();";
                    $this->assignLocal($catch->var->name,$local);
                }
                $this->tryPart('',$catch->stmts,$catch);
                $last = $catch->stmts ? end($catch->stmts) : null;
                $leaves = $last instanceof T\Return_ || $last instanceof T\Expression && $last->expr instanceof E\Throw_ || $stmt->getAttribute('retryOnError');
                if (!$leaves) $available = array_intersect_assoc($available,$this->variables);
                $this->lines[] = '}';
                $this->variables = $outer;
            }
            $this->lines[] = 'else { Ok(Err(error as Box<dyn std::error::Error>)) } } other => other };';
            $this->forgetWrites($stmt->catches);
        }
        if ($stmt->finally) {
            must(!$finder->findFirstInstanceOf($stmt->finally->stmts,T\Return_::class),$stmt->finally,'a return in a finally');
            $this->withinBlock(function () use ($stmt): void {
                foreach ($stmt->finally->stmts as $inner) $this->caseStatement($inner);
            },$stmt->finally);
            $this->forgetWrites($stmt->finally->stmts);
        }
        $this->lines[] = "let _tried_$id = match _tried_$id { Ok(result) => result?, Err(error) => std::panic::resume_unwind(error) };";
        if ($this->pageReturn && $this->hasReturn([...$stmt->stmts,...$stmt->catches])) {
            $label = $this->pageReturn[0];
            $this->lines[] = "if let Some(value) = _tried_$id { ".($label===null ? 'return Ok(Some(value));' : "break $label value;").' }';
        }
        if ($flag = $stmt->getAttribute('loopResult')) {
            $this->lines[] = "let _jump_$id = Bool(".($stmt->getAttribute('retryOnError') ? '' : '!')."_threw_$id);";
            $this->variables[$flag] = "_jump_$id";
        }
        $this->variables += $available;
    }

    // Whether these statements have a return of their own function.
    private function hasReturn(array $stmts): bool
    {
        $visitor = new class extends PhpParser\NodeVisitorAbstract {
            public bool $found = false;
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof PhpParser\Node\FunctionLike || $node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                if ($node instanceof T\Return_) $this->found = true;
                return null;
            }
        };
        (new PhpParser\NodeTraverser($visitor))->traverse($stmts);
        return $visitor->found;
    }

    private function tryPart(string $name, array $stmts, $node): void
    {
        $return = $this->pageReturn;
        if ($return) $this->pageReturn[0] = null;
        else must(!$this->hasReturn($stmts),$node,'a return in a try of the test');
        $this->lines[] = ($name==='' ? '' : "$name = ").'try_page(async {';
        try {
            $this->withinBlock(function () use ($stmts): void {
                foreach ($stmts as $inner) $this->caseStatement($inner);
            },$node);
        } finally {
            if ($return) $this->pageReturn[0] = $return[0];
        }
        // Nothing comes after a return.
        $this->lines[] = (end($stmts) instanceof T\Return_ ? '' : 'Ok(None) ').'}).await'.($name==='' ? '' : ';');
    }

    private function acceptsPage($type, ?string $kind): bool
    {
        if ($type instanceof PhpParser\Node\NullableType) $type = $type->type;
        $classes = ['pending'=>'Pest\\Browser\\Api\\PendingAwaitablePage','awaitable'=>'Pest\\Browser\\Api\\AwaitableWebpage'];
        $wanted = $kind===null ? $classes : [$classes[$kind]];
        $types = $type instanceof PhpParser\Node\UnionType ? $type->types : [$type];
        // Of a page that some path changed, all its classes.
        return !array_any($wanted,fn($class)=>!array_any($types,fn($one)=>$one instanceof Identifier ? in_array(strtolower((string)$one),['object','mixed'],true) :
            $one instanceof Name && ltrim($this->name($one,true),'\\')===$class));
    }
}
