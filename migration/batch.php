<?php
declare(strict_types=1);
// Reuse the parser but keep hooks, assignments and review state local to each file.
require_once __DIR__.'/migrate.php';

$combined = $argc === 5 && $argv[3] === '--combined';
if ((!$combined && $argc !== 3) || !is_dir($argv[1]) || !preg_match('/^[a-z][a-z0-9_]*$/D',$argv[2])) {
    fwrite(STDERR,"Usage: batch TEST_DIRECTORY NEW_SUITE_PREFIX [--combined PEST_ROOT]\n");
    exit(1);
}
$dir = realpath($argv[1]);
$root = $combined ? realpath($argv[4]) : $dir;
if (!$root || !str_starts_with($dir.'/', $root.'/')) throw new RuntimeException('Tests must be inside the Pest project');
$prefix = $argv[2];
$index = "tests/$prefix.batch.json";
$files = [];
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($dir,FilesystemIterator::SKIP_DOTS)) as $file) {
    if (!$file->isLink() && $file->isFile() && str_ends_with($file->getFilename(),'Test.php')) {
        $files[] = $file->getPathname();
    }
}
sort($files,SORT_STRING);
if (!$files || file_exists($index) || glob("tests/{$prefix}_*.rs*") ||
    ($combined && (file_exists("tests/$prefix.rs") || file_exists("tests/$prefix.rs.json")))) {
    throw new RuntimeException("Empty source or prefix already in use");
}
$jobs = $modules = $cases = $sources = [];
$review = 0;
foreach ($files as $path) {
    $relative = substr($path,strlen($root)+1);
    $id = substr(hash('sha256',$relative),0,16);
    $suite = $combined ? $prefix : $prefix.'_'.$id;
    $out = "tests/$suite.rs";
    [$result, $body] = translatePest(file_get_contents($path));
    $review += $result['review'];
    if ($combined) {
        $module = "file_$id";
        $sources[$relative] = $result['sha256'];
        foreach ($result['cases'] as $case) {
            $case['file'] = $relative;
            if (isset($case['rust'])) $case['rust'] = $module.'::'.$case['rust'];
            $cases[] = $case;
        }
        if ($body !== '') $modules[] = "mod $module {\nuse super::*;\n$body\n}";
    } else {
        saveSuite($out, $result, $body);
    }
    $jobs[] = ['source'=>$relative,'suite'=>$body === '' ? null : $suite,
        'manifest'=>"$out.json",'review'=>$result['review']];
}
if ($combined) {
    saveSuite("tests/$prefix.rs", ['sources'=>$sources, 'by_file'=>true, 'review'=>$review, 'cases'=>$cases],
        implode("\n", $modules));
}
saveNew($index, json_encode(['files'=>$jobs,'review'=>$review],JSON_THROW_ON_ERROR|JSON_PRETTY_PRINT)."\n");
echo "$index (".count($jobs)." files, $review review items)\n";
exit($review ? 2 : 0);
