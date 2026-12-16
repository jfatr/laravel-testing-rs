#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/strings.php" <<'PHP'
<?php
function echoString(string $input): string { return $input; }
test('binary, empty and numeric strings',function () {
    expect(echoString("\0\xff\x01"))->toBe("\0\xff\x01");
    expect(echoString(''))->toBe('');
    expect(echoString('001'))->toBe('001');
});
test('PHP still coerces non-strings',function () {
    expect(echoString(42))->toBe('42');
});
PHP
echo '<?php return new stdClass;' > "$dest/boot.php"
php migration/unit.php "$dest/strings.php" "$dest/out"
grep -q 'app.scalar("string"' "$dest/out/tests.rs"
cat >> "$dest/out/tests.rs" <<'RS'

#[test]
fn round_trip_every_byte() -> Result<()> {
    let v = Text((0..=255).collect());
    let mut buffer = String::new();
    v.encode(&mut buffer);
    assert_eq!(buffer.len(), 514);
    assert_eq!(Value::decode(&mut buffer.split_ascii_whitespace(), 0)?, v);
    for invalid in ["s0", "sxx", "s12zz"] {
        assert!(Value::decode(&mut invalid.split_ascii_whitespace(), 0).is_err());
    }
    Ok(())
}
RS
rustc --edition=2021 --test -Dwarnings "$dest/out/tests.rs" -o "$dest/out/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/out/run"
# A non-string still goes through the PHP binding in the caller's strict mode.
sed '1a\
declare(strict_types=1);
' "$dest/strings.php" > "$dest/strict.php"
php migration/unit.php "$dest/strict.php" "$dest/strict"
rustc --edition=2021 --test -Dwarnings "$dest/strict/tests.rs" -o "$dest/strict/run"
if UNIT_BOOTSTRAP="$dest/boot.php" "$dest/strict/run" > "$dest/error" 2>&1; then exit 1; fi
grep -q '1 passed; 1 failed' "$dest/error"
grep -q 'TypeError' "$dest/error"
