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
} finally {
    foreach(glob("$dir/*") as $file) unlink($file);
    rmdir($dir);
}
