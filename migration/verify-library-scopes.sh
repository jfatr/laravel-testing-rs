#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/boot.php" <<'PHP'
<?php
namespace Pest\Plugins\Tia;
final class WatchPatterns {
    public function matchedDirectories(): array { return ['tests']; }
}
namespace Symfony\Component\Mailer\Transport\Smtp;
class SmtpTransport { private int $pingThreshold = 10; }
PHP
cat > "$dest/ScopesTest.php" <<'PHP'
<?php
use Pest\Plugins\Tia\WatchPatterns;
use Symfony\Component\Mailer\Transport\Smtp\SmtpTransport;

test('typed SMTP property reader', function () {
    $smtp = new SmtpTransport;
    expect(Closure::bind(fn(): int => $this->pingThreshold, $smtp, SmtpTransport::class)())->toBe(10);
});
test('TIA watch patterns', function () {
    $patterns = new WatchPatterns;
    expect($patterns->matchedDirectories())->toBe(['tests']);
});
PHP
php migration/unit.php "$dest/ScopesTest.php" "$dest/suite" || { cat "$dest/suite/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/suite/tests.rs" -o "$dest/suite/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/suite/run"
sed 's/pingThreshold/otherField/' "$dest/ScopesTest.php" > "$dest/rejected.php"
status=0
php migration/unit.php "$dest/rejected.php" "$dest/rejected" || status=$?
test "$status" = 2
grep -q 'application scope required' "$dest/rejected/report.json"
