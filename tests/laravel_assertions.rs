//! The checks that Rust does by itself fail where those of Laravel and PHPUnit fail.
#![allow(dead_code, unused, clippy::all)]
include!("../migration/unit/runtime.rs");
include!("../migration/unit/testing.rs");

fn json(text: &str) -> Value {
    parse_json(text.as_bytes()).unwrap()
}

#[test]
fn a_missing_path_with_a_wildcard_looks_at_every_item() {
    let body =
        json(r#"{"data":[{"id":1},{"id":2,"password":"x","roles":[{"name":"a"}],"none":[]}]}"#);
    for path in [
        "data.*.password",
        "data.*.roles",
        "data.*.roles.*.name",
        "data.*.none",
        "*.1.password",
        "data.*",
        "data.1.password",
    ] {
        assert!(has_path(&body, path), "{path}");
    }
    for path in [
        "data.*.secret",
        "data.*.pass",
        "data.*.none.*",
        "items.*.password",
        "data.*.id.*",
        "data.0.password",
    ] {
        assert!(!has_path(&body, path), "{path}");
    }
    assert!(!has_path(&json("[]"), "*"));
    let unnamed = json(r#"{"":{"a":1}}"#);
    assert!(has_path(&unnamed, ".*") && !has_path(&unnamed, "*"));
    // Laravel makes a list of one value, and without a wildcard it does not take it.
    assert!(has_path(&json("0"), "*") && has_path(&json("1"), "password"));
    assert!(!has_path(&json("0"), "password") && !has_path(&json("null"), "*"));
}

fn response_with(body: &str) -> Value {
    let response = Response {
        status: 422,
        headers: Vec::new(),
        body: Some(body.as_bytes().to_vec()),
        json: Default::default(),
    };
    RESPONSES.with_borrow_mut(|all| all.insert(7, std::rc::Rc::new(response)));
    Object(7)
}

fn fails(check: impl FnOnce()) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)).is_err()
}

#[test]
fn the_assertions_of_a_response_use_these_rules() {
    let response = response_with(
        r#"{"data":[{"password":"x"}],"errors":{"user":{"name":["a"]},"items.0":["b"]}}"#,
    );
    response.assert_json_missing_path("data.*.secret");
    assert!(fails(|| {
        response.assert_json_missing_path("data.*.password");
    }));
    // The name of a field is a key, not a path.
    response.assert_invalid(&["user", "items.0"]);
    assert!(fails(|| {
        response.assert_invalid(&["user.name"]);
    }));
}

