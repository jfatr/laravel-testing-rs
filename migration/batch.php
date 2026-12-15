<?php
declare(strict_types=1);
// Convert a tree into separate Cargo integration suites next to tests/support.
if ($argc!==3 || !is_dir($argv[1]) || !preg_match('/^[a-z][a-z0-9_]*$/D',$argv[2])) {
    fwrite(STDERR,"Usage: batch TEST_DIRECTORY NEW_SUITE_PREFIX\n"); exit(1);
}
$dir=realpath($argv[1]);
$prefix=$argv[2];
$index="tests/$prefix.batch.json";
$files=[];
foreach(new RecursiveIteratorIterator(new RecursiveDirectoryIterator($dir,FilesystemIterator::SKIP_DOTS)) as $file){
    if (!$file->isLink() && $file->isFile() && str_ends_with($file->getFilename(),'Test.php')) $files[]=$file->getPathname();
}
sort($files,SORT_STRING);
if (!$files || file_exists($index) || glob("tests/{$prefix}_*.rs*")) throw new RuntimeException("Empty source or prefix already in use");
$jobs=[]; $review=0;
foreach($files as $path){
    $rel=substr($path,strlen($dir)+1);
    $suite=$prefix.'_'.substr(hash('sha256',$rel),0,16);
    $out="tests/$suite.rs";
    $proc=proc_open([PHP_BINARY,__DIR__.'/migrate.php',$path,$out],[1=>['file','/dev/null','w']],$pipes);
    if(!in_array(proc_close($proc),[0,2],true) || !is_file("$out.json"))throw new RuntimeException("Migration failed for $rel");
    $result=json_decode(file_get_contents("$out.json"),true,flags:JSON_THROW_ON_ERROR);
    $review+=$result['review'];
    $jobs[]=['source'=>$rel,'suite'=>is_file($out)?$suite:null,'manifest'=>"$out.json",'review'=>$result['review']];
}
file_put_contents($index,json_encode(['files'=>$jobs,'review'=>$review],JSON_THROW_ON_ERROR|JSON_PRETTY_PRINT)."\n");
echo "$index (".count($jobs)." files, $review review items)\n";
exit($review?2:0);
