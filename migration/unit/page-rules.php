<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// What the compiler knows of Pest Browser: the checks of a page, `pest()->browser()` and the test
// case's own methods. Files are read as syntax only.
trait UnitPageRules
{
    // The page checks that unit/page.cjs makes. Any other assertion of a page stays in review.
    private const PAGE_CHECKS = ['assertAriaAttribute','assertAttribute','assertAttributeContains','assertAttributeDoesntContain','assertAttributeMissing',
        'assertButtonDisabled','assertButtonEnabled','assertChecked','assertCount','assertDataAttribute','assertDisabled','assertDontSee','assertDontSeeIn',
        'assertDontSeeLink','assertEnabled','assertFocused','assertFragmentBeginsWith','assertFragmentIs','assertFragmentIsNot','assertHostIs','assertHostIsNot',
        'assertIndeterminate','assertMissing','assertNoAccessibilityIssues','assertNoBrokenImages','assertNoConsoleLogs','assertNoJavaScriptErrors',
        'assertNoMissingImages','assertNoSmoke','assertNotChecked','assertNotFocused','assertNotPresent','assertNotSelected','assertPathBeginsWith',
        'assertPathContains','assertPathEndsWith','assertPathIs','assertPathIsNot','assertPortIs','assertPortIsNot','assertPresent','assertQueryStringHas',
        'assertQueryStringMissing','assertRadioNotSelected','assertRadioSelected','assertRoute','assertSchemeIs','assertSchemeIsNot','assertScript','assertSee',
        'assertSeeAnythingIn','assertSeeIn','assertSeeLink','assertSeeNothingIn','assertSelected','assertSourceHas','assertSourceInHas','assertSourceInMissing',
        'assertSourceMissing','assertTitle','assertTitleContains','assertUrlIs','assertValue','assertValueIsNot','assertVisible','waitForText'];
    private bool $pestVisits = false;
    private array $browserSettings = []; // of pest()->browser(), or a reason that keeps every visit in review
    private ?string $browserReview = null;
    private static array $contextMethods = []; // tests folder => [method => whether it checks something]

    // pest()->browser()->timeout(10_000)...
    private function indexBrowserSettings(E $x): void
    {
        $calls = [];
        for (;$x instanceof E\MethodCall && $x->name instanceof Identifier; $x=$x->var) array_unshift($calls,$x);
        if (!called($x,['pest']) || !$calls || (string)$calls[0]->name!=='browser') return;
        foreach (array_slice($calls,1) as $call) {
            $value = $call->args[0]->value ?? null;
            match ((string)$call->name) {
                'timeout'=>$value instanceof S\Int_ ? BrowserWait::$timeout = $this->browserSettings['timeout'] = $value->value : $this->browserReview = 'dynamic browser timeout',
                'userAgent'=>$value instanceof S\String_ ? $this->browserSettings['userAgent'] = $value->value : $this->browserReview = 'dynamic browser user agent',
                'inDarkMode'=>$this->browserSettings['colorScheme'] = 'dark',
                'inLightMode'=>$this->browserSettings['colorScheme'] = 'light',
                // How a person watches the run.
                'inChrome','headed','slowMo','debug','trace','diff'=>null,
                default=>$this->browserReview = 'unsupported browser configuration '.$call->name,
            };
        }
    }

    // Playwright::setTimeout(30_000), also inside if (class_exists(Playwright::class)).
    private function indexBrowserTimeout(PhpParser\Node\Stmt $stmt, array $imports): void
    {
        $class = 'Pest\\Browser\\Playwright\\Playwright';
        $is = static fn($x)=>$x instanceof Name && ($imports[strtolower((string)$x)] ?? ltrim((string)$x,'\\'))===$class;
        foreach ((new PhpParser\NodeFinder)->findInstanceOf([$stmt],E\StaticCall::class) as $call) {
            if (!$is($call->class) || !$call->name instanceof Identifier || (string)$call->name!=='setTimeout') continue;
            $value = $call->args[0]->value ?? null;
            $guard = $stmt instanceof T\If_ && !$stmt->else && !$stmt->elseifs && called($stmt->cond,['class_exists']) &&
                ($known=$stmt->cond->args[0]->value ?? null) instanceof E\ClassConstFetch && $is($known->class) ? $stmt->stmts : [$stmt];
            if ($value instanceof S\Int_ && array_any($guard,static fn($s)=>$s instanceof T\Expression && $s->expr===$call))
                BrowserWait::$timeout = $this->browserSettings['timeout'] = $value->value;
            else $this->browserReview = 'dynamic browser timeout';
        }
    }

