//! The PHP that `cargo laravel-test suite rust` evaluates in Rust (migration/unit/backend.rs) gives
//! what PHP gives. Each expression runs with random small values in both; the evaluator may answer
//! "needs PHP", but never another value. It needs `php` on PATH.
//!
//! `PHP_FUNCTIONS_CASES` is the number of cases of each expression, and `PHP_FUNCTIONS_SEED` the
//! seed: a longer search is `PHP_FUNCTIONS_CASES=100000 cargo test --test php_functions`.
#![allow(dead_code, unused, clippy::all)]

include!("../migration/unit/runtime.rs");
include!("../migration/unit/testing.rs");
include!("../migration/unit/backend.rs");

// What `suite rust` writes for an application (src/suite/rust.rs, migration/runner/factories.php).
mod helpers {
    pub fn helpers() -> Vec<(&'static str, super::rust_backend::Helper)> {
        Vec::new()
    }
}
mod factories {
    use super::rust_backend::ModelInfo;
    const MODEL: ModelInfo = ModelInfo {
        class: "",
        table: "",
        key: "id",
        route_key: None,
        key_type: "int",
        created_at: None,
        updated_at: None,
        defaults: &[],
        relations: &[],
        children: &[],
        parents: &[],
        events: &[],
        scopes: &[],
        php_casts: &[],
        factory: None,
        states: &[],
    };
    pub static MODELS: &[ModelInfo] = &[
        ModelInfo {
            class: "App\\Models\\Author",
            table: "authors",
            children: &[("posts", "App\\Models\\Post", "author_id", "id")],
            ..MODEL
        },
        ModelInfo {
            class: "App\\Models\\Post",
            table: "posts",
            parents: &[("author", "App\\Models\\Author", "author_id", "id")],
            ..MODEL
        },
    ];
    pub static TOKEN_MODEL: &str = "";
    pub static ENUMS: &[(&str, &str, &str)] = &[];
    pub static ANCESTORS: &[(&str, &[&str])] = &[];
    pub static QUEUED_LISTENERS: &[&str] = &[];
}
mod signatures {
    pub static SIGNATURES: &[(&str, &[(&str, &str)])] = &[];
}
mod php_env {
    pub static APP_KEY: Option<&str> = None;
    pub static APP_CIPHER: Option<&str> = None;
}
pub static PHP_FUNCTIONS: &[&str] = &[];

