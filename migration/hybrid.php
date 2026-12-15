<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

require_once __DIR__.'/audit.php';
require_once __DIR__.'/bridge.php';

function fragment(string $source, PhpParser\Node $node): string
{
    return substr($source, $node->getStartFilePos(), $node->getEndFilePos()-$node->getStartFilePos()+1);
}

function action(string $source, $stmt): array
{
    $original = ['php',fragment($source, $stmt)];
    if ($stmt instanceof T\Foreach_ || $stmt instanceof T\If_ || $stmt instanceof T\For_ ||
        $stmt instanceof T\While_ || $stmt instanceof T\TryCatch) {
        $children = $stmt->stmts;
        if ($stmt instanceof T\If_) {
            foreach ($stmt->elseifs as $branch) array_push($children,...$branch->stmts);
            array_push($children,...($stmt->else?->stmts ?? []));
        }
        if ($stmt instanceof T\TryCatch) {
            foreach ($stmt->catches as $branch) array_push($children,...$branch->stmts);
            array_push($children,...($stmt->finally?->stmts ?? []));
        }
        $ops = [];
        $body = $original[1];
        foreach (array_reverse($children) as $child) {
            [$op,$code] = action($source,$child);
            if ($op === 'php') continue;
            $ops[] = ltrim($op,'*');
            $body = substr_replace($body,$code,$child->getStartFilePos()-$stmt->getStartFilePos(),
                $child->getEndFilePos()-$child->getStartFilePos()+1);
        }
        return $ops ? ['*'.implode(',',$ops),$body] : $original;
    }
    $x = $stmt instanceof T\Expression ? $stmt->expr : null;
    $chain = [];
    while ($x instanceof E\MethodCall || $x instanceof E\PropertyFetch) {
        if (!$x->name instanceof Identifier) return $original;
        array_unshift($chain,$x);
        $x = $x->var;
    }
    if (!$chain || !$x || $x instanceof E\New_ || $x instanceof E\BinaryOp || $x instanceof E\Ternary || $x instanceof E\NullsafeMethodCall || $x instanceof E\NullsafePropertyFetch) return $original;
    if ($x instanceof E\Variable && $x->name === 'this' && count($chain) === 1 &&
        $chain[0] instanceof E\MethodCall && in_array((string)$chain[0]->name, ['assertStringContainsString','assertStringNotContainsString'],true)) {
        try {
            [$needle,$haystack] = argsOf($chain[0],2);
            $negate = (string)$chain[0]->name === 'assertStringNotContainsString';
            return [$negate ? '!toContain' : 'toContain', '$__rustPlan->substring('.
                fragment($source,$needle).', '.fragment($source,$haystack).', '.($negate?'true':'false').');'];
        } catch (DomainException) {
            return $original;
        }
    }
    $expect = called($x,['expect']);
    $checks = [
        'toThrow'=>1,'toBeInstanceOf'=>1,'toHaveKey'=>1,'toEqual'=>1,'toBe'=>1,'toBeNull'=>0,'toBeFalse'=>0,'toBeTrue'=>0,'toHaveCount'=>1,
        'toContain'=>1,'toStartWith'=>1,'toEndWith'=>1,'toBeEmpty'=>0,
        'toBeString'=>0,'toBeInt'=>0,'toBeBool'=>0,'toBeArray'=>0,
        'toBeGreaterThan'=>1,'toBeLessThan'=>1,'toBeGreaterThanOrEqual'=>1,'toBeLessThanOrEqual'=>1,
    ];
    $documents = ['assertFetchedOne'=>200,'assertFetchedMany'=>200,'assertFetchedManyInOrder'=>200,
        'assertCreatedWithServerId'=>201,'assertCreatedWithClientId'=>201,'assertHasError'=>0,'assertErrorStatus'=>0];
    $statuses = ['assertNoContent'=>204,'assertBadRequest'=>400,'assertConflict'=>409,'assertGone'=>410,
        'assertTooManyRequests'=>429,'assertInternalServerError'=>500,'assertOk'=>200,'assertCreated'=>201,'assertAccepted'=>202,'assertForbidden'=>403,
        'assertNotFound'=>404,'assertUnprocessable'=>422,'assertUnauthorized'=>401,'assertSuccessful'=>0];
    $expr = fragment($source,$x);
    $ops = [];
    $negative = false;
    foreach ($chain as $call) {
        $method = (string)$call->name;
        $tail = substr($source,$call->var->getEndFilePos()+1,$call->getEndFilePos()-$call->var->getEndFilePos());
        if ($expect && $call instanceof E\PropertyFetch && $method === 'not' && !$negative) {
            $negative = true;
            continue;
        }
        try {
            if ($expect && $call instanceof E\MethodCall && isset($checks[$method])) {
                if ($method === 'toThrow' && $negative) return $original;
                if ($method === 'toThrow' && count($call->args) === 2) {
                    [$type,$message] = argsOf($call,2);
                    $expr = '$__rustPlan->exception('.$expr.', '.fragment($source,$type).', '.fragment($source,$message).')';
                    array_push($ops,'toContain','toThrow');
                    continue;
                }
                $values = argsOf($call,$checks[$method]);
                $arg = $values ? ', '.fragment($source,$values[0]) : '';
                $expr = '$__rustPlan->check('.$expr.", '$method', ".($negative?'true':'false').$arg.')';
                $ops[] = ($negative ? '!' : '').$method;
                $negative = false;
                continue;
            }
            if (!$expect && $call instanceof E\MethodCall && isset($documents[$method])) {
                $values = argsOf($call,count($call->args));
                $args = implode(', ',array_map(static fn($v)=>fragment($source,$v),$values));
                $expr = '$__rustPlan->document('.$expr.", '$method', ".$documents[$method].", [".$args."])";
                $ops[] = 'eq';
                continue;
            }
            if (!$expect && $call instanceof E\MethodCall && $method === 'assertJsonPath') {
                [$path,$wanted] = argsOf($call,2);
                $expr = '$__rustPlan->jsonPath('.$expr.', '.fragment($source,$path).', '.fragment($source,$wanted).')';
                $ops[] = 'eq';
                continue;
            }
            if (!$expect && $call instanceof E\MethodCall && ($method === 'assertStatus' || isset($statuses[$method]))) {
                $args = argsOf($call,$method === 'assertStatus' ? 1 : 0);
                if ($args && !$args[0] instanceof S\Int_) return $original;
                $status = $args ? $args[0]->value : $statuses[$method];
                $expr = '$__rustPlan->http('.$expr.", '$method', $status)";
                $ops[] = $method === 'assertSuccessful' ? 'success' : 'eq';
                continue;
            }
        } catch (DomainException) {
            return $original;
        }

        if ($expect && ($method !== 'and' || !$call instanceof E\MethodCall || $negative)) {
            if ($negative) $expr .= '->not';
            $negative = false;
            $expect = false;
        }
        if ($call instanceof E\MethodCall && $method === 'and' && called($x,['expect'])) $expect = true;
        $expr .= $tail;
    }
    if (!$ops || $negative) return $original;
    return [implode(',',$ops),$expr.';'];
}
function hybridFile(string $source, array &$plans, array &$stats): string
{
    global $parser;
    $tree = $parser->parse($source) ?? [];
    $inventory = new PestInventory;
    (new PhpParser\NodeTraverser($inventory))->traverse($tree);
    $stats['declared'] += count($inventory->declarations);
    $finder = new PhpParser\NodeFinder;
    if (str_contains($source,'__rustPlan') || preg_match('/use\s+function\b[^;]*\b(expect|test|it)\b/i',$source)) return $source;
    $changes = [];
    $end = -1;
    foreach ($finder->findInstanceOf($tree,E\FuncCall::class) as $test) {
        if (!called($test,['it','test']) || $test->getStartFilePos() <= $end) continue;
        $closure = $test->args[1]->value ?? null;
        if (!$closure instanceof E\Closure || !$closure->stmts || $closure->byRef) continue;
        $stmts = $closure->stmts;
        $start = $stmts[0]->getStartFilePos();
        $last = end($stmts)->getEndFilePos();
        if ($start < 0 || $last < $start) continue;
        // A surrounding switch/foreach may affect jumps, scope reflection or generators.
        $unsafe = $finder->findFirst($stmts, static fn($n) =>
            $n instanceof T\Goto_ || $n instanceof T\Label || $n instanceof E\Yield_ ||
            $n instanceof E\YieldFrom || $n instanceof S\MagicConst\Line ||
            ($n instanceof E\Variable && !is_string($n->name)) ||
            called($n,['get_defined_vars','extract','compact']) || (called($n,['test','it']) && $n->args));
        if ($unsafe) continue;
        $steps = [];
        $actions = '';
        foreach ($stmts as $i=>$stmt) {
            [$op,$body] = action($source,$stmt);
            $steps[] = $op;
            $actions .= "case $i: {\n".$body."\n} break;\n";
        }
        $index = count($plans);
        $plans[] = implode(' ',$steps);
        $rust = array_sum(array_map(static fn($op) => $op === 'php' ? 0 : 1+substr_count($op,','), $steps));
        if (!$rust) {
            array_pop($plans);
            continue;
        }

        $stats['rust_checks'] += $rust;
        $stats['with_rust_check']++;
        $code = 'foreach (\\LaravelTestingMigration\\Bridge::steps('.$index.', '.count($steps).') as $__rustPlan) { switch ($__rustPlan->step) { '.
            $actions.' } } unset($__rustPlan);';
        $changes[] = [$start,$last-$start+1,$code];
        $end = $last;
    }
    foreach (array_reverse($changes) as [$start,$length,$code]) $source = substr_replace($source,$code,$start,$length);
    return $source;
}

