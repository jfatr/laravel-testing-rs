#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_AUTOLOAD="${1:?autoload.php with PhpParser}"
cat > "$dest/boot.php" <<'PHP'
<?php
require getenv('UNIT_AUTOLOAD');
PHP
export UNIT_BOOTSTRAP="$dest/boot.php"
cat > "$dest/ChildrenTest.php" <<'PHP'
<?php
test('read process id',function() {
    $p = proc_open([PHP_BINARY,'-r','echo getmypid();'],[1=>['pipe','w']],$pipes);
    $pid = (int) stream_get_contents($pipes[1]);
    fclose($pipes[1]);
    expect(proc_close($p))->toBe(0);
    expect($pid)->toBeGreaterThan(0);
});
test('terminate owned child',function() {
    $p = proc_open([PHP_BINARY,'-r','sleep(60);'],[],$pipes);
    try { expect(proc_get_status($p)['pid'])->toBeGreaterThan(0); }
    finally { proc_terminate($p); proc_close($p); }
});
test('private directory link',function(){
    $folder = sys_get_temp_dir().'/target';
    $link = sys_get_temp_dir().'/link';
    @mkdir($folder,0700,true);
    file_put_contents($folder.'/data','safe');
    touch($folder,time()-600);
    symlink($folder,$link);
    touch($link,time()-600);
    @unlink($link);
    expect(file_get_contents($folder.'/data'))->toBe('safe');
});
test('loopback port',function() {
    $serverScript = <<<'CODE'
        $server = stream_socket_server("tcp://127.0.0.1:0");
        echo explode(":", stream_socket_get_name($server,false))[1], PHP_EOL;
        $client = @stream_socket_accept($server,0);
        if (!$client) { exit; }
        while (($line = fgets($client)) !== false) {
            [$tag,$op] = array_pad(explode(" ",trim($line),3),2,"");
            if ($op==="end") { fwrite($client,"$tag OK\r\n"); break; }
            elseif ($op==="next") { usleep(1); continue; }
            else { $acc .= $line; }
        }
        CODE;
    $process = proc_open([PHP_BINARY,'-r',$serverScript],[1=>['pipe','w']],$pipes);
    $port = (int) trim((string) fgets($pipes[1]));
    expect(proc_close($process))->toBe(0);
    expect($port)->toBeGreaterThan(0);
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1" || { cat "$dest/$1/report.json"; exit 1; }
    rustc --test --edition=2021 -Dwarnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite ChildrenTest
"$dest/ChildrenTest/run"
sed 's/127.0.0.1:0/0.0.0.0:0/' "$dest/ChildrenTest.php" > "$dest/Rejected.php"
compile_suite Rejected
if "$dest/Rejected/run" --exact case_3 > "$dest/negative" 2>&1; then exit 1; fi
grep -q 'Unsupported loopback fixture' "$dest/negative"
cat > "$dest/probe.php" <<'PHP'
<?php
namespace App;
require getenv('UNIT_AUTOLOAD');
final class Sample {
    public static function isolatedCommand(array $cmd,string $value): array {
        return ['/usr/bin/env','-i','TEST_PROBE='.$value,...$cmd];
    }
}
PHP
cat > "$dest/ProbeTest.php" <<'PHP'
<?php
use Symfony\Component\Process\Process;
test('only artificial values reach the command',function(){
    $_ENV['SECRET_SAMPLE'] = 'example';
    $_SERVER['SECRET_SAMPLE'] = 'example';
    $probe = new Process(App\Sample::isolatedCommand(['/usr/bin/env'],'ok'));
    $probe->run();
    expect(trim($probe->getOutput()))->toBe('TEST_PROBE=ok');
    unset($_ENV['SECRET_SAMPLE'],$_SERVER['SECRET_SAMPLE']);
});
PHP
compile_suite ProbeTest
UNIT_BOOTSTRAP="$dest/probe.php" "$dest/ProbeTest/run"
echo 'return new stdClass;' >> "$dest/boot.php"
cat > "$dest/CallbackTest.php" <<'PHP'
<?php
beforeEach(function(){
    $this->assertNumber = function(int $number): void { expect($number)->toBe(5); };
});
test('callback',function(){ ($this->assertNumber)(5); });
test('failure',function(){ ($this->assertNumber)(6); });
PHP
compile_suite CallbackTest
"$dest/CallbackTest/run" --exact case_0
if "$dest/CallbackTest/run" --exact case_1 > "$dest/failed" 2>&1; then exit 1; fi
grep -q 'case_1 .*FAILED' "$dest/failed"