#[test]
fn a_body_that_is_one_value_and_keys_in_another_order() {
    // As the TestResponse of Laravel 13 does with each of these bodies.
    response_with("0").assert_exact_json(json("[0]"));
    response_with("[-1,1]").assert_exact_json(json(r#"{"1":1,"0":-1}"#));
    assert!(fails(|| {
        response_with("[-1,1]").assert_exact_json(json(r#"{"1":1,"2":-1}"#));
    }));
    assert!(fails(|| {
        response_with("true").assert_json(json("[1]"));
    }));
    response_with("[10]").assert_json_structure(json(r#"["0"]"#));
    response_with(r#"{"a":null,"b":1}"#).assert_json_structure(json(r#"{"a":["b"]}"#));
    assert!(fails(|| {
        response_with("[10]").assert_json_structure(json(r#"["1"]"#));
    }));
    // Laravel takes both for a body that is no JSON.
    assert!(fails(|| {
        response_with("false").assert_exact_json(json("[false]"));
    }));
    assert!(fails(|| {
        response_with("null").assert_exact_json(json("[null]"));
    }));
    assert!(fails(|| {
        response_with("null").assert_json(json("[]"));
    }));
    assert!(fails(|| {
        response_with("null").assert_json_structure(json("[]"));
    }));
}

#[test]
fn an_empty_prefix_or_suffix_is_an_error() {
    for matcher in ["toStartWith", "toEndWith"] {
        assert!(text("abc").check(matcher, &text("")).is_err());
        assert!(text("").check(matcher, &text("")).is_err());
        assert!(text("aa").check(matcher, &text("a")).unwrap());
    }
}

#[test]
fn json_compares_as_php_does() {
    // actual, expected: does assertJson() take them as equal? and assertExactJson()?
    for (actual, expected, subset, exact) in [
        (Null, text("0"), false, false),
        (Null, text(""), true, false),
        (text("0"), Null, false, false),
        (Bool(false), text("0"), true, false),
        (Int(0), Null, true, false),
        (Int(1), text("1.0"), true, false),
        (text("1e3"), text("1000"), true, false),
        (Int(9007199254740993), Int(9007199254740992), false, false),
        (
            Int(9007199254740993),
            text("9007199254740992"),
            false,
            false,
        ),
        (
            text("9223372036854775808"),
            text("9223372036854775809"),
            false,
            false,
        ),
        (text("1e999"), text("1e1000"), false, false),
        (Float(f64::INFINITY), text("1e999"), true, false),
        (Int(1000), Float(1000.0), true, true),
        (
            Int(9007199254740993),
            Float(9007199254740992.0),
            true,
            false,
        ),
        (
            Int(100000000000000000),
            Float(100000000000000000.0),
            true,
            false,
        ),
        (Int(0), Float(-0.0), true, false),
        (Float(0.0), Float(-0.0), true, false),
        (Float(1.5), Float(1.5), true, true),
    ] {
        let list = |value: &Value| Array(vec![(text("a"), value.clone())]);
        assert_eq!(
            contains(&list(&actual), &list(&expected)),
            subset,
            "assertJson {actual:?} {expected:?}"
        );
        assert_eq!(
            same_json(&list(&actual), &list(&expected)),
            exact,
            "assertExactJson {actual:?} {expected:?}"
        );
    }
}

/// The table above is what PHP says.
#[test]
fn php_agrees() {
    let code = r#"
        $rows = [[null,'0',0],[null,'',1],['0',null,0],[false,'0',1],[0,null,1],[1,'1.0',1],['1e3','1000',1],
            [9007199254740993,9007199254740992,0],[9007199254740993,'9007199254740992',0],
            ['9223372036854775808','9223372036854775809',0],['1e999','1e1000',0],[INF,'1e999',1],[1000,1000.0,1],[9007199254740993,9007199254740992.0,1],
            [100000000000000000,1e17,1],[0,-0.0,1]];
        foreach ($rows as [$a,$b,$same]) if (($a==$b)!==(bool)$same) echo json_encode([$a,$b]),' ';
        foreach ([[1000,1000.0,1],[9007199254740993,9007199254740992.0,0],[100000000000000000,1e17,0],[0,-0.0,0],[0.0,-0.0,0]] as [$a,$b,$same])
            if ((json_encode($a)===json_encode($b))!==(bool)$same) echo 'exact ',json_encode([$a,$b]),' ';
    "#;
    let output = std::process::Command::new("php")
        .args(["-d", "serialize_precision=-1", "-r", code])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
}

#[test]
fn the_runner_writes_a_value_of_php_as_the_same_one() {
    let code = r#"
        $file = file_get_contents('migration/runner/factories.php');
        preg_match('/^const PLAIN_JSON = .*?;\n/ms', $file, $constant);
        eval($constant[0]);
        foreach (['rustString', 'rustValue', 'plainValue'] as $name) {
            preg_match("/^function $name\(.*?^}\n/ms", $file, $function);
            eval($function[0]);
        }
        foreach ([['ratio' => 1.0, 'none' => -0.0], "\xff", ["\xff"], INF, "\u{202e}a\u{2069}", "\"\\\n"] as $value) {
            try { echo rustValue($value) ?? 'needs PHP', "\n"; } catch (JsonException) { echo "needs PHP\n"; }
        }
        // What isn't plain here is left out before json_encode() throws for it.
        foreach ([[1, 'é', null, 1.5], "\xff", [["\xff" => 1]], [INF]] as $value) echo json_encode(plainValue($value)), "\n";
    "#;
    let output = std::process::Command::new("php")
        .args(["-d", "serialize_precision=-1", "-r", code])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .collect::<Vec<_>>(),
        [
            r#"parse_json("{\"ratio\":1.0,\"none\":-0.0}".as_bytes()).unwrap_or(Null)"#,
            "needs PHP",
            "needs PHP",
            "needs PHP",
            r#"text("\u{202e}a\u{2069}")"#,
            r#"text("\"\\\n")"#,
            "true",
            "false",
            "false",
            "false",
        ]
    );
}

#[test]
fn a_header_with_underscores_is_the_same_header() {
    let response = Response {
        status: 200,
        headers: vec![(b"x-custom-name".to_vec(), b"a".to_vec())],
        body: None,
        json: Default::default(),
    };
    assert_eq!(response.header("X_CUSTOM_NAME").as_deref(), Some("a"));
}

#[test]
fn failure_messages_distinguish_predicates_from_literal_null() {
    let check = Expectation {
        value: Bool(false),
        negated: false,
    };
    assert_eq!(
        check.failure("toBeTrue", &Null),
        "Failed asserting that false is true."
    );
    assert_eq!(
        check.failure("toBeNull", &Null),
        "Failed asserting that false is null."
    );
    assert_eq!(
        check.failure("toBeString", &Null),
        "Failed asserting that false is of type string."
    );
    assert_eq!(check.failure("toBeEmpty", &Null), "toBeEmpty(): got false");
    assert_eq!(
        check.failure("toContain", &Null),
        "toContain(Null): got Bool(false)"
    );
    assert_eq!(
        check.failure("toEqualWithDelta", &list![1, Float(0.1)]),
        "toEqualWithDelta(Int(1), Float(0.1)): got Bool(false)"
    );
    assert_eq!(
        check.not().failure("toBeFalse", &Null),
        "Expecting false not to be false ."
    );
}
