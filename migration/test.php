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
    require_once __DIR__.'/audit.php';
    $report = auditTree("$dir/src");
    check($report['total'] === 3 && $report['generated'] === 2, 'audit generated count');
    check($report['statuses'] === ['parse_error'=>1, 'candidate'=>2], 'audit syntax errors');
    $nested = auditPest(<<<'SOURCE'
<?php
use App\Models\User;
describe('example', function () {
    beforeEach(function () { User::factory()->create(); });
    it('saves', function ($value) { test()->with($value); })->with([true])->group('example');
    test('other', fn () => expect('it("not a test")')->toBeString());
});
class OtherTest { #[Test] public function example() {} }
SOURCE);
    check(count($nested['declarations']) === 3 && $nested['generated'] === 0, 'nested declarations');
    check($nested['calls']['User::factory'] === 1 && $nested['modifiers']['->with'] === 1, 'audit calls');
    check($nested['top_level']['Stmt_Use'] === 1 && $nested['status'] === 'review', 'audit imports');
    $unsafe = auditPest('<?php '.$examples[3][1]);
    check(!file_exists("$dir/executed") && $unsafe['status'] === 'review', 'audit executed source');
    check(auditPest('<?php '.$examples[7][1])['status'] === 'partial', 'partial migration');
    echo "ok static inventory\n";
} finally {
    foreach (['src','tests'] as $folder) {
        foreach (glob("$dir/$folder/*") as $file) unlink($file);
        if (is_dir("$dir/$folder")) rmdir("$dir/$folder");
    }
    foreach(glob("$dir/*") as $file) unlink($file);
    rmdir($dir);
}

// Public fixtures use separate Composer projects for Laravel and PHPUnit.
if (getenv('GITHUB_ACTIONS')==='true' || getenv('VERIFY_RUST_UNITS')==='1') {
    $phpunit = __DIR__.'/../baseline/vendor/autoload.php';
    $laravel = __DIR__.'/../tenancy/vendor/autoload.php';
    foreach ([
        ['verify-control.sh'],
        ['verify-datasets.sh'],
        ['verify-extensions.sh'],
        ['verify-imports.sh'],
        ['verify-fixtures.sh'],
        ['verify-parity.sh'],
        ['verify-comparisons.sh',$phpunit],
        ['verify-fakes.sh',$laravel,$phpunit],
        ['verify-octane.sh',$laravel],
    ] as $suite) {
        echo "Running $suite[0]\n";
        $proc = proc_open(['bash',...$suite],[], $pipes,__DIR__);
        check(proc_close($proc)===0,$suite[0]);
    }
}
