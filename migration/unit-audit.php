<?php
declare(strict_types=1);

require_once __DIR__.'/unit.php';

if ($argc < 3 || !is_dir($argv[1]) || file_exists($argv[2])) {
    fwrite(STDERR,"Usage: php migration/unit-audit.php TEST_ROOT NEW_REPORT.json [HELPER.php ...]\n");
    exit(1);
}
$dir = realpath($argv[1]);
$summary = ['files'=>0,'declared'=>0,'standalone'=>0,'service'=>0,'complete_files'=>0,'analysis_errors'=>0];
$compiler = new UnitCompiler(array_slice($argv,3));
$files = [];
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($dir,FilesystemIterator::SKIP_DOTS)) as $path) {
    if (!$path->isFile() || $path->isLink() || !str_ends_with($path->getFilename(),'Test.php')) continue;
    $name = substr($path->getPathname(),strlen($dir)+1);
    ++$summary['files'];
    try {
        [$result] = $compiler->compile(file_get_contents($path->getPathname()),$path->getPathname());
        foreach (['declared','standalone','service'] as $key) $summary[$key] += $result[$key];
        if (isset($result['inactive'])) $summary['inactive'] = ($summary['inactive'] ?? 0)+count($result['inactive']);
        if ($result['declared'] && !$result['review'] && $result['declared']===$result['standalone']+$result['service']+count($result['inactive'] ?? [])) ++$summary['complete_files'];
        $files[$name] = $result;
    } catch (Throwable $e) {
        ++$summary['analysis_errors'];
        $files[$name] = ['error'=>$e::class];
    }
}
if (!$files) throw new RuntimeException('No test files found');
ksort($files);
saveNew($argv[2],json_encode(['summary'=>$summary,'files'=>$files],JSON_THROW_ON_ERROR)."\n");
echo json_encode($summary)."\n";
exit($summary['analysis_errors'] ? 2 : 0);
