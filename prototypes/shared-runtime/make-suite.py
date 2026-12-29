#!/usr/bin/env python3
"""Rewrites translated browser files (the output of migration/migrate.php, unchanged) into a suite in another layout.

    make-suite.py REPOSITORY TRANSLATED_DIR NEW_DIR LAYOUT COPIES

LAYOUT is one of
  copied   today's output: one program for each file, each with its copy of the runtime
  combined   what `batch --combined` writes: one program, and each module with its copy of the runtime
  shared   the runtime once, in the crate `runtime`; still one program for each file
  one      `shared`, and all the files are modules of one program
  few:N    `shared`, and the files are modules of N programs
  dylib-few:N   `few:N`, with the runtime as a dynamic library
  dylib    `one`, with the runtime as a dynamic library
  dylib-shared   `shared`, with the runtime as a dynamic library

The translator could write these layouts itself. This script does it from outside to measure them first.
"""
import re, sys, shutil
from pathlib import Path

repo, source, dest = map(Path, sys.argv[1:4])
layout, copies = sys.argv[4], int(sys.argv[5])
few = int(layout.split(":")[1]) if ":" in layout else 1
is_shared = layout not in ("copied", "combined")
is_one = layout in ("one", "dylib", "combined") or ":" in layout
migration = repo / "migration"
read = lambda name: (migration / name).read_text()
LITERAL = r'"(?:[^"\\]|\\.)*"'

if dest.exists():
    shutil.rmtree(dest)
(dest / "tests/support").mkdir(parents=True)
(dest / "src").mkdir()
(dest / "src/lib.rs").write_text("")
shutil.copy(repo / "tests/support/application.rs", dest / "tests/support/")
shutil.copy(repo / "Cargo.lock", dest)

files = {}      # name of a PHP or JS file that every test writes, by content
direct = {}     # functions of `on_direct`, by their text


def strip(code):
    """What a module has of its own, without its copy of the runtime."""
    head = re.match(r"\nmod (\w+) \{\n((?:#!\[[^\n]*\]\n)+)\n", code)
    body = code[head.end():]
    for name in ["unit/runtime.rs", "browser-runtime.rs", "browser-try.rs", "browser-ops.rs", "browser-accessibility.rs"]:
        text = read(name)
        if body.startswith(text):
            body = body[len(text):]
    at = re.match(r"#\[allow\(unused_imports\)\]\nmod on_direct \{\n.*?^\}\n(?=\nfn services\(|\n#\[allow\(unused_imports\)\]\nuse super::\*;)", body, re.S | re.M)
    if at:
        module = at.group(0)[:-2]  # without its last brace
        starts = [m.start() for m in re.finditer(r"^(?:#\[allow\(dead_code\)\]\n)?pub\(super\) (?:async fn|mod) |^const _", module, re.M)]
        # A match inside of another is the same item without its attribute.
        starts = [at for at in starts if not module[:at].endswith("#[allow(dead_code)]\n")] + [len(module)]
        for begin, end in zip(starts, starts[1:]):
            part = module[begin:end]
            direct[re.search(r"(?:fn|mod|const) (\w+)", part).group(1)] = part
        body = body[at.end():]
    # The macros name their traits and types without a path, and the crate exports them at its root.
    assert "fn php_float" not in body, "a runtime was left"

    def literal(m):
        if m.group(1) in ("bindings.php", "strict.php"):
            return m.group(0)
        constant = "FILE_" + re.sub(r"\W", "_", m.group(1)).upper()
        assert files.setdefault(constant, m.group(2)) == m.group(2), m.group(1)
        return f'std::fs::write(dir.0.join("{m.group(1)}"), runtime::{constant})?;'
    body = re.sub(r'std::fs::write\(dir\.0\.join\("([\w.-]+)"\), (' + LITERAL + r")\)\?;", literal, body)
    uses = "use runtime::*;\n#[allow(unused_imports)]\nuse runtime::{Application, on_direct, pw};\n"
    return f"\nmod {head.group(1)} {{\n{head.group(2)}#![allow(unused_imports)]\n{uses}{body}"