/// Values of one kind, small so that a difference reads at a glance and the odd ones come up.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }

    fn join(&mut self, parts: &[&str], most: usize) -> Value {
        let count = self.below(most + 1);
        text(&(0..count).map(|_| self.pick(parts)).collect::<String>())
    }

    fn scalar(&mut self) -> Value {
        match self.below(8) {
            0 => Null,
            1 => Bool(self.below(2) == 1),
            2 => Int(self.pick(&[0, 1, -1, 2, 10, 1234567, i64::MAX])),
            3 => Float(self.pick(&[
                0.0,
                -0.0,
                1.0,
                0.5,
                -1.5,
                0.1,
                0.1 + 0.2,
                1234567.891,
                1e15,
                1e17,
                1e20,
                -1e19,
                1e-5,
                1e300,
            ])),
            4 | 5 => self.value('n'),
            _ => self.value('s'),
        }
    }

    fn array(&mut self, item: fn(&mut Self) -> Value) -> Value {
        let named = self.below(3);
        Array(
            (0..self.below(4))
                .map(|index| {
                    let key = match named {
                        0 => text(["a", "b", "c"][index]),
                        1 if index == 0 => text("a"),
                        1 => Int(index as i64 + 4),
                        _ => Int(index as i64),
                    };
                    (key, item(self))
                })
                .collect(),
        )
    }

    fn value(&mut self, kind: char) -> Value {
        const TEXT: &[&str] = &[
            "a",
            "B",
            "1",
            "0",
            " ",
            "-",
            ".",
            "é",
            "Ñ",
            "/",
            "\n",
            "\"",
            "_",
            "e",
            "\u{1f600}",
        ];
        match kind {
            // Text; bytes that may not be UTF-8; numeric strings; numbers; anything; arrays of anything.
            's' => self.join(TEXT, 4),
            'b' => match self.value('s') {
                Text(mut bytes) => {
                    if self.below(4) == 0 {
                        bytes.push(self.pick(&[0, 0xff, 0xc3, 0x7f, 0x0c, 0x0b]));
                    }
                    Text(bytes)
                }
                other => other,
            },
            'n' => self.join(
                &[
                    "1",
                    "0",
                    "2",
                    "-",
                    ".",
                    " ",
                    "a",
                    "e",
                    "5",
                    "+",
                    "9223372036854775808",
                    "\n",
                ],
                4,
            ),
            'i' => Int(self.below(7) as i64 - 3),
            'm' => {
                if self.below(2) == 0 {
                    self.value('i')
                } else {
                    Float(self.pick(&[0.0, 1.0, 0.5, -1.5]))
                }
            }
            'x' => self.scalar(),
            'l' => self.array(Self::scalar),
            'L' => self.array(|random| random.array(Self::scalar)),
            'M' => self.array(|random| random.value('m')),
            'v' => {
                if self.below(3) == 0 {
                    self.value('l')
                } else {
                    self.scalar()
                }
            }
            'k' => self.pick(&[
                text("a"),
                text("0"),
                text("1"),
                text("01"),
                text("-0"),
                text(""),
                Int(0),
                Int(1),
                Int(5),
                Null,
                Bool(true),
            ]),
            'j' => self.join(
                &[
                    "{",
                    "}",
                    "[",
                    "]",
                    "\"",
                    "a",
                    ":",
                    ",",
                    "1",
                    "0",
                    ".5",
                    "e",
                    "null",
                    "true",
                    " ",
                    "\\u00e9",
                    "\\ud83d\\ude00",
                    "\\n",
                    "\\q",
                    "-",
                    "\t",
                    "\"a\":",
                ],
                6,
            ),
            'u' => self.join(
                &[
                    "http://", "file:///", "//", "/", "a.b", "c:", "?", "#", ":", "80", "99999",
                    "@", "x", "=", "&", "mailto:", "[::1]", "+", "-", " ", "\n",
                ],
                5,
            ),
            'q' => self.join(
                &[
                    "YQ", "==", "=", "YWJj", "+", "/", "-", "_", "w6k", " ", "\n", "é",
                ],
                4,
            ),
            // Patterns, replacements and formats.
            'p' => self
                .pick(&[
                    "/a/",
                    "/^a$/",
                    "/^a$/D",
                    "/^a$/m",
                    "/\\d+/",
                    "/^\\w+$/",
                    "/^\\w+$/u",
                    "/(a)?(B)?(1)?/",
                    "/(a)|(B)/",
                    "/(?<first>a)(?<second>1)?/",
                    "/./",
                    "/./u",
                    "/./s",
                    "/\\s/i",
                    "/b/i",
                    "/é/",
                    "/é/ui",
                    "~/~",
                    "#\\s*$#",
                    "/$/",
                    "/[^a-z]+/",
                    "/|a/",
                    "/a*?/",
                    "/\\s*/",
                    "{a}",
                    "a",
                    "",
                ])
                .into(),
            'r' => self.join(
                &[
                    "$1", "$2", "\\1", "${1}", "${1", "$", "\\", "x", "$12", "{", "0",
                ],
                3,
            ),
            'f' => self.join(&["%s", "%d", "%05d", "%3s", "%%", "a", "%03s", "%5d"], 3),
            other => panic!("no values of the kind {other}"),
        }
    }
}

