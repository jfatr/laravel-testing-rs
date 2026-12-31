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
    // What the PHP of the machine says of the translator itself, such as a null as the offset of an array in 8.5.
    assert!(
        !text.contains("Deprecated: ") && !text.contains("Warning: "),
        "{text}"
    );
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
fn an_arrow_in_setup_can_build_a_livewire_component() {
    let dir = application(
        r#"<?php
use Livewire\Livewire;
beforeEach(function () {
    $this->panel = fn () => Livewire::test(App\Panel::class);
});
it('loads the panel', function () {
    ($this->panel)()->call('load')->assertNotFound();
});
"#,
    );
    write(
        &dir.path().join("composer.json"),
        r#"{"autoload":{"psr-4":{"Livewire\\":"livewire/"}}}"#,
    );
    write(
        &dir.path().join("livewire/Livewire.php"),
        r#"<?php namespace Livewire; class Livewire {}"#,
    );
    let files = translate(dir.path(), None);
    assert!(
        files
            .iter()
            .any(|(_, code)| code.contains("component_under_test(")
                && code.contains("assert_not_found(")),
        "{files:?}"
    );
}

#[test]
fn throws_checks_the_body_without_losing_the_throwing_step() {
    let dir = application(
        r#"<?php
it('throws', function () {
    throw new RuntimeException('actual');
})->throws(LogicException::class);
"#,
    );
    let files = translate(dir.path(), None);
    assert!(
        files.iter().any(
            |(_, code)| code.contains("check_exception_body(") && code.contains("// L3: throw")
        ),
        "{files:?}"
    );
}

#[test]
fn setup_failures_point_into_before_each() {
    let dir = application(
        r#"<?php
beforeEach(function () {
    $this->user = App\Models\User::firstOrFail();
});
it('loads', function () { expect($this->user)->not->toBeNull(); });
"#,
    );
    let files = translate(dir.path(), None);
    assert!(
        files
            .iter()
            .any(|(_, code)| code.contains("// L3: $this->user =")),
        "{files:?}"
    );
}

