<?php
declare(strict_types=1);

require_once __DIR__.'/compiler.php';

// Keep compatibility with existing Unit and Feature batch consumers.
class_alias(PestCompiler::class, 'UnitCompiler');

if (realpath($argv[0]) === __FILE__) {
    if ($argc<3 || !is_file($argv[1]) || file_exists($argv[2])) throw new RuntimeException('unit.php SOURCE NEW_DIRECTORY [HELPER.php ...]');
    [$report,$code,$bindings,$strict] = (new UnitCompiler(array_slice($argv,3)))->compile(file_get_contents($argv[1]),$argv[1]);
    $dest = $argv[2];
    writeUnitSuite($dest,$report,$code,$bindings,$strict);
    exit($report['review'] || !$code || $report['standalone']+$report['service']+count($report['inactive'] ?? [])!==$report['declared'] ? 2 : 0);
}

function writeUnitSuite(string $dest,array $report,string $code,string $bindings,string $strict): void
{
    if (!mkdir($dest,0700)) throw new RuntimeException('New output directory required');
    saveNew("$dest/report.json",json_encode($report,JSON_THROW_ON_ERROR|JSON_PRETTY_PRINT));
    if ($code !== '') {
        saveNew("$dest/tests.rs","#![forbid(unsafe_code)]\n#![allow(dead_code, unused_variables, unused_assignments)]\n".file_get_contents(__DIR__.'/unit/runtime.rs')."\n".$code."\n");
        if ($report['service']) {
            saveNew("$dest/adapter.php",file_get_contents(__DIR__.'/unit/adapter.php'));
            if (str_contains($bindings.$strict,'BrowserPage::')) {
                $bindings=str_replace("require __DIR__.'/adapter.php';",
                    "require_once __DIR__.'/page.php';\nrequire __DIR__.'/adapter.php';",$bindings);
                foreach (['page.php','page.cjs'] as $asset)
                    saveNew("$dest/$asset",file_get_contents(__DIR__.'/unit/'.$asset));
            }
            saveNew("$dest/bindings.php",$bindings);
            if ($strict !== '') saveNew("$dest/strict.php",$strict);
        }
    }
    echo json_encode(array_intersect_key($report,array_flip(['declared','standalone','service'])))."\n";
}
