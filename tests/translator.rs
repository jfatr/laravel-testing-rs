//! What migration/source.php writes, with the PHP of the machine and the parser of tenancy/vendor, which it takes by default.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Translates tests/HomeTest.php of the application in `root`. Returns the text of each file written.
fn translate(root: &Path, index: Option<&Path>) -> Vec<(PathBuf, String)> {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let target = tempfile::tempdir().unwrap();
    let config = target.path().join("config.json");
    // Reading so few files takes less than what the index is for: 0 keeps it all the same.
    let options = json!({"target": target.path(), "helpers": ["tests/Pest.php"], "sources": ["app"],
        "files": test_files(root), "preserve_inactive": false, "jobs": 1, "index": index, "index_millis": 0});
    write(&config, &options.to_string());
    let output = Command::new("php")
        .current_dir(root)
        .arg(repository.join("migration/source.php"))
        .arg(&config)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}");
    std::fs::remove_file(config).unwrap();
    let mut files: Vec<(PathBuf, String)> = std::fs::read_dir(target.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            (path.file_name().unwrap().into(), text)
        })
        .collect();
    files.sort();
    files
}

// The ones of tests/, as `suite` lists them.
fn test_files(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![root.join("tests")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.to_str().unwrap().ends_with("Test.php") {
                found.push(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_string(),
                );
            }
        }
    }
    found
}

fn application(home: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (file, text) in [
        ("tests/Pest.php", helper("7").as_str()),
        ("app/Status.php", status("open").as_str()),
        ("tests/HomeTest.php", home),
    ] {
        write(&dir.path().join(file), text);
    }
    dir
}

fn helper(value: &str) -> String {
    format!("<?php\nfunction answer(): int\n{{\n    return {value};\n}}\n")
}

fn status(value: &str) -> String {
    format!("<?php\nnamespace App;\nenum Status: string\n{{\n    case Open = '{value}';\n}}\n")
}

#[test]
fn the_saved_index_gives_the_translation_of_the_present_sources() {
    let dir = application(
        "<?php\nuse App\\Status;\nit('answers', function () {\n    expect(answer())->toBe(7);\n    expect(Status::Open->value)->toBe('open');\n});\n",
    );
    let root = dir.path().canonicalize().unwrap();
    let index = root.join("translator.index");
    let saved = || std::fs::read(&index).unwrap();
    let plain = translate(&root, None);
    assert_eq!(translate(&root, Some(&index)), plain);
    let first = saved();
    // A translation that reads the sources again replaces the file, and this one keeps it.
    let kept = root.join("kept.index");
    std::fs::hard_link(&index, &kept).unwrap();
    assert_eq!(translate(&root, Some(&index)), plain);
    std::fs::write(&kept, "").unwrap();
    assert!(
        saved().is_empty(),
        "the second translation did not use the index"
    );
    std::fs::write(&index, first).unwrap();

    let mut before = plain;
    for (file, text) in [
        ("app/Status.php", status("opened")),
        ("tests/Pest.php", helper("8")),
    ] {
        write(&root.join(file), &text);
        let after = translate(&root, Some(&index));
        assert_eq!(after, translate(&root, None), "{file}");
        assert_ne!(after, before, "{file}");
        before = after;
    }
}

