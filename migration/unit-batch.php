<?php
declare(strict_types=1);

require_once __DIR__.'/unit.php';

$helpers = $paths = [];
foreach (array_slice($argv,2) as $arg) {
    if (str_starts_with($arg,'--helper=')) $helpers[] = substr($arg,9);
    else $paths[] = $arg;
}
if (!$paths || file_exists($argv[1])) {
    throw new InvalidArgumentException('unit-batch.php NEW_DIRECTORY [--helper=FILE ...] TEST.php ...');
}
writeUnitSuite($argv[1],...(new UnitCompiler($helpers))->compileBatch($paths));