if (realpath($argv[0]) === __FILE__) {
    if ($argc !== 3 || !is_dir($argv[1]) || file_exists($argv[2])) throw new RuntimeException('hybrid.php TEST_ROOT NEW_DIRECTORY');
    $root = realpath($argv[1]);
    $dest = $argv[2];
    if (!mkdir($dest,0700)) throw new RuntimeException('New output directory required');
    if (str_starts_with(realpath($dest).'/', $root.'/')) throw new RuntimeException('Use an output directory outside tests');
    $plans = $files = [];
    $stats = ['declared'=>0,'with_rust_check'=>0,'rust_checks'=>0];
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root,FilesystemIterator::SKIP_DOTS)) as $p) {
        if ($p->isFile() && !$p->isLink() && str_ends_with($p->getFilename(),'Test.php')) $files[] = $p->getPathname();
    }
    sort($files);
    if (!$files) throw new RuntimeException('No test files found');
    foreach ($files as $file) {
        $path = $dest.'/tests/'.substr($file,strlen($root)+1);
        if (!is_dir(dirname($path))) mkdir(dirname($path),0700,true);
        $original = file_get_contents($file);
        $offset = count($plans);
        $previous = $stats;
        $output = hybridFile($original,$plans,$stats);
        try {
            $parser->parse($output);
        } catch (PhpParser\Error) {
            $output = $original;
            array_splice($plans,$offset);
            $previous['declared'] = $stats['declared'];
            $stats = $previous;
        }
        saveNew($path,$output);
    }
    saveNew($dest.'/plans.txt',implode("\n",$plans)."\n");
    foreach (['steps.rs','bridge.php'] as $name) saveNew($dest.'/'.$name,file_get_contents(__DIR__.'/'.$name));
    saveNew($dest.'/stats.json',json_encode($stats,JSON_THROW_ON_ERROR)."\n");
    echo json_encode($stats)."\n";
}