#[test]
fn a_test_without_translation_has_its_name_and_whether_php_skips_it() {
    let dir = application(
        r#"<?php
todo('later');
describe('off', function () { it('waits', function () { expect(1)->toBe(1); }); })->skip();
it('rests', function () { expect(1)->toBe(1); })->skip();
it('sleeps', function () { expect(1)->toBe(1); })->skip('slow');
it('comes', function () { expect(1)->toBe(1); })->todo();
describe('maybe', function () { it('runs', function () { expect(1)->toBe(1); }); })->skip(fn () => PHP_OS === 'x');
it('is higher order')->expect(1)->toBe(1);
describe('on', function () { it('evaluates', function () { eval('1;'); }); });
describe('unsure', function () {
    todo('later');
    it('rests', function () { expect(1)->toBe(1); })->skip();
    it('comes', function () { expect(1)->toBe(1); })->todo(assignee: 'ana', issue: 12);
    it('runs', function () { expect(1)->toBe(1); });
    it('waits '.PHP_OS, function () { expect(1)->toBe(1); })->skip('slow');
})->skip(fn () => PHP_OS === 'x');
describe('hooked', function () {
    it('waits', function () { expect(1)->toBe(1); });
    beforeEach(function () { $this->markTestSkipped(); });
})->skip(fn () => PHP_OS === 'x');
$reason = 'slow';
describe('own', function () {
    $reason = PHP_OS === 'x';
    it('runs', function () { expect(1)->toBe(1); })->skip($reason);
})->skip(fn () => PHP_OS === 'x');
describe('short', function () {
    beforeEach(fn () => $this->markTestSkipped());
    it('waits', function () { expect(1)->toBe(1); });
})->skip(fn () => PHP_OS === 'x');
describe('fails', function () {
    // PHP does not give $this to a static function, so Pest fails here.
    beforeEach(static fn () => $this->markTestSkipped());
    it('waits', function () { expect(1)->toBe(1); });
})->skip(fn () => PHP_OS === 'x');
"#,
    );
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let (_, manifest) = files
        .iter()
        .find(|(path, _)| path.ends_with("manifest.json"))
        .unwrap();
    let manifest: Value = serde_json::from_str(manifest).unwrap();
    let rows = manifest["tests/HomeTest.php"]["review"].as_array().unwrap();
    let mut rows: Vec<(u64, &str, bool)> = rows
        .iter()
        .map(|row| {
            (
                row["line"].as_u64().unwrap(),
                row["name"].as_str().unwrap_or("unknown"),
                row["skipped"] == true,
            )
        })
        .collect();
    rows.sort_unstable();
    assert_eq!(
        rows,
        [
            (2, "later", true),
            (3, "`off` → it waits", true),
            (4, "it rests", true),
            (5, "it sleeps", true),
            (6, "it comes", true),
            (7, "`maybe` → it runs", false),
            (8, "it is higher order", false),
            (9, "`on` → it evaluates", false),
            (11, "`unsure` → later", true),
            (12, "`unsure` → it rests", true),
            (13, "`unsure` → it comes", true),
            (14, "`unsure` → it runs", false),
            (15, "unknown", true),
            (18, "`hooked` → it waits", true),
            (24, "`own` → it runs", false),
            (28, "`short` → it waits", true),
            (33, "`fails` → it waits", false),
        ],
        "{manifest}"
    );
}

#[test]
fn a_file_with_a_static_hook_is_not_translated() {
    let dir = application(
        "<?php\nbeforeEach(static fn () => $this->markTestSkipped());\nit('fails', function () { expect(1)->toBe(1); });\n",
    );
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let manifest = &files
        .iter()
        .find(|(path, _)| path.ends_with("manifest.json"))
        .unwrap()
        .1;
    let manifest: Value = serde_json::from_str(manifest).unwrap();
    let row = &manifest["tests/HomeTest.php"];
    assert!(
        row["cases"] == json!([]) && row["review"][0]["skipped"].is_null(),
        "{manifest}"
    );
    assert_eq!(
        row["review"][0]["reason"], "line 2 complex lifecycle hook",
        "{manifest}"
    );
}

#[test]
fn json_api_requests_and_assertions_are_rust() {
    let dir = application(
        r#"<?php
it('shows', function () {
    $response = $this->jsonApi()->expects('tags')->includePaths('author', 'posts')->get('/tags/1');
    $response->assertFetchedOne(['type' => 'tags', 'id' => '1'])->assertIsIncluded('authors', '7');
});
it('creates', function () {
    $data = ['type' => 'tags'];
    $this->jsonApi('tags')->withData($data)->filter(['name' => 'x'])->post('/tags', ['X-Team' => '1'])
        ->assertCreatedWithServerId('/tags', $data);
});
it('has another builder', function () {
    $this->jsonApi()->expects('tags')->asFormUrlEncoded()->get('/tags')->assertStatus(200);
});
"#,
    );
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    for line in [
        r#"let response = app.json_api("tags").include_paths(["author", "posts"]).get("/tags/1").now();"#,
        r#"response.assert_fetched_one(json!({ "type": "tags", "id": "1" })).assert_is_included("authors", "7");"#,
        r#"app.json_api("tags").data(&data_2).filter(json!({ "name": "x" })).headers(json!({ "X-Team": "1" })).post("/tags").now().assert_created_with_server_id("/tags", &data_2);"#,
        // What the API does not have is still PHP.
        "asFormUrlEncoded()",
    ] {
        assert!(code.contains(line), "{line}\n\n{code}");
    }
}

