<?php
declare(strict_types=1);
// Only parse source. Never load a tested file or execute its closures.
use PhpParser\Node;
use PhpParser\Node\{Expr as E, Scalar as S, Name, Identifier};
use PhpParser\NodeVisitorAbstract;

require_once __DIR__.'/groups.php';
require (getenv('LARAVEL_TEST_PARSER_AUTOLOAD') ?: __DIR__.'/../tenancy/vendor/autoload.php');
$parser=(new PhpParser\ParserFactory)->createForNewestSupportedVersion();
$pp=new PhpParser\PrettyPrinter\Standard;
function fingerprint($e){global $pp;return hash('sha256',$pp->prettyPrintExpr($e));}
function must($condition,$node,$message){
    if (!$condition) throw new DomainException("line ".$node->getStartLine()." ".$message);
}
function called($e,$names){
    return $e instanceof E\FuncCall && $e->name instanceof Name && $e->name->isUnqualified() && in_array((string)$e->name,$names,true);
}
// expects('posts') of laravel-json-api names the type of the answer. It is not an expectation of a mock.
function expectsJsonApi($e): bool {
    if ((string)$e->name!=='expects') return false;
    for ($from=$e->var; $from instanceof E\MethodCall; $from=$from->var)
        if ($from->name instanceof PhpParser\Node\Identifier && (string)$from->name==='jsonApi') return true;
    return false;
}
function argsOf($expr,$n){
    must(count($expr->args)===$n,$expr,"argument count");
    $args=[];
    foreach($expr->args as $arg){
        must($arg instanceof PhpParser\Node\Arg && !$arg->name && !$arg->unpack && !$arg->byRef,$arg,"argument modifier");
        $args[]=$arg->value;
    }
    return $args;
}
function lit($s){
    must($s instanceof S\String_ && !preg_match('/[\\x00-\\x1f]/',$s->value) && preg_match('//u',$s->value),$s,"expected literal");
    return $s->value;
}
function quoteRs($s){
    $quoted = json_encode($s,JSON_THROW_ON_ERROR|JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES|JSON_UNESCAPED_LINE_TERMINATORS);
    // Rust writes the control characters in another way than JSON.
    $quoted = preg_replace_callback('/\\\\(?:u([0-9a-f]{4})|[bf]|.)/',static fn($m) => match (true) {
        isset($m[1]) => '\\u{'.ltrim(substr($m[1],0,3),'0').$m[1][3].'}', $m[0]==='\\b' => '\\u{8}', $m[0]==='\\f' => '\\u{c}', default => $m[0],
    },$quoted);
    // Keep directional formatting characters in the input, never in Rust source.
    return preg_replace_callback('/[\x{202A}-\x{202E}\x{2066}-\x{2069}]/u',
        static fn($m) => '\\u{'.substr(json_encode($m[0]),3,4).'}',$quoted);
}
function saveNew(string $path, string $contents): void
{
    $stream = fopen($path, 'xb');
    if (!$stream) throw new RuntimeException("Cannot create $path");
    try {
        if (fwrite($stream, $contents) !== strlen($contents)) throw new RuntimeException("Cannot write $path");
    } finally {
        fclose($stream);
    }
}

// Writes where its file is in the place of __DIR__ and __FILE__, for code that is copied to another one.
final class SourcePlace extends NodeVisitorAbstract
{
    public function __construct(private string $file, private bool $classes) {}

    public function enterNode(Node $node)
    {
        if (!$this->classes && $node instanceof Node\Stmt\ClassLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
        if ($node instanceof S\MagicConst\Dir) return new S\String_(dirname($this->file),['sourceDirectory'=>true]+$node->getAttributes());
        if ($node instanceof S\MagicConst\File) return new S\String_($this->file,$node->getAttributes());
        return null;
    }
}

// Collect syntax only. Never include a test file or resolve a dataset.
final class PestInventory extends NodeVisitorAbstract
{
    public array $declarations = [];
    public array $calls = [];
    public array $browser = [];
    public array $modifiers = [];
    public int $dynamic = 0;

