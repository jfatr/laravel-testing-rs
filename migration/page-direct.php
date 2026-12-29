<?php
declare(strict_types=1);

use PhpParser\Node;
use PhpParser\Node\{Expr as E, Scalar as S, Stmt as T, Name, Identifier};

// Which engine drives a page that PHP holds. The body of such a case can call any code of the project, so this
// follows what it can reach, by name: a function or a method is reached when something reached calls that name,
// on whatever object, or has it as a text. That is more than what runs, and never less inside of the project.
// If something there needs what src/direct/pages.rs lacks, the case is for Playwright. What comes from a
// package or from data can't be seen here: then the case begins again on Playwright, or fails when it has a page open, see run_case().
final class PageNeeds
{
    // The calls of a page or a locator that the direct engine lacks.
    private const CALLS=['withinframe'=>'withinFrame','evaluateall'=>'evaluateAll','selecttext'=>'selectText'];
    // What a selector has when only Playwright reads it.
    private const SELECTORS='/:(?:near|left-of|right-of|above|below|light)\(|internal:(?:control|describe)=|_(?:react|vue)=|\*(?:css|text|xpath)=/i';
    private const CLICKS=['click','press','rightclick','dblclick'];
    private const CLICK_OPTIONS=['button','clickCount','force','modifiers','timeout'];
    private const CONTEXT_OPTIONS=['colorScheme','deviceScaleFactor','geolocation','hasTouch','isMobile','locale','permissions','timezoneId','userAgent','viewport'];
    // What PHPUnit and PHP call by themselves.
    private const ALWAYS=['setup','teardown','setupbeforeclass','teardownafterclass','createapplication'];

    /** @param array<string,list<array{calls:array<string,true>,need:?string}>> $known the functions and methods of the project by name */
    private function __construct(private array $known,private array $shared,private array $tests,private array $asked) {}