#[test]
fn factories_and_models_are_rust() {
    let dir = application(
        r#"<?php
use App\Models\{Company, Tag};
it('makes', function () {
    $company = Company::factory()->create();
    $this->tag = Tag::factory()->item()->withCompany($company)->count(2)->create();
    $tag = Tag::factory()->for($company)->state(['name' => 'x', 'meta' => ['a' => null]])->create(['kind' => $company->kind]);
    $made = Tag::factory(3)->ownedBy($company, 'me')->ownedBy(answer())->make($tag->options);
    $this->getJson('/tags/'.$tag->getRouteKey())->assertJsonPath('company', $this->tag->company->fresh()->id);
    $tag->refresh();
    $made->first();
});
it('stays', function () {
    $tag = Tag::factory()->withCompany(...answer())->create();
    $tag->publish();
    expect($tag->company?->name)->toBe('x');
});
"#,
    );
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    for line in [
        "classes! {\n    App::Models::Company { factory(); }\n    App::Models::Tag { factory(); factory_with(value) = \"factory\"; }\n}\n",
        "    owned_by(value);\n    owned_by_with(company, value) = \"ownedBy\";\n",
        r#"app.set_attr("tag", Tag::factory().item().with_company(&company).count(2).create()).now();"#,
        r#"create!(Tag::factory().for_(&company).state(json!({ "name": "x", "meta": { "a": null } })) { kind: company.attr("kind") }).now();"#,
        r#"Tag::factory_with(3).owned_by_with(&company, "me").owned_by(answer()).make(tag.attr("options")).now();"#,
        "tag.route_key().now()",
        r#"app.attr("tag").attr("company").fresh().attr("id").now();"#,
        "tag.refresh().now();",
        // PHP spreads a list over the parameters.
        r#"with_company_with(values: "...") = "withCompany";"#,
        "Tag::factory().with_company_with(answer()).create().now();",
        "tag.publish().now();",
        r#"checks.expect(tag.attr("company").attr_if_any("name")).to_be("x")?;"#,
    ] {
        assert!(code.contains(line), "{line}\n\n{code}");
    }
}