/// An expression and the kind of each of its variables, $a, $b and $c.
const EXPRESSIONS: &[(&str, &str)] = &[
    (
        "(function ($a) { $r=[]; foreach ([['1'=>'x']] as ['1'=>$v]) $r[] = $v; return $r; })($a)",
        "s",
    ),
    (
        "(function ($a) { return array_column([['0'=>'x'],[1=>2]], '0'); })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = []; $s[2.0] = 'x'; return $s[2.0]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = [1.0 => 'x']; return count($s); })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = ['a','b','c']; return $s[7.0] ?? 'd'; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = ['a','b','c']; return $s[1.0]; })($a)",
        "s",
    ),
    (
        "(function ($a) { return array_key_exists('1', ['a','b']); })($a)",
        "s",
    ),
    (
        "(function ($a) { $i=1; ++$i; $x = --$i; return [$x, $i]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $i=1; for (;$i < 4; ++$i) $a .= $i; return ++$i; })($a)",
        "s",
    ),
    (
        "(function ($a) { $i=1; if ($a === '') ++$i; else --$i; return $i; })($a)",
        "s",
    ),
    (
        "(function ($a) { ['5'=>$x] = [5=>$a]; return $x; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = []; for ($i = 0, $n = 3; $i < $n; $i++) { for ($j = $i; $j < 3; $j++) { $s[] = $a . $i . $j; } } return [$s, $i]; })($a)",
        "s",
    ),
    (
        "(function ($a) { foreach ([1, 2] as $i) { foreach ([] as $j) { $t = $j; } if ($i === 3) $u = 1; } return [$i ?? null, $j ?? null, $t ?? $a, $u ?? null]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = []; for ($i = 0; $i < 3; ++$i) { foreach ([['x', $a], [$i, 'y']] as $p) { [$k, $v] = $p; ['z' => $z] = ['z' => $v]; $s[] = [$k, $z]; --$i; $n = ++$i; $s[] = $n; } } return $s; })($a)",
        "s",
    ),
    (
        "(function ($a) { $n = 0; do { $a .= $n; $n++; } while ($n < 3); do { $n++; } while (false); return [$a, $n]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $a[] = 1; $a[] = 2; return $a; })($a)",
        "l",
    ),
    (
        "(function ($a) { $s = ['t' => $a, 7 => 1, 3 => 2]; $s[] = $a; $s[] = 1; $e = ['t' => 1]; $e[] = 2; return [$s, $e]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = ['0' => $a, true => 'b', '-7' => 1]; $s[] = 'c'; $s['x']['3'] = 1; $s['x'][] = 2; $s['3'] = 4; $s[3] = 5; foreach (explode(',', '8,9') as $k) $s[$k] = $k; $s[] = $s['9'] . $s[8]; return $s; })($a)",
        "s",
    ),
    (
        "(function ($a) { $n = 5; while ($n > 1) { $n -= 2; $a .= $n; } return [$a, $n]; })($a)",
        "s",
    ),
    ("(int) $a", "x"),
    ("(float) $a", "x"),
    ("(bool) $a", "v"),
    ("(string) $a", "x"),
    ("(string) $a", "b"),
    ("(array) $a", "v"),
    ("$a == $b", "vv"),
    ("$a == $b", "nn"),
    ("$a == $b", "xx"),
    ("$a === $b", "xx"),
    ("$a < $b", "nn"),
    ("$a >= $b", "nn"),
    ("$a > $b", "ss"),
    ("intval($a)", "x"),
    ("strval($a)", "x"),
    ("is_numeric($a)", "x"),
    ("is_numeric($a)", "n"),
    ("abs($a)", "m"),
    ("max($a, $b)", "mm"),
    ("min($a, $b)", "mm"),
    ("max($a, $b, $c)", "mmm"),
    ("min($a, $b, $c)", "mmm"),
    ("max($a)", "M"),
    ("min($a)", "M"),
    ("strlen($a)", "b"),
    ("strtoupper($a)", "b"),
    ("strtolower($a)", "b"),
    ("ucfirst($a)", "b"),
    ("trim($a)", "b"),
    ("ltrim($a)", "b"),
    ("rtrim($a)", "b"),
    ("trim($a, $b)", "ss"),
    ("str_repeat($a, $b)", "bi"),
    ("str_contains($a, $b)", "bb"),
    ("str_starts_with($a, $b)", "bb"),
    ("str_ends_with($a, $b)", "bb"),
    ("str_replace($a, $b, $c)", "sss"),
    ("str_replace([$a, $b], $c, 'a1B/é')", "sss"),
    ("str_replace([$a, 'a'], [$b], $c)", "sss"),
    ("strtr($a, $b, $c)", "sss"),
    ("strtr($a, ['a' => $b, 'é' => $c])", "sss"),
    ("strtok($a, $b)", "ss"),
    ("explode($a, $b)", "sb"),
    ("implode($a, $b)", "sl"),
    ("sprintf($a, $b, $c, 7)", "fxx"),
    ("urlencode($a)", "s"),
    ("rawurlencode($a)", "s"),
    ("base64_encode($a)", "b"),
    ("base64_decode($a)", "q"),
    ("base64_decode($a, true)", "q"),
    ("crc32($a)", "b"),
    ("hash('sha256', $a)", "b"),
    ("hash_hmac('sha256', $a, $b)", "bb"),
    ("json_encode($a)", "v"),
    ("json_encode($a)", "L"),
    (
        "json_encode($a, JSON_UNESCAPED_UNICODE + JSON_UNESCAPED_SLASHES)",
        "v",
    ),
    ("json_encode($a, JSON_UNESCAPED_SLASHES)", "v"),
    ("json_encode($a, JSON_UNESCAPED_UNICODE)", "v"),
    ("json_encode($a, JSON_PRESERVE_ZERO_FRACTION)", "v"),
    ("json_encode($a, JSON_THROW_ON_ERROR)", "b"),
    ("json_decode($a, true)", "j"),
    ("json_decode($a, true, 512, JSON_THROW_ON_ERROR)", "j"),
    ("parse_url($a)", "u"),
    ("parse_url($a, PHP_URL_HOST)", "u"),
    ("parse_url($a, PHP_URL_PATH)", "u"),
    ("preg_match($a, $b)", "pb"),
    ("preg_replace($a, $b, $c)", "prb"),
    ("range($a, $b)", "ii"),
    ("array_sum($a)", "M"),
    ("array_filter($a)", "l"),
    ("array_unique($a)", "l"),
    ("array_values($a)", "l"),
    ("array_keys($a)", "l"),
    ("array_merge($a, $b)", "ll"),
    ("array_column($a, 'a')", "L"),
    ("array_key_exists($a, $b)", "kl"),
    ("in_array($a, $b)", "xl"),
    ("in_array($a, $b)", "vL"),
    ("in_array($a, $b, true)", "xl"),
];

