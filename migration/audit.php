<?php
declare(strict_types=1);

use PhpParser\Node\Expr;
use PhpParser\Node\Name;
use PhpParser\Node\Stmt;
use PhpParser\NodeTraverser;

require_once __DIR__.'/migrate.php';

function auditPest(string $source, ?array $pageInputs=null, bool $preserveInactive=false): array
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
        [$report] = translatePest($source, $tree, $pageInputs,$preserveInactive);
        $inactive=count($report['inactive'] ?? []);
        if ($inactive) $result['inactive']=$inactive;
        $result['generated_rows'] = count($report['cases']) - $report['review'];
        $result['generated'] = $report['generated_declarations'] ?? 0;
        foreach ($report['cases'] as $case) {
            if ($case['status'] !== 'generated') {
                $reason = preg_replace('/^line [0-9]+ /', '', $case['reason']);
                preg_match('/^line ([0-9]+) /',$case['reason'],$location);
                $result['review_sites'][]=[
                    'declaration_line'=>$case['line'] ?? null,
                    'diagnostic_line'=>isset($location[1]) ? (int)$location[1] : null,
                    'reason'=>$reason,
                ];
                $result['reasons'][$reason] = ($result['reasons'][$reason] ?? 0) + 1;
            }
        }
        if ($result['generated'] > 0 || $inactive) {
            $result['status'] = !$report['review'] && $result['generated']+$inactive === count($inventory->declarations)
                ? ($result['generated'] ? 'candidate' : 'inactive') : 'partial';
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

function auditTree(string $directory, bool $preserveInactive=false): array
{
    $root = realpath($directory);
    if (!$root || !is_dir($root)) throw new InvalidArgumentException('Invalid test directory');
    $pageInputs=browserPageInputs();
    $files = [];
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root, FilesystemIterator::SKIP_DOTS)) as $path) {
        if ($path->isLink() || !$path->isFile() || !str_ends_with($path->getFilename(),'Test.php')) continue;
        $relative = substr($path->getPathname(), strlen($root)+1);
        $source = file_get_contents($path->getPathname());
        $files[$relative] = $source === false ? ['status'=>'read_error'] : auditPest($source,$pageInputs,$preserveInactive);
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
        'generated'=>$generated,'generated_rows'=>array_sum(array_column($files,'generated_rows')),
        'inactive'=>array_sum(array_column($files,'inactive')),'files_per_call'=>$frequency,'files'=>$files];
}

if (realpath($argv[0]) === __FILE__) {
    $preserveInactive=($argv[3] ?? null)==='--preserve-inactive';
    if ($argc !== ($preserveInactive ? 4 : 3)) {
        fwrite(STDERR,"Usage: audit TEST_DIRECTORY NEW_REPORT.json [--preserve-inactive]\n");
        exit(1);
    }
    $report = auditTree($argv[1],$preserveInactive);
    saveNew($argv[2], json_encode($report, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES)."\n");
    echo json_encode(array_diff_key($report, array_flip(['files','files_per_call'])))."\n";
    exit(array_intersect(['analysis_error','read_error','parse_error'],array_keys($report['statuses'])) ? 2 : 0);
}
