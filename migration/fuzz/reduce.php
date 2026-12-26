<?php
declare(strict_types=1);

// Leaves the least of a program that still differs in the same way. Each round tries many smaller ones at once.
// php reduce.php PROJECT FILE CASE...
// The project's test files are replaced. CASE is the name of the test, without its data set.

use PhpParser\{Node, NodeFinder, NodeTraverser, NodeVisitorAbstract};
use PhpParser\Node\{Expr, Stmt, Scalar};

require_once __DIR__.'/compare.php';
[,$project,$file] = $argv;
$project = realpath($project);
require $project.'/app/vendor/autoload.php';

final class Reducer
{
    private PhpParser\Parser $parser;
    private PhpParser\PrettyPrinter\Standard $printer;
    private array $shared = [];

    public function __construct(private string $project, string $source)
    {
        $this->parser = (new PhpParser\ParserFactory)->createForNewestSupportedVersion();
        $this->printer = new PhpParser\PrettyPrinter\Standard;
        $this->tree = $this->parser->parse($source);
        foreach ($this->tree as $stmt) if (!$stmt instanceof Stmt\Expression) $this->shared[] = $stmt;
    }
    private array $tree;

    private function copy(Node $node): Node { return unserialize(serialize($node)); }

    public function find(string $case): ?Node
    {
        foreach ($this->tree as $stmt) {
            $call = (new NodeFinder)->findFirst([$stmt],static fn($n)=>$n instanceof Expr\FuncCall && ($n->args[0]->value ?? null) instanceof Scalar\String_ && $n->args[0]->value->value===$case);
            if ($call) return $stmt;
        }
        return null;
    }

    /** @return list<Node> smaller versions */
    public function smaller(Node $test): array
    {
        $found = [];
        $count = $this->visit($this->copy($test),null,0);
        for ($i=0;$i<$count;++$i) for ($how=0;$how<4;++$how) {
            $copy = $this->copy($test);
            if ($this->visit($copy,$i,$how)===-1) $found[$this->printer->prettyPrint([$copy])] = $copy;
        }
        // Halves and quarters of each long list of statements, first.
        $lists = count((new NodeFinder)->find([$test],static fn($n)=>isset($n->stmts) && count($n->stmts)>3));
        for ($list=0;$list<$lists;++$list) for ($part=0;$part<6;++$part) {
            $copy = $this->copy($test);
            $node = (new NodeFinder)->find([$copy],static fn($n)=>isset($n->stmts) && count($n->stmts)>3)[$list];
            $size = (int)ceil(count($node->stmts)/($part<2 ? 2 : 4));
            if ($node instanceof Stmt\While_) continue;
            array_splice($node->stmts,($part<2 ? $part : $part-2)*$size,$size);
            $found[$this->printer->prettyPrint([$copy])] = $copy;
        }
        unset($found[$this->printer->prettyPrint([$test])]);
        uksort($found,static fn($a,$b)=>strlen($a) <=> strlen($b));
        return $found;
    }

    /** Counts the places where something can go or, at $at, changes it in its way $how and gives -1. */
    private function visit(Node $test, ?int $at, int $how): int
    {
        $visitor = new class($at,$how) extends NodeVisitorAbstract {
            public int $count = 0;
            public bool $done = false;
            public function __construct(private ?int $at, private int $how) {}
            public function enterNode(Node $node)
            {
                foreach (['stmts','items','cases','arms','elseifs','catches'] as $list) {
                    if (!isset($node->$list) || !is_array($node->$list)) continue;
                    foreach ($node->$list as $i=>$item) if ($this->count++===$this->at) {
                        // The loop would not end.
                        if ($node instanceof Stmt\While_ && $item instanceof Stmt\Expression && $item->expr instanceof Expr\PostInc) return self::STOP_TRAVERSAL;
                        if ($this->how===0) { array_splice($node->$list,$i,1); $this->done = true; }
                        if ($this->how===1 && $list==='stmts' && isset($item->stmts)) { array_splice($node->$list,$i,1,$item->stmts); $this->done = true; }
                        if ($this->how===2 && $list==='stmts' && $item instanceof Stmt\If_ && $item->else) { array_splice($node->$list,$i,1,$item->else->stmts); $this->done = true; }
                        if ($this->how===3 && $list==='stmts' && $item instanceof Stmt\If_ && $item->else) { $item->else = null; $this->done = true; }
                        return self::STOP_TRAVERSAL;
                    }
                }
                foreach (['expr','cond','left','right','value','if','else','dim','finally'] as $name) {
                    $child = $node->$name ?? null;
                    if ($name==='cond' && ($node instanceof Stmt\While_ || $node instanceof Stmt\Do_)) continue;
                    if ($child instanceof Stmt\Finally_ && $this->count++===$this->at) { if ($this->how===0) { $node->finally = null; $this->done = true; } return self::STOP_TRAVERSAL; }
                    if (!$child instanceof Expr || $child instanceof Scalar\Int_ || ($child instanceof Expr\Array_ && !$child->items) || $child instanceof Expr\Closure || $child instanceof Expr\Match_ && $node instanceof Stmt\Expression) continue;
                    if ($this->count++!==$this->at) continue;
                    $inner = array_values(array_filter(array_map(static fn($n)=>$child->$n,$child->getSubNodeNames()),static fn($n)=>$n instanceof Expr));
                    $new = [new Scalar\Int_(1),new Expr\Array_([],['kind'=>Expr\Array_::KIND_SHORT]),...$inner][$this->how] ?? null;
                    if ($new && !$node instanceof Stmt\Expression) { $node->$name = $new; $this->done = true; }
                    return self::STOP_TRAVERSAL;
                }
                return null;
            }
        };
        (new NodeTraverser($visitor))->traverse([$test]);
        return $at!==null && $visitor->done ? -1 : $visitor->count;
    }

