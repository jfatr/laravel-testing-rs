<?php
declare(strict_types=1);

// The cache is private to one trusted project. Never store test results here.
if ($argc < 3) throw new InvalidArgumentException('unit-build.php CACHE_DIRECTORY [--helper=FILE ...] TEST.php ...');
$cache = $argv[1];
if (!is_dir($cache) && !@mkdir($cache,0700,true) && !is_dir($cache)) throw new RuntimeException('Cannot create batch cache');
$cache = realpath($cache);
$lock = fopen("$cache/build.lock",'c');
if (!$lock || !flock($lock,LOCK_EX)) throw new RuntimeException('Cannot lock batch cache');

function digest(string $file): string
{
    if (!is_file($file) || ($hash = hash_file('sha256',$file)) === false) {
        throw new RuntimeException("Cannot hash $file");
    }
    return $hash;
}

// The Datasets files that Pest asks for a test, as folderDataset() reads them: null, there is none.
function datasetFiles(string $test): array
{
    $path = realpath($test);
    if ($path===false || ($at = strrpos($path,'/tests/'))===false) return [];
    $found = [];
    for ($folder = dirname($path); strlen($folder)>=$at+6; $folder = dirname($folder)) {
        $found["$folder/Datasets.php"] = is_file("$folder/Datasets.php") ? digest("$folder/Datasets.php") : null;
        if (!is_dir("$folder/Datasets")) continue;
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$folder/Datasets",FilesystemIterator::SKIP_DOTS)) as $file) {
            if ($file->isFile() && !$file->isLink() && $file->getExtension()==='php') $found[$file->getPathname()] = digest($file->getPathname());
        }
    }
    return $found;
}

function buildKey(array $inputs): string
{
    $files = array_merge(glob(__DIR__.'/*.php'),array_filter(glob(__DIR__.'/unit/*'),'is_file'),[__DIR__.'/known.txt']);
    // Embedded assets are extracted to a fresh directory on each invocation.
    // Key them by relative name and content, keeping project paths absolute.
    $assets = [];
    foreach ($files as $file) $assets[substr($file,strlen(__DIR__)+1)] = digest($file);
    $files = [];
    if ($autoload = getenv('LARAVEL_TEST_PARSER_AUTOLOAD')) {
        $files[] = $autoload;
        $installed = dirname($autoload).'/composer/installed.json';
        if (is_file($installed)) $files[] = $installed;
    }
    foreach (['composer.lock','vendor/composer/installed.json'] as $name) {
        $path = __DIR__.'/../tenancy/'.$name;
        if (is_file($path)) $files[] = $path;
    }
    // The variables that datasetScalar() reads.
    $seeds = array_filter(getenv(),static fn($name)=>preg_match('/^[A-Z][A-Z0-9_]*_SEEDS?$/D',(string)$name)===1,ARRAY_FILTER_USE_KEY);
    ksort($seeds,SORT_STRING);
    $datasets = [];
    foreach ($inputs as $arg) {
        if ($arg==='--preserve-inactive') continue;
        if (!str_starts_with($arg,'--')) $datasets += datasetFiles($arg);
        if (str_starts_with($arg,'--sources=')) {
            $root = substr($arg,10);
            if (is_dir($root)) {
                $sources = [];
                foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root)) as $path) {
                    if ($path->isFile() && !$path->isLink() && $path->getExtension()==='php') $sources[] = $path->getRealPath();
                }
                sort($sources,SORT_STRING);
                array_push($files,...$sources);
            } else $files[] = $root;
        } else $files[] = str_starts_with($arg,'--helper=') ? substr($arg,9) : $arg;
    }
    ksort($datasets,SORT_STRING);
    $version = proc_open(['rustc','-vV'],[STDIN,['pipe','w'],STDERR],$pipes);
    if (!$version) throw new RuntimeException('Cannot start rustc');
    $rust = stream_get_contents($pipes[1]);
    fclose($pipes[1]);
    if (proc_close($version)) throw new RuntimeException('Cannot identify rustc');
    return hash('sha256',serialize([PHP_VERSION,$rust,getcwd(),$assets,$inputs,$seeds,$datasets,array_map('realpath',$files),array_map('digest',$files)]));
}

function outputs(string $dir): array
{
    $hashes = [];
    foreach (['tests.rs','report.json','run','adapter.php','bindings.php','strict.php'] as $file) {
        if (is_file("$dir/$file")) $hashes[$file] = digest("$dir/$file");
    }
    return $hashes;
}

$inputs = array_slice($argv,2);
$key = buildKey($inputs);
$dest = "$cache/$key";
if (is_dir($dest)) {
    if (!is_executable("$dest/run") || !is_file("$dest/build.json") ||
        json_decode(file_get_contents("$dest/build.json"),true) !== outputs($dest)) {
        throw new RuntimeException("Incomplete or modified batch: $dest");
    }
    echo "$dest/run\n";
    exit;
}

// Keep the Rust input path stable across edits and publish only complete builds.
$work = "$cache/work";
if (file_exists($work)) throw new RuntimeException("Unexpected build directory: $work");
try {
    $generator = proc_open([PHP_BINARY,__DIR__.'/unit-batch.php',$work,...$inputs],[STDIN,STDERR,STDERR],$pipes);
    if (!$generator || proc_close($generator)) throw new RuntimeException('Batch translation failed');
    $compiler = proc_open(['rustc','--edition=2021','-Dwarnings',"-Cincremental=$cache/incremental",
        "$work/tests.rs",'-o',"$work/run"],[STDIN,STDERR,STDERR],$pipes);
    if (!$compiler || proc_close($compiler)) throw new RuntimeException('Batch compilation failed');
    if ($key !== buildKey($inputs)) throw new RuntimeException('Inputs changed during build');
    $manifest = json_encode(outputs($work),JSON_THROW_ON_ERROR);
    if (file_put_contents("$work/build.json",$manifest) !== strlen($manifest) || !rename($work,$dest)) {
        throw new RuntimeException('Cannot publish batch');
    }
    echo "$dest/run\n";
} finally {
    if (is_dir($work)) {
        foreach (glob("$work/*") as $path) if (is_file($path)) unlink($path);
        rmdir($work);
    }
}
