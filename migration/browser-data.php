<?php
declare(strict_types=1);

// Writes the browser tests of a project for `cargo laravel-test browser`: one Rust file for each, which runs against
// the application in PHP and against the one in Rust, on either engine, and a manifest with the cases, those whose
// data has no Rust form and why.
//
//   php browser-data.php CONFIG.json, from the application root. CONFIG: {target, files, helpers, sources, facts}
require_once __DIR__.'/source.php';
require_once __DIR__.'/migrate.php';
require_once __DIR__.'/data-steps.php';

if (realpath($argv[0])!==__FILE__) return;
$config=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
$root=getcwd();
$target=$config['target'];
$facts=json_decode(file_get_contents($config['facts']),true,flags:JSON_THROW_ON_ERROR);
$helpers=[];
foreach ($config['helpers'] as $pattern) array_push($helpers,...(glob("$root/$pattern") ?: throw new RuntimeException("No helper matches $pattern")));
putenv('LARAVEL_TEST_BROWSER_HELPERS='.implode(PATH_SEPARATOR,$helpers));
// A folder inside of another one is read with it: its enums would be there twice.
$folders=array_unique(array_map(static fn($dir)=>rtrim($dir,'/'),array_filter(['app',...$config['sources']],static fn($dir)=>is_dir("$root/$dir"))));
$sources=array_filter($folders,static fn($dir)=>!array_any($folders,static fn($other)=>str_starts_with($dir,"$other/")));
[$pages,$hashes]=browserPageInputs();
$shared=new PestCompiler([...$helpers,...array_map(static fn($dir)=>"--sources=$root/$dir",$sources),'--preserve-inactive']);
$shared->testingApi=true;
$shared->applicationRoot=$root;
$manifest=$enums=[];
foreach ($config['files'] as $path) {
    $source=file_get_contents("$root/$path");
    $row=['sha256'=>hash('sha256',$source),'cases'=>[]];
    $code='';
    try {
        $compiler=clone $shared;
        $tree=($pages ?? new BrowserPages([]))->resolve($compiler->lowerVisits($parser->parse($source) ?? [],"$root/$path"));
        $browser=new BrowserCompiler($pages,true,"$root/$path");
        $browser->portable=true;
        $browser->needsPhp=(new DataSteps($facts['models']))(...);
        $browser->enumName=$compiler->enumName(...);
        $browser->isEnumCase=$compiler->isEnumCase(...);
        $tree=$browser->lifecycle($tree);
        [$result,$body,$bindings,$strict]=$compiler->compile($source,"$root/$path",$browser,$tree);
        $cases=$result['cases'];
        // What the class of the test case does around each test, which the evaluator doesn't run.
        if ($facts['test_case'] ?? null) foreach ($cases as &$case) $case['setup']=$facts['test_case'];
        unset($case);
        $code=$browser->suite($body,$bindings,$strict,$cases);
        foreach ($cases as $case) $row['cases'][]=array_intersect_key($case,array_flip(['line','pest_name','rust','assertions','status','data','data_reason','engine','engine_reason','runtime_skip','setup']));
        foreach ($result['review'] as $review) $row['cases'][]=['line'=>$review['line'] ?? null,'pest_name'=>$review['name'] ?? null,'status'=>'review','reason'=>$review['reason']];
        foreach ($result['inactive'] ?? [] as $entry) $row['cases'][]=['line'=>$entry['line'] ?? null,'pest_name'=>$entry['name'],'status'=>'inactive','reason'=>trim($entry['kind'].' '.$entry['reason'])];
        foreach (array_keys($browser->enumItems) as $class) $enums[$class]=$compiler->rustEnum($class);
    } catch (PhpParser\Error|DomainException $error) {
        $row['cases'][]=['line'=>null,'pest_name'=>null,'status'=>'review','reason'=>$error->getMessage()];
        $code='';
    }
    usort($row['cases'],static fn($a,$b)=>($a['line'] ?? 0)<=>($b['line'] ?? 0));
    if (str_contains($code,$root)) throw new RuntimeException("The translation of $path contains an absolute path");
    $file="$target/".rustFile($path);
    if ($code!=='') {
        $code="// Written by `cargo laravel-test browser`. The same bytes run against the application in PHP and in Rust.\n$code";
        if (!is_dir(dirname($file))) mkdir(dirname($file),0777,true);
        // An unchanged file keeps its date, and cargo compiles nothing.
        if (!is_file($file) || file_get_contents($file)!==$code) file_put_contents($file,$code);
        $row['file']=rustFile($path);
        $row['rust_sha256']=hash('sha256',$code);
    } elseif (is_file($file)) unlink($file);
    $manifest[$path]=$row;
}
ksort($enums,SORT_STRING);
$write=static function (string $name,string $content) use ($target): void {
    if (!is_file("$target/$name") || file_get_contents("$target/$name")!==$content) file_put_contents("$target/$name",$content);
};
$write('enums.rs',"// The application's enums that the tests use.\n".implode("\n",$enums));
$write('engines.rs',"// The steps of the page over the direct engine.\n".BrowserCompiler::enginesModule());
$write('manifest.json',json_encode($manifest,JSON_PRETTY_PRINT|JSON_THROW_ON_ERROR|JSON_UNESCAPED_SLASHES|JSON_UNESCAPED_UNICODE)."\n");