/// Reads "code, arguments, result" lines and prints the ones where PHP differs.
const PHP: &str = r##"
error_reporting(0);
function read(string $s, int &$i): mixed {
    switch ($s[$i++]) {
        case 'N': return null;
        case 'b': return $s[$i++] === '1';
        case 'i': $n = strspn($s, '-0123456789', $i); $v = (int) substr($s, $i, $n); $i += $n; return $v;
        case 'd': $v = unpack('E', hex2bin(substr($s, $i, 16)))[1]; $i += 16; return $v;
        case 's': $n = strspn($s, '0123456789abcdef', $i); $v = (string) hex2bin(substr($s, $i, $n)); $i += $n + 1; return $v;
        case '[':
            $a = [];
            while ($s[$i] !== ']') { $k = read($s, $i); $a[$k] = read($s, $i); }
            $i++;
            return $a;
    }
    throw new Exception("Cannot read $s");
}
$show = fn ($v) => preg_replace('/\s+/', ' ', var_export($v, true));
$run = [];
while (($line = fgets(STDIN)) !== false) {
    [$code, $arguments, $rust] = explode("\t", rtrim($line, "\n"));
    $run[$code] ??= eval("return function (\$a = null, \$b = null, \$c = null) { return $code; };");
    $i = 0;
    $values = read($arguments, $i);
    try {
        $php = $run[$code](...$values);
    } catch (Throwable $error) {
        $php = $error;
    }
    $i = 0;
    $rust = read($rust, $i);
    if (!$php instanceof Throwable && serialize($php) === serialize($rust)) continue;
    echo strlen($arguments), "\t", $code, "\t", implode(', ', array_map($show, $values)), "\tPHP ",
        $php instanceof Throwable ? 'throws '.$php::class : $show($php), "\tRust ", $show($rust), "\n";
}
echo "done\n";
"##;

