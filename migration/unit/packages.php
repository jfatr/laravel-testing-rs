<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Name, Identifier};

// Which classes outside the list of PestCompiler::name() a test may call in PHP.
//
// The list keeps three things: PHP runs only code that the application already runs, the test
// touches files and processes only through the adapter, which confines them to the case, and no
// argument is written back behind the values that Rust holds. Composer's own data say the same of
// a class that is not in the list. It may be called when it is one of
//
// - the application: a namespace that its composer.json loads outside autoload-dev;
// - a Laravel package that the application requires outside require-dev: Laravel discovers it, or it
//   requires illuminate/* or another Laravel package. It lives in the container that each case boots
//   and drops, as Illuminate, whose classes are all in the list;
// - a package that one of those requires, of the same vendor, such as sentry/sentry of
//   sentry/sentry-laravel, when its file, read as syntax, and those of the ancestors that Composer
//   finds there use no files, processes or sockets themselves.
//
// A class that extends one of a test framework stays out: its checks would run where Rust counts none.
// The digest of what was read goes with the translation, so a composer update translates it again.
trait UnitPackages
{
    private array $composer = []; // application root => [namespace => folders, namespace => [folders, package]]
    private array $packageFiles = []; // file => [digest, class name => node]
    private array $callable = []; // root|class => null, or the reason and the class files read
    private array $packageNames = [];
    private array $calledNames = []; // the classes outside the list that this file calls

    private const DIRECT_EFFECTS = '/^(?:exec|shell_exec|system|passthru|popen|proc_open|pcntl_\w+|posix_kill|mail|'.
        'fopen|file_put_contents|unlink|rename|copy|mkdir|rmdir|touch|chmod|chown|chgrp|symlink|link|tempnam|tmpfile|'.
        'move_uploaded_file|fsockopen|pfsockopen|stream_socket_\w+|socket_\w+|putenv|ini_set|set_time_limit|'.
        'set_error_handler|set_exception_handler|register_shutdown_function|eval)$/i';

    private function directEffect(PhpParser\Node $node): ?PhpParser\Node
    {
        return (new PhpParser\NodeFinder)->findFirst([$node],static fn($n)=>
            ($n instanceof E\FuncCall && $n->name instanceof Name && preg_match(self::DIRECT_EFFECTS,(string)$n->name)) ||
            $n instanceof E\ShellExec || $n instanceof E\Eval_ || $n instanceof E\Exit_);
    }

    // Null when the class may be called. Otherwise, why not.
    private function outsideApplication(string $class): ?string
    {
        // A real-time facade calls the class that its name has.
        if ($this->testingApi && str_starts_with($class,'Facades\\')) {
            $class = substr($class,strlen('Facades\\'));
            if (str_starts_with($class,'App\\')) return null;
        }
        if ($this->applicationRoot===null) return "only application classes may be called: $class";
        $key = $this->applicationRoot.'|'.$class;
        [$reason,$files,$package] = $this->callable[$key] ??= $this->classOrigin($class);
        if ($reason!==null) return $reason;
        foreach ($files as $name=>$hash) $this->sourceHashes[$name] = $hash;
        if ($package) $this->packageNames['\\'.$class] = true;
        $this->calledNames['\\'.$class] = true;
        return null;
    }

    // it(...)->fails() of a test that fails with $this->fail(). The failure of an expect() is Rust's.
    private function failsInPhp(E\MethodCall $case): bool
    {
        for ($test=$case->var; $test instanceof E\MethodCall; $test=$test->var);
        return $test instanceof E\FuncCall && (bool)(new PhpParser\NodeFinder)->findFirst($test->args,static fn($n)=>$n instanceof E\MethodCall &&
            $n->name instanceof Identifier && (string)$n->name==='fail' && $n->var instanceof E\Variable && $n->var->name==='this');
    }

    // A facade of Laravel, of a package or of the application.
    private function isFacade(string $class): bool
    {
        for ($class=ltrim($class,'\\'); !str_starts_with($class,'Illuminate\\Support\\Facades\\'); $class=(string)$entry[1]->extends) {
            if ($this->applicationRoot===null) return false;
            [$own,$packages] = $this->composer[$this->applicationRoot] ??= self::composerNamespaces($this->applicationRoot);
            $entry = $this->packageClass($class,$own) ?? $this->packageClass($class,$packages);
            if (!$entry || !$entry[1] instanceof T\Class_ || !$entry[1]->extends) return false;
        }
        return true;
    }

