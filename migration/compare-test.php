<?php
declare(strict_types=1);
// A run that stops before its report, as it does without FrankenPHP: compare.php says why, and writes no report.
$folder = sys_get_temp_dir().'/compare-'.bin2hex(random_bytes(6));
foreach (['','/bin','/tests','/pest'] as $name) mkdir($folder.$name,0700);
try {
    $source = "$folder/pest/SumTest.php";
    file_put_contents($source,'<?php it("adds",fn() => expect(1)->toBe(1));');
    file_put_contents("$folder/tests/sum.rs.json",json_encode(['sha256'=>hash_file('sha256',$source),'review'=>0,
        'cases'=>[['status'=>'generated','pest_name'=>'it adds','rust'=>'pest_1_adds']]]));
    file_put_contents("$folder/pest/pest.php",'<?php file_put_contents(end($argv),"<testsuites><testcase name=\"it adds\" file=\"SumTest.php::it adds\"/></testsuites>");');
    file_put_contents("$folder/bin/cargo","#!/bin/sh\necho 'Error: cannot start FrankenPHP database owner' >&2\nexit 1\n");
    chmod("$folder/bin/cargo",0700);
    $process = proc_open([PHP_BINARY,__DIR__.'/compare.php','pest','pest/SumTest.php','sum',"$folder/report.json"],[1=>['pipe','w'],2=>['redirect',1]],$pipes,$folder,
        ['PATH'=>"$folder/bin:".getenv('PATH'),'PEST_BIN'=>'pest.php']+getenv());
    $said = stream_get_contents($pipes[1]);
    if (proc_close($process)===0 || is_file("$folder/report.json") || !str_contains($said,'The run left no report: Error: cannot start FrankenPHP database owner'))
        throw new RuntimeException("a run without a report: $said");
} finally {
    foreach (['/bin','/tests','/pest',''] as $name) {
        foreach (glob("$folder$name/*") as $file) unlink($file);
        rmdir($folder.$name);
    }
}
echo "ok a comparison without a report\n";