fn write_value(value: &Value, out: &mut String) {
    match value {
        Null => out.push('N'),
        Bool(flag) => out.push_str(if *flag { "b1" } else { "b0" }),
        Int(number) => out.push_str(&format!("i{number}")),
        Float(number) => out.push_str(&format!("d{:016x}", number.to_bits())),
        Text(bytes) => {
            out.push('s');
            bytes
                .iter()
                .for_each(|byte| out.push_str(&format!("{byte:02x}")));
            // The next value's letter can be a hexadecimal digit.
            out.push('.');
        }
        Array(items) => {
            out.push('[');
            for (key, item) in items {
                write_value(key, out);
                write_value(item, out);
            }
            out.push(']');
        }
        other => panic!("{other:?} in a result"),
    }
}

/// PHP reads the variable before or after the change, depending on the rest of the expression.
#[test]
fn an_increment_within_an_expression_needs_php() {
    for code in [
        "$s[++$i] = $i; return $s;",
        "$s[$i - 1] = ++$i; return $s;",
        "$s[(++$i)] = $i; return $s;",
        "$s[++$i][] = 1; return $s;",
        "$i += ++$i; return $i;",
        "return $i + (++$i);",
        "return $i + ($x = ++$i);",
        "return [++$i => $i];",
    ] {
        let step = format!("(function ($i) {{ $s = []; {code} }})($a)\0a");
        let result = rust_backend::php(&step, vec![Int(1)]);
        assert!(result.is_err(), "{code}: {result:?}");
    }
}

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |value| {
        value
            .parse()
            .unwrap_or_else(|_| panic!("{name} is a number"))
    })
}

#[test]
fn the_evaluator_gives_what_php_gives() {
    let cases = setting("PHP_FUNCTIONS_CASES", 2000);
    let mut random = Random(setting("PHP_FUNCTIONS_SEED", 0x9e37_79b9_7f4a_7c15).max(1));
    let mut php = Command::new("php")
        .args(["-n", "-r", PHP])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("this test runs php");
    let mut stdin = php.stdin.take().unwrap();
    let output = std::thread::spawn(move || php.wait_with_output().unwrap());
    let mut unread = Vec::new();
    for (code, kinds) in EXPRESSIONS {
        // The names of the step's arguments, as the translated tests give them.
        let step = format!("{code}{}", ["\0a", "\0b", "\0c"][..kinds.len()].concat());
        let mut answered = 0;
        for _ in 0..cases {
            let arguments: Vec<Value> = kinds.chars().map(|kind| random.value(kind)).collect();
            // An error is the evaluator's "needs PHP".
            let Ok(result) = rust_backend::php(&step, arguments.clone()) else {
                continue;
            };
            answered += 1;
            let mut line = format!("{code}\t");
            write_value(
                &Array(
                    arguments
                        .into_iter()
                        .enumerate()
                        .map(|(index, value)| (Int(index as i64), value))
                        .collect(),
                ),
                &mut line,
            );
            line.push('\t');
            write_value(&result, &mut line);
            writeln!(stdin, "{line}").unwrap();
        }
        // Without this, an evaluator that reads nothing would pass.
        if answered * 50 < cases {
            unread.push(format!("{code} ({answered} of {cases})"));
        }
    }
    drop(stdin);
    let output = output.join().unwrap();
    let output = String::from_utf8_lossy(&output.stdout);
    let mut lines: Vec<&str> = output.lines().collect();
    assert_eq!(lines.pop(), Some("done"), "PHP stopped before the end");
    // The shortest arguments of each expression say it best.
    lines.sort_by_key(|line| {
        line.split('\t')
            .next()
            .and_then(|length| length.parse::<usize>().ok())
    });
    let mut report = String::new();
    for (code, _) in EXPRESSIONS {
        let found: Vec<&str> = lines
            .iter()
            .filter(|line| line.split('\t').nth(1) == Some(code))
            .copied()
            .collect();
        if !found.is_empty() && !report.contains(&format!("\n{code}: ")) {
            report.push_str(&format!("\n{code}: {} differ\n", found.len()));
            for line in found.iter().take(4) {
                report.push_str(&format!(
                    "    {}\n",
                    line.splitn(3, '\t')
                        .nth(2)
                        .unwrap_or_default()
                        .replace('\t', "  ")
                ));
            }
        }
    }
    assert!(report.is_empty(), "The evaluator and PHP differ:\n{report}");
    assert!(
        unread.is_empty(),
        "The evaluator answers too few cases of: {}",
        unread.join(", ")
    );
}

