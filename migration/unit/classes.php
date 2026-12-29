<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, ArrayItem, Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// The name that Pest shows: PHPUnit's, with a small first letter.
function phpunitTestName(string $method): string
{
    $name = preg_replace('/^test_?/','',$method);
    if ($name==='') return $method;
    if (str_contains($name,'_')) return lcfirst(trim(strtr($name,'_',' ')));
    // PHPUnit's NamePrettifier: a space before each capital and each number.
    $words = '';
    $number = false;
    foreach (str_split(lcfirst($name)) as $i=>$letter) {
        if ($i && ctype_upper($letter)) $words .= ' '.strtolower($letter);
        elseif (ctype_digit($letter)) $words .= ($number || !$i ? '' : ' ').$letter;
        else $words .= $letter;
        $number = ctype_digit($letter);
    }
    return $words;
}

// A PHPUnit class of `suite`, as the tests of a Pest file. PHP runs the class itself: the context of the
// file is an object of it, so its setUp(), its properties and its other methods stay as they are
// (runner/classes.php), and only the bodies of its tests are translated.
trait UnitTestClasses
{
    private array $classFiles = []; // class => [file, digest, node] or null, of the application and its tests

    // The tests of the file's class, in place of it, or the same statements when it has none.
    private function classTests(array $tree, array &$review): array
    {
        $classes = array_filter($tree,fn($node)=>$node instanceof T\Class_ && $node->name && !$node->isAbstract() && $node->extends && (self::testMethods($node) || (string)$node->name===basename((string)$this->sourcePath,'.php')));
        if (!$classes) return $tree;
        $at = array_key_first($classes);
        $class = $classes[$at];
        // PHPUnit runs the class with the name of the file.
        must(count($classes)===1 && $this->sourcePath!==null && (string)$class->name===basename($this->sourcePath,'.php'),$class,'several test classes');
        $name = ($this->doubleNamespace!=='' ? $this->doubleNamespace.'\\' : '').$class->name;
        $chain = $this->ancestors($class,$tree,$review);
        foreach ($class->attrGroups as $group) foreach ($group->attrs as $attribute)
            must(in_array($attribute->name->getLast(),['TestDox','Group','Large','Medium','Small','Ticket','CoversNothing','CoversClass','CoversMethod','CoversFunction','UsesClass','UsesMethod','UsesFunction'],true),$attribute,'test class attribute '.$attribute->name->getLast());
        $own = array_fill_keys(array_map(static fn($method)=>strtolower((string)$method->name),$class->getMethods()),true);
        foreach (array_slice($chain,1) as $ancestor) foreach (self::testMethods($ancestor) as $method)
            // PHPUnit runs it here too, and nothing of this file says so.
            if (!isset($own[strtolower((string)$method->name)])) $review[] = ['line'=>$class->getStartLine(),'reason'=>'line '.$class->getStartLine().' inherited test','name'=>phpunitTestName((string)$method->name)];
        $tests = [];
        foreach (self::testMethods($class) as $method) {
            try {
                $tests[] = $this->classTest($name,$class,$method,$chain);
            } catch (DomainException $error) {
                $review[] = ['line'=>$method->getStartLine(),'reason'=>$error->getMessage(),'name'=>phpunitTestName((string)$method->name)];
            }
        }
        // PHP declares the others of the file with it.
        foreach ($tree as $i=>$node) if ($i!==$at && $node instanceof T\ClassLike && $node->name) {
            $this->loadedClasses[strtolower($double=($this->doubleNamespace!=='' ? $this->doubleNamespace.'\\' : '').$node->name)] = [$double,''];
            $tree[$i] = new T\Nop;
        }
        array_splice($tree,array_search($at,array_keys($tree),true),1,$tests);
        return $tree;
    }

    private static function testMethods(T\ClassLike $class): array
    {
        return array_values(array_filter($class->getMethods(),static fn($method)=>$method->isPublic() && !$method->isAbstract() &&
            (str_starts_with((string)$method->name,'test') || preg_match('/@test\b/',$method->getDocComment()?->getText() ?? '') ||
            array_any($method->attrGroups,static fn($group)=>array_any($group->attrs,static fn($attribute)=>$attribute->name->getLast()==='Test')))));
    }

