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
    openssl_x509_export($cert,$pem);
    expect(strlen($pem))->toBeGreaterThan(0);
    openssl_pkey_export($key,$data);
    expect(strlen($data))->toBeGreaterThan(0);
    openssl_pkcs12_export($cert,$bundle,$key,'fixture');
    expect(strlen($bundle))->toBeGreaterThan(0);
});
PHP
compile_fixture fixtures
"$dest/fixtures/run"
cat > "$dest/specs/reject.php" <<'PHP'
<?php
test('unregistered object',function(){
    $external = $this->outside();
    openssl_pkey_export($external,$data);
    expect(true)->toBeTrue();
});
PHP
compile_fixture reject
if "$dest/reject/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q 'Expected a certificate fixture from this case' "$dest/errors"