/// What the evaluator reads of Carbon, which `php -n` doesn't have: PHP's own dates do the same.
#[test]
fn dates_are_what_php_gives() {
    let dates = [
        "2023-01-31 00:00:00",
        "2024-01-31 09:05:07",
        "2024-02-29 13:00:00",
        "2024-12-31 23:59:59",
        "2025-03-30 12:00:00",
    ];
    let moves = [
        ("addMonth", "+1 month"),
        ("subMonth", "-1 month"),
        ("addYear", "+1 year"),
        ("subYears", "-1 year"),
    ];
    let formats = [
        "j",
        "j M Y",
        "D, d F y",
        "n/j/Y G:i",
        "g:i A",
        "h:i:s",
        "l",
        r"Y-m-d\\TH:i",
        "100%",
    ];
    let mut rust = Vec::new();
    let mut code = String::from("date_default_timezone_set('UTC'); $out = [];");
    for date in dates {
        for (method, change) in moves {
            rust.push(rust_backend::php(&format!("$a->{method}()\0a"), vec![text(date)]).unwrap());
            code.push_str(&format!(
                "$out[] = date('Y-m-d H:i:s',strtotime('{change}',strtotime('{date}')));"
            ));
        }
        for format in formats {
            rust.push(
                rust_backend::php(&format!("$a->format('{format}')\0a"), vec![text(date)]).unwrap(),
            );
            code.push_str(&format!("$out[] = date('{format}',strtotime('{date}'));"));
        }
    }
    // Not a guess: a letter without an answer needs PHP.
    assert!(rust_backend::php("$a->format('S')\0a", vec![text(dates[0])]).is_err());
    let output = Command::new("php")
        .args(["-n", "-r", &format!("{code} echo implode(\"\\n\",$out);")])
        .output()
        .unwrap();
    let rust: Vec<String> = rust
        .into_iter()
        .map(|value| String::from_utf8(value.concat_bytes().unwrap()).unwrap())
        .collect();
    assert_eq!(
        rust,
        String::from_utf8(output.stdout)
            .unwrap()
            .split('\n')
            .collect::<Vec<_>>()
    );
}

#[test]
fn validation_errors_need_a_field_and_a_message() {
    let body = br#"{"errors":{"name":["The name is required."]}}"#;
    let response = Response {
        status: 422,
        headers: Vec::new(),
        body: Some(body.to_vec()),
        json: Default::default(),
    };
    RESPONSES.with_borrow_mut(|all| all.insert(7, std::rc::Rc::new(response)));
    let holds = |errors: &str| {
        rust_backend::php(
            &format!("$a->assertJsonValidationErrors({errors})\0a"),
            vec![Object(7)],
        )
        .is_ok()
    };
    assert!(holds("'name'") && holds("['name']") && holds("['name' => 'required']"));
    assert!(
        holds("['name' => null]") && !holds("['name' => [null]]") && !holds("['email' => null]")
    );
    assert!(
        !holds("[]")
            && !holds("['name' => '']")
            && !holds("['name' => 'other']")
            && !holds("'email'")
    );
}

