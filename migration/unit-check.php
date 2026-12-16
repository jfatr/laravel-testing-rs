<?php
declare(strict_types=1);

require_once __DIR__.'/unit.php';

// Compile and enumerate only. Never invoke a generated test body, even when
// the source file contains declarations that still require review.
function checkCommand(array $cmd): string
{
    $process = proc_open($cmd,[STDIN,['pipe','w'],STDERR],$pipes);
    if (!$process) throw new RuntimeException("Cannot start $cmd[0]");
    $output = stream_get_contents($pipes[1]);
    fclose($pipes[1]);
    if (proc_close($process) !== 0) throw new RuntimeException("Failed: ".implode(' ',$cmd)."\n".$output);
    return $output;
}

function checkBatch(UnitCompiler $compiler, array $files, string $dir): array
{
    [$report,$code,$bindings,$strict] = $compiler->compileBatch($files,checkOnly:true);
    writeUnitSuite($dir,$report,$code,$bindings,$strict);
    $expected = array_column([...$report['cases'],...($report['inactive'] ?? [])],'rust');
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
        } finally {
            if (is_file("$dir/run")) unlink("$dir/run");
        }
    }
    $translated = $report['standalone']+$report['service'];
    return ['files'=>count($files),'incomplete_files'=>count($report['incomplete'] ?? []),
        'declared'=>$report['declared'],'translated'=>$translated,'compiled_cases'=>count($report['cases'])] +
        (isset($report['inactive']) ? ['inactive'=>count($report['inactive'])] : []);
}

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
    foreach (checkBatch($compiler,$chunk,"$dest/$i") as $key=>$count) {
        $totals[$key] = ($totals[$key] ?? 0)+$count;
    }
}
$json = json_encode($totals,JSON_THROW_ON_ERROR)."\n";
saveNew("$dest/summary.json",$json);
echo $json;
exit($totals['incomplete_files'] ? 2 : 0);
