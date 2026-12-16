<?php
declare(strict_types=1);

use PhpParser\Node;
use PhpParser\Node\Expr;
use PhpParser\Node\Identifier;
use PhpParser\Node\Name;
use PhpParser\Node\Stmt;
use PhpParser\NodeTraverser;
use PhpParser\NodeVisitorAbstract;

require_once __DIR__.'/migrate.php';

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

    private function phpUnitMethod(Stmt\ClassMethod $node): bool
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
        if ($node instanceof Stmt\ClassMethod && $this->phpUnitMethod($node)) {
            $this->add('phpunit', $node);
        }
        if (!$node instanceof Expr\CallLike || $node instanceof Expr\New_ || $node->isFirstClassCallable()) return;
        if ($node instanceof Expr\FuncCall && $node->name instanceof Name) {
            $key = $node->name->toString();
            if (($node->args || $key === 'arch') && in_array($key, ['it','test','arch','todo'], true)) {
                $this->add($key, $node);
                if (in_array($key,['test','it'],true) && ($details = browserDependencies($node))!==null) {
                    $this->browser[] = $details;
                }
            }
        } elseif ($node instanceof Expr\StaticCall && $node->class instanceof Name && $node->name instanceof Identifier) {
            $key = $node->class->getLast().'::'.$node->name;
        } elseif (($node instanceof Expr\MethodCall || $node instanceof Expr\NullsafeMethodCall)
            && $node->name instanceof Identifier) {
            $key = '->'.$node->name;
            $base = $node->var;
            while ($base instanceof Expr\MethodCall) $base = $base->var;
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
function browserDependencies(Expr\FuncCall $test): ?array
{
    $body = $test->args[1]->value ?? null;
    if (!$body instanceof Expr\Closure && !$body instanceof Expr\ArrowFunction) return null;
    $finder = new PhpParser\NodeFinder();
    $nodes = $finder->find($body,static fn($node)=>$node instanceof Expr);
    $visits = $helpers = $objects = $actions = $pages = [];
    foreach ($nodes as $node) {
        if (called($node,['visit'])) {
            $arg = $node->args[0]->value ?? null;
            $visits[] = ['line'=>$node->getStartLine(),'literal'=>$arg instanceof Node\Scalar\String_];
        }
        if ($node instanceof Expr\Assign && $node->var instanceof Expr\Variable && is_string($node->var->name)) {
            $base = $node->expr;
            while ($base instanceof Expr\MethodCall) $base = $base->var;
            $pages[$node->var->name] = called($base,['visit']);
        }
        if ($node instanceof Expr\New_ && $node->class instanceof Name) $objects[] = $node->class->toString();
        if (!$node instanceof Expr\MethodCall || !$node->name instanceof Identifier) continue;
        $receiver = $node->var;
        if ($receiver instanceof Expr\Variable && $receiver->name==='this') $helpers[] = (string)$node->name;
        while ($receiver instanceof Expr\MethodCall) $receiver = $receiver->var;
        if (called($receiver,['visit']) || ($receiver instanceof Expr\Variable && is_string($receiver->name)
            && ($pages[$receiver->name] ?? false))) $actions[] = (string)$node->name;
    }
    if (!$visits) return null;
    return ['line'=>$test->getStartLine(),'visits'=>$visits,'context_methods'=>array_values(array_unique($helpers)),
        'constructed_types'=>array_values(array_unique($objects)),'page_methods'=>array_values(array_unique($actions))];
}

function auditPest(string $source): array
{
    global $parser;
    $inventory = new PestInventory();
    $result = ['status'=>'review','sha256'=>hash('sha256',$source),'generated'=>0,'reasons'=>[]];
    try {
        $tree = $parser->parse($source) ?? [];
        (new NodeTraverser($inventory))->traverse($tree);
        $result['top_level'] = [];
        foreach ($tree as $statement) {
            $kind = $statement->getType();
            if ($statement instanceof Stmt\Expression) {
                $base = $statement->expr;
                while ($base instanceof Expr\MethodCall) $base = $base->var;
                $kind = $base instanceof Expr\FuncCall && $base->name instanceof Name
                    ? $base->name->toString().'()' : $base->getType();
            }
            $result['top_level'][$kind] = ($result['top_level'][$kind] ?? 0) + 1;
        }
        [$report] = translatePest($source, $tree);
        $expanded = [];
        $result['generated_rows'] = 0;
        foreach ($report['cases'] as $case) {
            if ($case['status'] === 'generated') {
                $result['generated_rows']++;
                if (isset($case['declaration'])) {
                    if (isset($expanded[$case['declaration']])) continue;
                    $expanded[$case['declaration']] = true;
                }
                $result['generated']++;
            } else {
                $reason = preg_replace('/^line [0-9]+ /', '', $case['reason']);
                $result['reasons'][$reason] = ($result['reasons'][$reason] ?? 0) + 1;
            }
        }
        if ($result['generated'] > 0) {
            $result['status'] = !$report['review'] && $result['generated'] === count($inventory->declarations)
                ? 'candidate' : 'partial';
        }
    } catch (PhpParser\Error $error) {
        $result['status'] = 'parse_error';
        $result['line'] = $error->getStartLine();
    } catch (Throwable $error) {
        $result['status'] = 'analysis_error';
        $result['error'] = get_class($error);
    }
    ksort($inventory->calls);
    ksort($inventory->modifiers);
    return $result + get_object_vars($inventory);
}

function auditTree(string $directory): array
{
    $root = realpath($directory);
    if (!$root || !is_dir($root)) throw new InvalidArgumentException('Invalid test directory');
    $files = [];
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root, FilesystemIterator::SKIP_DOTS)) as $path) {
        if ($path->isLink() || !$path->isFile() || !str_ends_with($path->getFilename(),'Test.php')) continue;
        $relative = substr($path->getPathname(), strlen($root)+1);
        $source = file_get_contents($path->getPathname());
        $files[$relative] = $source === false ? ['status'=>'read_error'] : auditPest($source);
    }
    if (!$files) throw new RuntimeException('No *Test.php files');
    ksort($files);
    $counts = array_count_values(array_column($files,'status'));
    $declared = $generated = 0;
    $frequency = [];
    foreach ($files as $file) {
        $declared += count($file['declarations'] ?? []);
        $generated += $file['generated'] ?? 0;
        foreach ($file['calls'] ?? [] as $call => $count) {
            $frequency[$call] = ($frequency[$call] ?? 0) + 1;
        }
    }
    arsort($frequency);
    return ['version'=>1,'total'=>count($files),'statuses'=>$counts,'declarations'=>$declared,
        'generated'=>$generated,'files_per_call'=>$frequency,'files'=>$files];
}

if (realpath($argv[0]) === __FILE__) {
    if ($argc !== 3) {
        fwrite(STDERR,"Usage: audit TEST_DIRECTORY NEW_REPORT.json\n");
        exit(1);
    }
    $report = auditTree($argv[1]);
    saveNew($argv[2], json_encode($report, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES)."\n");
    echo json_encode(array_diff_key($report, array_flip(['files','files_per_call'])))."\n";
    exit(array_intersect(['analysis_error','read_error','parse_error'],array_keys($report['statuses'])) ? 2 : 0);
}
