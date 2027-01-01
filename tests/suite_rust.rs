#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Writes nothing in each file and folder that the runner's PHP writes of the application, its last argument, and
/// the name of its script in $CALLS.
const PHP: &str = r#"#!/bin/sh
for last; do :; done
while [ "$1" = -d ]; do shift 2; done
[ -n "$CALLS" ] && echo "${1##*/}" >> "$CALLS"
case "$1" in
    -r) printf "$IDENTITY" ;;
    *factories.php) printf '%s' "$FACTS" > "$last" ;;
    *browser-app.php) mkdir -p "$last" && printf '%s' "$APP_FACTS" > "$last/app.rs" && : > "$last/typed.rs" ;;
    *models.php) mkdir -p "$last" ;;
    *databases.php) printf "$DATABASES" ;;
    *browser-schema.php)
        # An application can ask its database as it boots: a file has to be there.
        case "$DB_DATABASE" in */*) [ -e "$DB_DATABASE" ] || { echo "no database" >&2; exit 1; } ;; esac
        [ "$2" = check ] && [ -n "$REFUSED" ] && exit 1
        exit 0
        ;;
esac
"#;

/// Stands for `cargo test --exact NAMES`: says that it started, waits up to 3 s for the file
/// $WAIT_FOR, as a build of the dependencies does, and only then reads the tests, as rustc does.
const CARGO: &str = r#"#!/bin/sh
[ "$1" = metadata ] && { printf '%s' "$METADATA"; exit 0; }
[ -n "$STARTED" ] && : > "$STARTED"
if [ -n "$WAIT_FOR" ]; then
    tries=0
    while [ ! -e "$WAIT_FOR" ] && [ $tries -lt 30 ]; do sleep 0.1; tries=$((tries + 1)); done
fi
while [ $# -gt 0 ] && [ "$1" != --exact ]; do shift; done
[ $# -gt 0 ] && shift
for name; do
    grep -q "fn $name()" tests/suite.rs || { echo "$name is not in the crate"; exit 1; }
    echo "ran $name"
    if [ -n "$SKIP" ]; then
        printf 'skip\t%s\t%s\n' "$name" "$SKIP" >> "$LARAVEL_TESTING_RS_RUST_FAILURES"
    else
        echo pass >> "$LARAVEL_TESTING_RS_RUST_FAILURES"
    fi
    echo "test $name ... ok"
    if [ -n "$LEFT" ]; then sleep 20 2> /dev/null & fi
done
echo "test result: ok. ${RAN:-1} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A translated suite of two files, tests/Alpha.php and tests/Beta.php, with a case each.
fn project(base: &Path) {
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), "<?php\n");
    write(&base.join("app/tests/Beta.php"), "<?php\n");
    write(&base.join("translated/Alpha.rs"), "pub fn it_works() {}\n");
    write(&base.join("translated/Beta.rs"), "pub fn it_works() {}\n");
    write(
        &base.join("translated/manifest.json"),
        r#"{"tests/Alpha.php": {"cases": [["it_works", "it works"]]}, "tests/Beta.php": {"cases": [["it_works", "it works"]]}}"#,
    );
    write(
        &base.join("api/Cargo.toml"),
        "[package]\nname = \"api\"\n\n[dependencies]\nlaravel-rust = \"0.7\"\n",
    );
    write(&base.join("schema.sql"), "");
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n\n[rust]\ncrate = \"api\"\ntests = [\"tests\"]\nschema = \"schema.sql\"\n",
    );
    for (name, script) in [("php", PHP), ("cargo", CARGO)] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn suite_rust(base: &Path, file: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"));
    command
        .current_dir(base)
        .env(
            "PATH",
            format!(
                "{}:{}",
                base.join("bin").display(),
                std::env::var("PATH").unwrap()
            ),
        )
        .env_remove("LARAVEL_TESTING_CODEGEN")
        // The stub cargo writes to $STARTED: never to a path of the caller's.
        .env_remove("STARTED")
        .env_remove("WAIT_FOR")
        .env_remove("CALLS")
        .env_remove("FACTS")
        .env_remove("APP_FACTS")
        .env_remove("METADATA")
        .env_remove("DATABASES")
        .env_remove("IDENTITY")
        .env_remove("REFUSED")
        .args(["suite", "rust", file])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Two runs of different files at once: each compiles the cases it asked for.
#[test]
fn concurrent_runs_of_different_files_keep_their_cases() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let (started, second_done) = (base.join("started"), base.join("second-done"));

    let first = suite_rust(base, "tests/Alpha.php")
        .env("STARTED", &started)
        .env("WAIT_FOR", &second_done)
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(30);
    while !started.exists() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(20));
    }
    let second = suite_rust(base, "tests/Beta.php").output().unwrap();
    std::fs::write(&second_done, "").unwrap();
    let first = first.wait_with_output().unwrap();

    for (output, case) in [
        (second, "ran Beta__it_works"),
        (first, "ran Alpha__it_works"),
    ] {
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains(case),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// `rows` goes after the tables in the test database, and `dependencies` beside those of the crate.
#[test]
fn the_crate_has_the_rows_and_the_dependencies_of_the_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(&base.join("schema.sql"), "create table roles (name text);");
    write(
        &base.join("rows.sql"),
        "insert into roles values ('admin');",
    );
    let config = base.join("laravel-testing.toml");
    let whole = std::fs::read_to_string(&config).unwrap()
        + "rows = \"rows.sql\"\n\n[rust.dependencies]\nhex = { version = \"0.4\", default-features = false }\n";
    write(&config, &whole);

    let output = suite_rust(base, "tests/Alpha.php").output().unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let made =
        |name: &str| std::fs::read_to_string(base.join(".laravel-test/rust").join(name)).unwrap();
    assert_eq!(
        made("schema.sql"),
        "create table roles (name text);\ninsert into roles values ('admin');"
    );
    let workspace: toml::Table = made("Cargo.toml").parse().unwrap();
    assert_eq!(
        workspace["workspace"]["dependencies"]["hex"]["version"].as_str(),
        Some("0.4")
    );
    // The helpers are compiled in this one.
    let manifest: toml::Table = made("evaluator/Cargo.toml").parse().unwrap();
    assert_eq!(
        manifest["dependencies"]["hex"]["workspace"].as_bool(),
        Some(true)
    );
    assert_eq!(manifest["dependencies"]["serde_json"].as_str(), Some("1"));
}

/// `--check` says what each case lacks, all of it, without compiling anything.
#[test]
fn check_tells_whose_work_each_case_waits_for() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(
        &base.join("app/tests/Alpha.php"),
        r#"<?php

it('has every step', function () {
    expect(strtoupper('a'))->toBe('A');
    $this->getJson('/v1/orders/7')->assertOk();
});

it('waits for the port', function () {
    $this->getJson('/v1/invoices')->assertOk();
    $this->postJson('/v1/invoices')->assertCreated();
});

it('lacks a class', function () {
    expect(resolve(App\Pricing::class)->of(7))->toBe(70);
});

it('lacks an object of a package', function () {
    expect(resolve(Acme\Maps\Atlas::class))->not->toBeNull();
});

it('lacks a method of an object with a name', function () {
    app('invoice-import')->process();
    app('invoice-import')->postProcess();
});

it('has a function that the evaluator lacks', function () {
    $this->getJson('/v1/invoices')->assertOk();
    expect(no_such_function('a'))->toBe('b');
});

it('is about the source', function () {
    expect((new ReflectionClass(Order::class))->getMethods())->not->toBeEmpty();
});

it('depends on a value', function () {
    $order = json_decode($this->getJson('/v1/orders')->getContent());
    expect($order['total']->inWords())->toBe('one');
});

it('has the rows of a generator', function (string $word) {
    expect(strtoupper($word))->soundsWell();
})->with(function () {
    yield 'one' => ['a'];
});
"#,
    );
    write(
        &base.join("app/tests/Pest.php"),
        "<?php\nexpect()->extend('soundsWell', fn () => $this->toBe('A'));\n",
    );
    write(
        &base.join("translated/Alpha.rs"),
        "// has every step (Alpha.php:3)\npub fn ready() {}\n// waits for the port (Alpha.php:8)\npub fn port() {}\n// lacks a class (Alpha.php:13)\npub fn class() {}\n// lacks an object of a package (Alpha.php:17)\npub fn package() {}\n// lacks a method of an object with a name (Alpha.php:21)\npub fn named() {}\n// has a function that the evaluator lacks (Alpha.php:26)\npub fn translator() {}\n// is about the source (Alpha.php:31)\npub fn php() {}\n// depends on a value (Alpha.php:35)\npub fn unknown() {}\n// has the rows of a generator (Alpha.php:40)\npub fn yielded() {}\n",
    );
    write(
        &base.join("translated/manifest.json"),
        r#"{"tests/Alpha.php": {"cases": [["ready", "has every step"], ["port", "waits for the port"], ["class", "lacks a class"], ["package", "lacks an object of a package"], ["named", "lacks a method of an object with a name"], ["translator", "has a function"], ["php", "is about the source"], ["unknown", "depends on a value"], ["yielded", "has the rows of a generator"]]}}"#,
    );
    write(
        &base.join("api/src/routes.rs"),
        "pub fn routes(route: &mut Router) {\n    route.prefix(\"/v1/orders\").group(|route| {\n        route.get(\"/\", index);\n        route.get(\"/{order}\", show);\n    });\n}\n",
    );

    write(
        &base.join("helpers.rs"),
        "pub fn helpers() -> Vec<(&'static str, rust_backend::Helper)> {\n    vec![(\"invoice-import->process\", process)]\n}\n",
    );
    let config = std::fs::read_to_string(base.join("laravel-testing.toml")).unwrap();
    write(
        &base.join("laravel-testing.toml"),
        &format!("{config}helpers = \"helpers.rs\"\n"),
    );

    let output = suite_rust(base, "tests/Alpha.php")
        .args(["--check", "--report", "check.jsonl"])
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows = std::fs::read_to_string(base.join("check.jsonl")).unwrap();
    let mut verdicts = Vec::new();
    for row in rows.lines() {
        let row: serde_json::Value = serde_json::from_str(row).unwrap();
        let reasons: Vec<String> = row["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|reason| reason["what"].as_str().unwrap().to_owned())
            .collect();
        verdicts.push((
            row["test"].as_str().unwrap().to_owned(),
            row["verdict"].as_str().unwrap().to_owned(),
            reasons.join("; "),
        ));
    }
    let expected = [
        ("Alpha__ready", "ready", ""),
        (
            "Alpha__port",
            "port",
            "the route GET /v1/invoices; the route POST /v1/invoices",
        ),
        (
            "Alpha__class",
            "class",
            "Pricing->of(); the service Pricing",
        ),
        ("Alpha__package", "class", "the service Atlas"),
        ("Alpha__named", "class", "invoice-import->postProcess()"),
        (
            "Alpha__translator",
            "translator",
            "the route GET /v1/invoices; no_such_function()",
        ),
        ("Alpha__php", "php", "->getMethods() of ReflectionClass"),
        (
            "Alpha__unknown",
            "unknown",
            "->inWords() of a value that only a run says",
        ),
        ("Alpha__yielded", "ready", ""),
    ];
    assert_eq!(
        verdicts,
        expected.map(|(test, verdict, reasons)| (test.into(), verdict.into(), reasons.into()))
    );
    assert!(
        stdout.contains("9 cases")
            && stdout.contains("Ready: 2 cases, and 5 with those that lack only a class"),
        "{stdout}"
    );
    assert!(!base.join(".laravel-test/rust/tests/suite.rs").exists());
}

/// A file of tests of `--check`: the code before its cases, and each one with what it is and why.
type Checked<'a> = (&'a str, &'a [(&'a str, &'a str, &'a str)]);

/// Writes the files as the translation would, checks them, and compares what is said of each case.
fn checked(base: &Path, files: &[Checked], run: impl Fn(&mut Command)) {
    let mut manifest = serde_json::Map::new();
    let mut expected = Vec::new();
    for (name, (head, cases)) in ["Alpha", "Beta", "Gamma"].iter().zip(files) {
        let mut php = format!("<?php\n\n{head}\n");
        let mut rust = String::new();
        let mut rows = Vec::new();
        for (at, (code, verdict, reasons)) in cases.iter().enumerate() {
            let line = php.lines().count() + 1;
            if let Some(body) = code.strip_prefix("// left: ") {
                rust += &format!(
                    "\n// case {at}\npub fn case_{at}() -> Result<()> {{\n    {body}\n}}\n"
                );
            } else {
                php += &format!("it('is case {at}', {code};\n");
                rust += &format!(
                    "\n// is case {at} ({name}.php:{line})\npub fn case_{at}() -> Result<()> {{\n}}\n"
                );
            }
            rows.push(serde_json::json!([
                format!("case_{at}"),
                format!("is case {at}")
            ]));
            let mut reasons: Vec<&str> = reasons.split("; ").collect();
            reasons.sort();
            expected.push(format!("{name} {code}: {verdict} [{}]", reasons.join("; ")));
        }
        write(&base.join(format!("app/tests/{name}.php")), &php);
        write(&base.join(format!("translated/{name}.rs")), &rust);
        manifest.insert(
            format!("tests/{name}.php"),
            serde_json::json!({"cases": rows}),
        );
    }
    write(
        &base.join("translated/manifest.json"),
        &serde_json::Value::Object(manifest).to_string(),
    );
    let mut command = suite_rust(base, "tests");
    command.args(["--check", "--report", "check.jsonl"]);
    run(&mut command);
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let codes = files
        .iter()
        .flat_map(|(_, cases)| cases.iter().map(|(code, ..)| code));
    let rows = std::fs::read_to_string(base.join("check.jsonl")).unwrap();
    let found: Vec<String> = rows
        .lines()
        .zip(codes)
        .map(|(row, code)| {
            let row: serde_json::Value = serde_json::from_str(row).unwrap();
            let reasons = row["reasons"].as_array().unwrap().iter();
            let mut reasons: Vec<&str> = reasons.map(|one| one["what"].as_str().unwrap()).collect();
            reasons.sort();
            format!(
                "{} {code}: {} [{}]",
                row["test"].as_str().unwrap().split_once("__").unwrap().0,
                row["verdict"].as_str().unwrap(),
                reasons.join("; ")
            )
        })
        .collect();
    let wrong: Vec<_> = found
        .iter()
        .zip(&expected)
        .filter(|(one, other)| one != other)
        .collect();
    assert!(
        wrong.is_empty() && found.len() == expected.len(),
        "{wrong:#?}"
    );
}

/// A case is ready only when each of its steps is one that the evaluator answers: what the check can't follow is unknown.
#[test]
fn check_says_of_no_case_that_it_is_ready_without_following_it() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(
        &base.join("translated/contexts.answers.json"),
        r#"{"files": {"tests/Alpha.php": {"base": "Tests\\TestCase", "traits": []}, "tests/Beta.php": {"base": "Tests\\TestCase", "traits": []}}}"#,
    );
    let facts = r#"
pub static TEST_METHODS: &[(&str, &str, &str)] = &[
    ("Tests\\TestCase", "setUp", "function ($case) {\n    $case->boot();\n}"),
    ("Tests\\TestCase", "boot", "function ($case) {\n    no_such_boot();\n}"),
    ("Tests\\TestCase", "guest", "function ($case) {\n    $case->assertGuest();\n}"),
    ("Tests\\Concerns\\Boots", "setUpBoots", "function ($case) {\n    no_such_trait();\n}"),
];
pub static TEST_CLASSES: &[(&str, &str)] = &[
    ("Tests\\Requests\\NoteRequestFactory", "extends \\Worksome\\RequestFactories\\RequestFactory { public function definition(): array { return ['name' => $this->faker->word()]; } }"),
    ("Tests\\Requests\\PageRequestFactory", "{ public function definition(): array { return []; } }"),
    ("Tests\\Requests\\App\\NamedFactory", "extends \\Worksome\\RequestFactories\\RequestFactory { public function definition(): array { return ['name' => no_such_definition()]; } }"),
];
pub static DATA_CLASSES: &[laravel_data::DataClass] = &[
    laravel_data::DataClass { name: "App\\Data\\Page", gap: "", from_array: false, array: "", constructor: "", methods: &[], new: "", properties: &[
        ("size", &["App\\Data\\Size"], false, true, None, ["", "", ""]),
        ("either", &["App\\Data\\Size", "string"], false, true, None, ["", "", ""])
    ], before: &[] },
    laravel_data::DataClass { name: "App\\Data\\Size", gap: "", from_array: false, array: "", constructor: "", methods: &[], new: "", properties: &[
        ("width", &["int"], false, true, None, ["", "", ""])
    ], before: &[] },
    laravel_data::DataClass { name: "App\\Data\\Cast", gap: "", from_array: false, array: "", constructor: "", methods: &[], new: "", properties: &[
        ("at", &["string", "!cast"], false, true, None, ["", "", ""])
    ], before: &[] },
    laravel_data::DataClass { name: "App\\Data\\Own", gap: "a constructor that does more", from_array: false, array: "its own toArray()", constructor: "", methods: &[], new: "", properties: &[], before: &[] },
];
pub static REQUEST_FACTORIES: &[(&str, &str)] = &[
    ("App\\BillRequest", "Tests\\Requests\\App\\NamedFactory"),
];
"#;
    let untranslated = "// left: Err(\"Untranslated: unavailable data set\".into())";
    let whole = "// left: let result = php!(app, \"WholeTest::run($test, $row, 0)\")?;";
    let alpha: &[(&str, &str, &str)] = &[
        // setUp() goes on without what stops there, and the case that asks for the same stops.
        ("fn () => expect(1)->toBe(1))", "ready", "no_such_boot()"),
        ("fn () => $this->boot())", "translator", "no_such_boot()"),
        // What a branch may reach, and then the case itself.
        (
            "function () { if (time() > 1) { lacking(); } lacking(); })",
            "translator",
            "no_such_boot(); no_such_function()",
        ),
        // Deeper than the check goes, and one that calls itself.
        (
            "fn () => deep1())",
            "unknown",
            "no_such_boot(); calls deeper than the check follows",
        ),
        ("fn () => again(3))", "ready", "no_such_boot()"),
        // Two calls to itself in each call, every one with functions of its own.
        (
            "fn () => fork(fn () => 1))",
            "unknown",
            "no_such_boot(); calls deeper than the check follows; more calls than the check follows",
        ),
        // The checks that the translation writes itself, which the evaluator lacks in a method of the tests.
        (
            "function () { $this->assertGuest(); expect(['a' => 1])->toMatchArray(['a' => 1]); })",
            "ready",
            "no_such_boot()",
        ),
        (
            "fn () => $this->guest())",
            "translator",
            "$this->assertGuest(); no_such_boot()",
        ),
        // The package of JSON:API gives the same response.
        (
            "function () { $read = fn () => $this->get('/'); LaravelJsonApi\\Testing\\TestResponse::cast($read())->willSeeResourceType('notes'); })",
            "port",
            "no_such_boot(); the route GET /",
        ),
        // The faker is the same one by its own name, and another class's isn't.
        (
            "function () { $faker = Faker\\Factory::create('es_ES'); $faker->regexify('[A-Z]{2}'); $faker->dateTimeBetween('-1 year', 'now'); })",
            "ready",
            "no_such_boot()",
        ),
        (
            "fn () => Faker\\Factory::create()->no_such_word())",
            "translator",
            "->no_such_word() of the faker; no_such_boot()",
        ),
        (
            "fn () => Acme\\Factory::create()->regexify('[A-Z]{2}'))",
            "translator",
            "->regexify(), which the evaluator has, of a value that only a run says; Factory::create(); no_such_boot()",
        ),
        // A method by a name that the function has when the call leaves it out.
        ("fn () => asked())", "ready", "no_such_boot()"),
        (
            "fn () => lacks())",
            "translator",
            "->no_such_word() of the faker; no_such_boot()",
        ),
        (
            "fn () => lacks(word: 'x'))",
            "translator",
            "->no_such_word() of the faker; no_such_boot()",
        ),
        ("fn () => lacks('x', 'word'))", "ready", "no_such_boot()"),
        (
            "fn () => lacks(...array_reverse(['word', 'x'])))",
            "unknown",
            "a method whose name only a run says; no_such_boot()",
        ),
        (
            "fn () => asked(getenv('NAMED')))",
            "unknown",
            "a method whose name only a run says; no_such_boot()",
        ),
        // Each turn of a list that is written whole, and those that may not come.
        (
            "function () { foreach (['word', 'no_such_word'] as $name) { fake()->{$name}(); } })",
            "translator",
            "->no_such_word() of the faker; no_such_boot()",
        ),
        (
            "function () { foreach (['word', 'no_such_word'] as $name) { fake()->{$name}(); if (time() > 1) { break; } } })",
            "unknown",
            "->no_such_word() of the faker; no_such_boot()",
        ),
        (
            "function () { foreach (['faker', 'word'] as $name) { $this->{$name}; } $name = 'faker'; $this->{$name}->no_such_word(); })",
            "translator",
            "->no_such_word() of the faker; no_such_boot()",
        ),
        // What a property of a data object holds, and the array that the evaluator makes of one.
        (
            "function () { $page = App\\Data\\Page::from([]); $name = 'size'; $page->{$name}?->toArray(); $page->toArray(); })",
            "ready",
            "no_such_boot()",
        ),
        (
            "fn () => App\\Data\\Page::from([])->either->toArray())",
            "unknown",
            "->toArray(), which the evaluator has, of a value that only a run says; no_such_boot()",
        ),
        (
            "fn () => App\\Data\\Cast::from([])->toArray())",
            "unknown",
            "->toArray() of Cast, which has more than data; no_such_boot()",
        ),
        (
            "fn () => App\\Data\\Own::from([])->toArray())",
            "class",
            "Own->toArray(); Own::from(); no_such_boot()",
        ),
        (
            "fn () => fake()->dateTimeBetween('-1 year', 'now')->format('Y'))",
            "ready",
            "no_such_boot()",
        ),
        (
            "fn () => fake()->word()->format('Y'))",
            "unknown",
            "->format(), which the evaluator has, of a value that only a run says; no_such_boot()",
        ),
        // The factory of a request is that of the tests with its name, or the one that it names.
        (
            "fn () => App\\Http\\Requests\\NoteRequest::factory()->state(['name' => 'a'])->create())",
            "ready",
            "no_such_boot()",
        ),
        (
            "fn () => App\\BillRequest::factory()->create())",
            "translator",
            "no_such_boot(); no_such_definition()",
        ),
        (
            "fn () => App\\Http\\Requests\\PageRequest::factory())",
            "class",
            "PageRequest::factory(); no_such_boot()",
        ),
        (
            "fn () => App\\Http\\Requests\\NoteRequest::factory(2))",
            "class",
            "NoteRequest::factory(); no_such_boot()",
        ),
        // The clock: what waits for its unit, and the date that it stops at.
        (
            "function () { $this->travel(5)->minutes(); $this->freezeTime()->addMinutes(2); })",
            "ready",
            "no_such_boot()",
        ),
        (
            "fn () => $this->travel(5)->fortnights())",
            "translator",
            "$this->travel()->fortnights(); no_such_boot()",
        ),
        // Assertions by names that nothing has, and by those that the translation counts.
        (
            "fn () => Illuminate\\Support\\Facades\\Bus::assertBatched(fn ($batch) => true))",
            "translator",
            "no_such_boot(); Bus::assertBatched()",
        ),
        (
            "fn () => Illuminate\\Support\\Facades\\Http::assertSequencesAreEmpty())",
            "translator",
            "no_such_boot(); Http::assertSequencesAreEmpty()",
        ),
        (
            "fn () => Illuminate\\Support\\Facades\\Queue::assertClosurePushed())",
            "translator",
            "no_such_boot(); Queue::assertClosurePushed()",
        ),
        (
            "fn () => Illuminate\\Support\\Facades\\Exceptions::bogus())",
            "translator",
            "no_such_boot(); Exceptions::bogus()",
        ),
        (
            "function () { Illuminate\\Support\\Facades\\Exceptions::fake(); Illuminate\\Support\\Facades\\Exceptions::assertNothingReported(); })",
            "ready",
            "no_such_boot()",
        ),
        (
            "function () { Illuminate\\Support\\Facades\\Mail::fake(); Illuminate\\Support\\Facades\\Mail::assertQueued('App\\Mail\\Bill', fn ($mail) => true); Illuminate\\Support\\Facades\\Mail::assertQueuedTimes('App\\Mail\\Bill', 2); })",
            "ready",
            "no_such_boot()",
        ),
        (
            "fn () => $this->assertBogus(1))",
            "translator",
            "no_such_boot(); $this->assertBogus()",
        ),
        (
            "fn () => $this->assertSame(1, 1))",
            "ready",
            "no_such_boot()",
        ),
        (
            "fn () => expect(1)->toBogus(1))",
            "translator",
            "no_such_boot(); expect()->toBogus()",
        ),
        // Doubles: what Mockery has, what the test told them, and nothing else.
        (
            "fn () => Mockery::mock('Acme\\X')->shouldReceive('a')->bogus())",
            "translator",
            "no_such_boot(); ->bogus() of a double",
        ),
        (
            "function () { $it = Mockery::mock('Acme\\X'); $it->shouldReceive('send')->once()->andReturn(1); expect($it->send())->toBe(1); })",
            "ready",
            "no_such_boot()",
        ),
        // A method that the evaluator has of another kind of value.
        (
            "fn () => request()->mapSpread(fn () => 1))",
            "unknown",
            "no_such_boot(); ->mapSpread() of an object of Laravel, which the evaluator has of other values",
        ),
        // Functions by their names.
        (
            "fn () => array_map('no_such_callback', [1]))",
            "translator",
            "no_such_boot(); no_such_callback()",
        ),
        (
            "fn () => call_user_func('no_such_callback', 1))",
            "translator",
            "no_such_boot(); no_such_callback()",
        ),
        (
            "fn () => array_map(no_such_callback(...), [1]))",
            "unknown",
            "no_such_boot(); no_such_callback()",
        ),
        (
            "fn () => array_map('lacking', [1]))",
            "translator",
            "no_such_boot(); no_such_function()",
        ),
        (
            "fn () => expect(array_map('strtoupper', ['a']))->toBe(['A']))",
            "ready",
            "no_such_boot()",
        ),
        // PHP throws there, and the other cases have their answer.
        (
            "fn () => with(...[]))",
            "translator",
            "no_such_boot(); with() without arguments",
        ),
        // A dataset that only a run reads says nothing of the parameters after it.
        (
            "function (string $word, $date) { $date->addDay(); })->with(fn () => [['x']])->with([[now()]])",
            "unknown",
            "no_such_boot(); ->addDay(), which the evaluator has, of a value that only a run says",
        ),
        // What the translation leaves is not the case before it.
        (
            whole,
            "translator",
            "a case that the translation leaves whole to PHP",
        ),
        (
            untranslated,
            "translator",
            "a case that the translation has without its data",
        ),
    ];
    let head = {
        let deep: String = (1..60)
            .map(|at| format!("function deep{at}() {{ return deep{}(); }}\n", at + 1))
            .collect();
        format!(
            "{deep}function deep60() {{ no_such_end(); }}\nfunction again($n) {{ return $n > 0 ? again($n - 1) : 0; }}\nfunction lacking() {{ no_such_function(); }}\nfunction asked(string $named = 'word') {{ return fake()->{{$named}}(); }}\nfunction lacks($word = null, string $named = 'no_such_word') {{ return fake()->{{$named}}(); }}\nfunction fork($f) {{ fork(fn () => $f); fork(fn () => $f); }}\n"
        )
    };
    let beta = [(
        "fn () => expect(1)->toBe(1))",
        "translator",
        "no_such_boot(); no_such_trait()",
    )];
    // The hooks of a file and of a group count wherever they are.
    let gamma = [
        (
            "fn () => expect(1)->toBe(1)); beforeEach(function () { no_such_before(); })",
            "translator",
            "no_such_after(); no_such_before()",
        ),
        (
            "fn () => expect(1)->toBe(1)); afterEach(fn () => no_such_after())",
            "translator",
            "no_such_after(); no_such_before()",
        ),
    ];
    checked(
        base,
        &[
            (&head, alpha),
            ("use Tests\\Concerns\\Boots;\nuses(Boots::class);\n", &beta),
            ("", &gamma),
        ],
        |command| {
            command.env("FACTS", facts);
        },
    );
}

/// The application in Rust has the routes and the commands that its source says in any of its ways.
#[test]
fn check_reads_each_way_to_write_a_route_and_a_command() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(
        &base.join("api/src/routes.rs"),
        r#"
pub fn routes(route: &mut Router) {
    route.resource("photos", Resource::new().index(list).show(view));
    route.resource("photos.notes", Resource::new().store(add));
    route.resource("drafts", Resource::new().index(list)).except(Action::Index);
    resource!(handlers::albums);
    resource!(labels::{index});
    route.redirect("/old", "/new");
    route.prefix("admin").group(|route| {
        route.get("plain", plain);
    });
    cache.put("kept", value);
}
"#,
    );
    write(
        &base.join("api/src/handlers/albums.rs"),
        "pub async fn index() {}\npub async fn destroy() {}\n",
    );
    write(
        &base.join("api/src/commands.rs"),
        "#[command(description = \"x\", name = \"later:named\")]\nfn a() {}\n#[command(\"first:named\")]\nfn b() {}\n// #[command(name = \"commented:out\")]\n#[cfg(test)]\nmod tests {\n    #[command(\"of:tests\")]\n    fn c() {}\n}\n",
    );
    write(
        &base.join("package/src/lib.rs"),
        "#[command(name = \"cache:clear\")]\nstruct Clear;\n",
    );
    let metadata = serde_json::json!({"packages": [{
        "name": "laravel-rust",
        "manifest_path": base.join("package/Cargo.toml"),
        "dependencies": [],
    }]});
    let get = |path: &str| format!("fn () => $this->get('{path}'))");
    let runs = |name: &str| format!("fn () => $this->artisan('{name}'))");
    let asked = [
        (get("/photos"), "ready", ""),
        (get("/photos/7"), "ready", ""),
        (
            get("/photos/7/edit"),
            "port",
            "the route GET /photos/{id}/edit",
        ),
        (
            "fn () => $this->post('/photos/7/notes'))".to_owned(),
            "ready",
            "",
        ),
        (get("/drafts"), "unknown", "the route GET /drafts"),
        (get("/albums"), "ready", ""),
        (
            "fn () => $this->delete('/albums/7'))".to_owned(),
            "ready",
            "",
        ),
        (get("/albums/7"), "port", "the route GET /albums/{id}"),
        (get("/labels"), "ready", ""),
        (get("/old"), "ready", ""),
        (get("/admin/plain"), "ready", ""),
        (
            "fn () => $this->put('/kept'))".to_owned(),
            "port",
            "the route PUT /kept",
        ),
        (runs("later:named"), "ready", ""),
        (runs("first:named"), "ready", ""),
        (runs("cache:clear"), "ready", ""),
        (runs("commented:out"), "port", "the command commented:out"),
        (runs("of:tests"), "port", "the command of:tests"),
    ];
    let asked: Vec<_> = asked
        .iter()
        .map(|(code, verdict, why)| (code.as_str(), *verdict, *why))
        .collect();
    checked(base, &[("", &asked)], |command| {
        command.env("METADATA", metadata.to_string());
    });
}

/// A resource of JSON:API has the writes that its source asks for. One that the application in PHP lacks too isn't
/// missing: the refusal is what the test expects.
#[test]
fn check_knows_what_a_resource_lets_write() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(
        &base.join("api/src/resources.rs"),
        r#"
impl Resource for Coin {
    const TYPE: &'static str = "coins";
}
impl Resource for Mint {
    const TYPE: &'static str = "mints";
}
pub fn resources(server: &mut Resources<'_>) {
    server.resource::<Coin>().store_with(create).update();
    server.resource::<Mint>();
}
"#,
    );
    let facts = r#"
pub static PATHS: &[(&str, &str, &[&str])] = &[
    ("GET|HEAD", "^/v1/coins/(?P<coin>[^/]++)$", &[]),
    ("POST", "^/v1/coins$", &[]),
    ("PATCH", "^/v1/coins/(?P<coin>[^/]++)$", &[]),
    ("GET|HEAD", "^/v1/mints/(?P<mint>[^/]++)$", &[]),
    ("POST", "^/v1/mints$", &[]),
    ("PATCH", "^/v1/mints/(?P<mint>[0-9]+)$", &[]),
    ("GET|HEAD", "^/v1/notes$", &[]),
    ("PUT", "^/v1/mints/(?P<mint>[0-9]+)/keys/(?P<key>[a-z]+)$", &[]),
];
"#;
    let asked = [
        ("fn () => $this->post('/v1/coins'))", "ready", ""),
        ("fn () => $this->patch('/v1/coins/7'))", "ready", ""),
        ("fn () => $this->get('/v1/mints/7'))", "ready", ""),
        (
            "fn () => $this->post('/v1/mints'))",
            "port",
            "the route POST /v1/mints",
        ),
        (
            "fn () => $this->patch('/v1/mints/' . random_int(1, 9)))",
            "port",
            "the route PATCH /v1/mints/{id}",
        ),
        // Neither of them has it.
        ("fn () => $this->delete('/v1/mints/7'))", "ready", ""),
        (
            "fn () => $this->delete('/v1/mints/' . random_int(1, 9)))",
            "ready",
            "",
        ),
        ("fn () => $this->post('/v1/nowhere'))", "ready", ""),
        // PHP says 405 of it, and the one in Rust 404.
        (
            "fn () => $this->post('/v1/notes'))",
            "port",
            "the route POST /v1/notes",
        ),
        (
            "fn () => $this->put('/v1/mints/' . random_int(1, 9) . '/keys/' . Str::random(3)))",
            "port",
            "the route PUT /v1/mints/{id}/keys/{id}",
        ),
        // Nothing says that what isn't known is an id.
        (
            "fn () => $this->delete('/v1/mints/7/' . random_int(1, 9)))",
            "port",
            "the route DELETE /v1/mints/{id}/{id}",
        ),
    ];
    checked(base, &[("", &asked)], |command| {
        command.env("APP_FACTS", facts);
    });
}

/// `--check` takes [[rust.not_applicable]] as a run does: it says how many it leaves out, and refuses an old entry.
#[test]
fn check_says_what_does_not_apply() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config = base.join("laravel-testing.toml");
    let whole = std::fs::read_to_string(&config).unwrap();
    let apart = |name: &str| {
        format!(
            "{whole}\n[[rust.not_applicable]]\ntests = \"tests/Beta.php\"\nname = \"{name}\"\nreason = \"it reads the PHP\"\n"
        )
    };
    let check = || suite_rust(base, "tests").arg("--check").output().unwrap();

    write(&config, &apart("it works"));
    let output = check();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success()
            && stdout.contains("1 cases")
            && stdout.contains("1 don't apply to the application in Rust")
            && stdout.contains("it reads the PHP"),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );

    write(&config, &apart("it is gone"));
    let output = check();
    assert!(
        !output.status.success()
            && String::from_utf8_lossy(&output.stderr).contains("matches no case"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The facts of the application come from its tests and languages too, so a change of one reads them again.
#[test]
fn a_change_of_what_the_facts_come_from_reads_them_again() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(
        &base.join("app/composer.json"),
        r#"{"autoload": {"psr-4": {"App\\": "app/", "Shop\\": "modules/shop"}}}"#,
    );
    let calls = base.join("calls");
    let scripts = |change: &str| {
        let _ = std::fs::remove_file(&calls);
        let output = suite_rust(base, "tests/Alpha.php")
            .env("CALLS", &calls)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{change}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::read_to_string(&calls).unwrap_or_default()
    };
    let read = |calls: &str| {
        ["factories.php", "models.php", "browser-app.php"]
            .iter()
            .all(|script| calls.contains(script))
    };

    assert!(read(&scripts("the first run")));
    let same = scripts("no change");
    assert!(!same.contains("factories.php"), "{same}");
    for (path, text) in [
        ("tests/Concerns/Totals.php", "<?php trait Totals {}"),
        ("tests/Concerns/Totals.php", "<?php trait Totals { }"),
        ("lang/es/validation.php", "<?php return [];"),
        ("modules/shop/Price.php", "<?php class Price {}"),
    ] {
        write(&base.join("app").join(path), text);
        let calls = scripts(path);
        assert!(read(&calls), "{path}: {calls}");
        let same = scripts(path);
        assert!(!same.contains("factories.php"), "{path}: {same}");
    }
    std::fs::remove_file(base.join("app/tests/Concerns/Totals.php")).unwrap();
    assert!(read(&scripts("a file that goes")));
    // What the configuration gives to that PHP.
    let config = base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap() + "\n[env]\nAPP_LOCALE = \"es\"\n";
    write(&config, &text);
    assert!(read(&scripts("[env]")));
}

/// A change of a helper reaches the program, and not the code that every test is compiled against.
#[test]
fn a_change_of_a_helper_writes_the_tables_alone() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let home = base.join(".laravel-test/rust");
    let made = |name: &str| std::fs::read_to_string(home.join(name)).unwrap();
    let run = |text: &str| {
        write(&base.join("app/tests/Helpers.php"), text);
        let output = suite_rust(base, "tests/Alpha.php").output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let evaluator = ["lib", "signatures", "app", "factories"].map(|name| {
            let folder = if name == "lib" { "src/" } else { "" };
            made(&format!("evaluator/{folder}{name}.rs"))
        });
        (evaluator, made("facts.rs"))
    };

    let (evaluator, facts) = run("<?php function total($tax = 1) {}\n");
    assert!(facts.contains(r#"("total", &[("tax", "1")])"#), "{facts}");
    let (same, facts) = run("<?php function total($tax = 2) {}\n");
    assert!(facts.contains(r#"("total", &[("tax", "2")])"#), "{facts}");
    assert_eq!(evaluator, same);
}

/// The cases of `[[rust.not_applicable]]` are not in the crate, and the run says how many and why.
#[test]
fn cases_that_do_not_apply_to_rust_are_told_and_do_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config = base.join("laravel-testing.toml");
    let before = std::fs::read_to_string(&config).unwrap();
    let run = |entry: &str| {
        write(
            &config,
            &format!("{before}\n[[rust.not_applicable]]\n{entry}\n"),
        );
        let output = suite_rust(base, "tests").output().unwrap();
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };

    let (passed, stdout, stderr) =
        run("tests = \"tests/Alpha.php\"\nreason = \"it reads the PHP\"");
    assert!(passed, "{stdout}{stderr}");
    assert!(
        stdout.contains("Rust backend: 1 of 1 cases, 1 don't apply, compiling 1 of 2 files"),
        "{stdout}"
    );
    assert!(
        stdout.contains("- 1 of tests/Alpha.php: it reads the PHP\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("ran Beta__it_works") && !stdout.contains("Alpha__it_works"),
        "{stdout}"
    );
    let suite = std::fs::read_to_string(base.join(".laravel-test/rust/tests/suite.rs")).unwrap();
    assert!(!suite.contains("Alpha__it_works"), "{suite}");

    for (entry, error) in [
        ("tests = \"tests/Alpha.php\"", "missing field `reason`"),
        (
            "tests = \"tests/Gamma.php\"\nreason = \"it is gone\"",
            "matches no test file",
        ),
        (
            "tests = \"tests/Alpha.php\"\nname = \"it worked\"\nreason = \"it has another name\"",
            "matches no case",
        ),
    ] {
        let (passed, stdout, stderr) = run(entry);
        assert!(
            !passed && stderr.contains(error) && !stdout.contains("ran "),
            "{stdout}{stderr}"
        );
    }
}

/// libtest counts a skipped case as one that passed: here it is told apart, and the run ends well all the same.
#[test]
fn a_skipped_case_is_told_apart_with_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let started = Instant::now();
    // What a case left running holds the output, and the run doesn't wait for it.
    let output = suite_rust(base, "tests/Alpha.php")
        .env("SKIP", "no service here")
        .env("LEFT", "1")
        .output()
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(15));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    for line in [
        "test Alpha__it_works ... skipped\n",
        "test result: ok. 0 passed; 1 skipped; 0 failed; 0 ignored;",
        "Rust backend: 0 passed, 1 skipped, 0 failed of 1 cases in ",
        "Tests that were skipped: 1\n- tests/Alpha.php: it works: no service here\n",
    ] {
        assert!(stdout.contains(line), "{line}: {stdout}");
    }

    let output = suite_rust(base, "tests/Alpha.php").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Rust backend: 1 passed, 0 skipped, 0 failed of 1 cases in ")
            && !stdout.contains("Tests that were skipped"),
        "{stdout}"
    );
}

/// Of a server, the database of the models is made again when it is gone, and what a run wrote stays when it is there.
#[test]
fn a_database_of_the_models_that_is_gone_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(&base.join("bin/pg_dump"), "#!/bin/sh\n");
    std::fs::set_permissions(
        base.join("bin/pg_dump"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let config = base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap() + "\n[env]\nDB_CONNECTION = \"pgsql\"\n";
    write(&config, &text);
    let calls = base.join("calls");
    let run = |databases: &str| {
        let _ = std::fs::remove_file(&calls);
        let output = suite_rust(base, "tests/Alpha.php")
            .env("CALLS", &calls)
            .env("DATABASES", databases)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "{said}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let calls = std::fs::read_to_string(&calls).unwrap();
        assert_eq!(calls.matches("databases.php").count(), 1, "{calls}");
        (said, calls.contains("browser-schema.php"))
    };

    assert!(run("missing\n").1);
    assert!(!run("there\n").1);
    let (said, made) = run("missing\n");
    assert!(
        made && said.contains("its database app_testing_models_") && said.contains(" is gone"),
        "{said}"
    );
    assert!(!run("there\n").1);
}

/// A database that the application would not use stops the run before anything writes on it, and no later run takes what
/// that one left.
#[test]
fn a_database_that_is_refused_is_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let calls = base.join("calls");
    let run = |refused: &str| {
        let _ = std::fs::remove_file(&calls);
        let output = suite_rust(base, "tests/Alpha.php")
            .env("CALLS", &calls)
            .env("REFUSED", refused)
            .output()
            .unwrap();
        let calls = std::fs::read_to_string(&calls).unwrap();
        (output.status.success(), calls)
    };

    let (passed, calls) = run("1");
    assert!(!passed && !calls.contains("models.php"), "{calls}");
    assert_eq!(calls.matches("browser-schema.php").count(), 1, "{calls}");
    let (passed, calls) = run("");
    assert!(passed && calls.contains("models.php"), "{calls}");
    assert!(calls.matches("browser-schema.php").count() > 1, "{calls}");
}

/// What only the models come from leaves the database as it is, and the PHP that makes its rows does not.
#[test]
fn the_database_of_the_models_is_made_again_only_for_what_it_comes_from() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config = base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    let calls = base.join("calls");
    let run = |tests: &str, data: &str, seeder: &str, php: &str| {
        let text = text.replace(
            "tests = [\"tests\"]\n",
            &format!("tests = {tests}\ndata = {data}\n"),
        );
        write(
            &config,
            &format!("{text}\n[template]\nseeder = \"{seeder}\"\n"),
        );
        let _ = std::fs::remove_file(&calls);
        let output = suite_rust(base, "tests/Alpha.php")
            .env("CALLS", &calls)
            .env("IDENTITY", php)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let calls = std::fs::read_to_string(&calls).unwrap();
        (
            calls.contains("browser-schema.php"),
            calls.contains("browser-app.php"),
        )
    };
    let (one, two) = (r#"["tests"]"#, r#"["tests", "tests/Beta.php"]"#);

    assert_eq!(run(two, "[]", "Shop", "8.4"), (true, true));
    assert_eq!(run(two, "[]", "Shop", "8.4"), (false, false));
    let other = r#"["tests/Beta.php", "tests"]"#;
    assert_eq!(run(other, "[]", "Shop", "8.4"), (false, false));
    assert_eq!(run(one, "[]", "Shop", "8.4"), (false, true));
    assert_eq!(run(one, r#"["Made"]"#, "Shop", "8.4"), (false, true));
    assert_eq!(run(one, r#"["Made"]"#, "Market", "8.4"), (true, true));
    assert_eq!(run(one, r#"["Made"]"#, "Market", "8.5"), (true, true));
    assert_eq!(run(one, r#"["Made"]"#, "Market", "8.5"), (false, false));
}

/// Without `[rust] schema` the tables come from the suite's database: one without any is told, with how to fill it.
#[test]
fn a_suite_database_without_tables_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config = base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config)
        .unwrap()
        .replace("schema = \"schema.sql\"\n", "")
        + "\n[env]\nDB_CONNECTION = \"pgsql\"\n";
    write(&config, &text);
    for (databases, says) in [
        (
            "there\nempty\n",
            "The suite's database app_testing has no table",
        ),
        (
            "missing\nmissing\n",
            "The suite's database app_testing does not exist",
        ),
    ] {
        let output = suite_rust(base, "tests/Alpha.php")
            .env("DATABASES", databases)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success()
                && error.contains(says)
                && error.contains("DB_DATABASE=app_testing php artisan migrate"),
            "{error}"
        );
    }
}
