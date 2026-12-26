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

/// The table above is what PHP says, and so is `atLeast()` for "greater than or equal".
#[test]
fn php_agrees() {
    let code = r#"
        $rows = [[null,'0',0],[null,'',1],['0',null,0],[false,'0',1],[0,null,1],[1,'1.0',1],['1e3','1000',1],
            [9007199254740993,9007199254740992,0],[9007199254740993,'9007199254740992',0],
            ['9223372036854775808','9223372036854775809',0],[1000,1000.0,1],[9007199254740993,9007199254740992.0,1],
            [100000000000000000,1e17,1],[0,-0.0,1]];
        foreach ($rows as [$a,$b,$same]) if (($a==$b)!==(bool)$same) echo json_encode([$a,$b]),' ';
        foreach ([[1000,1000.0,1],[9007199254740993,9007199254740992.0,0],[100000000000000000,1e17,0],[0,-0.0,0],[0.0,-0.0,0]] as [$a,$b,$same])
            if ((json_encode($a)===json_encode($b))!==(bool)$same) echo 'exact ',json_encode([$a,$b]),' ';
        preg_match('/^function atLeast\(.*?^}/ms',file_get_contents($argv[1]),$found);
        eval($found[0]);
        echo json_encode([atLeast('10.00','10'),atLeast('10','10'),atLeast('11','10'),atLeast('9','10'),atLeast('b','a'),atLeast('10',10),atLeast(10,9.5)]);
    "#;
    let output = std::process::Command::new("php")
        .args(["-d", "serialize_precision=-1", "-r", code])
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migration/unit/adapter.php"
        ))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[false,true,true,false,true,true,true]"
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
