//! `suite rust --check` reads PHP with the parser of the evaluator that runs the cases: this takes it from
//! migration/unit, where it is written once. A part that is gone, or that needs another one, doesn't compile.
use quote::ToTokens;
use std::fmt::Write as _;
use std::path::Path;
use syn::{Item, ItemMod, Visibility};

/// The items of each file that read PHP, by the name of the item or of the type of its `impl`.
const PARTS: &[(&str, &[&str])] = &[
    ("runtime.rs", &["Value", "text"]),
    (
        "backend.rs",
        &[
            "Token",
            "tokens",
            "Expr",
            "Stmt",
            "Param",
            "Closure",
            "Parser",
            "short",
            "helper_name",
            "reads",
            "OF_CLOSURE",
            "GLOBAL",
        ],
    ),
    (
        "language.rs",
        &[
            "Class", "Member", "UNSAID", "CLASSES", "declare", "declared", "constant", "heredoc",
            "escape",
        ],
    ),
    ("steps.rs", &["constant"]),
];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=migration/unit");
    let mut out = String::new();
    for (file, names) in PARTS {
        let path = Path::new("migration/unit").join(file);
        let code = std::fs::read_to_string(&path).expect("a file of the evaluator");
        let code = syn::parse_file(&code).expect("the evaluator is Rust");
        let mut found = Vec::new();
        items(&code.items, names, &mut found);
        let code: String = found
            .iter()
            .map(|item| item.to_token_stream().to_string() + "\n")
            .collect();
        let code = code
            // The cases have the data in Rust, always.
            .replace("# [cfg (rust_data)]", "")
            // What the application says, which is known when the check runs.
            .replace(
                "crate :: factories :: PHP_CONSTANTS",
                "super::php_constants ()",
            );
        match file.strip_suffix(".rs") {
            Some(module @ ("language" | "steps")) => {
                writeln!(out, "pub mod {module} {{ use super::*; {code} }}").unwrap()
            }
            _ => out.push_str(&code),
        }
    }
    let folder = std::env::var("OUT_DIR").expect("OUT_DIR");
    std::fs::write(Path::new(&folder).join("php.rs"), out).expect("the parser, written");
}

fn items(all: &[Item], names: &[&str], found: &mut Vec<Item>) {
    for item in all {
        let name = match item {
            Item::Mod(ItemMod {
                ident,
                content: Some((_, inner)),
                ..
            }) if ident == "rust_backend" => {
                items(inner, names, found);
                continue;
            }
            Item::Const(item) => item.ident.to_string(),
            Item::Enum(item) => item.ident.to_string(),
            Item::Struct(item) => item.ident.to_string(),
            Item::Fn(item) => item.sig.ident.to_string(),
            Item::Impl(item) if item.trait_.is_none() => item.self_ty.to_token_stream().to_string(),
            Item::Macro(item) => {
                let code = item.mac.tokens.to_string();
                names
                    .iter()
                    .find(|name| code.contains(&format!("static {name} :")))
                    .map_or(String::new(), |name| name.to_string())
            }
            _ => continue,
        };
        // What a value does when it runs is not of the reader.
        let runs = name == "Value" && matches!(item, Item::Impl(_));
        if names.contains(&name.as_str()) && !runs {
            let mut item = item.clone();
            open(&mut item);
            found.push(item);
        }
    }
}

/// The check has it in a module of its own.
fn open(item: &mut Item) {
    let all: Visibility = syn::parse_quote!(pub);
    match item {
        Item::Const(item) => item.vis = all,
        Item::Enum(item) => item.vis = all,
        Item::Fn(item) => item.vis = all,
        Item::Struct(item) => {
            for field in &mut item.fields {
                field.vis = all.clone();
            }
            item.vis = all;
        }
        Item::Impl(item) => {
            for member in &mut item.items {
                if let syn::ImplItem::Fn(method) = member {
                    method.vis = all.clone();
                }
            }
        }
        _ => {}
    }
}