modules = []
for file in sorted(source.glob("*.rs")):
    code = file.read_text()
    if is_shared:
        parts = re.split(r"(?=^mod pest_(?:cases|pages)_\w+ \{$)", code, flags=re.M)
        code = parts[0] + "".join(strip("\n" + part) for part in parts[1:])
    for copy in range(copies):
        # Another name for each copy, as in a project where no two files are the same.
        name = f"{re.sub(r'_(direct|playwright)$', '', file.stem).lower()}_{copy}"
        modules.append((name, re.sub(r"\bpest_(cases|pages)_(\w{12})\b", rf"pest_\1_\2_{copy}", code)))

dependencies = f"""laravel-testing-rs = {{ path = "{repo}" }}
laravel = {{ package = "laravel-rust", version = "0.7.0", default-features = false, features = ["database-sqlite"] }}
laravel-browser-rs = {{ version = "0.5.2", features = ["direct-chrome"] }}
axum = "0.8"
serde_json = "1"
tokio = {{ version = "1", features = ["full"] }}
futures-util = "0.3"
"""
(dest / "Cargo.toml").write_text(
    '[package]\nname = "bench"\nversion = "0.0.0"\nedition = "2024"\n\n[lints.cargo]\nunused_dependencies = "allow"\n\n[dependencies]\n' + dependencies
    + ('runtime = { path = "runtime" }\n' if is_shared else "") + "\n[workspace]\n" + ('members = ["runtime"]\n' if is_shared else ""))

if is_shared:
    runtime = "".join(read(name) for name in ["unit/runtime.rs", "browser-runtime.rs", "browser-try.rs", "browser-ops.rs", "browser-accessibility.rs"])
    runtime = runtime.replace("cfg_attr(unit_runtime, macro_export)", "macro_export")
    runtime = re.sub(r"^macro_rules! (until_held|hold\w*)", r"#[macro_export]\nmacro_rules! \1", runtime, flags=re.M)
    runtime = re.sub(r"^((?:async |const )?fn|type|struct|enum) ", r"pub \1 ", runtime, flags=re.M)
    runtime = re.sub(r"^use (laravel_browser::playwright_rs::protocol as pw)", r"pub use \1", runtime, flags=re.M)
    runtime = re.sub(r"^    fn (browser|served|spawn)\(", r"    pub fn \1(", runtime, flags=re.M)
    runtime = runtime.replace("pub struct CaseDirectory(std::path::PathBuf)", "pub struct CaseDirectory(pub std::path::PathBuf)")
    module = "pub mod on_direct {\nuse super::*;\npub use laravel_testing::direct::{self as laravel_browser, TestApp, playwright_rs::protocol as pw};\n"
    module += "".join(re.sub(r"pub\(super\)", "pub", part) for part in direct.values()) + "}\n"
    constants = "".join(f"pub const {name}: &str = {text};\n" for name, text in sorted(files.items()))
    crate = dest / "runtime"
    (crate / "src").mkdir(parents=True)
    (crate / "src/lib.rs").write_text(
        "#![forbid(unsafe_code)]\n#![allow(dead_code, unused_imports, unused_variables, unused_assignments, unused_macros, private_interfaces)]\n"
        "pub use laravel_testing;\npub use laravel_testing::TestApp;\npub use laravel_browser;\n" + runtime + module + constants)
    kind = '\n[lib]\ncrate-type = ["dylib"]\n' if layout.startswith("dylib") else ""
    (crate / "Cargo.toml").write_text(f'[package]\nname = "runtime"\nversion = "0.0.0"\nedition = "2024"\n{kind}\n[dependencies]\n' + dependencies)

if is_one:
    for index in range(few):
        mine = modules[index::few]
        folder = dest / f"tests/suite_{index}"
        folder.mkdir()
        (folder / "main.rs").write_text('include!("../support/application.rs");\n' + "".join(f"mod {name};\n" for name, _ in mine))
        for name, code in mine:
            (folder / f"{name}.rs").write_text(code.replace('include!("support/application.rs");', "use super::*;", 1))
else:
    for name, code in modules:
        (dest / f"tests/{name}.rs").write_text(code)
print(f"{len(modules)} files in {dest}, layout {layout}")