    private function classOrigin(string $class): array
    {
        $unknown = ["only application classes may be called: $class",[],false];
        [$own,$packages] = $this->composer[$this->applicationRoot] ??= self::composerNamespaces($this->applicationRoot);
        $entry = $this->packageClass($class,$own);
        // An application's class is the application, whatever it does.
        if ($entry) return [null,[$class=>$entry[0]],false];
        $files = [];
        for ($name=$class,$pending=[],$first=true; $name!==null; $name=array_pop($pending),$first=false) {
            if (preg_match('/^(?:PHPUnit|Pest|Orchestra|Mockery)\\\\/',$name)) return $first ? $unknown : ["test framework class: $class",[],false];
            $entry = $this->packageClass($name,$packages);
            if (!$entry) {
                if ($first) return $unknown;
                continue;
            }
            if (isset($files[$name])) continue;
            [$files[$name],$node,$laravel] = $entry;
            if (!$laravel && $this->directEffect($node)) return ["package class with direct effects: $class",[],false];
            foreach ($node->getTraitUses() as $use) foreach ($use->traits as $trait) $pending[] = (string)$trait;
            if ($node instanceof T\Class_ && $node->extends) $pending[] = (string)$node->extends;
        }
        return [null,$files,true];
    }

    // [digest, syntax, whether it is of a Laravel package] of a class that Composer finds in one of these namespaces.
    private function packageClass(string $class, array $namespaces): ?array
    {
        $prefix = $class;
        while (($end=strrpos($prefix,'\\'))!==false) {
            $prefix = substr($prefix,0,$end);
            foreach ($namespaces[$prefix.'\\'] ?? [] as [$folder,$laravel]) {
                $path = $folder.'/'.str_replace('\\','/',substr($class,$end+1)).'.php';
                if (!is_file($path)) continue;
                // Non-Laravel packages need the whole tree for the direct effect scan.
                $key = (int)$laravel.'|'.$path;
                if (!isset($this->packageFiles[$key])) {
                    global $parser;
                    $source = $this->readSource($path,$path);
                    $nodes = [];
                    $tree = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\NameResolver))->traverse($parser->parse($source) ?? []);
                    foreach ((new PhpParser\NodeFinder)->findInstanceOf($tree,T\ClassLike::class) as $node)
                        if (isset($node->namespacedName)) $nodes[(string)$node->namespacedName] = $laravel ? self::signatures($node) : $node;
                    $this->packageFiles[$key] = [hash('sha256',$source),$nodes];
                }
                [$hash,$nodes] = $this->packageFiles[$key];
                if (isset($nodes[$class])) return [$hash,$nodes[$class],$laravel];
            }
        }
        return null;
    }

    // Composer's data are read, and none of its PHP files loaded.
    private static function composerNamespaces(string $root): array
    {
        $read = static fn(string $path): array => is_file($path) ? (json_decode((string)file_get_contents($path),true) ?: []) : [];
        $folders = static function (array $psr4, string $base, bool $laravel): array {
            $result = [];
            foreach ($psr4 as $namespace=>$paths) foreach ((array)$paths as $path) $result[$namespace][] = [rtrim($base.'/'.$path,'/'),$laravel];
            return $result;
        };
        $own = $folders($read("$root/composer.json")['autoload']['psr-4'] ?? [],$root,true);
        // Those of its modules, which a plugin such as composer-merge-plugin adds from their own composer.json.
        // Composer writes one line for each namespace.
        $map = (string)@file_get_contents("$root/vendor/composer/autoload_psr4.php");
        preg_match_all("~^\\s*'((?:[^'\\\\]|\\\\\\\\)+)' => array\\((.*)\\),$~m",$map,$lines,PREG_SET_ORDER);
        foreach ($lines as [,$namespace,$paths]) {
            $namespace = str_replace('\\\\','\\',$namespace);
            if (isset($own[$namespace]) || !preg_match_all("~\\\$baseDir \\. '/([^']+)'~",$paths,$found)) continue;
            // The tests of a module are of its autoload-dev.
            $found = array_values(array_filter($found[1],static fn($path)=>
                preg_match('~^modules/[a-z0-9_-]+/(?:src|app)/?$~iD',$path) &&
                str_starts_with((string)realpath("$root/$path"),realpath($root).'/modules/')));
            if ($found) $own += $folders([$namespace=>$found],$root,true);
        }
        $installed = $read("$root/vendor/composer/installed.json");
        $development = array_flip($installed['dev-package-names'] ?? []);
        $all = [];
        foreach ($installed['packages'] ?? [] as $package)
            if (isset($package['name'],$package['install-path']) && !isset($development[$package['name']])) $all[$package['name']] = $package;
        $laravel = [];
        do {
            $known = count($laravel);
            foreach ($all as $name=>$package) {
                if (isset($package['extra']['laravel']['providers']) || isset($package['extra']['laravel']['aliases']) ||
                    array_any(array_keys($package['require'] ?? []),static fn($required)=>
                        $required==='laravel/framework' || str_starts_with($required,'illuminate/') || isset($laravel[$required]))) $laravel[$name] = true;
            }
        } while (count($laravel)>$known);
        $safe = $laravel;
        foreach (array_keys($laravel) as $name) foreach (array_keys($all[$name]['require'] ?? []) as $required)
            if (isset($all[$required]) && strstr($required,'/',true)===strstr($name,'/',true)) $safe[$required] ??= false;
        $packages = [];
        foreach ($safe as $name=>$isLaravel) {
            foreach ($folders($all[$name]['autoload']['psr-4'] ?? [],"$root/vendor/composer/".$all[$name]['install-path'],$isLaravel) as $namespace=>$paths)
                $packages[$namespace] = [...$packages[$namespace] ?? [],...$paths];
        }
        return [$own,$packages];
    }

    // PHP gives a by-reference parameter the adapter's copy of the argument, and what the method
    // writes there would be lost.
    private function keepsArguments(Name $class, string $method, array $args, PhpParser\Node $call): void
    {
        if (!$args || !isset($this->calledNames[$name=$this->name($class)])) return;
        $class = substr($name,1);
        [$own,$packages] = $this->composer[$this->applicationRoot] ??= self::composerNamespaces($this->applicationRoot);
        for ($pending=[$class]; $pending;) {
            $entry = $this->packageClass($next=array_pop($pending),$own) ?? $this->packageClass($next,$packages);
            if (!$entry) continue;
            if ($found=$entry[1]->getMethod($method)) {
                foreach ($args as $i=>$arg) {
                    $param = $found->params[$i] ?? end($found->params) ?: null;
                    if ($arg instanceof PhpParser\Node\Arg && $arg->name) foreach ($found->params as $named)
                        if ((string)$named->var->name===(string)$arg->name) $param = $named;
                    must(!$param?->byRef,$call,"reference parameter of $class::$method");
                }
                return;
            }
            if ($entry[1] instanceof T\Class_ && $entry[1]->extends) $pending[] = (string)$entry[1]->extends;
            foreach ($entry[1]->getTraitUses() as $use) foreach ($use->traits as $trait) $pending[] = (string)$trait;
        }
    }

    // The same for a method of an object and for a callable, whose class only PHP knows. byValue() and
    // byValueCall() in the adapter fail the case.
    private function checksArguments(string $target, $x, array $outputs = []): string
    {
        $callable = $target==='asClosure($args[0])';
        if (!$this->calledNames || (!$callable && (!$x instanceof E\MethodCall || !$x->name instanceof Identifier || $target!=='$args[0]->'.$x->name ||
            // (fn() => $this->secret)->call($object) is of the test, and native-steps.php knows it by its shape.
            $x->var instanceof E\Closure || $x->var instanceof E\ArrowFunction || ($x->var instanceof E\Variable && $x->var->name==='this')))) return $target;
        $passed = [];
        // Rust gets what the call writes in $outputs.
        foreach ($x->args as $i=>$arg) if ($arg instanceof PhpParser\Node\Arg && !isset($outputs[$i])) {
            if ($arg->unpack) $passed[] = -1-$i;
            elseif ($arg->value instanceof E\Variable || $arg->value instanceof E\ArrayDimFetch || $arg->value instanceof E\PropertyFetch ||
                $arg->value instanceof E\StaticPropertyFetch) $passed[] = $arg->name ? "'".$arg->name."'" : $i;
        }
        if (!$passed) return $target;
        $list = '['.implode(',',$passed).']';
        return $callable ? "byValueCall($target,$list)" : "byValue(\$args[0],'".$x->name."',$list)->".$x->name;
    }

    // A package keeps its settings in the container and in facades: its cases boot the application.
    private function callsPackage(string $code): bool
    {
        return array_any(array_keys($this->packageNames),static fn($name)=>str_contains($code,$name.'::') || str_contains($code,'new '.$name));
    }
}