    private static function called(Node $test): ?Expr\FuncCall
    {
        return (new NodeFinder)->findFirst([$test],static fn($n)=>$n instanceof Expr\FuncCall && ($n->args[0]->value ?? null) instanceof Scalar\String_ &&
            $n->name instanceof Node\Name && in_array((string)$n->name,['test','it'],true));
    }

    /** Those that PHP compiles. @param list<array{0:string,1:Node}> $tests */
    public function valid(array $tests): array
    {
        $directory = sys_get_temp_dir().'/fuzz-reduce-'.getmypid();
        mkdir($directory);
        $tests = array_values(array_filter($tests,fn($test)=>self::called($test[1])!==null));
        foreach ($tests as $i=>[,$test]) file_put_contents("$directory/$i.php","<?php\n".$this->printer->prettyPrint([$test]));
        $said = step($directory,[PHP_BINARY,'-d','display_errors=0','-l',...array_map(static fn($i)=>"$i.php",array_keys($tests))]);
        foreach (array_keys($tests) as $i) {
            if (!str_contains($said,"No syntax errors detected in $i.php\n")) unset($tests[$i]);
            unlink("$directory/$i.php");
        }
        rmdir($directory);
        return array_values($tests);
    }

    /** @param list<Node> $tests @return array<int,array> the difference of each one that has it */
    public function run(array $tests): array
    {
        $code = "<?php\n\n".$this->printer->prettyPrint($this->shared)."\n";
        foreach ($tests as $i=>$test) {
            $copy = $this->copy($test);
            self::called($copy)->args[0]->value = new Scalar\String_("r$i");
            // One line each, so the place of an assertion is that of its test.
            $code .= "\n".$this->printer->prettyPrint([$copy])."\n";
        }
        foreach (glob("$this->project/app/tests/Feature/*") as $old) unlink($old);
        file_put_contents("$this->project/app/tests/Feature/ReducedTest.php",$code);
        $found = [];
        foreach (compareProject($this->project)['differences'] as $row)
            if (preg_match('~: r(\d+)\b~',$row['case'],$m)) $found[(int)$m[1]] ??= $row;
        return $found;
    }

    public function print(Node $test): string { return $this->printer->prettyPrint([$test]); }
}

$sameKind = static fn(array $a,array $b): bool => $a['kind']===$b['kind'] &&
    ($a['kind']==='does not compile' || strtok($a['rust']['message'],' ')===strtok($b['rust']['message'],' ')) && ($a['kind']!=='does not compile' ||
    preg_replace('~`[^`]*`~','',$a['rust']['message'])===preg_replace('~`[^`]*`~','',$b['rust']['message'])) &&
    str_contains($a['rust']['message'],'PHP process')===str_contains($b['rust']['message'],'PHP process');
$reducer = new Reducer($project,file_get_contents($file));
$open = [];
foreach (array_slice($argv,3) as $case) if ($test=$reducer->find($case)) $open[$case] = $test;
$first = $reducer->run(array_values($open));
$kinds = [];
foreach (array_keys($open) as $i=>$case) {
    if (isset($first[$i])) $kinds[$case] = $first[$i];
    else { echo "$case: no difference\n"; unset($open[$case]); }
}
$limit = (int)(getenv('FUZZ_ROUND') ?: 90);
$final = [];
while ($open) {
    $batch = [];
    foreach ($open as $case=>$test) {
        $all = array_values($reducer->smaller($test));
        // The smallest ones, and some of all sizes.
        $share = max(12,min(intdiv($limit,count($open)),intdiv(60_000,count($open)*strlen($reducer->print($test)))));
        $step = max(1,intdiv(2*count($all),$share));
        foreach ($all as $n=>$node) if ($n<$share/2 || $n%$step===0) $batch[] = [$case,$node];
        if ($step>1) $skipped[$case] = true; else unset($skipped[$case]);
    }
    $batch = $reducer->valid($batch);
    $rows = $reducer->run(array_column($batch,1));
    $better = [];
    foreach ($rows as $i=>$row) {
        [$case,$node] = $batch[$i] ?? [null,null];
        if ($case===null || isset($better[$case]) || !$sameKind($row,$kinds[$case])) continue;
        $better[$case] = [$node,$row];
    }
    ksort($better);
    foreach ($open as $case=>$test) {
        if (isset($better[$case])) { [$open[$case],$kinds[$case]] = $better[$case]; continue; }
        $final[$case] = $test;
        unset($open[$case]);
        echo "== $case: {$kinds[$case]['kind']}\n   Pest: ",substr(strtr($kinds[$case]['pest']['message'],"\n",' '),0,160),"\n   Rust: ",substr($kinds[$case]['rust']['message'],0,240),"\n",$reducer->print($test),"\n";
    }
}
