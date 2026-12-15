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
