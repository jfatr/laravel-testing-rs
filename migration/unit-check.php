<?php
declare(strict_types=1);

require_once __DIR__.'/unit.php';

// unit-check only compiles and enumerates. unit-bench explicitly opts into
// running cases without application calls, including from partial batches.
function checkCommand(array $cmd): string
{
    $process = proc_open($cmd,[STDIN,['pipe','w'],STDERR],$pipes);
    if (!$process) throw new RuntimeException("Cannot start $cmd[0]");
    $output = stream_get_contents($pipes[1]);
    fclose($pipes[1]);
    if (proc_close($process) !== 0) throw new RuntimeException("Failed: ".implode(' ',$cmd)."\n".$output);
    return $output;
}

function checkBatch(UnitCompiler $compiler, array $files, string $dir, bool $benchmark): array
{
    $start = hrtime(true);
    [$report,$code,$bindings,$strict] = $compiler->compileBatch($files,checkOnly:true);
    writeUnitSuite($dir,$report,$code,$bindings,$strict);
    $expected = array_column([...$report['cases'],...($report['inactive'] ?? [])],'rust');
    $translatedAt = hrtime(true);
    $builtAt = $translatedAt;
    $standalone = [];
    if ($expected) {
        foreach (['adapter.php','bindings.php','strict.php'] as $name) {
            if (is_file("$dir/$name")) checkCommand([PHP_BINARY,'-l',"$dir/$name"]);
        }
        try {
            checkCommand(['rustc','--test','--edition=2021','-Dwarnings',"$dir/tests.rs",'-o',"$dir/run"]);
            $list = checkCommand(["$dir/run",'--list']);
            preg_match_all('/^([^\s]+): test$/m',$list,$matches);
            sort($matches[1]);
            sort($expected);
            if ($expected !== $matches[1]) throw new RuntimeException("Test inventory mismatch in $dir");
            $builtAt = hrtime(true);
            if ($benchmark) {
                foreach ($report['cases'] as $case) {
                    if (!$case['calls']) $standalone[] = $case['rust'];
                }
                // Rust's empty filter runs everything, including application tests.
                foreach (array_chunk($standalone, 512) as $ids) {
                    $log = checkCommand(["$dir/run", '--exact', ...$ids]);
                    if (!str_contains($log, "test result: ok. ".count($ids)." passed;")) {
                        throw new RuntimeException("Unexpected test count in $dir");
                    }
                }
            }
        } finally {
            if (is_file("$dir/run")) unlink("$dir/run");
        }
    }
    $translated = $report['standalone']+$report['service'];
    $timings = $benchmark ? [
        'standalone_ran'=>count($standalone),
        'translation_ms'=>($translatedAt-$start)/1e6,
        'build_and_list_ms'=>($builtAt-$translatedAt)/1e6,
        'execution_ms'=>$standalone ? (hrtime(true)-$builtAt)/1e6 : 0,
    ] : [];
    return $timings + ['files'=>count($files),'incomplete_files'=>count($report['incomplete'] ?? []),
        'declared'=>$report['declared'],'translated'=>$translated,'compiled_cases'=>count($report['cases'])] +
        (isset($report['inactive']) ? ['inactive'=>count($report['inactive'])] : []);
}

$benchmark = basename($argv[0]) === 'unit-bench.php';
$helpers = $roots = [];
foreach (array_slice($argv,2) as $arg) {
    if (str_starts_with($arg,'--helper=')) $helpers[] = substr($arg,9);
    elseif ($arg==='--preserve-inactive' || str_starts_with($arg,'--sources=')) $helpers[] = $arg;
    else $roots[] = $arg;
}
if (!$roots || file_exists($argv[1])) throw new InvalidArgumentException(
    'unit-check.php NEW_DIRECTORY [--helper=PATH ...] TEST_DIRECTORY ...'
);
$compiler = new UnitCompiler($helpers);
$files = [];
foreach ($roots as $root) {
    $before = count($files);
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root,FilesystemIterator::SKIP_DOTS)) as $path) {
        if (!$path->isFile() || $path->isLink() || !str_ends_with($path->getFilename(),'Test.php')) continue;
        $real = $path->getRealPath();
        if (!$real || isset($files[$real])) throw new RuntimeException("Invalid or overlapping test path: $path");
        $files[$real] = $real;
    }
    if ($before === count($files)) throw new RuntimeException("No tests found in $root");
}
sort($files,SORT_STRING);
$dest = $argv[1];
if (!mkdir($dest,0700)) throw new RuntimeException('Cannot create check directory');
$totals = [];
foreach (array_chunk($files,64) as $i=>$chunk) {
    foreach (checkBatch($compiler,$chunk,"$dest/$i",$benchmark) as $key=>$count) {
        $totals[$key] = ($totals[$key] ?? 0)+$count;
    }
}
$json = json_encode($totals,JSON_THROW_ON_ERROR)."\n";
saveNew("$dest/summary.json",$json);
echo $json;
exit($totals['incomplete_files'] ? 2 : 0);