#[test]
fn loops_and_closures_are_rust() {
    let dir = application(
        r#"<?php
use App\Models\Tag;
it('loops', function () {
    $names = [];
    foreach (Tag::query()->get() as $position => $tag) {
        $names[] = $tag->name;
        expect($position)->toBeLessThan(3);
    }
    $kinds = array_map(fn (Tag $tag): string => match ($tag->kind) { 'a', 'b' => 'first', default => 'other' }, Tag::all()->all());
    $texts = array_filter($kinds, is_string(...));
    $this->total = function (array $prices, int $type = 1): int {
        $total = 0;
        foreach ($prices as $price) {
            $total += $price * $type;
        }
        return $total;
    };
    expect(($this->total)([1, 2]))->toBe(3);
});
it('keeps the class', function () {
    app()->instance('tag', new class(3) extends Tag implements Countable {
        use \App\Models\HasLabel { label as public; }
        protected const int LIMIT = 0;
        public array $namesSeen = [];
        public function __construct(private ?int $size = null) {}
        public function name(string $of, ?Tag &$tag = null): string {
            $total = 0;
            foreach ($this->namesSeen as $key => $name) {
                if ($name === $of) { $total++; continue; }
                $total += $this->size;
            }
            $this->namesSeen[] = $of;
            return parent::name($total);
        }
    });
    expect(app('tag')->name('x'))->toBe('x');
});
it('reads the last one', function () {
    foreach (Tag::query()->get() as $tag) {
        $tag->publish();
    }
    expect($tag->name)->toBe('x');
});
it('counts', function () {
    $count = 0;
    Tag::saved(function (Tag $saved) use (&$count): void {
        if (str_contains($saved->name, 'x')) {
            $count++;
        }
    });
    $this->remembered = function () {
        $first = Tag::query()->first();
        return once(fn () => $first);
    };
    expect($count)->toBe(0);
});
"#,
    );
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    println!("{code}");
    for line in [
        "let get_2 = Tag::query().get().now();",
        "for (position, tag) in get_2.entries() {",
        "names.push_next(value_2)?;",
        "checks.expect(&position).to_be_less_than(3)?;",
        r#"php_match!(tag.attr("kind"); ["a", "b"] => "first", _ => "other")"#,
        r#"Php::callable("is_string")"#,
        r#"rust_fn!({ //~ (prices: "array", type_ "type": "int" = 1)"#,
        "for price in prices.iter() {",
        // The closure shares the counter of the test.
        "let count = Shared::new(0);",
        r#"rust_fn!({ //~ (saved: Tag) use (&count)"#,
        r#"if text_contains(saved.attr("name"), "x") {"#,
        "count += 1;",
        // `once()` remembers by the function that calls it, so PHP runs this one.
        "php_fn!(() => php_do! { let first = Tag::query().first(); once(php_fn!(() => &first)) })",
        // PHP declares an anonymous class.
        "php_class!((3) extends Tag implements Countable {",
        "use HasLabel {",
        "label as pub,",
        r#"protected const LIMIT: "int" = 0;"#,
        r#"pub names_seen: "array" = list![];"#,
        r#"pub fn new(this, private size: ?"int" = Null) {}"#,
        r#"pub fn name(this, of: "string", &tag: ?Tag = Null) -> "string" {"#,
        r#"for (key, name) in (this.attr("namesSeen")) {"#,
        "total += 1;",
        "continue;",
        r#"Php::scoped("parent", "name", args![&total])"#,
        // PHP leaves the last item in the variable of the loop, so this one is of PHP too.
        "foreach (",
    ] {
        assert!(code.contains(line), "{line}\n\n{code}");
    }
}

#[test]
fn chained_database_checks_are_separate_statements() {
    let dir = application(
        r#"<?php
use App\Models\Tag;
it('saves', function () {
    $this->assertDatabaseHas(Tag::class, ['name' => 'x'])
        ->assertDatabaseMissing(Tag::class, ['name' => 'y'])
        ->assertDatabaseCount('tags', 1);
});
"#,
    );
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    let places: Vec<usize> = [
        "assert_database_has(",
        "assert_database_missing(",
        "assert_database_count(",
    ]
    .iter()
    .map(|check| {
        code.find(check)
            .unwrap_or_else(|| panic!("{check}\n\n{code}"))
    })
    .collect();
    assert!(places.is_sorted(), "{code}");
}