#[test]
fn an_inlined_local_helper_reports_its_steps_then_returns_to_the_caller() {
    let dir = application(
        r#"<?php
function capture(): string {
    ob_start();
    imagewebp(imagecreatetruecolor(4, 4));
    return (string) ob_get_clean();
}
it('captures output', function () {
    expect(capture())->toBeString();
});
"#,
    );
    let files = translate(dir.path(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    let (_, body) = code
        .split_once("// L3: ob_start")
        .unwrap_or_else(|| panic!("{code}"));
    assert!(
        body.contains("// L4: imagewebp") && body.contains("// L8: expect"),
        "{code}"
    );
}

#[test]
fn a_computed_form_field_has_its_own_line_before_the_request() {
    let dir = application(
        r#"<?php
use Illuminate\Http\UploadedFile;
it('uploads', function () {
    $this->post('/', [
        'file' => UploadedFile::fake()->image('photo.png'),
    ])->assertCreated();
});
"#,
    );
    let files = translate(dir.path(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    let (_, field) = code
        .split_once("// L5: ")
        .unwrap_or_else(|| panic!("{code}"));
    let (image, request) = field
        .split_once("// L4: ")
        .unwrap_or_else(|| panic!("{code}"));
    assert!(
        image.contains("UploadedFile::fake().image") && request.contains("app.post("),
        "{code}"
    );
}

#[test]
fn each_request_in_a_list_has_its_own_assertion_location() {
    let dir = application(
        r#"<?php
it('requests', function () {
    $items = [
        $this->get('/one')->assertOk(),
        $this->get('/two')->assertOk(),
    ];
    expect($items)->toHaveCount(2);
});
"#,
    );
    let files = translate(dir.path(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    let (one, two) = code
        .split_once("// L5: ")
        .unwrap_or_else(|| panic!("{code}"));
    assert!(
        one.contains("// L4: ") && one.contains(".assert_ok()"),
        "{code}"
    );
    assert!(two.contains(".assert_ok()"), "{code}");
}

#[test]
fn multiline_assertions_keep_their_own_php_lines() {
    let dir = application(
        r#"<?php
it('checks a response', function () {
    $this->get('/')
        ->assertOk()
        ->assertSee('welcome');
    expect(1)
        ->toBeInt()
        ->toBe(2);
    expect('content')
        ->toMatchSnapshot();
});
"#,
    );
    let files = translate(dir.path(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    assert!(code.contains("toMatchSnapshot at PHP line 10"), "{code}");
    for marker in [
        "4: ->assertOk",
        "5: ->assertSee",
        "7: ->toBeInt",
        "8: ->toBe(",
    ] {
        assert!(code.contains(&format!("// L{marker}")), "{code}");
    }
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

    // A key alone says that the sources are read sooner: it stays until one of them changes.
    let key = saved()[..64].to_vec();
    std::fs::write(&index, &key).unwrap();
    assert_eq!(translate(&root, Some(&index)), before);
    assert_eq!(saved(), key);
    write(&root.join("tests/Pest.php"), &helper("9"));
    let after = translate(&root, Some(&index));
    assert_eq!(after, translate(&root, None));
    assert_ne!(after, before);
    assert_ne!(saved()[..64], key[..]);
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
        r#"app.json_api("tags").data(&data_2).filter(json!({ "name": "x" })).headers(json!({ "X-Team": "1" })).post("/tags").now();"#,
        r#"response.assert_created_with_server_id("/tags", &data_2);"#,
        // What the API does not have is still PHP.
        "asFormUrlEncoded()",
    ] {
        assert!(code.contains(line), "{line}\n\n{code}");
    }
}

#[test]
fn the_type_that_a_json_api_request_expects_is_not_a_mock() {
    let dir = application(
        r#"<?php
beforeEach(function () {
    $this->assertShown = function (string $id) {
        $this->jsonApi()->expects('tags')->get('/tags/'.$id)->assertFetchedOne(['type' => 'tags', 'id' => $id]);
    };
});
it('shows', function () {
    ($this->assertShown)('1');
});
"#,
    );
    let files = translate(&dir.path().canonicalize().unwrap(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    assert!(!code.contains("toBeGreaterThan"), "{code}");
}

#[test]
fn factories_and_models_are_rust() {
    let dir = application(
        r#"<?php
use App\Models\{Company, Tag};
it('makes', function () {
    $company = Company::factory()->create();
    $model = Tag::class;
    $model::factory()->create(['name' => 'simple']);
    $model::factory()->recycle([$company])->count(2)->create(['name' => 'many']);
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
    // A row can start with either Tag::factory() or a dynamic model lookup.
    assert!(code.contains("create!(model_class("), "{code}");
    let unit = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit");
    let source = dir.path().join("fixture.rs");
    write(
        &source,
        &format!(
            "include!({:?});\ninclude!({:?});\nmod fixture {{ use super::*; const PHP_FILE: usize = 0;\n{code}\n}}",
            unit.join("runtime.rs"),
            unit.join("testing.rs"),
        ),
    );
    let output = Command::new("rustc")
        .current_dir(dir.path())
        .args([
            "--edition=2021",
            "--crate-type=lib",
            "--emit=metadata",
            "-Awarnings",
        ])
        .arg(source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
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

// PHP raises an error where such a variable was not assigned, and Rust would read a null.
#[test]
fn a_variable_that_only_some_paths_assign_is_not_read_after_them() {
    let found = reasons(&[(
        "",
        r#"<?php
it('and', function () { $r = is_dir('x') && ($v = 3) > 2; expect($v)->toBeNull(); });
it('coalesce', function () { $r = getenv('X') ?? ($v = 3); expect($v)->toBeNull(); });
it('match', function () { $r = match (getenv('X')) { 'a' => 2, default => $v = 3 }; expect($v)->toBeNull(); });
it('native', function () { $l = []; if (is_dir('x')) { $v = 3; } for ($i = 0; $i < 2; $i++) { foreach ([1] as $x) { $l[] = abs($x) + max($i, 1) + min($v, 2); } } expect($l)->toBe([]); });
it('inside', function () { if (is_dir('x') && ($v = 3) > 2) { expect($v)->toBe(3); } expect(1)->toBe(1); });
it('ternary', function () { expect(is_dir('x') && ($v = 3) ? $v : 0)->toBe(0); });
it('always', function () { $l = [1]; while (($v = array_pop($l)) !== null) { expect($v)->toBe(1); } expect($v)->toBeNull(); });
"#,
    )]);
    for name in ["it and", "it coalesce", "it match", "it native"] {
        assert!(found[name].contains("unknown variable"), "{found:?}");
    }
    for name in ["it inside", "it ternary", "it always"] {
        assert_eq!(found[name], "translated", "{found:?}");
    }
}

#[test]
fn ambiguous_outputs_and_skipped_arguments_stay_in_review() {
    let found = reasons(&[
        (
            "",
            r#"<?php
use App\{Box, NullableSvc, Other, Svc};
it('missing variable', function () { $s = collect([new Svc])->first(); $s->double($zz); expect($zz)->toBeNull(); });
it('nullsafe chain', function () { $b = new Box; if ($b->next?->add()->add($v = 3) === null) { expect($v)->toBeNull(); } });
it('literal output', function () { (new Other)->double(1); expect(true)->toBeTrue(); });
it('callable method', function () { $s = new Other; $f = $s->double(...); $n = 1; $f($n); expect($n)->toBe(1); });
it('spread', function () { $a = [1]; (new Other)->many(...$a); expect($a)->toBe([1]); });
it('missing nullable variable', function () { $s = collect([new NullableSvc])->first(); $s->double($zz); expect($zz)->toBeNull(); });
"#,
        ),
        (
            "app/Other.php",
            "<?php namespace App; class Other { public function double(int &$n): void {} public function many(int &...$items): void {} }",
        ),
        (
            "app/Svc.php",
            "<?php namespace App; class Svc { public function double(int $n): void {} }",
        ),
        (
            "app/NullableSvc.php",
            "<?php namespace App; class NullableSvc { public function double(?int $n): void {} }",
        ),
        (
            "app/Box.php",
            "<?php namespace App; class Box { public ?Box $next = null; public function add(int $by=1): self { return $this; } }",
        ),
    ]);
    assert!(
        found["it literal output"].contains("local output argument"),
        "{found:?}"
    );
    assert!(
        found["it callable method"].contains("method callable"),
        "{found:?}"
    );
    for name in ["it missing variable", "it missing nullable variable"] {
        assert!(found[name].contains("uninitialized argument"), "{found:?}");
    }
    assert!(
        found["it nullsafe chain"].contains("unknown variable"),
        "{found:?}"
    );
    assert!(
        found["it spread"].contains("spread into possible reference"),
        "{found:?}"
    );
}

// Only PHP knows the class of an object: the adapter checks what it takes by reference, in the files that
// call a class outside the translator's list and in no other of the same process.
// The classes of the test file are of no namespace of Composer, and nothing else of the file asks for those.
#[test]
fn a_file_creates_with_arguments_the_classes_that_it_declares() {
    let found = reasons(&[
        (
            "",
            r#"<?php
namespace Tests;
final class HomeTest extends TestCase
{
    public function test_it_keeps_its_amount(): void { $price = new Price(3); $this->assertSame(3, $price->amount); }
    public function test_it_is_made_with_an_amount(): void { $this->assertSame(4, Price::of(4)->amount); }
}
class Price
{
    public function __construct(public int $amount) {}
    public static function of(int $amount): self { return new self($amount); }
}
"#,
        ),
        (
            "tests/TestCase.php",
            "<?php\nnamespace Tests;\nabstract class TestCase extends \\Illuminate\\Foundation\\Testing\\TestCase {}\n",
        ),
    ]);
    for name in ["it keeps its amount", "it is made with an amount"] {
        assert_eq!(found[name], "translated", "{found:?}");
    }
}

#[test]
fn a_callable_of_what_no_variable_has_and_an_empty_body_are_rust() {
    let found = reasons(&[(
        "",
        r#"<?php
it('takes a method of a new object', function () {
    $count = (new ArrayObject([1]))->count(...);
    expect($count())->toBe(1);
});
it('leaves a branch empty', function () {
    $seen = 0;
    foreach ([1, 2] as $one) {
        if ($one === 1) { $seen++; } elseif ($one === 2) { }
    }
    expect($seen)->toBe(1);
});
"#,
    )]);
    assert!(
        found.values().all(|reason| reason == "translated"),
        "{found:?}"
    );
}

#[test]
fn factory_states_can_write_a_local_when_the_model_is_created() {
    let dir = application(
        r#"<?php
use App\Models\Invite;
it('keeps the output', function () {
    $token = '';
    Invite::factory()->withToken($token)->create();
    expect($token)->toBe('filled');
});
"#,
    );
    write(
        &dir.path().join("database/factories/InviteFactory.php"),
        r#"<?php
namespace Database\Factories;
class InviteFactory extends \Illuminate\Database\Eloquent\Factories\Factory {
    public function withToken(string &$token): static {
        return $this->state(function () use (&$token) { $token = 'filled'; return []; });
    }
}
"#,
    );
    let files = translate(dir.path(), None);
    let code = &files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap()
        .1;
    assert!(
        code.contains(r#"with_token(token.attr("value"))"#)
            && code.contains(r#"expect(token.attr("value"))"#),
        "{code}"
    );
}

#[test]
fn the_container_and_the_class_of_a_variable_take_a_method_by_its_name() {
    let found = reasons(&[
        (
            "",
            r#"<?php
use App\{Job, Other, Seeder};
const SECRETS = ['one' => 1, 'two' => 2];
it('container', function () { $job = new Job; app()->call($job->handle(...)); expect($job->done)->toBeTrue(); });
it('container with a value', function () { $job = new Job; app()->call($job->handle(...), ['by' => 2]); expect($job->done)->toBeTrue(); });
it('kept', function () { $job = new Job; $run = $job->handle(...); $n = 1; $run($n); expect($n)->toBe(1); });
it('another call', function () { $job = new Job; $job->call($job->handle(...)); expect(true)->toBeTrue(); });
it('static', function (string $seeder) { expect($seeder::rows('a'))->toBe([]); })->with([Seeder::class]);
it('static that writes', function (string $seeder) { $n = 1; $seeder::handle($n); expect($n)->toBe(1); })->with([Seeder::class]);
it('static check', function (string $seeder) { $seeder::assertRows(); })->with([Seeder::class]);
it('keys', function () { expect(['one' => 1])->not->toHaveKeys(array_keys(SECRETS)); });
it('a list', function () { expect([['id' => 1, 'at' => 2]])->toMatchArray([['id' => 1, 'at' => 2]]); });
it('expected', function () { expect((new Job)->expectedTotal())->toBe(1); });
it('asserted', function () { expect((new Job)->assertedLines())->toBe(1); });
it('expects', function () { (new Job)->expectsTotal(); });
it('no keys', function () { expect(['one' => 1])->toHaveKeys([]); });
"#,
        ),
        (
            "app/Other.php",
            "<?php namespace App; class Other { public function handle(int &$n): void {} }",
        ),
        (
            "app/Job.php",
            "<?php namespace App; class Job { public bool $done = false; public function handle(int $by = 1): void { $this->done = true; } public function call($x): void {} public function expectedTotal(): int { return 1; } public function assertedLines(): int { return 1; } public function expectsTotal(): void {} }",
        ),
        (
            "app/Seeder.php",
            "<?php namespace App; class Seeder { public static function rows(string $of): array { return []; } public static function assertRows(): void {} public static function handle(int $n): void {} }",
        ),
    ]);
    let of = |name: &str| {
        found
            .iter()
            .find(|(case, _)| case.starts_with(name))
            .map(|(_, reason)| reason.as_str())
            .unwrap_or_else(|| panic!("{name}: {found:?}"))
    };
    for name in [
        "it container",
        "it container with a value",
        "it static with",
        "it keys",
        "it a list",
        "it expected",
        "it asserted",
    ] {
        assert_eq!(of(name), "translated", "{found:?}");
    }
    for (name, reason) in [
        ("it kept", "method callable"),
        ("it another call", "method callable"),
        ("it static that writes", "dynamic service"),
        ("it static check", "dynamic service"),
        ("it expects", "test operation"),
        ("it no keys", "literal key list"),
    ] {
        assert!(of(name).contains(reason), "{found:?}");
    }
    // The value goes with the call, by its name.
    let dir = application(
        r#"<?php
use App\Job;
it('container', function () { $job = new Job; app()->call($job->handle(...)); expect($job->done)->toBeTrue(); });
it('container with a value', function () { $job = new Job; app()->call($job->handle(...), ['by' => 2]); expect($job->done)->toBeTrue(); });
"#,
    );
    write(
        &dir.path().join("app/Job.php"),
        "<?php namespace App; class Job { public bool $done = false; public function handle(int $by = 1): void { $this->done = true; } }",
    );
    let files = translate(dir.path(), None);
    let (_, code) = files
        .iter()
        .find(|(path, _)| path.ends_with("HomeTest.rs"))
        .unwrap();
    let (alone, with) = code.split_once("fn it_container_with_a_value").unwrap();
    assert!(
        alone.contains(r#"(job.callable("handle")).now()"#) && !alone.contains("\"by\""),
        "{alone}"
    );
    assert!(
        with.contains(r#"(job.callable("handle"), json!({ "by": 2 })).now()"#),
        "{with}"
    );
}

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
        // Of an unknown class, and one of the application writes in it: Rust gets what the call wrote.
        r#"fill(rows.attr("value"))"#,
        "by_value_call(fill.closure(), list![0]).apply(args![&rows])",
        ".call_(BillingBox::new(), &end)",
    ] {
        assert!(home.contains(call), "{call}\n\n{home}");
    }
    assert!(!code("OtherTest.rs").contains("by_value"));
}

#[test]
fn http_assertions_use_the_factory_returned_by_the_helper() {
    let dir = application(
        r#"<?php
it('uses its own requests', function () {
    $client = localClient();
    $client->assertSentCount(1);
});
it('empty history', function () {
    $client = localClient();
    $client->assertNothingSent();
});
it('unknown client', function () {
    $client = untypedClient();
    $client->assertSentCount(1);
});
"#,
    );
    let root = dir.path().canonicalize().unwrap();
    write(
        &root.join("tests/Helpers.php"),
        r#"<?php
use Illuminate\Http\Client\Factory;
function localClient(): Factory { return new Factory; }
function untypedClient() { return new Factory; }
"#,
    );
    let files = translate(&root, None);
    let read = |file: &str| &files.iter().find(|(p, _)| p.ends_with(file)).unwrap().1;
    let manifest: Value = serde_json::from_str(read("manifest.json")).unwrap();
    let row = &manifest["tests/HomeTest.php"];
    assert_eq!(row["cases"].as_array().unwrap().len(), 3, "{row}");
    let code = read("HomeTest.rs");
    assert!(code.contains(".assert_nothing_sent()"));
    assert!(code.contains(".assert_sent_count(1)"));
    // A helper that doesn't say what it gives: PHP's own count tells whether the call checked anything.
    let unknown = code.split("pub fn it_unknown_client()").nth(1).unwrap();
    assert!(
        unknown.contains("client.assert_sent_count(1)") && unknown.contains("Assert::get_count()")
    );
}

#[test]
fn pest_boot_helpers_are_called_in_php_and_tracked_as_sources() {
    let dir = application(
        r#"<?php
it('uses helpers', function () {
    expect(twice(initial()))->toBe(4);
    board()->assertOk();
});
it('checks inside the helper', function () { checkNumber(1); });
it('needs a reference', function () {
    $value = 1;
    updateNumber($value);
    expect($value)->toBe(2);
});
"#,
    );
    let root = dir.path().canonicalize().unwrap();
    write(
        &root.join("tests/Helpers.php"),
        r#"<?php
use Livewire\Features\SupportTesting\Testable as Component;
function initial() { return 2; }
function checkNumber(int $n) { if ($n) expect($n)->toBe(1); }
function board(): Component { return Livewire\Livewire::test(Board::class); }
"#,
    );
    let path = "tests/Helpers/functions/numbers.php";
    write(
        &root.join(path),
        "<?php function twice(int $n) { return 2 * $n; } function updateNumber(&$n) { ++$n; }",
    );
    let files = translate(&root, None);
    let read = |file: &str| &files.iter().find(|(p, _)| p.ends_with(file)).unwrap().1;
    let manifest: Value = serde_json::from_str(read("manifest.json")).unwrap();
    let row = &manifest["tests/HomeTest.php"];
    assert_eq!(row["cases"].as_array().unwrap().len(), 2, "{row}");
    assert!(read("HomeTest.rs").contains("toBeGreaterThan"));
    assert_eq!(row["review"][0]["name"], "it needs a reference");
    assert!(read("HomeTest.rs").contains("component_under_test("));
    for helper in ["tests/Helpers.php", path] {
        let hash = row["sources"][helper].as_str().unwrap();
        assert!(read("HomeTest.rs").contains(hash));
    }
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
it('calls its own namespace', function () {
    $class = Invoice::class;
    $invoice = new $class;
    expect($invoice)->toBeInstanceOf(Invoice::class)->and(Invoice::two())->toBe(2);
});
it('calls a Laravel package', function () { expect(Tools::two())->toBe(2); });
it('calls a package over a Laravel package', function () { expect(Panel::two())->toBe(2); });
it('calls a library of its vendor', function () { expect(Pure::two())->toBe(2); });
it('calls a library that writes files', function () { expect(Writes::two())->toBe(2); });
it('calls a development package indirectly', function () { expect(\Dev\Tool::save())->toBe(2); });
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
        (
            "vendor/dev/tool/src/Tool.php",
            &class(
                "Dev",
                "Tool",
                "public static function save() { return Writer::save(); }",
            ),
        ),
    ]);
    for name in [
        "a module",
        "its own namespace",
        "a Laravel package",
        "a package over a Laravel package",
        "a library of its vendor",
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
        ("it calls another library", outside),
        ("it calls a development package", outside),
        ("it calls a development package indirectly", outside),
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

#[test]
fn an_agent_assertion_must_come_from_promptable() {
    let dir = application(
        r#"<?php
it('uses the framework', function () { Support\Writer::assertNeverPrompted(); });
it('overrides the check', function () { Support\Other::assertNeverPrompted(); });
"#,
    );
    let root = dir.path();
    write(
        &root.join("composer.json"),
        r#"{"autoload":{"psr-4":{"Support\\":"app/"}}}"#,
    );
    for (name, body) in [
        ("Writer", ""),
        ("Other", "public static function assertNeverPrompted() {}"),
    ] {
        write(
            &root.join(format!("app/{name}.php")),
            &format!(
                "<?php namespace Support; class {name} {{ use \\Laravel\\Ai\\Promptable; {body} }}"
            ),
        );
    }
    let files = translate(root, None);
    let manifest: Value = serde_json::from_str(
        &files
            .iter()
            .find(|(path, _)| path.ends_with("manifest.json"))
            .unwrap()
            .1,
    )
    .unwrap();
    let row = &manifest["tests/HomeTest.php"];
    assert_eq!(row["cases"].as_array().unwrap().len(), 1, "{row}");
    assert_eq!(row["review"][0]["name"], "it overrides the check");
}

#[test]
fn filament_notifications_keep_the_package_assertion() {
    let dir = application(
        r#"<?php
use Filament\Notifications\Notification;
it('notifies', function () { Notification::assertNotified('saved'); });
"#,
    );
    let root = dir.path();
    write(
        &root.join("composer.json"),
        r#"{"autoload":{"psr-4":{"Filament\\":"lib/"}}}"#,
    );
    write(
        &root.join("lib/Notifications/Notification.php"),
        r#"<?php namespace Filament\Notifications; class Notification {}"#,
    );
    let files = translate(root, None);
    assert!(
        files
            .iter()
            .any(|(_, code)| code.contains("assert_notified(")),
        "{files:?}"
    );
}

#[test]
fn filament_manager_uses_the_application() {
    let dir = application(
        r#"<?php
it('has a tenant', function () { expect(filament()->getTenant())->not->toBeNull(); });
"#,
    );
    let files = translate(dir.path(), None);
    assert!(
        files.iter().any(|(_, code)| code.contains("filament(")),
        "{files:?}"
    );
}

#[test]
fn language_paths_use_the_framework_helper() {
    let dir = application(
        r#"<?php
it('resolves', function () { expect(lang_path('en'))->toBeString(); });
"#,
    );
    let files = translate(dir.path(), None);
    assert!(
        files.iter().any(|(_, code)| code.contains("lang_path(")),
        "{files:?}"
    );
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
    let found = reasons(&[
        (
            "",
            r#"<?php
namespace Tests;
use PHPUnit\Framework\Attributes\DataProvider;
class HomeTest extends \PHPUnit\Framework\TestCase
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
        ),
        (
            "vendor/composer/autoload_classmap.php",
            r"<?php
return array(
    'PHPUnit\\Framework\\TestCase' => $vendorDir . '/TestCase.php',
);",
        ),
        (
            "vendor/TestCase.php",
            r"<?php namespace PHPUnit\Framework; abstract class TestCase {}",
        ),
    ]);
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

#[test]
fn vendor_ancestors_are_read_without_loading_them() {
    for parent in ["Framework", "Contract"] {
        let source = format!(
            r"<?php
use Illuminate\Foundation\Testing\{{RefreshDatabase, WithFaker}};
class HomeTest extends \Package\{parent} {{
    use RefreshDatabase, WithFaker;
    public function testLocal() {{ self::assertTrue(true); }}
}}
"
        );
        let found = reasons(&[
            ("", &source),
            (
                "vendor/composer/autoload_psr4.php",
                r"<?php
return array(
    'Illuminate\\Foundation\\Testing\\' => array($vendorDir . '/framework'),
);
",
            ),
            (
                "vendor/composer/autoload_classmap.php",
                r"<?php
return array(
    'Package\\Framework' => $vendorDir . '/package/Base.php',
    'Package\\Contract' => $vendorDir . '/package/Base.php',
);
",
            ),
            (
                "vendor/framework/RefreshDatabase.php",
                r"<?php namespace Illuminate\Foundation\Testing; trait RefreshDatabase {}",
            ),
            (
                "vendor/framework/WithFaker.php",
                r"<?php namespace Illuminate\Foundation\Testing; trait WithFaker {}",
            ),
            (
                "vendor/package/Base.php",
                r"<?php namespace Package;
throw new \Exception('do not load');
abstract class Framework {}
abstract class Contract extends Framework { public function testInherited() {} }
",
            ),
        ]);
        assert_eq!(found["local"], "translated");
        assert!(!found.contains_key(""), "{found:?}");
        if parent == "Contract" {
            assert!(found["inherited"].contains("inherited test"), "{found:?}");
        } else {
            assert_eq!(found.len(), 1, "{found:?}");
        }
    }
}

#[test]
fn inherited_tests_and_unresolved_traits_stay_visible() {
    for own in [
        "",
        "public function testLocal() { self::assertTrue(true); }",
    ] {
        let source = format!(
            r"<?php
abstract class Base extends \PHPUnit\Framework\TestCase {{ public function testBase() {{}} }}
trait More {{ public function testExtra() {{}} }}
class HomeTest extends Base {{ use More, \Vendor\Missing; {own} }}
"
        );
        let found = reasons(&[("", &source)]);
        for name in ["base", "extra"] {
            assert!(found[name].contains("inherited test"), "{found:?}");
        }
        assert!(found[""].contains("unresolved ancestor"), "{found:?}");
    }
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

#[test]
fn registration_warnings_stay_visible_and_body_warnings_still_fail() {
    let dir = tempfile::tempdir().unwrap();
    write(
        &dir.path().join("WarningTest.php"),
        r#"<?php compact('missing'); return new ReflectionClass(stdClass::class);"#,
    );
    let result = Command::new("php")
        .args(["-d", "display_errors=stderr", "-r"])
        .arg(
            r#"
namespace PHPUnit\Runner;
class TestSuiteLoader {
    public function load($path) { return require $path; }
}
require $argv[1];
set_error_handler(static fn($level,$message) => throw new \ErrorException($message));
if (\PestRustUnit\PestRows::load($argv[2],'WarningTest.php') !== 'stdClass') exit(1);
try { require $argv[2].'/WarningTest.php'; exit(2); }
catch (\ErrorException $error) { if (!str_contains($error->getMessage(),'missing')) exit(3); }
"#,
        )
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/rows.php"))
        .arg(dir.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success() && stderr.contains("missing"),
        "{stderr}"
    );
}

#[test]
fn php_fallback_rejects_missing_discovery_and_incomplete_rows() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/source.php");
    let result = Command::new("php")
        .arg("-r")
        .arg(
            r#"
require $argv[1];
require dirname($argv[1]).'/runner/rows.php';
class DuplicateRows {
    /** @dataProvider rows */
    public function testRows() {}
    public static function rows() { yield 'same'=>[false]; yield 'same'=>[true]; }
}
try { PestRustUnit\PestRows::ofMethod(DuplicateRows::class,'testRows'); exit(4); }
catch (RuntimeException $error) { if (!str_contains($error->getMessage(),'duplicate row')) exit(5); }
class SharedRows {
    /** @dataProvider rows */
    public function testRows() {}
    public static function rows() { static $run = 0; $run++; $one = new stdClass; foreach (['a','b','c'] as $name) yield $name=>[$run,$one]; }
}
$first = PestRustUnit\PestRows::ofMethod(SharedRows::class,'testRows');
$rows = PestRustUnit\PestRows::ofMethod(SharedRows::class,'testRows');
if (array_column($rows,0)!==[1,1,1] || reset($first)[1]!==end($rows)[1]) exit(7);
$label = array_key_last($rows);
if (PestRustUnit\PestRows::row($rows,$label,3,'rows','MixedTest.php')!==$rows[$label] || PestRustUnit\PestRows::row([],'',0,'rows','MixedTest.php')!==[]) exit(8);
// A row more, a row with another name, and rows where there were none.
foreach ([[$rows,$label,2],[$rows,'"d"',3],[$rows,'',0]] as [$has,$asked,$count]) {
    try { PestRustUnit\PestRows::row($has,$asked,$count,'rows','MixedTest.php'); exit(9); }
    catch (RuntimeException $error) { if (!str_contains($error->getMessage(),'run suite translate MixedTest.php')) exit(10); }
}
$row = ['cases'=>[], 'inactive'=>[]];
$file = tempnam(sys_get_temp_dir(),'whole');
runWhole($row,[['rows',[['"a"',0],['"b"',1]],false],['alone',null,false]],'MixedTest.php',$file);
if (substr_count(file_get_contents($file),'WholeTest::run($test, $row, 2)')!==2 || substr_count(file_get_contents($file),'WholeTest::run($test, $row, 0)')!==1) exit(11);
unlink($file);
$row = ['cases'=>[], 'inactive'=>[]];
runWhole($row,[['browser only',null,true]],'MixedTest.php','unused');
if ($row['browser']!==['browser only'] || $row['cases']) exit(3);
foreach ([false, []] as $rows) {
    $row = ['cases'=>[['ok','passes']], 'inactive'=>[]];
    $file = tempnam(sys_get_temp_dir(),'whole');
    runWhole($row,[['passes',null,false],['missing',$rows,false],['next',null,false]],'MixedTest.php',$file);
    if (array_column($row['cases'],1)!==['passes','missing','next'] || !str_contains(file_get_contents($file),'Err("Untranslated')) exit(6);
    unlink($file);
}
foreach ([[['one',1],['one',1]], [['',1]], [['bad']], [[42,1]]] as $rows) {
    $row = ['cases'=>[['ok','passes']], 'inactive'=>[]];
    try {
        runWhole($row,[['passes',null,false],['missing',$rows,false]],'MixedTest.php','unused');
        exit(1);
    } catch (RuntimeException $error) {
        if (!str_contains($error->getMessage(),'MixedTest.php')) exit(2);
    }
}
"#,
        )
        .arg(&source)
        .status()
        .unwrap();
    assert!(result.success());

    let root = application("<?php it('untranslated', function () { unsupported(); });");
    let target = tempfile::tempdir().unwrap();
    let config = target.path().join("config.json");
    let discover = root.path().join("discover.php");
    write(&discover, "<?php exit(1);");
    write(
        &config,
        &json!({"target":target.path(),"helpers":[],"sources":[],"jobs":1,
        "files":["tests/HomeTest.php"],"preserve_inactive":true,"whole":true,"datasets":discover})
        .to_string(),
    );
    let output = Command::new("php")
        .current_dir(root.path())
        .arg(&source)
        .arg(&config)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success()
            && log.contains("Pest could not discover tests in tests/HomeTest.php"),
        "{log}"
    );
    // A file that looks complete can still have another test registered at runtime.
    write(
        &root.path().join("tests/HomeTest.php"),
        "<?php it('visible', function () { expect(true)->toBeTrue(); });",
    );
    write(
        &discover,
        r#"<?php file_put_contents($argv[1], json_encode(['tests/HomeTest.php'=>[['it visible',null,false],['it hidden',null,false]]]));"#,
    );
    let complete = Command::new("php")
        .current_dir(root.path())
        .arg(&source)
        .arg(&config)
        .output()
        .unwrap();
    assert!(complete.status.success(), "{complete:?}");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(target.path().join("manifest.json")).unwrap())
            .unwrap();
    let cases = manifest["tests/HomeTest.php"]["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2, "{manifest}");
    assert_eq!(cases[1][1], "it hidden");
    assert_eq!(cases[1][2], "php");
    write(&discover, "<?php exit(1);");
    // A skip in [translate] still needs PHP discovery.
    let mut settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
    settings["skip"] = json!(["tests/HomeTest.php"]);
    write(&config, &settings.to_string());
    let skipped = Command::new("php")
        .current_dir(root.path())
        .arg(source)
        .arg(config)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&skipped.stdout).to_string()
        + &String::from_utf8_lossy(&skipped.stderr);
    assert!(
        !skipped.status.success() && log.contains("Pest could not discover"),
        "{log}"
    );
}

// Each question boots the application, and one at the end of the translation makes a project with one such file wait.
#[test]
fn pest_is_asked_at_once_for_the_first_file_that_needs_it_and_once_for_the_others() {
    for count in [1, 5] {
        let dir = application("<?php it('plain', function () { expect(1)->toBe(1); });");
        for n in 0..count {
            write(
                &dir.path().join(format!("tests/Late{n}Test.php")),
                &format!(
                    "<?php\nclass Late{n} {{}}\nit('goes', function (int $a) {{ expect($a)->toBe($a); }})->with([...array_map(fn ($x) => [$x], range(1, 2))]);\n"
                ),
            );
        }
        let discover = dir.path().join("discover.php");
        write(
            &discover,
            r#"<?php $files = json_decode(file_get_contents($argv[2]), true);
file_put_contents(__DIR__.'/asked', count($files)."\n", FILE_APPEND);
file_put_contents($argv[1], json_encode(array_fill_keys($files, [['it goes', [['(1)', 1], ['(2)', 1]], false]])));"#,
        );
        let target = tempfile::tempdir().unwrap();
        let config = target.path().join("config.json");
        let options = json!({"target": target.path(), "helpers": [], "sources": [], "jobs": 2,
            "files": test_files(dir.path()), "preserve_inactive": false, "datasets": discover});
        write(&config, &options.to_string());
        let output = Command::new("php")
            .current_dir(dir.path())
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/source.php"))
            .arg(&config)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let asked = std::fs::read_to_string(dir.path().join("asked")).unwrap();
        assert_eq!(asked, if count == 1 { "1\n" } else { "1\n4\n" });
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(target.path().join("manifest.json")).unwrap())
                .unwrap();
        for n in 0..count {
            let row = &manifest[format!("tests/Late{n}Test.php")];
            assert_eq!(row["cases"].as_array().unwrap().len(), 2, "{manifest}");
            assert!(row.get("asked").is_none(), "{manifest}");
        }
        let left = std::fs::read_dir(target.path()).unwrap();
        assert!(
            !left
                .flatten()
                .any(|file| file.file_name().to_string_lossy().starts_with("rows"))
        );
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

#[test]
#[cfg(unix)]
fn application_writes_only_change_files_created_by_this_case() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit/adapter.php");
    let status = Command::new("php")
        .current_dir(dir.path())
        .arg("-r")
        .arg(
            r#"
namespace {
    function storage_path($path = '') { return getcwd().'/storage'.($path === '' ? '' : "/$path"); }
}
namespace Illuminate\Container {
    // An application that a test booted has the folder.
    class Container {
        public static function getInstance(): self { return new self; }
        public function storagePath(): string { return \storage_path(); }
    }
}
namespace PestRustUnit {
class Suite {
    public static bool $writes = true;
    public static function root(): string { return getcwd(); }
    public static function writing(): void {}
}
$octaneStream = $reuseSession = true;
require $argv[1];
$base = getcwd();
mkdir('storage/app',0777,true);
file_put_contents('storage/app/from-app','ok');
TemporaryFiles::remove("$base/storage/app/from-app",false);
if (file_exists('storage/app/from-app')) exit(7);
file_put_contents('keep','user');
mkdir('dir');
TemporaryFiles::write("$base/dir/gone",'ok');
TemporaryFiles::remove("$base/dir/gone",false);
file_put_contents('dir/gone','user');
try { TemporaryFiles::remove("$base/dir/gone",false); exit(5); } catch (\Error) {}
try { TemporaryFiles::remove("$base/keep",false); exit(6); } catch (\Error) {}
symlink('dir','link');
foreach (['keep','link/new','dir/../new','.gitignore'] as $name) {
    try { TemporaryFiles::write("$base/$name",'bad'); exit(1); } catch (\Error) {}
}
TemporaryFiles::write("$base/dir/new",'ok');
TemporaryFiles::write("$base/dir/new",'second');
if (file_get_contents('dir/new')!=='second') exit(2);
link('dir/new','alias');
try { TemporaryFiles::remove("$base/dir/new",false); exit(3); } catch (\Error) {}
if (file_get_contents('keep')!=='user') exit(4);
}
"#,
        )
        .arg(adapter)
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn application_writers_share_a_permit_across_files() {
    let permits = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/permits.php");
    let status = Command::new("php").arg("-r").arg(r#"
namespace PestRustUnit;
class Suite {
    public static function root(): string { return '/app'; }
    public static function config(): array {
        return ['limits'=>[['file'=>'A','tests'=>['number'],'group'=>'application','max'=>2]]];
    }
}
require $argv[1];
$report = ['cases'=>[], 'files'=>[], 'whole'=>[]];
foreach (['A','B','C'] as $i=>$name) {
    $report['files'][] = ['path'=>"/app/$name",'writes'=>true];
    $report['cases'][] = ['rust'=>$name,'name'=>'number with data set #0','file'=>$i,'test'=>'number'];
    $report['whole'][] = $name;
}
$limits = caseLimits($report);
if ($limits['A']!==['user-application',2] || $limits['B']!==[WRITE_GROUP,1] || $limits['C']!==$limits['B']) exit(1);
"#).arg(permits).status().unwrap();
    assert!(status.success());
}

// `fn () => expect(…)` gives the expectation to the function that calls it. Only one that drops it can stay in PHP
// with the check in Rust: another could look at the object, which PHP does not have.
#[test]
fn a_check_in_an_arrow_function_is_of_rust_when_its_caller_drops_what_it_gives() {
    let written = |body: &str, call: &str| {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("VisitTest.php");
        let out = dir.path().join("out");
        write(
            &file,
            &format!(
                "<?php\nfunction visitNumber(int $n, Closure $verify): mixed {{ {body} }}\n\
                 test('through a function', function () {{ {call}; }});\n"
            ),
        );
        let output = Command::new("php")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit.php"))
            .args([&file, &out])
            .output()
            .unwrap();
        let report = std::fs::read_to_string(out.join("report.json")).unwrap_or_default();
        let code = std::fs::read_to_string(out.join("tests.rs")).unwrap_or_default();
        assert_eq!(
            output.status.success(),
            code.contains(r#"check("toBe", &Int(4))"#),
            "{report}{output:?}"
        );
        output.status.success()
    };
    let drops = "$verify($n); return $n;";
    assert!(written(
        drops,
        "visitNumber(4, fn (int $n) => expect($n)->toBe(4))"
    ));
    assert!(written(
        drops,
        "visitNumber(verify: fn (int $n) => expect($n)->toBe(4), n: 4)"
    ));
    assert!(!written(
        "return $verify($n);",
        "visitNumber(4, fn (int $n) => expect($n)->toBe(4))"
    ));
}
