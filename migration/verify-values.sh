#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
# Supply Composer autoload with Guzzle PSR-7, Symfony Mime, PHP IMAP and AWS SDK.
export UNIT_BOOTSTRAP="$1"
cat > "$dest/values.php" <<'PHP'
<?php
use GuzzleHttp\Psr7\Response;
use Symfony\Component\Mime\Email;
use Webklex\PHPIMAP\Support\AttachmentCollection;
use Aws\Result;
test('reads byte offsets from strings and nested arrays',function () {
    $values = ['abc', ['xyz']];
    expect($values[0][0])->toBe('a');
    expect($values[0][-1])->toBe('c');
    expect($values[1][0])->toBe('xyz');
});
test('keeps strict membership, sparse keys and PHP coercion',function () {
    $values = [2 => 'two', 0 => 'zero', 1 => 'one'];
    $i = 0;
    expect($values[$i])->toBe('zero');
    expect(in_array('2', [2], true))->toBeFalse();
    expect(in_array('2', [2], false))->toBeTrue();
    expect(is_array($values))->toBeTrue();
    expect('a'.'b')->toBe('ab');
    expect('a' . 2)->toBe('a2');
    expect('2' + 1)->toBe(3);
});
test('reads value objects without sending a request',function () {
    $response = new Response(202,['X-Count'=>'3']);
    expect($response->getStatusCode())->toBe(202);
    expect($response->getHeaderLine('X-Count'))->toBe('3');
    $message = (new Email)->subject('local test');
    expect($message->getSubject())->toBe('local test');
    expect((new AttachmentCollection([]))->count())->toBe(0);
    $result = new Result(['count'=>3]);
    expect($result->get('count'))->toBe(3);
});
PHP
php migration/unit.php "$dest/values.php" "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
