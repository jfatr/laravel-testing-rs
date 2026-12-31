<?php
declare(strict_types=1);
// Reuse the parser but keep hooks, assignments and review state local to each file.
require_once __DIR__.'/migrate.php';
require_once __DIR__.'/jobs.php';

$onlyFiles=null;
if ($argc===7 && $argv[3]==='--combined' && $argv[5]==='--only-files') {
    $onlyFiles=json_decode($argv[6],true,flags:JSON_THROW_ON_ERROR);
    if (!is_array($onlyFiles) || !array_is_list($onlyFiles) || !$onlyFiles ||
        array_filter($onlyFiles,fn ($file)=>!is_string($file) || $file==='')) {
        throw new RuntimeException('Expected browser test filenames');
    }
    $onlyFiles=array_fill_keys($onlyFiles,true);
    $argv=array_slice($argv,0,5);
    $argc=5;
}
$preserveInactive=end($argv)==='--preserve-inactive';
if ($preserveInactive) { array_pop($argv); --$argc; }
$inactive=[];
$reuse = $argc === 6 && $argv[5] === '--reuse';
$combined = ($argc === 5 || $reuse) && $argv[3] === '--combined';
if ((!$combined && $argc !== 3) || !is_dir($argv[1]) || !preg_match('/^[a-z][a-z0-9_]*$/D',$argv[2])) {
    fwrite(STDERR,"Usage: batch TEST_DIRECTORY NEW_SUITE_PREFIX [--combined PEST_ROOT [--reuse | --only-files JSON]] [--preserve-inactive]\n");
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
        // Intersect with discovered sources. A retry report never supplies
        // a path to open or a new root to traverse.
        if ($onlyFiles!==null) {
            $name=substr($file->getPathname(),strlen($root)+1);
            if (!isset($onlyFiles[$name])) continue;
            unset($onlyFiles[$name]);
        }
        $files[] = $file->getPathname();
    }
}
if ($onlyFiles) throw new RuntimeException('Retry files outside the selected test inventory');
sort($files,SORT_STRING);
$existing = file_exists($index) || ($combined && (file_exists("tests/$prefix.rs") || file_exists("tests/$prefix.rs.json")));
if (!$files || ($existing && !$reuse) || glob("tests/{$prefix}_*.rs*")) {
    throw new RuntimeException("Empty source or prefix already in use");
}
$jobs = $modules = $cases = $sources = $rows = [];
$review = 0;
$pageInputs = browserPageInputs();
if ($combined) BrowserCompiler::shareRuntime();
$translated = laravelTestApart($files,static function (string $path) use ($pageInputs,$preserveInactive): array {
    [$report,$body] = translatePest(file_get_contents($path),null,$pageInputs,$preserveInactive,$path);
    return [$report,$body,BrowserCompiler::takePrograms()];
});
foreach ($files as $path) {
    $relative = substr($path,strlen($root)+1);
    $id = substr(hash('sha256',$relative),0,16);
    $suite = $combined ? $prefix : $prefix.'_'.$id;
    $out = "tests/$suite.rs";
    if (($known = $translated($path)) !== null) {
        [$result, $body, $programs] = $known;
        $body = BrowserCompiler::addPrograms($body,$programs);
    } else [$result, $body] = translatePest(file_get_contents($path),null,$pageInputs,$preserveInactive,$path);
    $review += $result['review'];
    if ($combined) {
        $module = "file_$id";
        $sources[$relative] = $result['sha256'];
        foreach ($result['inactive'] ?? [] as $entry) {
            $entry['file']=$relative;
            $entry['rust']=$module.'::'.$entry['rust'];
            $inactive[]=$entry;
        }
        foreach ($result['cases'] as $case) {
            $case['file'] = $relative;
            if (isset($case['rust'])) $case['rust'] = $module.'::'.$case['rust'];
            $cases[] = $case;
        }
        if ($body !== '') {
            // Its lines stay as they are: a text of several lines would get the spaces too.
            $modules[] = "mod $module {\nuse super::*;\n$body\n}";
        }
    } else {
        saveSuite($out, $result, $body);
    }
    array_push($rows,...$result['cases']);
    $jobs[] = ['source'=>$relative,'suite'=>$body === '' ? null : $suite,
        'manifest'=>"$out.json",'review'=>$result['review']];
}
$indexJson = json_encode(['files'=>$jobs,'review'=>$review],JSON_THROW_ON_ERROR|JSON_PRETTY_PRINT)."\n";
if ($existing) {
    // Reuse is all-or-nothing. Never overwrite local edits or accept a stale inventory.
    if (is_link($index) || !is_file($index) || file_get_contents($index) !== $indexJson) {
        throw new RuntimeException("Batch index differs, choose a new prefix");
    }
}
if ($combined) {
    $extra = $pageInputs[1] ? ['page_sources'=>$pageInputs[1]] : [];
    if ($onlyFiles!==null) $extra['filtered']=true;
    if ($inactive) $extra['inactive']=$inactive;
    saveSuite("tests/$prefix.rs", $extra + ['sources'=>$sources, 'by_file'=>true, 'review'=>$review, 'cases'=>$cases],
        implode("\n", $modules)."\n".BrowserCompiler::sharedRuntime(), $existing);
}
if (!$existing) saveNew($index, $indexJson);
fwrite(STDERR,pageSummary($rows).BrowserCompiler::engineSummary($rows));
echo "$index (".count($jobs)." files, $review review items)\n";
exit($review ? 2 : 0);