    private function classTest(string $name, T\Class_ $class, T\ClassMethod $method, array $chain): T\Expression
    {
        must(!$method->isStatic(),$method,'static PHPUnit test');
        must(!$method->byRef && (!$method->returnType || ($method->returnType instanceof Identifier && (string)$method->returnType==='void')),$method,'test method signature');
        $document = $method->getDocComment()?->getText() ?? '';
        must(!preg_match('/@(?:depends|runInSeparateProcess|testWith|requires)\b/',$document),$method,'test method annotation');
        $rows = preg_match_all('/@dataProvider\s+(\w+)/',$document,$found) ? $found[1] : [];
        $written = [];
        foreach ($method->attrGroups as $group) foreach ($group->attrs as $attribute) {
            $kind = $attribute->name->getLast();
            if ($kind==='DataProvider') $rows[] = lit($attribute->args[0]->value);
            elseif ($kind==='TestWith') $written[] = $attribute;
            else must(in_array($kind,['Test','TestDox','Group','Large','Medium','Small','Ticket','CoversNothing','CoversClass','UsesClass','DoesNotPerformAssertions','Override','Before','After'],true),
                $attribute,"test method attribute $kind");
        }
        $constants = [];
        foreach ($chain as $ancestor) foreach ($ancestor->getConstants() as $group) foreach ($group->consts as $constant)
            $constants[(string)$constant->name] ??= [$constant->value,$group->isPublic()];
        // What the method writes in the variable would be lost.
        $references = [];
        foreach ($chain as $ancestor) foreach ($ancestor->getMethods() as $other)
            if (array_any($other->params,static fn($param)=>$param->byRef)) $references[strtolower((string)$other->name)] = true;
        $lost = (new PhpParser\NodeFinder)->findFirst($method->stmts ?? [],static fn($node)=>($node instanceof E\MethodCall || $node instanceof E\StaticCall) &&
            $node->name instanceof Identifier && isset($references[strtolower((string)$node->name)]));
        must(!$lost,$lost ?? $method,'reference parameter of the test class');
        $lower = fn(array $nodes): array => (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$this->classScope($name,$constants)))->traverse($nodes);
        $values = ['params'=>array_map(static function ($param) { $param = clone $param; $param->attrGroups = []; return $param; },$lower($method->params)),
            'stmts'=>$lower($method->stmts ?? [])];
        $test = new E\FuncCall(new Name('test'),[new Arg(new S\String_(phpunitTestName((string)$method->name))),
            new Arg(new E\Closure($values,$method->getAttributes()))],['phpunit'=>true]+$method->getAttributes());
        if ($known=$this->knownRows[phpunitTestName((string)$method->name)] ?? null)
            return new T\Expression(new E\MethodCall($test,'with',[new Arg(new S\String_('rows of the provider'))],$method->getAttributes()),$method->getAttributes());
        if ($rows || $written) {
            must(!$rows || !$written,$method,'mixed data providers');
            $items = [];
            foreach ($rows as $provider) {
                $source = null;
                foreach ($chain as $ancestor) if ($source ??= $ancestor->getMethod($provider)) break;
                must($source && !$source->params,$method,'data provider');
                array_push($items,...$this->providerItems($source));
            }
            foreach ($written as $attribute) $items[] = new ArrayItem($attribute->args[0]->value,$attribute->args[1]->value ?? null);
            must((bool)$items,$method,'empty data provider');
            $number = 0;
            $table = [];
            foreach ($items as $i=>$item) {
                must(!$item->unpack && !$item->byRef && $item->value instanceof E\Array_ && (!$item->key || $item->key instanceof S\String_ || $item->key instanceof S\Int_),$item,'literal data provider');
                foreach ($item->value->items as $value) must($value && !$value->key && !$value->unpack,$item,'named data provider arguments');
                $table[] = new ArrayItem($item->value,new S\String_($item->key instanceof S\String_ ? $item->key->value : '#'.$number++));
            }
            $test = new E\MethodCall($test,'with',[new Arg($lower([new E\Array_($table,$method->getAttributes())])[0])],$method->getAttributes());
        }
        return new T\Expression($test,$method->getAttributes());
    }

    // return [...], or one yield after another.
    private function providerItems(T\ClassMethod $provider): array
    {
        $items = [];
        foreach ($provider->stmts ?? [] as $stmt) {
            if ($stmt instanceof T\Return_ && $stmt->expr instanceof E\Array_ && !$items) return $stmt->expr->items;
            $yield = $stmt instanceof T\Expression ? $stmt->expr : null;
            must($yield instanceof E\Yield_ && $yield->value,$stmt,'dynamic data provider');
            $items[] = new ArrayItem($yield->value,$yield->key,attributes:$yield->getAttributes());
        }
        return $items;
    }

    // The body leaves its class: what it calls self, static or parent has another name outside.
    private function classScope(string $name, array $constants): PhpParser\NodeVisitor
    {
        return new class($name,$constants) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private string $name, private array $constants) {}

            private function own(?PhpParser\Node $class): bool
            {
                if (!$class instanceof Name) return false;
                $text = strtolower((string)$class);
                must($text!=='parent',$class,'parent of a test class');
                return $text==='self' || $text==='static';
            }

            public function enterNode(PhpParser\Node $node)
            {
                if ($node instanceof T\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                if ($node instanceof S\MagicConst\Class_) return new S\String_($this->name,$node->getAttributes());
                must(!$node instanceof S\MagicConst\Function_ && !$node instanceof S\MagicConst\Method,$node,'name of the test method');
                if ($node instanceof E\StaticPropertyFetch) must(!$this->own($node->class),$node,'static property of the test class');
                return null;
            }

            public function leaveNode(PhpParser\Node $node)
            {
                // PHP calls a static method on the object too.
                if ($node instanceof E\StaticCall && $this->own($node->class))
                    return new E\MethodCall(new E\Variable('this',$node->getAttributes()),$node->name,$node->args,$node->getAttributes());
                if ($node instanceof E\ClassConstFetch && $this->own($node->class)) {
                    $constant = $node->name instanceof Identifier ? (string)$node->name : '';
                    if ($constant!=='class') {
                        [$value,$public] = $this->constants[$constant] ?? [null,true];
                        // One that is a value has it, also when only the class can read it.
                        if ($value && !(new PhpParser\NodeFinder)->findFirst([$value],static fn($n)=>$n instanceof E\ClassConstFetch || $n instanceof E\ConstFetch && !in_array(strtolower((string)$n->name),['true','false','null'],true))) return $value;
                        must($public,$node,'constant of the test class');
                    }
                    $node->class = new Name\FullyQualified($this->name,$node->class->getAttributes());
                    return $node;
                }
                if ($node instanceof E\New_ && $node->class instanceof Name && $this->own($node->class)) $node->class = new Name\FullyQualified($this->name);
                return null;
            }
        };
    }

    // The class and those of the project that it extends or uses, the nearest first.
    private function ancestors(T\Class_ $class, array $tree, array &$review): array
    {
        $imports = [];
        foreach ($tree as $stmt) if ($stmt instanceof T\Use_ || $stmt instanceof T\GroupUse) foreach ($stmt->uses as $use)
            if (($use->type ?: $stmt->type)===T\Use_::TYPE_NORMAL) $imports[strtolower((string)$use->getAlias())] = ($stmt instanceof T\GroupUse ? $stmt->prefix.'\\' : '').$use->name;
        $resolve = function (Name $name) use ($imports): string {
            if ($name->isFullyQualified()) return (string)$name;
            $parts = $name->getParts();
            $first = $imports[strtolower($parts[0])] ?? ($this->doubleNamespace!=='' ? $this->doubleNamespace.'\\' : '').$parts[0];
            return implode('\\',[$first,...array_slice($parts,1)]);
        };
        $local = [];
        foreach ($tree as $node) if ($node instanceof T\ClassLike && $node->name)
            $local[strtolower(($this->doubleNamespace!=='' ? $this->doubleNamespace.'\\' : '').$node->name)] = $node;
        $found = [$class];
        $pending = [];
        foreach ($class->getTraitUses() as $use) foreach ($use->traits as $trait) $pending[] = $resolve($trait);
        $pending[] = $resolve($class->extends);
        for ($seen=[]; $pending;) {
            $name = array_shift($pending);
            $key = strtolower($name);
            if (isset($seen[$key])) continue;
            $seen[$key] = true;
            $node = $local[$key] ?? null;
            if (!$node) {
                $entry = $this->projectClass($name);
                if (!$entry) {
                    $review[] = ['line'=>$class->getStartLine(),'reason'=>"unresolved ancestor $name"];
                    continue;
                }
                [,$hash,$node] = $entry;
                $this->sourceHashes[$name] = $hash;
            }
            $qualified = isset($local[$key]) ? $resolve : strval(...);
            $found[] = $node;
            foreach ($node->getTraitUses() as $use) foreach ($use->traits as $trait) $pending[] = $qualified($trait);
            if ($node instanceof T\Class_ && $node->extends) $pending[] = $qualified($node->extends);
        }
        return $found;
    }

    // Read Composer's generated maps as data. Requiring a map or autoloading a
    // class here would execute application code during syntax-only translation.
    private static function ancestorPaths(string $root): array
    {
        $map = $folders = [];
        $vendor = "$root/vendor";
        foreach (['classmap','psr4'] as $type) {
            foreach (@file("$vendor/composer/autoload_$type.php") ?: [] as $line) {
                if (!preg_match("~^\\s*'([^']*)'\\s*=>\\s*(.*)~",$line,$entry)) continue;
                $name = str_replace('\\\\','\\',$entry[1]);
                preg_match_all("~(?:(\\\$vendorDir|\\\$baseDir|__DIR__)\\s*\\.\\s*)?'([^']*)'~",$entry[2],$paths,PREG_SET_ORDER);
                foreach ($paths as [,$base,$suffix]) {
                    $path = match ($base) {
                        '$vendorDir'=>$vendor, '$baseDir'=>$root, '__DIR__'=>"$vendor/composer", default=>'',
                    }.str_replace('\\\\','/',$suffix);
                    if ($type==='classmap') $map[$name] = $path;
                    else $folders[] = [$name,rtrim($path,'/')];
                }
            }
        }
        $composer = json_decode((string)@file_get_contents("$root/composer.json"),true) ?: [];
        foreach (['autoload','autoload-dev'] as $section) foreach ($composer[$section]['psr-4'] ?? [] as $prefix=>$paths)
            foreach ((array)$paths as $path) $folders[] = [$prefix,rtrim("$root/$path",'/')];
        return [$map,$folders];
    }

    // [file, digest, syntax with whole names] of an ancestor.
    private function projectClass(string $class): ?array
    {
        if (array_key_exists($class,$this->classFiles) || $this->applicationRoot===null) return $this->classFiles[$class] ?? null;
        static $paths = [];
        [$map,$folders] = $paths[$this->applicationRoot] ??= self::ancestorPaths($this->applicationRoot);
        $files = isset($map[$class]) ? [$map[$class]] : [];
        foreach ($folders as [$prefix,$folder]) if (str_starts_with($class,$prefix))
            $files[] = $folder.'/'.strtr(substr($class,strlen($prefix)),'\\','/').'.php';
        foreach (array_unique($files) as $path) {
            if (!is_file($path) || !is_readable($path)) continue;
            global $parser;
            $source = $this->readSource($path,$path);
            try {
                $tree = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\NameResolver,new CaseAliases))->traverse($parser->parse($source) ?? []);
            } catch (PhpParser\Error) {
                continue;
            }
            $node = (new PhpParser\NodeFinder)->findFirst($tree,static fn($node)=>$node instanceof T\ClassLike && (string)($node->namespacedName ?? '')===$class);
            if ($node) return $this->classFiles[$class] = [$path,hash('sha256',$source),$node];
        }
        return $this->classFiles[$class] = null;
    }
}