/// The reason that keeps each test out of the translation of an application with these files.
fn reasons(files: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    let dir = application(files[0].1);
    for (file, text) in &files[1..] {
        write(&dir.path().join(file), text);
    }
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let (_, manifest) = files
        .iter()
        .find(|(path, _)| path.ends_with("manifest.json"))
        .unwrap();
    let manifest: Value = serde_json::from_str(manifest).unwrap();
    let home = &manifest["tests/HomeTest.php"];
    let mut found: std::collections::BTreeMap<String, String> = home["review"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|case| {
            (
                case["name"].as_str().unwrap_or_default().to_owned(),
                case["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    for case in home["cases"].as_array().unwrap() {
        found.insert(case[1].as_str().unwrap().to_owned(), "translated".into());
    }
    found
}

#[test]
fn what_a_file_covers_or_mutates_runs_nothing() {
    let test = |call: &str| {
        reasons(&[(
            "",
            &format!(
                "<?php\nuse App\\Status;\n{call};\nit('answers', function () {{ expect(1)->toBe(1); }});\n"
            ),
        )])
    };
    for call in [
        "covers(Status::class)",
        "mutates(Status::class)",
        "mutates(Status::class, App\\Other::class)",
    ] {
        assert_eq!(test(call)["it answers"], "translated", "{call}");
    }
    assert!(test("mutates($classes)")[""].contains("dynamic mutates"));
    assert!(test("prepare(Status::class)")[""].contains("file setup or helper"));
}

// Only PHP knows the class of an object: the adapter checks what it takes by reference, in the files that
// call a class outside the translator's list and in no other of the same process.
#[test]
fn a_variable_that_an_object_can_fill_is_checked() {
    let dir = application(
        r#"<?php
use Billing\Box;
it('calls', function () { $box = new Box; $rows = []; $box->fill($rows); expect($rows)->toBe([]); });
it('calls what is not null', function () { $box = new Box; $rows = []; $box?->next->fill($rows); expect($rows)->toBe([]); });
it('calls a callable', function () { $box = new Box; $fill = $box->fill(...); $rows = []; $fill($rows); expect($rows)->toBe([]); });
it('calls a closure on an object', function () { $end = '!'; expect((fn ($end) => $this->secret.$end)->call(new Box, $end))->toBe('s!'); });
"#,
    );
    for (file, text) in [
        (
            "composer.json",
            r#"{"autoload": {"psr-4": {"App\\": "app/", "Billing\\": "billing/"}}}"#,
        ),
        (
            "billing/Box.php",
            "<?php\nnamespace Billing;\nclass Box { public ?Box $next = null; private string $secret = 's'; public function fill(array &$rows): void { $rows[] = 1; } }\n",
        ),
        // After the other one, in the same process.
        (
            "tests/OtherTest.php",
            "<?php\nuse App\\Svc;\nit('mocks', function () { $svc = Mockery::mock(Svc::class); $svc->shouldReceive('fill')->andReturn(9); $rows = []; expect($svc->fill($rows))->toBe(9); });\n",
        ),
        (
            "app/Svc.php",
            "<?php\nnamespace App;\nclass Svc { public function fill(array &$rows): int { return 1; } }\n",
        ),
    ] {
        write(&dir.path().join(file), text);
    }
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let code = |name: &str| {
        &files
            .iter()
            .find(|(path, _)| path.ends_with(name))
            .unwrap_or_else(|| panic!("{name}: {files:?}"))
            .1
    };
    let home = code("HomeTest.rs");
    for call in [
        r#"by_value(&box_, "fill", list![0]).fill(&rows)"#,
        r#"by_value(receiver.attr("next"), "fill", list![0]).fill(&rows)"#,
        "by_value_call(fill.closure(), list![0]).apply(args![&rows])",
        ".call_(BillingBox::new(), &end)",
    ] {
        assert!(home.contains(call), "{call}\n\n{home}");
    }
    assert!(!code("OtherTest.rs").contains("by_value"));
}

// The runner translates a test again when a file of its row in the manifest changes.
#[test]
fn a_dataset_of_the_folder_is_a_source_of_the_test() {
    let dir = application(
        "<?php\nit('takes a row', function (int $n) { expect($n)->toBe(1); })->with('numbers');\n",
    );
    let path = dir.path().join("tests/Datasets/Numbers.php");
    write(&path, "<?php\ndataset('numbers', [1]);\n");
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let (_, manifest) = files
        .iter()
        .find(|(path, _)| path.ends_with("manifest.json"))
        .unwrap();
    let manifest: Value = serde_json::from_str(manifest).unwrap();
    let sources = &manifest["tests/HomeTest.php"]["sources"];
    assert!(
        sources["tests/Datasets/Numbers.php"].is_string(),
        "{manifest}"
    );
}

// Which classes outside the translator's list a test may call: what Composer says of each package decides.
#[test]
fn a_test_calls_the_classes_of_the_application_and_of_its_laravel_packages() {
    let installed = json!({
        "packages": [
            {"name": "acme/laravel-tools", "require": {"illuminate/support": "*", "acme/core": "*"},
             "autoload": {"psr-4": {"Acme\\Tools\\": "src/"}}, "install-path": "../acme/laravel-tools"},
            {"name": "acme/panel", "require": {"acme/laravel-tools": "*", "other/lib": "*"},
             "autoload": {"psr-4": {"Acme\\Panel\\": "src/"}}, "install-path": "../acme/panel"},
            {"name": "acme/core", "autoload": {"psr-4": {"Acme\\Core\\": "src/"}}, "install-path": "../acme/core"},
            {"name": "other/lib", "autoload": {"psr-4": {"Other\\": "src/"}}, "install-path": "../other/lib"},
            {"name": "dev/tool", "require": {"laravel/framework": "*"},
             "autoload": {"psr-4": {"Dev\\": "src/"}}, "install-path": "../dev/tool"}
        ],
        "dev-package-names": ["dev/tool"]
    })
    .to_string();
    let class = |namespace: &str, name: &str, rest: &str| {
        format!(
            "<?php\nnamespace {namespace};\nclass {name} {rest} {{\n    public static function two(): int {{ return 2; }}\n    public static function fill(array &$rows): int {{ return 2; }}\n}}\n"
        )
    };
    let test = r#"<?php
use Acme\Core\{Pure, Writes};
use Acme\Panel\Panel;
use Acme\Tools\{Cases, Tools};
use Billing\Invoice;
it('calls a module', function () { expect(\Shop\Cart\Cart::two())->toBe(2); });
it('calls the tests of a module', function () { expect(\Shop\Cart\Tests\Cart::two())->toBe(2); });
it('calls its own namespace', function () { expect(Invoice::two())->toBe(2); });
it('calls a Laravel package', function () { expect(Tools::two())->toBe(2); });
it('calls a package over a Laravel package', function () { expect(Panel::two())->toBe(2); });
it('calls a library of its vendor', function () { expect(Pure::two())->toBe(2); });
it('calls a library that writes files', function () { expect(Writes::two())->toBe(2); });
it('calls another library', function () { expect(\Other\Lib::two())->toBe(2); });
it('calls a development package', function () { expect(\Dev\Tool::two())->toBe(2); });
it('calls a class that is missing', function () { expect(\Acme\Tools\Missing::two())->toBe(2); });
it('calls a test case', function () { expect(Cases::two())->toBe(2); });
it('gives a variable to fill', function () { $rows = []; expect(Tools::fill($rows))->toBe(2); });
it('gives its own class a variable to fill', function () { $rows = []; expect(Invoice::fill($rows))->toBe(2); });
"#;
    let found = reasons(&[
        ("", test),
        (
            "composer.json",
            r#"{"autoload": {"psr-4": {"App\\": "app/", "Billing\\": "packages/billing/src"}}}"#,
        ),
        ("vendor/composer/installed.json", &installed),
        (
            "vendor/composer/autoload_psr4.php",
            "<?php\nreturn array(\n    'Shop\\\\Cart\\\\Tests\\\\' => array($baseDir . '/modules/cart/tests'),\n    'Shop\\\\Cart\\\\' => array($baseDir . '/modules/cart/src'),\n);\n",
        ),
        (
            "modules/cart/src/Cart.php",
            &class("Shop\\Cart", "Cart", ""),
        ),
        (
            "modules/cart/tests/Cart.php",
            &class("Shop\\Cart\\Tests", "Cart", ""),
        ),
        (
            "packages/billing/src/Invoice.php",
            &class("Billing", "Invoice", ""),
        ),
        (
            "vendor/acme/laravel-tools/src/Tools.php",
            &class("Acme\\Tools", "Tools", ""),
        ),
        (
            "vendor/acme/laravel-tools/src/Cases.php",
            &class(
                "Acme\\Tools",
                "Cases",
                "extends \\PHPUnit\\Framework\\TestCase",
            ),
        ),
        (
            "vendor/acme/panel/src/Panel.php",
            &class("Acme\\Panel", "Panel", ""),
        ),
        (
            "vendor/acme/core/src/Pure.php",
            &class("Acme\\Core", "Pure", ""),
        ),
        (
            "vendor/acme/core/src/Writes.php",
            &class("Acme\\Core", "Writes", "extends Base"),
        ),
        (
            "vendor/acme/core/src/Base.php",
            "<?php\nnamespace Acme\\Core;\nabstract class Base { public function keep(): void { file_put_contents('/tmp/kept', ''); } }\n",
        ),
        ("vendor/other/lib/src/Lib.php", &class("Other", "Lib", "")),
        ("vendor/dev/tool/src/Tool.php", &class("Dev", "Tool", "")),
    ]);
    for name in [
        "a module",
        "its own namespace",
        "a Laravel package",
        "a package over a Laravel package",
        "a library of its vendor",
        "another library",
        "a development package",
    ] {
        assert_eq!(found[&format!("it calls {name}")], "translated", "{name}");
    }
    let outside = "only application classes may be called";
    for (name, reason) in [
        ("it calls the tests of a module", outside),
        (
            "it calls a library that writes files",
            "package class with direct effects",
        ),
        ("it calls a class that is missing", outside),
        ("it calls a test case", "test framework class"),
        (
            "it gives a variable to fill",
            "reference parameter of Acme\\Tools\\Tools::fill",
        ),
        (
            "it gives its own class a variable to fill",
            "reference parameter of Billing\\Invoice::fill",
        ),
    ] {
        assert!(found[name].contains(reason), "{name}: {}", found[name]);
    }
}

/// What the translator writes for tests/HomeTest.php of an application with these files.
fn home(files: &[(&str, &str)]) -> String {
    let dir = application(files[0].1);
    for (file, text) in &files[1..] {
        write(&dir.path().join(file), text);
    }
    translate(&dir.path().canonicalize().unwrap(), None)
        .into_iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .map_or(String::new(), |(_, text)| text)
}

// Pest gives its functions to the helpers of tests/Pest.php too, and PHPUnit has each check as a function.
#[test]
fn imported_functions_are_the_methods_of_the_test_case() {
    let found = reasons(&[
        (
            "",
            r#"<?php
use App\Models\User;
use function PHPUnit\Framework\assertSame;
use function str_repeat as again;
it('signs in with a helper', function () { signIn(new User); $this->get('/')->assertOk(); });
it('checks with a function of PHPUnit', function () { assertSame('aa', again('a', 2)); });
"#,
        ),
        (
            "tests/Pest.php",
            "<?php\nuse function Pest\\Laravel\\actingAs;\nfunction signIn($user) { actingAs($user); return $user; }\n",
        ),
        (
            "app/Models/User.php",
            "<?php\nnamespace App\\Models;\nclass User extends \\Illuminate\\Foundation\\Auth\\User {}\n",
        ),
    ]);
    for name in [
        "it signs in with a helper",
        "it checks with a function of PHPUnit",
    ] {
        assert_eq!(found[name], "translated", "{name}");
    }
}

// `X::new()` is a method that a class can have. As `new X`, a test would run the constructor.
#[test]
fn a_static_method_called_new_is_not_the_constructor() {
    let code = home(&[
        (
            "",
            "<?php\nuse App\\Data;\nit('makes one', function () { expect(Data::new(['a' => 1])->a)->toBe(1); });\n",
        ),
        (
            "app/Data.php",
            "<?php\nnamespace App;\nclass Data {\n    public $a = 0;\n    public static function new(array $of): static { $data = new static; $data->a = $of['a']; return $data; }\n}\n",
        ),
    ]);
    assert!(code.contains(r#"= "::new""#), "{code}");
}

// A PHPUnit class is a file of tests: its methods and the rows of its providers are cases.
#[test]
fn the_methods_of_a_phpunit_class_are_cases() {
    let found = reasons(&[(
        "",
        r#"<?php
namespace Tests;
use PHPUnit\Framework\Attributes\DataProvider;
class HomeTest extends TestCase
{
    private int $two = 0;
    protected function setUp(): void { parent::setUp(); $this->two = 2; }
    public function test_it_adds(): void { $this->assertSame(2, $this->two); }
    /** @test */
    public function adds_again(): void { $this->assertSame(2, 1 + 1); }
    public static function rows(): array { return ['one' => [1], 'two' => [2]]; }
    #[DataProvider('rows')]
    public function test_a_row(int $row): void { $this->assertGreaterThan(0, $row); }
    public function helper(): void {}
}
"#,
    )]);
    let names: Vec<&str> = found.keys().map(String::as_str).collect();
    assert_eq!(names.len(), 4, "{found:?}");
    assert!(
        found.values().all(|reason| reason == "translated"),
        "{found:?}"
    );
    assert!(
        names
            .iter()
            .any(|name| name.ends_with(" with data set \"one\"")),
        "{names:?}"
    );
}

// rustc took 10 GB for a test of 440 rows.
#[test]
fn a_test_with_too_much_code_stays_in_php() {
    let body = "$this->get('/a')->assertOk()->assertSee('a');\n".repeat(60);
    let rows = |count: usize| {
        let found = reasons(&[(
            "",
            &format!(
                "<?php\nit('repeats', function (int $n) {{ {body} expect($n)->toBeGreaterThan(0); }})->with([{}]);\n",
                "1,".repeat(count)
            ),
        )]);
        found.into_iter().next().unwrap().1
    };
    assert_eq!(rows(20), "translated");
    assert!(rows(2500).contains("MB of Rust"), "{}", rows(2500));
}

// The names that PHP knows without a list of ours.
#[test]
fn a_test_uses_what_php_and_the_application_know() {
    let found = reasons(&[
        (
            "",
            r#"<?php
use App\Models\User;
it('uses the alias of a facade', function () { Cache::put('a', 1); expect(Cache::get('a'))->toBe(1); });
it('uses a constant of PHP', function () { expect(json_encode('/', JSON_UNESCAPED_SLASHES))->toBe('"/"'); });
it('uses a function without effects', function () { expect(array_flip(['a']))->toBe(['a' => 0]); });
it('compacts', function () { $name = 'a'; expect(compact('name'))->toBe(['name' => 'a']); });
it('expects two things of an exception', function () {
    $this->expectException(RuntimeException::class);
    $this->expectExceptionMessage('no');
    throw new RuntimeException('no');
});
it('runs a program', function () { exec('true'); expect(1)->toBe(1); });
"#,
        ),
        (
            "composer.json",
            r#"{"autoload": {"psr-4": {"App\\": "app/"}}}"#,
        ),
    ]);
    for (name, reason) in &found {
        let translated = reason == "translated";
        assert_eq!(translated, name != "it runs a program", "{name}: {reason}");
    }
}

// The runner gives the cases of such a file one at a time: they can use the same path.
#[test]
fn a_file_that_writes_in_the_application_says_so() {
    let writes = |line: &str| {
        let dir = application(&format!(
            "<?php\nit('writes', function () {{ {line} expect(1)->toBe(1); }});\nit('reads', function () {{ expect(1)->toBe(1); }});\n"
        ));
        let files = translate(&dir.path().canonicalize().unwrap(), None);
        let (_, manifest) = files
            .iter()
            .find(|(path, _)| path.ends_with("manifest.json"))
            .unwrap();
        let manifest: Value = serde_json::from_str(manifest).unwrap();
        let row = &manifest["tests/HomeTest.php"];
        // The case that does it, and not the others of the file.
        assert!(
            row["writes"] != true || row["alone"] == json!(["it_writes"]),
            "{row}"
        );
        row["writes"] == true
    };
    assert!(writes("file_put_contents(resource_path('a.txt'), 'a');"));
    assert!(!writes(
        "file_put_contents(sys_get_temp_dir().'/a.txt', 'a');"
    ));
    assert!(writes(
        "Illuminate\\Support\\Facades\\Storage::disk('local')->put('a', 'a');"
    ));
    assert!(!writes("$path = resource_path('a.txt');"));
}