    // The project's folders, its helper files, and the tree of the test's own file.
    public static function of(array $folders,array $files,array $tree): self
    {
        $known=self::project($folders,$files);
        $finder=new PhpParser\NodeFinder;
        foreach (self::definitions($tree,false) as $name=>$list) $known[$name]=[...$known[$name] ?? [],...$list];
        // The hooks and the datasets of the file are of every test. A test is only its own.
        $tests=[];
        $asked=[];
        foreach ($finder->find($tree,self::isTest(...)) as $test) {
            $tests[$test->getStartLine()][]=$test;
            if (BrowserCompiler::commentAsks($test)) $asked[$test->getStartLine()]=true;
        }
        // A comment before a statement is of the statement, and not of the call in it.
        foreach ($finder->findInstanceOf($tree,T\Expression::class) as $stmt) if (BrowserCompiler::commentAsks($stmt,false))
            foreach ($finder->find([$stmt],self::isTest(...)) as $test) $asked[$test->getStartLine()]=true;
        $traverser=new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,new class(self::isTest(...)) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private Closure $isTest) {}
            public function enterNode(Node $node) { return ($this->isTest)($node) ? new S\String_('') : null; }
        });
        return new self($known,[self::summary($traverser->traverse($tree))],array_map(static fn($list)=>self::summary($list),$tests),$asked);
    }

    private static function isTest(Node $node): bool
    {
        return $node instanceof E\FuncCall && $node->name instanceof Name && in_array($node->name->toLowerString(),['test','it'],true) && count($node->args)>1;
    }

    // Null when the case of this line reaches nothing that the direct engine lacks, or what.
    public function gap(int $line): ?string
    {
        if (!isset($this->tests[$line])) return 'a test that the translator can\'t find again';
        if (isset($this->asked[$line])) return 'a comment of the test';
        $left=[...$this->shared,$this->tests[$line],...array_merge(...array_values(array_intersect_key($this->known,array_flip(self::ALWAYS))))];
        foreach ($this->known as $name=>$list) if (str_starts_with($name,'__')) array_push($left,...$list);
        $seen=[];
        while ($one=array_pop($left)) {
            if ($one['need']!==null) return $one['need'];
            foreach ($one['calls'] as $name=>$_) {
                if (isset($seen[$name])) continue;
                $seen[$name]=true;
                array_push($left,...$this->known[$name] ?? []);
            }
        }
        return null;
    }

    private static function project(array $folders,array $files): array
    {
        static $read=[];
        $key=json_encode([$folders,$files]);
        if (isset($read[$key])) return $read[$key];
        global $parser;
        $known=[];
        foreach ($folders as $folder) foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($folder,FilesystemIterator::SKIP_DOTS)) as $file)
            // The tests of other files are of no use to this one.
            if ($file->isFile() && $file->getExtension()==='php' && !str_ends_with($file->getFilename(),'Test.php')) $files[]=$file->getPathname();
        foreach (array_unique($files) as $path) {
            $source=(string)file_get_contents($path);
            try { $tree=$parser->parse($source) ?? []; } catch (PhpParser\Error) { continue; }
            foreach (self::definitions($tree) as $name=>$list) $known[$name]=[...$known[$name] ?? [],...$list];
        }
        return $read[$key]=$known;
    }

    private static function definitions(array $tree,bool $withHooks=true): array
    {
        $known=[];
        $finder=new PhpParser\NodeFinder;
        foreach ($finder->find($tree,static fn($node)=>$node instanceof T\Function_ || $node instanceof T\ClassMethod) as $one)
            $known[$one->name->toLowerString()][]=self::summary($one->stmts ?? []);
        // Pest.php has its hooks outside of any function, and a class its constants and defaults.
        $values=$finder->find($tree,static fn($node)=>$node instanceof T\ClassConst || $node instanceof T\Property || $node instanceof T\EnumCase);
        $hooks=$withHooks ? array_filter($tree,static fn($stmt)=>$stmt instanceof T\Expression) : [];
        foreach ([$values,$hooks] as $nodes) if ($nodes) $known['__file'][]=self::summary($nodes);
        return $known;
    }

    // The names that this code calls or writes, and the first thing in it that the direct engine lacks.
    private static function summary(Node|array $nodes): array
    {
        $calls=[];
        $need=null;
        foreach ((new PhpParser\NodeFinder)->find($nodes,static fn($node)=>$node instanceof E\CallLike || $node instanceof S\String_ || $node instanceof Node\InterpolatedStringPart) as $node) {
            if ($node instanceof S\String_ || $node instanceof Node\InterpolatedStringPart) {
                if (preg_match(self::SELECTORS,$node->value)) $need??='the selector '.$node->value;
                // A method can have its name in a text, as [$this,'name'] and $page->{$name}() do.
                $name=strtolower(preg_replace('/^.*::/','',$node->value));
                if (isset(self::CALLS[$name])) $need??=self::CALLS[$name];
                if (preg_match('/^[a-z_]\w*$/D',$name)) $calls[$name]=true;
                continue;
            }
            $name=match (true) {
                $node instanceof E\New_=>null,
                $node->name instanceof Identifier=>$node->name->toLowerString(),
                $node->name instanceof Name=>strtolower($node->name->getLast()),
                default=>null,
            };
            if ($name===null) continue;
            $calls[$name]=true;
            if (isset(self::CALLS[$name])) $need??=self::CALLS[$name];
            if ($node->isFirstClassCallable()) continue;
            // That of a locator. The one of Laravel takes a callback.
            if ($name==='tap' && $node instanceof E\MethodCall && (!$node->args || $node->args[0]->value instanceof E\Array_)) $need??='tap';
            if (in_array($name,self::CLICKS,true)) $need??=self::options($node,self::CLICK_OPTIONS,'a click with ');
            if ($name==='visit') $need??=self::options($node,self::CONTEXT_OPTIONS,'the context option ');
        }
        return ['calls'=>$calls,'need'=>$need];
    }

    private static function options(E\CallLike $call,array $known,string $what): ?string
    {
        foreach ($call->getArgs() as $argument) {
            // A visit of several pages is a list.
            if (!$argument->value instanceof E\Array_) continue;
            foreach ($argument->value->items as $item)
                if ($item?->key instanceof S\String_ && !in_array($item->key->value,$known,true)) return $what.$item->key->value;
        }
        return null;
    }
}
