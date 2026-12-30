<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, Expr as E, Identifier, Name, Scalar as S, Stmt as T};
use PhpParser\{NodeFinder, NodeTraverser, NodeVisitor\NameResolver};

// What the project's own classes need of LARAVEL_TEST_BROWSER_HELPERS when PHP runs them, as in Pest: the functions
// and constants of those files, and the hooks that they give to a folder, uses()->beforeEach(...)->in('Browser').
// Nothing else of those files runs. A case loads this after its bootstrap, which may declare the same functions.
final class ProjectFunctions
{
    /** @var array<string,string> PHP files of a case, by name */
    public array $files = [];
    /** @var list<array{string,list<?string>}> the folder of the file and what in() says, for each group of hooks */
    private array $hooks = [];
    /** @var array<int,list<array{string,E\Closure|E\ArrowFunction}>> their code, which a test without PHP has inside */
    public array $hookCode = [];
    private static array $known = [];

    public static function given(): self
    {
        $paths = browserHelperPaths();
        $key = implode(' ',array_map(static fn($path)=>$path.hash_file('sha256',$path),$paths));
        return self::$known[$key] ??= new self($paths);
    }

    private function __construct(array $paths)
    {
        global $parser;
        $printer = new PhpParser\PrettyPrinter\Standard;
        $code = [];
        foreach ($paths as $path) {
            $tree = (new NodeTraverser(new NameResolver))->traverse($parser->parse((string)file_get_contents($path)) ?? []);
            foreach ((new NodeFinder)->find($tree,static fn($n)=>$n->getComments()!==[]) as $node) $node->setAttribute('comments',[]);
            $strict = false;
            foreach ($tree as $node) if ($node instanceof T\Declare_) foreach ($node->declares as $one)
                if ((string)$one->key==='strict_types' && $one->value instanceof S\Int_) $strict = $one->value->value===1;
            $written = static fn(string $php): string => PestRustUnit\RustData::inside($php,$strict,false);
            $name = $strict ? 'functions-strict.php' : 'functions.php';
            foreach ($tree as $node) {
                [$space,$stmts] = $node instanceof T\Namespace_ ? [(string)$node->name,$node->stmts] : ['',[$node]];
                $out = '';
                foreach ($stmts as $stmt) {
                    // if (! function_exists('money')) { function money(...) }, with one function or more.
                    $guarded = $stmt instanceof T\If_ && str_contains($printer->prettyPrintExpr($stmt->cond),'function_exists(');
                    foreach ($guarded ? $stmt->stmts : [$stmt] as $one) {
                        if ($one instanceof T\Const_) foreach ($one->consts as $const) {
                            $full = var_export(ltrim("$space\\$const->name",'\\'),true);
                            $out .= "defined($full) || define($full,".$printer->prettyPrintExpr($const->value).");\n";
                        }
                        elseif ($one instanceof T\Function_) {
                            if (self::placed($one->stmts)) $one->stmts = self::refuses("$one->name()");
                            $full = var_export(ltrim("$space\\$one->name",'\\'),true);
                            $out .= "if (!\\function_exists($full)) {\n".$written($printer->prettyPrint([$one]))."\n}\n";
                        }
                        elseif ($one instanceof T\Expression && ($hooks = $this->folderHooks($one->expr,$path))) {
                            $list = [];
                            $this->hookCode[array_key_last($this->hooks)] = $hooks;
                            foreach ($hooks as [$when,$hook]) {
                                if (self::placed([$hook]) || $hook instanceof E\Closure && $hook->uses)
                                    $hook = new E\Closure(['stmts'=>self::refuses("a hook of a folder that has $when()",$hook)]);
                                $list[] = "['$when',".$written($printer->prettyPrintExpr($hook)).']';
                            }
                            $out .= '\PestRustUnit\Registry::$folderHooks['.array_key_last($this->hooks).'] = ['.implode(",\n",$list)."];\n";
                        }
                    }
                }
                if ($out!=='') $code[$name][] = 'namespace'.($space==='' ? '' : " $space")." {\n$out}\n";
            }
        }
        foreach ($code as $name=>$parts) $this->files[$name] = "<?php\ndeclare(strict_types=".(int)($name==='functions-strict.php').");\n".implode('',$parts);
    }

    // The case has a copy of the code in a directory of its own.
    private static function placed(array $stmts): bool
    {
        return (new NodeFinder)->findFirst($stmts,static fn($n)=>$n instanceof S\MagicConst\Dir || $n instanceof S\MagicConst\File)!==null;
    }

    private static function refuses(string $what, ?E $hook = null): array
    {
        global $parser;
        $why = $hook instanceof E\Closure && $hook->uses ? 'uses a variable of its file' : 'reads where its file is';
        return $parser->parse('<?php throw new \LogicException('.var_export("$what $why, which a case in Rust does not have",true).');');
    }

    // uses(A::class)->beforeEach(function () {...})->afterEach(...)->in('Browser'), in the order of the file.
    private function folderHooks(E $x, string $path): array
    {
        $hooks = $targets = [];
        for (; $x instanceof E\MethodCall && $x->name instanceof Identifier; $x = $x->var) {
            $hook = ($x->args[0] ?? null) instanceof Arg ? $x->args[0]->value : null;
            if (in_array((string)$x->name,['beforeEach','afterEach'],true) && ($hook instanceof E\Closure || $hook instanceof E\ArrowFunction)) array_unshift($hooks,[(string)$x->name,$hook]);
            if ((string)$x->name==='in') foreach ($x->args as $arg) $targets[] = $arg instanceof Arg ? PestCompiler::literalPath($arg->value,dirname(realpath($path) ?: $path)) : null;
        }
        if (!$hooks || !$targets || !$x instanceof E\FuncCall || !$x->name instanceof Name || !in_array((string)$x->name,['uses','pest'],true)) return [];
        $this->hooks[] = [dirname(realpath($path) ?: $path),$targets];
        return $hooks;
    }

    /** The hooks of the folders that a test file is in, by their number. */
    public function hooksOf(?string $file): array
    {
        $file = $file===null ? false : realpath($file);
        return $file===false ? [] : array_keys(array_filter($this->hooks,static fn($hook)=>PestCompiler::isOf($file,...$hook)));
    }
}
