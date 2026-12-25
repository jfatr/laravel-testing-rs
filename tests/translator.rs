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
        "preserve_inactive": false, "jobs": 1, "index": index, "index_millis": 0});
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
