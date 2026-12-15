<?php
declare(strict_types=1);
function check(bool $value,string $message) { if (!$value) throw new RuntimeException($message); }
$dir=sys_get_temp_dir().'/pest-ast-'.bin2hex(random_bytes(6));
mkdir($dir,0700);
try {
    $examples=[
        ['literal', 'it("ok",function(){visit("/")->assertSee("A")->assertDontSee("B");});',0,1],
        ['dynamic', 'it("dynamic",function(){visit("/")->assertSee($s);});',2,0],
        ['partial', 'it("partial",function(){visit("/")->assertSee("A")->screenshot();});',2,0],
        ['side effect', 'file_put_contents("'.$dir.'/executed","x");it("bad",function(){visit("/")->assertSee("A");});',2,0],
        ['hooks', 'beforeEach(function(){seed();});it("bad",function(){visit("/")->assertSee("A");});',2,0],
        ['dataset', 'it("bad",function(){visit("/")->assertSee("A");})->with("data");',2,0],
        ['invalid', 'it("broken"',2,0],
        ['mixed', 'test("good",function(){visit("/")->assertSee("ok");});test("bad",function(){factory();});',2,1],
        ['foreign', 'it("bad",function(){visit("https://example.org")->assertSee("A");});',2,0],
        ['empty','it("no assert",function(){visit("/")->press("A");});',2,0],
    ];
    foreach($examples as $i=>[$label,$php,$status,$count]){
        $file="$dir/case$i.php"; $out="$dir/case$i.rs";
        file_put_contents($file,"<?php ".$php);
        $proc=proc_open([PHP_BINARY,__DIR__.'/migrate.php',$file,$out],[1=>['file','/dev/null','w']],$pipes);
        check(proc_close($proc)===$status,$label);
        check(!file_exists("$dir/executed"),'source executed');
        $json=json_decode(file_get_contents("$out.json"),true,flags:JSON_THROW_ON_ERROR);
        check(count($json['cases'])-$json['review']===$count,$label);
        check(is_file($out)===($count>0),$label);
        echo "ok $label\n";
    }
    require_once __DIR__.'/junit.php';
    mkdir("$dir/tests");
    mkdir("$dir/src");
    $sample = '<?php it("same",function(){visit("/")->assertSee("A");});';
    file_put_contents("$dir/src/ATest.php", '<?php it(');
    file_put_contents("$dir/src/BTest.php", $sample);
    file_put_contents("$dir/src/CTest.php", $sample."\n");
    $proc = proc_open([PHP_BINARY,__DIR__.'/batch.php','src','grouped','--combined','.'], [], $pipes, $dir);
    check(proc_close($proc) === 2, 'invalid source must require review');
    $manifest = json_decode(file_get_contents("$dir/tests/grouped.rs.json"), true, flags: JSON_THROW_ON_ERROR);
    check($manifest['review'] === 1 && count($manifest['cases']) === 3, 'per-file parser state');
    $reuse = static function () use ($dir): int {
        $cmd = [PHP_BINARY,'-d','display_errors=stderr',__DIR__.'/batch.php','src','grouped','--combined','.','--reuse'];
        return proc_close(proc_open($cmd, [2=>['file',"$dir/errors",'w']], $pipes, $dir));
    };
    $suite = "$dir/tests/grouped.rs";
    touch($suite, 1234567890);
    check($reuse() === 2, 'reused suite must preserve review status');
    clearstatcache();
    check(filemtime($suite) === 1234567890, 'unchanged suite was rewritten');
    $xml = "$dir/report.xml";
    file_put_contents($xml, '<testsuite><testcase name="it same" file="src/CTest.php"/><testcase name="it same" file="src/BTest.php"/></testsuite>');
    $results = pestResults($manifest, $xml, $dir);
    check(count($results) === 2 && !in_array(false,$results,true), 'duplicate labels across files');
    file_put_contents("$dir/src/CTest.php", $sample);
    try {
        pestResults($manifest, $xml, $dir);
        throw new RuntimeException('accepted changed file');
    } catch (RuntimeException $error) {
        check(str_contains($error->getMessage(),'Unexpected source'), 'source hash mismatch');
    }
    check($reuse() !== 2 && str_contains(file_get_contents("$dir/errors"), 'Suite differs'), 'accepted stale manifest');
    file_put_contents("$dir/src/CTest.php", $sample."\n");
    file_put_contents($suite, '// local edit');
    check($reuse() !== 2 && file_get_contents($suite) === '// local edit' &&
        str_contains(file_get_contents("$dir/errors"), 'Suite differs'), 'overwrote a local edit');
    echo "ok grouped migration\n";
} finally {
    foreach (['src','tests'] as $folder) {
        foreach (glob("$dir/$folder/*") as $file) unlink($file);
        if (is_dir("$dir/$folder")) rmdir("$dir/$folder");
    }
    foreach(glob("$dir/*") as $file) unlink($file);
    rmdir($dir);
}
