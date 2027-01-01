#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
mkdir "$dest/helpers" "$dest/specs"
cat > "$dest/helpers/paths.php" <<'PHP'
<?php
function helperLocation(): string { return basename(__DIR__); }
PHP
cat > "$dest/specs/paths.php" <<'PHP'
<?php
test('paths follow the declaring source',function(){
    expect(basename(__FILE__))->toBe('paths.php');
    expect(basename(__DIR__))->toBe('specs');
    expect(helperLocation())->toBe('helpers');
});
PHP
cat > "$dest/context.php" <<'PHP'
<?php
namespace App {
    trait Samples {
        protected static function number(): int { return 7; }
    }
}
namespace {
function class_uses_recursive(object $object): array { return class_uses($object); }
return new class {
    use \App\Samples;
    public static function unrelated(): int { return 1; }
    public function outside() { return openssl_pkey_new(['private_key_bits'=>2048]); }
};
}
PHP
export RANDFILE="$dest/random-state"
export UNIT_BOOTSTRAP="$dest/context.php"
compile_fixture() {
    php migration/unit.php "$dest/specs/$1.php" "$dest/$1" "$dest/helpers/paths.php"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_fixture paths
"$dest/paths/run"
cat > "$dest/specs/trait.php" <<'PHP'
<?php
use App\Samples;
uses(Samples::class);
final class SampleProbe {
    use Samples;
    public static function sample(): int { return self::number(); }
}
final class SampleStream {
    public function stream_open(string $path,string $mode,int $options,?string &$opened): bool { return true; }
    public function stream_read(int $length): string { return 'sample'; }
    public function stream_eof(): bool { return true; }
}
function captureFailure(bool $fail): ?Throwable {
    $caught = null;
    try {
        if ($fail) throw new DomainException('failure');
    } catch (DomainException $error) {
        $caught = $error;
    }
    return $caught;
}
function tryValue(bool $fail): int {
    try {
        if ($fail) throw new DomainException('failure');
        return 2;
    } catch (DomainException $error) {
        return 3;
    }
}
test('declared fixture',function(){
    expect(static::number())->toBe(7);
    expect(self::number())->toBe(7);
    expect(tryValue(false))->toBe(2);
    expect(tryValue(true))->toBe(3);
    expect(captureFailure(false))->toBeNull();
    expect(captureFailure(true))->toBeInstanceOf(DomainException::class);
    $label = 'probe';
    expect(SampleProbe::sample(),"testing {$label}")->toBe(7);
    expect((new SampleStream)->stream_read(6))->toBe('sample');
});
PHP
compile_fixture trait
"$dest/trait/run"
sed 's/expect(static::number()/expect(static::unrelated()/' "$dest/specs/trait.php" > "$dest/specs/other.php"
compile_fixture other
if "$dest/other/run" > "$dest/method-errors" 2>&1; then exit 1; fi
grep -q 'Expected a method from a declared test trait' "$dest/method-errors"
if ! php -r 'exit(extension_loaded("openssl") ? 0 : 1);'; then exit 0; fi
cat > "$dest/specs/fixtures.php" <<'PHP'
<?php
test('ephemeral certificate',function(){
    $key = openssl_pkey_new(['private_key_type'=>OPENSSL_KEYTYPE_RSA,'private_key_bits'=>2048]);
    expect(openssl_pkey_get_details($key)['bits'])->toBe(2048);
    $request = openssl_csr_new(['commonName'=>'example.invalid'],$key);
    $cert = openssl_csr_sign($request,null,$key,1,['digest_alg'=>'sha256']);
    $named = openssl_csr_sign($request,null,$key,days: 1);
    expect($named)->not->toBeFalse();
    openssl_x509_export($cert,$pem);
    expect(openssl_x509_parse($pem)['subject']['CN'])->toBe('example.invalid');
    $public = openssl_pkey_get_details($key)['key'];
    openssl_sign('fixture',$signature,$key,OPENSSL_ALGO_SHA256);
    expect(openssl_verify('fixture',$signature,$public,OPENSSL_ALGO_SHA256))->toBe(1);
    expect(openssl_verify('other',$signature,$public,OPENSSL_ALGO_SHA256))->toBe(0);
    expect(strlen($pem))->toBeGreaterThan(0);
    openssl_pkey_export($key,$data);
    expect(strlen($data))->toBeGreaterThan(0);
    openssl_pkcs12_export($cert,$bundle,$key,'fixture');
    expect(strlen($bundle))->toBeGreaterThan(0);
    expect(openssl_pkcs12_read($bundle,$parts,'fixture'))->toBeTrue();
    expect(openssl_pkcs12_export($parts['cert'],$copy,$parts['pkey'],'1234'))->toBeTrue();
    expect(openssl_pkcs12_read($copy,$again,'1234'))->toBeTrue();
    expect($again['cert'])->toBe($parts['cert']);
    $pair = sodium_crypto_sign_keypair();
    expect(strlen(sodium_crypto_sign_publickey($pair)))->toBe(32);
    $signed = sodium_crypto_sign_detached('sample',sodium_crypto_sign_secretkey($pair));
    expect(strlen($signed))->toBe(64);
});
final class BrokenTestStream {
    public $context;
    public function stream_open(string $path,string $mode,int $options,?string &$opened): bool { return true; }
    public function stream_read(int $count): string { throw new RuntimeException('sample read failure'); }
    public function stream_eof(): bool { return false; }
}
test('local read failure',function(){
    stream_wrapper_register('brokenfixture',BrokenTestStream::class);
    $stream=fopen('brokenfixture://sample','rb');
    expect(fn()=>fread($stream,1))->toThrow(RuntimeException::class,'sample read failure');
    stream_wrapper_unregister('brokenfixture');
});
PHP
openssl req -x509 -newkey rsa:2048 -nodes -keyout /dev/null -days 1 -subj /CN=committed.invalid -out "$dest/public.pem" 2> /dev/null
{
    printf "test('a public certificate in PEM text',function(){\n    \$pem = <<<'PEM'\n"
    cat "$dest/public.pem"
    printf "PEM;\n    expect(openssl_x509_parse(\$pem.\"\\\\n\")['subject']['CN'])->toBe('committed.invalid');\n});\n"
} >> "$dest/specs/fixtures.php"
# A bundle that the test did not make, and bytes that are not one.
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$dest/bundle.key" -days 1 -subj /CN=bundle.invalid -out "$dest/bundle.pem" 2> /dev/null
openssl pkcs12 -export -inkey "$dest/bundle.key" -in "$dest/bundle.pem" -passout pass:fixture -out "$dest/bundle.p12"
cat >> "$dest/specs/fixtures.php" <<PHP
test('a certificate bundle from elsewhere',function(){
    expect(openssl_pkcs12_read(base64_decode('$(base64 < "$dest/bundle.p12" | tr -d '\n')'),\$parts,'fixture'))->toBeTrue();
    expect(openssl_x509_parse(\$parts['cert'])['subject']['CN'])->toBe('bundle.invalid');
    expect(openssl_pkcs12_read('outside',\$none,'fixture'))->toBeFalse();
    \$kept = ['x'];
    expect(openssl_pkcs12_read('outside',\$kept,'fixture'))->toBeFalse();
    expect(\$kept)->toBe(['x']);
});
PHP
# A private key written in the test, and one that a function of the test returns.
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$dest/private.pem" 2> /dev/null
{
    printf "function writtenKey(): string {\n    return <<<'PEM'\n"
    cat "$dest/private.pem"
    printf "PEM.\"\\n\";\n}\n"
    cat <<'PHP'
test('a private key in PEM text',function(){
    expect(openssl_sign('fixture',$signature,writtenKey(),OPENSSL_ALGO_SHA256))->toBeTrue();
    expect(strlen($signature))->toBe(256);
});
test('a variable with a lower case name',function(){
    $before = getenv('sample_proxy');
    expect($before)->toBeFalse();
    putenv('sample_proxy=http://proxy.test:3128');
    expect(getenv('sample_proxy'))->toBe('http://proxy.test:3128');
    putenv('sample_proxy');
    expect(getenv('sample_proxy'))->toBeFalse();
});
test('a switch with the name of a credential',function(){
    expect(getenv('SAMPLE_PRIVATE_NETWORKS'))->toBe('false');
    $_SERVER['SAMPLE_PRIVATE_NETWORKS'] = 'on';
    expect($_SERVER['SAMPLE_PRIVATE_NETWORKS'])->toBe('on');
});
PHP
} >> "$dest/specs/fixtures.php"
compile_fixture fixtures
SAMPLE_PRIVATE_NETWORKS=false "$dest/fixtures/run"
cat > "$dest/specs/reject.php" <<'PHP'
<?php
test('unregistered object',function(){
    $external = $this->outside();
    openssl_pkey_export($external,$data);
    expect(true)->toBeTrue();
});
test('unregistered pair',function(){
    expect(sodium_crypto_sign_publickey('outside'))->toBeString();
});
test('certificate by its path',function(){
    expect(openssl_x509_parse('file:///outside.pem'))->toBeFalse();
});
test('private key by its path',function(){
    openssl_sign('fixture',$signature,'file:///outside.pem',OPENSSL_ALGO_SHA256);
    expect($signature)->toBe('');
});
test('credential of the host',function(){
    expect(getenv('sample_api_token'))->toBe('host');
});
test('unregistered protocol',function(){
    expect(fopen('outsidefixture://sample','rb'))->toBeFalse();
});
PHP
compile_fixture reject
if sample_api_token=host "$dest/reject/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 6 failed' "$dest/errors"
test "$(grep -c 'Expected a certificate fixture from this case' "$dest/errors")" -ge 2

grep -q 'Expected a local signing pair' "$dest/errors"
grep -q 'Expected a case-local certificate' "$dest/errors"
grep -q 'Not a fixture protocol' "$dest/errors"
grep -q 'Expected a test variable' "$dest/errors"
grep -q 'Expected a test variable' "$dest/errors"

cat > "$dest/jobs.php" <<'PHP'
<?php
namespace Illuminate\Contracts\Queue { interface ShouldQueue {} }
namespace App\Jobs {
    final class Sample implements \Illuminate\Contracts\Queue\ShouldQueue {
        private string $currentAt='2020-01-02';
        private ?string $priorAt;
        public function prior(): ?string { return $this->priorAt; }
    }
}
PHP
cat > "$dest/specs/job.php" <<'PHP'
<?php
use App\Jobs\Sample;
test('legacy field',function(){
    $wire=serialize(new Sample());
    $previous=preg_replace_callback('/s:(\d+):"\x00([^\x00]+)\x00currentAt";s:10:"2020-01-02";/',
        fn(array $m): string=>'s:'.(strlen($m[2])+9).":\"\x00{$m[2]}\x00priorAt\";s:10:\"2020-01-03\";",$wire);
    $job=unserialize($previous);
    expect($job->prior())->toBe('2020-01-03');
});
PHP
compile_fixture job
UNIT_BOOTSTRAP="$dest/jobs.php" "$dest/job/run"
sed 's/2020-01-03/invalid!!!/g' "$dest/specs/job.php" > "$dest/specs/invalid.php"
compile_fixture invalid
if UNIT_BOOTSTRAP="$dest/jobs.php" "$dest/invalid/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q 'Expected a local queued job' "$dest/errors"

cat > "$dest/helpers/checks.php" <<'PHP'
<?php
declare(strict_types=1);
namespace Tests\Support\Traits;
use Closure as Transform;
trait Measurements {
    protected function assertReading(int $raw, Transform $convert, int $wanted): void {
        $converted = $convert($raw);
        expect($this->magnitude($converted))->toBe($wanted, 'reading mismatch');
    }
    private function magnitude(int $n): int {
        expect($n)->not->toBe(0);
        return $n < 0 ? -$n : $n;
    }
}
PHP
cat > "$dest/check-context.php" <<'PHP'
<?php
require __DIR__.'/helpers/checks.php';
function class_uses_recursive(object $object): array { return class_uses($object); }
return new class {
    use \Tests\Support\Traits\Measurements;
};
PHP
export UNIT_BOOTSTRAP="$dest/check-context.php"
cat > "$dest/specs/readings.php" <<'PHP'
<?php
use Tests\Support\Traits\Measurements;
uses(Measurements::class);
function readings(): array {
    return ['up'=>[3,fn(int $n): int => $n + 1,4],'down'=>[1,fn(int $n): int => $n - 3,2]];
}
test('trait assertion',function(int $n, Closure $convert, int $wanted) {
    $this->assertReading($n,$convert,wanted: $wanted);
})->with(fn(): array => readings());
PHP
compile_readings() {
    php migration/unit.php "$dest/specs/$1.php" "$dest/$1" "$dest/helpers/checks.php" || { cat "$dest/$1/report.json"; exit 1; }
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_readings readings
UNIT_REPORT_CHECKS=1 "$dest/readings/run" --nocapture --test-threads=1 2>"$dest/checks" || { cat "$dest/checks"; exit 1; }
test "$(grep -c ': 2 checks' "$dest/checks")" = 2
sed -e 's/+ 1,4/+ 1,5/' -e 's/- 3,2/- 1,2/' "$dest/specs/readings.php" > "$dest/specs/incorrect.php"
compile_readings incorrect
if "$dest/incorrect/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 2 failed' "$dest/errors"
grep -q 'reading mismatch' "$dest/errors"
grep -q 'toBe at PHP line' "$dest/errors"
sed 's/^};$/    public function assertReading(...$args): void {} };/g' "$dest/check-context.php" > "$dest/override.php"
if UNIT_BOOTSTRAP="$dest/override.php" "$dest/readings/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q 'Test trait method changed' "$dest/errors"

export ARCH_CONTEXT="$PWD/migration/unit/architecture-context.php"
export UNIT_BOOTSTRAP="$dest/arch-boot.php"
cat > "$dest/arch-boot.php" <<'PHP'
<?php
require getenv('ARCH_CONTEXT');
require __DIR__.'/helpers/limits.php';
PHP
cat > "$dest/helpers/limits.php" <<'PHP'
<?php
namespace Tests\Support\Arch;
use function expect;
final class Limits {
    public static function scan(array $files, callable $measure): array {
        return array_map($measure,$files);
    }
    public static function size(string $name): int { return strlen($name); }
    public static function assertSizes(array $sizes, int $limit = 3): void {
        if ($limit < 0) return;
        $long = $short = $blank = [];
        foreach ($sizes as $length) {
            if ($length > $limit) $long[] = $length;
            elseif (!$length) $blank[] = $length;
            elseif ($length < $limit) $short[] = $length;
        }
        expect($long)->toBeEmpty("over $limit");
        expect($short)->toBeEmpty("below $limit");
        expect($blank)->toBeEmpty('empty name');
    }
    public static function assertMixed(array $sizes): void {
        expect($sizes)->toBeArray();
        expect($sizes)->toBeEmpty();
    }
}
PHP
cat > "$dest/specs/sizes.php" <<'PHP'
<?php
use Tests\Support\Arch\Limits;
test('architecture checks',function() {
    $sizes = Limits::scan(['abc','xyz'],Limits::size(...));
    Limits::assertSizes($sizes);
    Limits::assertSizes([2],limit: 2);
});
PHP
compile_limits() {
    php migration/unit.php "$dest/specs/$1.php" "$dest/$1" "$dest/helpers/limits.php" || { cat "$dest/$1/report.json"; exit 1; }
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_limits sizes
UNIT_REPORT_CHECKS=1 "$dest/sizes/run" --nocapture 2>"$dest/checks" || { cat "$dest/checks"; exit 1; }
grep -q 'case_0: 6 checks' "$dest/checks"
cat > "$dest/specs/bad-sizes.php" <<'PHP'
<?php
use Tests\Support\Arch\Limits;
test('too long',function(){ Limits::assertSizes([4]); });
test('too short',function(){ Limits::assertSizes([2]); });
test('empty',function(){ Limits::assertSizes([0]); });
test('early return',function(){ Limits::assertSizes([], -1); });
PHP
compile_limits bad-sizes
if "$dest/bad-sizes/run" > "$dest/errors" 2>&1; then exit 1; fi
for detail in '0 passed; 4 failed' 'over 3' 'below 3' 'empty name' 'Unexpected architecture assertion count'; do
    grep -q "$detail" "$dest/errors" || { cat "$dest/errors"; exit 1; }
done
sed 's/::assertSizes/::assertMixed/g' "$dest/specs/sizes.php" > "$dest/specs/mixed.php"
status=0
php migration/unit.php "$dest/specs/mixed.php" "$dest/mixed" "$dest/helpers/limits.php" || status=$?
test "$status" = 2
test ! -f "$dest/mixed/tests.rs"
echo '// changed since translation' >> "$dest/helpers/limits.php"
if "$dest/sizes/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q 'Architecture helper changed' "$dest/errors"
# The exporter hardcodes /tmp. A collision, an unissued name or a directory
# replaced after creation must never authorize cleanup.
cat > "$dest/temporary-directory.php" <<'PHP'
<?php
namespace Ramsey\Uuid;
use PestRustUnit\TemporaryFiles;
interface UuidInterface {}
final class Uuid implements UuidInterface {
    private function __construct(private string $id) {}
    public static function uuid7(): self { return new self(bin2hex(random_bytes(16))); }
    public function __toString(): string { return $this->id; }
}
$octaneStream = [];
$reuseSession = true;
require 'migration/unit/adapter.php';
function rejected(\Closure $attempt): void {
    try { $attempt(); } catch (\Error $error) { return; }
    throw new \RuntimeException('Expected directory guard to reject operation');
}
$path = '/tmp/'.TemporaryFiles::freshUuid().'.csv';
if (TemporaryFiles::remove($path,true)!==false || !TemporaryFiles::makeDirectory($path)) exit(1);
try {
    rename($path,$path.'.original');
    mkdir($path,0700);
    rejected(fn()=>TemporaryFiles::removeDirectory($path,true));
    rmdir($path);
    rename($path.'.original',$path);
    if (!TemporaryFiles::removeDirectory($path,true)) exit(1);
    rejected(fn()=>TemporaryFiles::makeDirectory($path));
} finally {
    if (is_dir($path)) rmdir($path);
    if (is_dir($path.'.original')) rmdir($path.'.original');
}
$collision = '/tmp/'.TemporaryFiles::freshUuid().'.csv';
$handle = fopen($collision,'x');
if (!$handle) exit(1);
try {
    rejected(fn()=>TemporaryFiles::remove($collision,true));
    rejected(fn()=>TemporaryFiles::makeDirectory($collision));
    if (!is_file($collision)) exit(1);
} finally {
    fclose($handle);
    unlink($collision);
}
PHP
php "$dest/temporary-directory.php"
# An application keeps its /tmp directory between runs and makes one inside for each job.
# Only the job made since this process started is the case's own.
kept="$(mktemp -d /tmp/unit-kept.XXXXXX)"
mkdir "$kept/old"
sleep 1.1
mkdir "$dest/kept-batch"
echo '<?php TemporaryFiles::write();' > "$dest/kept-batch/bindings.php"
cat > "$dest/kept-directory.php" <<'PHP'
<?php
namespace Ramsey\Uuid;
use PestRustUnit\TemporaryFiles;
$octaneStream = [];
$reuseSession = true;
require 'migration/unit/adapter.php';
[, $kept, $batch] = $argv;
function rejected(string $path): void {
    try { TemporaryFiles::check($path); } catch (\Error $error) { return; }
    throw new \RuntimeException("Expected the file guard to reject $path");
}
TemporaryFiles::observe($batch);
mkdir($kept.'/new');
TemporaryFiles::check($kept.'/new/document.pdf');
file_put_contents($kept.'/new/document.pdf','new');
TemporaryFiles::check($kept.'/new/document.pdf');
file_put_contents($kept.'/old/document.pdf','old');
symlink($kept.'/old',$kept.'/link');
symlink($kept.'/old/document.pdf',$kept.'/new/link.pdf');
link($kept.'/old/document.pdf',$kept.'/new/hard.pdf');
foreach (['/document.pdf','/old/document.pdf','/new/../old/document.pdf','/link/document.pdf','/new/link.pdf','/new/hard.pdf','/new/..'] as $path)
    rejected($kept.$path);
PHP
status=0
php "$dest/kept-directory.php" "$kept" "$dest/kept-batch" || status=$?
rm -rf "$kept"
test "$status" = 0
# An error of the test names the test. getFile() of anything else stays what it is.
cat > "$dest/throwing-file.php" <<'PHP'
<?php
$octaneStream = [];
$reuseSession = true;
require 'migration/unit/adapter.php';
$own = dirname((new ReflectionFunction('PestRustUnit\throwingFile'))->getFileName());
$download = new ArrayObject;
foreach ([[$own.'/bindings.php','test.php'],[$own.'/expressions/0a.php','test.php'],
    ['/app/expressions/0a.php','/app/expressions/0a.php'],[$download,$download]] as [$file,$want])
    if (PestRustUnit\throwingFile($file,'test.php')!==$want) exit(1);
PHP
php "$dest/throwing-file.php"
