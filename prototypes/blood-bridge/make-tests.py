#!/usr/bin/env python3
"""The same cases in three languages, to compare the cost of the language and not of the test.

    make-tests.py blood-in-process|blood-socket|rust|json FOLDER [FILES]

Without FILES, the three cases by hand: data (migration/fixtures/Database.php), a page (baseline/tests/ParityTest.php)
and one that has to fail. With FILES, that many files of eight cases with sixteen steps or checks each, which is
what a translated test of the fixtures has. No two cases have the same texts.
"""
import json, sys
from pathlib import Path

target, folder = sys.argv[1], Path(sys.argv[2])
count = int(sys.argv[3]) if len(sys.argv) > 3 else 0

# A step: (variable or None, name, arguments). A check: ("==", (name, arguments) or (variable, keys), expected).
def data(a, b):
    return [("user", "factory", [a]), (None, "acting_as", [("user", "id")]), (None, "update", [("user", "id"), b]),
            ("response", "get_json", ["/me"]), ("==", ("response", ["status"]), 200), ("==", ("response", ["json", "name"]), b),
            ("==", ("count", []), 1)]
def more_data(a, b):
    return [("other", "factory", [a + " 2"]), ("==", ("count", []), 2), (None, "acting_as", [("other", "id")]),
            ("again", "get_json", ["/me"]), ("==", ("again", ["json", "name"]), a + " 2"), (None, "update", [("other", "id"), b + " 2"]),
            ("fresh", "fresh", [("other", "id")]), ("==", ("fresh", ["name"]), b + " 2"), ("==", ("count", []), 2)]
def page():
    return [(None, "visit", ["/"]), ("==", ("text", ["#result"]), ""), (None, "press", ["Submit"]), ("==", ("text", ["#result"]), "Button Pressed")]
def more_page(a):
    return [(None, "see", ["About Us"]), (None, "click_text", ["About Us"]), (None, "path", ["/about"]), (None, "see", ["About Page"]),
            ("user", "factory", [a]), ("==", ("user", ["name"]), a), (None, "acting_as", [("user", "id")]), ("response", "get_json", ["/me"]),
            ("==", ("response", ["status"]), 200), ("==", ("response", ["json", "name"]), a), (None, "visit", ["/"]), ("==", ("text", ["#result"]), "")]
MISTAKE = [("user", "factory", ["Alice"]), (None, "update", [("user", "id"), "Bob"]), ("fresh", "fresh", [("user", "id")]), ("==", ("fresh", ["name"]), "Alice")]

files = {}
if count:
    for index in range(count):
        cases = []
        for case in range(8):
            a, b = f"Alice {index} {case}", f"Bob {index} {case}"
            cases.append((f"file {index} case {case}", data(a, b) + more_data(a, b) if case % 2 == 0 else page() + more_page(a)))
        files[f"suite_{index}"] = cases
else:
    files["fixtures"] = [("it reloads a model and checks the response", data("Alice", "Bob")), ("it presses a button", page()), ("mistake: it expects the old name", MISTAKE)]

quote = lambda text: json.dumps(text)
is_blood = target.startswith("blood")

def value(item):
    if isinstance(item, tuple):
        return item[0] + "".join(f'.at("{key}")?' for key in item[1:])
    if isinstance(item, int):
        return f"Value.Int({item})" if is_blood else f"Int({item})"
    return f"text({quote(item)})"

def call(name, args):
    inner = ", ".join(value(arg) for arg in args)
    return f'call("{name}", [{inner}])?' if is_blood else f'app.call("{name}", &[{inner}])?'

def lines(steps):
    for first, *rest in steps:
        if first == "==":
            (name, args), expected = rest
            # A variable with keys, or another step.
            actual = value((name, *args)) if name in ("response", "again", "fresh", "user", "other") else call(name, args)
            yield f"assert {actual} == {value(expected)}" if is_blood else f"assert_eq!({actual}, {value(expected)});"
        else:
            yield f"let {first or '_'} = {call(*rest)}" + ("" if is_blood else ";")

folder.mkdir(parents=True, exist_ok=True)
for name, cases in files.items():
    if target == "json":
        (folder / f"{name}.json").write_text(json.dumps([{"name": title, "steps": steps} for title, steps in cases], indent=1) + "\n")
    elif is_blood:
        layer = "Host, InProcess" if target == "blood-in-process" else 'std.sys.Unix.Live, std.sys.Net.Live, Socket("/tmp/bridge-host.sock")'
        text = "namespace bridge\n"
        for title, steps in cases:
            text += f'\ntest "{title}" {{\n    provide {{ {layer} }} {{\n' + "".join(f"        {line}\n" for line in lines(steps)) + "    }\n}\n"
        (folder / f"{name}_tests.blood").write_text(text)
    else:
        text = "use crate::client::*;\n"
        for title, steps in cases:
            text += f'\n#[test]\nfn {"".join(c if c.isalnum() else "_" for c in title)}() -> Result<()> {{\n    let mut app = App::open()?;\n'
            text += "".join(f"    {line}\n" for line in lines(steps)) + "    Ok(())\n}\n"
        (folder / f"{name}.rs").write_text(text)
