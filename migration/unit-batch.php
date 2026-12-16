<?php
declare(strict_types=1);

require_once __DIR__.'/unit.php';

$helpers = $paths = [];
foreach (array_slice($argv,2) as $arg) {
    if (str_starts_with($arg,'--helper=')) $helpers[] = substr($arg,9);
    elseif ($arg==='--browser-page' || $arg==='--preserve-inactive' || str_starts_with($arg,'--sources=')) $helpers[] = $arg;
    else $paths[] = $arg;
}
if (!$paths || file_exists($argv[1])) {
    throw new InvalidArgumentException('unit-batch.php NEW_DIRECTORY [--helper=FILE ...] TEST.php ...');
}
[$report,$code,$bindings,$strict] = (new UnitCompiler($helpers))->compileBatch($paths);
$code .= "\n".file_get_contents(__DIR__.'/unit/batch.rs');
$code .= "\n#[cfg(not(test))]\nfn main() -> Result<()> {\n    run_batch(&[\n";
foreach ($report['cases'] as ['rust'=>$id]) {
    $code .= "        (\"$id\", $id),\n";
}
$code .= "    ], &[\n";
foreach ($report['inactive'] ?? [] as ['rust'=>$id]) $code .= '        "'.$id.'",'."\n";
$code .= "    ])\n}\n";
writeUnitSuite($argv[1],$report,$code,$bindings,$strict);