    private function add(string $kind, Node $node): void
    {
        $this->declarations[] = ['kind' => $kind, 'line' => $node->getStartLine()];
    }

    private function phpUnitMethod(Node\Stmt\ClassMethod $node): bool
    {
        if (!$node->isPublic() || $node->isAbstract()) return false;
        if (str_starts_with((string) $node->name, 'test')) return true;
        if (preg_match('/@test\b/', $node->getDocComment()?->getText() ?? '')) return true;
        foreach ($node->attrGroups as $group) {
            foreach ($group->attrs as $attr) {
                if ($attr->name->getLast() === 'Test') return true;
            }
        }
        return false;
    }

    public function enterNode(Node $node): void
    {
        if ($node instanceof Node\Stmt\ClassMethod && $this->phpUnitMethod($node)) {
            $this->add('phpunit', $node);
        }
        if (!$node instanceof E\CallLike || $node instanceof E\New_ || $node->isFirstClassCallable()) return;
        if ($node instanceof E\FuncCall && $node->name instanceof Name) {
            $key = $node->name->toString();
            if (($node->args || $key === 'arch') && in_array($key, ['it','test','arch','todo'], true)) {
                $this->add($key, $node);
                if (in_array($key,['test','it'],true) && ($details = browserDependencies($node))!==null) {
                    $this->browser[] = $details;
                }
            }
        } elseif ($node instanceof E\StaticCall && $node->class instanceof Name && $node->name instanceof Identifier) {
            $key = $node->class->getLast().'::'.$node->name;
        } elseif (($node instanceof E\MethodCall || $node instanceof E\NullsafeMethodCall)
            && $node->name instanceof Identifier) {
            $key = '->'.$node->name;
            $base = $node->var;
            while ($base instanceof E\MethodCall) $base = $base->var;
            if (called($base, ['test','it','arch','describe','todo'])
                && ($base->args || (string) $base->name === 'arch')) {
                $this->modifiers[$key] = ($this->modifiers[$key] ?? 0) + 1;
            }
        } else {
            $this->dynamic++;
            return;
        }
        $this->calls[$key] = ($this->calls[$key] ?? 0) + 1;
    }
}

// Surface the whole scenario even when translation stops at the first fixture.
// Only record method and type names. Do not copy form data or URLs into audit output.
function browserDependencies(E\FuncCall $test): ?array
{
    $body = $test->args[1]->value ?? null;
    if (!$body instanceof E\Closure && !$body instanceof E\ArrowFunction) return null;
    $finder = new PhpParser\NodeFinder();
    $nodes = $finder->find($body,static fn($node)=>$node instanceof E);
    $visits = $helpers = $objects = $actions = $pages = [];
    foreach ($nodes as $node) {
        if (called($node,['visit'])) {
            $arg = $node->args[0]->value ?? null;
            $visits[] = ['line'=>$node->getStartLine(),'literal'=>$arg instanceof Node\Scalar\String_];
        }
        if ($node instanceof E\Assign && $node->var instanceof E\Variable && is_string($node->var->name)) {
            $base = $node->expr;
            while ($base instanceof E\MethodCall) $base = $base->var;
            $pages[$node->var->name] = called($base,['visit']);
        }
        if ($node instanceof E\New_ && $node->class instanceof Name) $objects[] = $node->class->toString();
        if (!$node instanceof E\MethodCall || !$node->name instanceof Identifier) continue;
        $receiver = $node->var;
        if ($receiver instanceof E\Variable && $receiver->name==='this') $helpers[] = (string)$node->name;
        while ($receiver instanceof E\MethodCall) $receiver = $receiver->var;
        if (called($receiver,['visit']) || ($receiver instanceof E\Variable && is_string($receiver->name)
            && ($pages[$receiver->name] ?? false))) $actions[] = (string)$node->name;
    }
    if (!$visits) return null;
    return ['line'=>$test->getStartLine(),'visits'=>$visits,'context_methods'=>array_values(array_unique($helpers)),
        'constructed_types'=>array_values(array_unique($objects)),'page_methods'=>array_values(array_unique($actions))];
}