#[test]
fn a_collection_sorts_as_in_php() {
    let lists = [
        "['10', '9', '9.5']",
        "['b', 'a', '']",
        "['b', 'a', '1']",
        "['v2', '10', 'v1']",
        "['1', '', 'x']",
        "[3, null, 1]",
        "[2.5, null, 1, null]",
        "[true, false]",
        "[null]",
        "['3', 2, 1.5]",
        "[1234567890123456789, '5']",
        "[1234567890123456789, '1234567890123456788', 1234567890123456790]",
        "[-1234567890123456789, 3]",
    ];
    for list in lists {
        for (rust, php) in [("sort", "asort"), ("sortDesc", "arsort")] {
            let code =
                format!("$list = {list}; {php}($list); echo json_encode(array_values($list));");
            let output = std::process::Command::new("php")
                .args(["-r", &code])
                .output()
                .unwrap();
            let expected = String::from_utf8(output.stdout).unwrap();
            let code = format!("json_encode(collect({list})->{rust}()->values()->all())");
            assert_eq!(
                rust_backend::php(&code, Vec::new()).unwrap(),
                text(&expected),
                "{rust} {list}"
            );
        }
    }
    // PHP's order of these depends on where they start.
    let unknown = [
        "['10', '9a', '9']",
        "[0, null]",
        // Floats above 2^53 are not exact.
        "[1234567890123456789, null]",
        "[1.5, 1234567890123456789]",
        "['1e999', '1e1000']",
    ];
    for list in unknown {
        let code = format!("collect({list})->sort()");
        assert!(rust_backend::php(&code, Vec::new()).is_err(), "{list}");
    }
}

#[test]
fn a_session_of_the_web_guard_signs_in_as_a_token_does() {
    for guard in ["", ", 'web'", ", 'sanctum'"] {
        let code = format!("$this->actingAs($user{guard})");
        rust_backend::php(&code, vec![Int(1)]).unwrap();
    }
    let other = rust_backend::php("$this->actingAs($user, 'admin')", vec![Int(1)]).unwrap_err();
    assert!(
        other
            .to_string()
            .contains("needs PHP (actingAs(..., \"admin\")"),
        "{other}"
    );
}

#[test]
fn a_relation_kept_in_a_variable_writes_as_the_whole_chain_does() {
    let author = || rust_backend::php("new \\App\\Models\\Author(['id' => 7])", vec![]).unwrap();
    let key = |post: Value| rust_backend::php("$value0->author_id", vec![post]).unwrap();

    let posts = rust_backend::php("$value0->posts()", vec![author()]).unwrap();
    let split =
        rust_backend::php("$value0->make(['title' => 'One'])", vec![posts.clone()]).unwrap();
    let chained =
        rust_backend::php("$value0->posts()->make(['title' => 'One'])", vec![author()]).unwrap();
    assert_eq!((key(split), key(chained)), (Int(7), Int(7)));

    let post = rust_backend::php("new \\App\\Models\\Post([])", vec![]).unwrap();
    let relation = rust_backend::php("$value0->author()", vec![post]).unwrap();
    let post = rust_backend::php("$value0->associate($value1)", vec![relation, author()]).unwrap();
    assert_eq!(key(post), Int(7));

    let read = rust_backend::php("$value0->count()", vec![posts]).unwrap_err();
    assert!(
        read.to_string()
            .contains(r"needs PHP (->posts() of App\Models\Author)"),
        "{read}"
    );
}

#[test]
fn no_double_expects_a_call_without_php() {
    let expected = rust_backend::php("mockExpectations()", vec![]).unwrap();
    assert_eq!(expected, Int(0));
}
