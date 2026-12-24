//! The classes and functions that a test writes with `php_class!` and `php_fn!` are what PHP runs.
//! It needs `php` on PATH.
#![allow(dead_code, unused, clippy::all)]

include!("../migration/unit/runtime.rs");
include!("../migration/unit/testing.rs");

classes! {
    ArrayObject as Rows { new(items); }
    Countable {}
    Lists {}
    LogicException { new(message); }
}
methods! {
    add(item, times);
    count();
    size();
    get_message();
}
functions! {
    array_shift(items);
}

const PHP: &str = r#"
trait Lists { private function size(): int { return count($this->names); } }
function context() { return null; }
"#;

/// What PHP prints for the expression, as JSON. Its values must be constants.
fn shown_by_php(php: Php) -> String {
    let count = php.args.len();
    let mut values = php.args.iter().map(php_literal).collect::<Vec<_>>();
    let mut index = 0;
    let code: String = php
        .code
        .chars()
        .map(|c| match c {
            VALUE => {
                index += 1;
                format!("$args[{}]", index - 1)
            }
            USED => "$args".to_owned(),
            c => c.to_string(),
        })
        .collect();
    let output = std::process::Command::new("php")
        .arg("-r")
        .arg(format!(
            "{PHP} echo json_encode((static function (array $args) {{ return {code}; }})([{}]));",
            values.join(",")
        ))
        .output()
        .unwrap();
    assert!(output.status.success(), "{code}\n{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_class_with_members() {
    let class = php_class!(("a", 2) extends Rows implements Countable {
        use Lists { size as pub, size as protected own_size };
        const LIMIT = 3;
        pub names: "array" = list!["it's", "\\"];
        protected static last "lastName": ?"string" = Null;
        fn new(this, private first: "string", public_count "count": "int" = 1) {
            this.attr("names").append(&first);
            this.attr("total").assign(&public_count);
        }
        pub total;
        pub fn add(this, item: "string", times "howMany": "int" = Php::constant("self::LIMIT")) -> "array" {
            let added = 0;
            while (added.op("<", &times)) {
                if (added.op("===", 1)) {
                    added += 1;
                    continue;
                } else if (added.op(">", 100)) {
                    break;
                }
                this.attr("names").append(&item);
                added += 1;
            }
            let found;
            for (key, name) in (this.attr("names")) {
                if (name.op("===", &item)) {
                    found = key;
                }
            }
            list![]
        }
        pub fn count(this) -> "int" {
            Php::scoped("parent", "count", args![]).op("+", 10)
        }
        pub fn __call(this, name, values: "array") {
            try {
                LogicException::new(&name).throw();
            } catch (error: "\\RuntimeException|\\LogicException") {
                return error.get_message();
            } finally {
                this.attr("names").append("end");
            }
        }
    });
    // $rows = new class(...); $rows->add('x'); return [...]
    let all = php_fn!((rows) {
        rows.call("add", args!["x"]);
        php_list![rows.attr("names"), rows.count(), rows.size(), rows.attr("total"), rows.call("other", args![1])]
    })
    .apply(args![class]);
    assert_eq!(
        shown_by_php(all),
        r#"[["it's","\\","a","x","x"],10,5,2,"other"]"#
    );
}

#[test]
fn a_function_changes_what_it_takes_by_reference() {
    let start = Value::from(list![3, 4]);
    let all = php_fn!((start: "array") {
        let total = 0;
        let add = php_fn!((&items: "array", more: ?"int" = Null) use (&total) -> "void" {
            total += array_shift(&items);
            unset(items.entry(9));
        });
        add.apply(args![&start]);
        add.apply(args![&start]);
        php_list![&total, &start, &add.instance_of("\\Closure"), &start_of(2)]
    });
    assert_eq!(shown_by_php(all.apply(args![&start])), "[7,[],true,2]");
}
// A value of Rust inside a function gets in with it.
fn start_of(value: i64) -> Php {
    php_fn!(static () { value }).apply(args![])
}

#[test]
#[should_panic(expected = "PHP needs a constant here")]
fn a_method_takes_no_value_of_the_test() {
    let user = Object(1);
    let _ = php_class!(() { pub fn user(this) { &user } });
}