    // The methods that the classes and traits under tests/ give to a test case, by name.
    private function contextMethods(?string $path): array
    {
        if ($path===null || ($at=strrpos($path=realpath($path) ?: $path,'/tests/'))===false) return [];
        $root = substr($path,0,$at).'/tests';
        if (isset(self::$contextMethods[$root])) return self::$contextMethods[$root];
        global $parser;
        $calls = $checks = [];
        if (!is_dir($root)) return self::$contextMethods[$root] = [];
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root,FilesystemIterator::SKIP_DOTS)) as $file) {
            if (!$file->isFile() || $file->isLink() || $file->getExtension()!=='php' || str_ends_with($file->getFilename(),'Test.php')) continue;
            $source = (string)file_get_contents($file->getPathname());
            if (!preg_match('/\b(?:class|trait)\s+\w+/',$source)) continue;
            try { $tree = $parser->parse($source) ?? []; } catch (PhpParser\Error) { continue; }
            $finder = new PhpParser\NodeFinder;
            foreach ($finder->findInstanceOf($tree,T\ClassLike::class) as $class) foreach ($class->getMethods() as $method) {
                $name = (string)$method->name;
                $checks[$name] ??= false;
                foreach ($finder->find($method->stmts ?? [],static fn($n)=>$n instanceof E\CallLike && !$n instanceof E\New_ && ($n->name instanceof Identifier || $n->name instanceof Name)) as $call) {
                    $called = $call->name instanceof Name ? $call->name->getLast() : (string)$call->name;
                    if (preg_match('/^(?:assert[A-Z]|expect$|fail$|addToAssertionCount$)/',$called)) $checks[$name] = true;
                    elseif ($call instanceof E\MethodCall && $call->var instanceof E\Variable && $call->var->name==='this') $calls[$name][] = $called;
                }
            }
        }
        // A method that calls another one that checks.
        do {
            $before = count(array_filter($checks));
            foreach ($calls as $name=>$targets) $checks[$name] = $checks[$name] || array_any($targets,static fn($target)=>$checks[$target] ?? false);
        } while (count(array_filter($checks))>$before);
        return self::$contextMethods[$root] = $checks;
    }

    // $this->visit() and test()->visit() are the visit() of Pest's test case, unless the project has its own.
    public function lowerVisits(array $tree, ?string $path): array
    {
        if ($this->browserPage) $tree = $this->lowerDelays($tree);
        if ($path===null || isset($this->contextMethods($path)['visit'])) return $tree;
        return (new PhpParser\NodeTraverser(new class extends PhpParser\NodeVisitorAbstract {
            public function leaveNode(PhpParser\Node $node) {
                if (!$node instanceof E\MethodCall || !$node->name instanceof Identifier || (string)$node->name!=='visit' || $node->isFirstClassCallable() ||
                    !(($node->var instanceof E\Variable && $node->var->name==='this') || (called($node->var,['test']) && !$node->var->args))) return null;
                return new E\FuncCall(new Name('visit'),$node->args,$node->getAttributes());
            }
        }))->traverse($tree);
    }

    // Amp's delay(), which waits while the server of Pest Browser answers. Only what the test itself waits:
    // a request that waits for the test needs the two to run at once.
    private function lowerDelays(array $tree): array
    {
        $alias = null;
        foreach ($tree as $i=>$stmt) {
            if (!$stmt instanceof T\Use_ || $stmt->type!==T\Use_::TYPE_FUNCTION || count($stmt->uses)!==1 ||
                (string)$stmt->uses[0]->name!=='Amp\\delay') continue;
            $alias = (string)$stmt->uses[0]->getAlias();
            unset($tree[$i]);
        }
        return (new PhpParser\NodeTraverser(new class($alias) extends PhpParser\NodeVisitorAbstract {
            private int $depth = 0;
            public function __construct(private ?string $alias) {}
            public function enterNode(PhpParser\Node $node) {
                $this->depth += (int)($node instanceof PhpParser\Node\FunctionLike);
                return null;
            }
            public function leaveNode(PhpParser\Node $node) {
                $this->depth -= (int)($node instanceof PhpParser\Node\FunctionLike);
                if ($this->depth!==1) return null;
                if (!$node instanceof E\FuncCall || !$node->name instanceof Name || $node->isFirstClassCallable() || count($node->args)!==1 ||
                    !($node->name instanceof Name\FullyQualified ? (string)$node->name==='Amp\\delay' : $this->alias!==null && (string)$node->name===$this->alias)) return null;
                $node->setAttribute('pagePause',true);
                return $node;
            }
        }))->traverse(array_values($tree));
    }

    private function pageVisit(E\FuncCall $x): string
    {
        must($this->browserReview===null,$x,(string)$this->browserReview);
        must(in_array(count($x->args),[1,2],true) && !($x->args[0]->value ?? null) instanceof E\Array_,$x,'visit of one page');
        $args = argsOf($x,count($x->args));
        return $this->invoke('BrowserPage::visit($args[0],'.(isset($args[1]) ? '$args[1]' : '[]').')',array_map($this->value(...),$args));
    }

    // Rust can only drive a page that the test opens. One that comes from PHP needs the page of PHP.
    private function ownPages(array $nodes): void
    {
        $finder = new PhpParser\NodeFinder;
        $given = []; // the variables that a function or a class of the project gives
        foreach ($finder->findInstanceOf($nodes,E\Assign::class) as $set)
            if ($set->var instanceof E\Variable && is_string($set->var->name) &&
                !$this->ownCall($set->expr) && ($set->expr instanceof E\StaticCall || ($set->expr instanceof E\FuncCall && !called($set->expr,['visit'])))) $given[$set->var->name] = true;
        foreach ($finder->findInstanceOf($nodes,E\MethodCall::class) as $call) {
            if (!$call->name instanceof Identifier) continue;
            // Only a page has these.
            must(!($call->var instanceof E\Variable && is_string($call->var->name) && isset($given[$call->var->name]) &&
                in_array((string)$call->name,['script','click','press','fill','type','hover','resize','navigate','screenshot','withinFrame'],true) &&
                // A model has a fill() too, with an array.
                ((string)$call->name!=='fill' || count($call->args)===2)),
                $call,'a page that PHP opens');
            if (!in_array((string)$call->name,self::PAGE_CHECKS,true)) continue;
            for ($root=$call->var; $root instanceof E\MethodCall && $root->name instanceof Identifier &&
                !($root->name instanceof Identifier && (string)$root->name==='call' && $this->closureSource($root->var)) &&
                (!$root->var instanceof E\Variable || $root->var->name!=='this'); $root=$root->var);
            if ($this->ownCall($root) || $call->var instanceof E\StaticCall && $this->ownCall($call->var)) continue;
            if ($root instanceof E\MethodCall ? !isset(self::REQUESTS[(string)$root->name]) :
                (($root instanceof E\FuncCall && !called($root,['visit','get','post','put','patch','delete','test']) &&
                    // ($this->look)($page), a closure of beforeEach(). PHP cannot take the page, so Rust has the closure or stops there.
                    !($root->name instanceof E\PropertyFetch && self::isTestCase($root->name->var) && $root->args)) ||
                 ($root instanceof E\StaticCall && !$this->isComponent($call->var))))
                must(false,$call,'a page that PHP opens');
        }
    }

    // A check of a page, which gives the page back.
    private function pageCheck(E\MethodCall $x): string
    {
        $page = $this->call('BrowserPage::checked($args[0])->'.$x->name,$x,[$this->value($x->var)]);
        $this->recordCheck();
        return $page;
    }

    // $this->assertSomething(), a check that the project's own test case makes in PHP.
    private function ownCheck($x): bool
    {
        return $x instanceof E\MethodCall && $x->var instanceof E\Variable && $x->var->name==='this' && $x->name instanceof Identifier &&
            !$x->isFirstClassCallable() && str_starts_with((string)$x->name,'assert') && ($this->contextMethods($this->sourcePath)[(string)$x->name] ?? false);
    }

    // A method of the test case, with the checks it makes in PHP.
    private function pageHelper(E\MethodCall $x): string
    {
        $this->context = true;
        $name = (string)$x->name;
        $result = $this->call('BrowserPage::helper('.var_export($name,true).')',$x);
        if ($this->contextMethods($this->sourcePath)[$name] ?? false) {
            $made = $this->invoke('BrowserPage::checks()',[]);
            // The report counts the call once, and the case what PHP counted.
            ++$this->checks;
            $this->lines[] = "_checks.set(_checks.get() + $made.number()? as usize);";
        } elseif (in_array($name,['waitForTestId','waitForCondition','waitForBrowserCondition','waitForText',
            'waitForBrowserText','waitForAnyText','waitForPath','waitForRowCount'],true)) $this->recordCheck();
        return $result;
    }
}
