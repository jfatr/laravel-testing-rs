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
    expect(echoString('u!@~'))->toBe('u!@~');
    expect(echoString("a b\n\t"))->toBe("a b\n\t");
    expect(echoString(str_repeat('x',512)))->toBe(str_repeat('x',512));
    expect(echoString(str_repeat('x',513)))->toBe(str_repeat('x',513));
    $mapped = array_map(static fn(int $i): string => 'n'.$i, [-3,0,42]);
    expect(implode(',', $mapped))->toBe('n-3,n0,n42');
    $body = "\0bin".str_repeat("\xff",100000);
    expect(strlen($body))->toBe(100004);
    expect(substr($body,0,5))->toBe("\0bin\xff");
    $html = str_repeat("<br>\0",40000);
    expect(substr($html,-6))->toBe("\0<br>\0");
    expect(substr($html.'!',-2))->toBe("\0!");
    $zeros = str_repeat("\0",8193);
    expect(strlen($zeros))->toBe(8193);
    expect(substr($zeros,0,2))->toBe("\0\0");
});
test('PHP still coerces non-strings',function () {
    expect(echoString(42))->toBe('42');
});
PHP
echo '<?php return new stdClass;' > "$dest/boot.php"
php migration/unit.php "$dest/strings.php" "$dest/out"
grep -q 'app.scalar("int"' "$dest/out/tests.rs"
grep -q 'app.scalar("string"' "$dest/out/tests.rs"
cat >> "$dest/out/tests.rs" <<'RS'

#[test]
fn round_trip_every_byte() -> Result<()> {
    let v = Text((0..=255).collect());
    let mut buffer = String::new();
    v.encode(&mut buffer);
    assert_eq!(buffer.len(), 514);
    assert_eq!(Value::decode(&mut buffer.split_ascii_whitespace(), 0)?, v);
    for byte in 0u8..=255 {
        let v = Text(vec![byte; 3]);
        buffer.clear();
        v.encode(&mut buffer);
        assert_eq!(buffer.starts_with('u'),byte.is_ascii_graphic());
        assert_eq!(Value::decode(&mut buffer.split_ascii_whitespace(),0)?,v);
    }
    for n in [0,1,512,513] {
        let v=Text(vec![b'!';n]);
        buffer.clear();
        v.encode(&mut buffer);
        assert_eq!(buffer.starts_with('u'),(1..=512).contains(&n));
        assert_eq!(Value::decode(&mut buffer.split_ascii_whitespace(),0)?,v);
    }
    for invalid in ["u","u\x00","u\x7f",&format!("u{}", "a".repeat(513))] {
        assert!(Value::decode(&mut invalid.split(' '),0).is_err());
    }
    for byte in [0u8, 32, 255] {
        let run = Text(vec![byte; 8193]);
        buffer.clear();
        run.encode(&mut buffer);
        assert!(buffer.starts_with('b'));
        assert_eq!(Value::decode(&mut buffer.split_ascii_whitespace(), 0)?, run);
        let mut mixed = vec![byte; 8193];
        mixed[8192] ^= 1;
        buffer.clear();
        Text(mixed.clone()).encode(&mut buffer);
        assert!(buffer.starts_with('s'));
        assert_eq!(Value::decode(&mut buffer.split_ascii_whitespace(), 0)?, Text(mixed));
    }
    for data in [b"abc\0\xff".repeat(20000), [b"short".to_vec(),vec![0xff;90000]].concat()] {
        let v = Text(data.clone());
        buffer.clear();
        v.encode(&mut buffer);
        assert!(buffer.starts_with('p'));
        assert!(buffer.len() < 4096);
        assert_eq!(Value::decode(&mut buffer.split_ascii_whitespace(),0)?,v);
        let mut changed=data;
        *changed.last_mut().unwrap() ^= 1;
        buffer.clear();
        Text(changed).encode(&mut buffer);
        assert!(buffer.starts_with('s'));
    }
    // What is longer than the old limits arrives whole, up to the one of both sides.
    for (word, byte, len) in [("baa16777217", 0xaa, 16_777_217), ("p33554433::bb", 0xbb, 33_554_433)] {
        assert!(Value::decode(&mut word.split_ascii_whitespace(), 0)? == Text(vec![byte; len]));
    }
    for invalid in ["p65536::", "p268435457::aa", "p65536:f:aa", "p65536::yy","p65536::aaa","s0", "sxx", "s12zz", "bzz1024", "bff1", "baa268435457"] {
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
