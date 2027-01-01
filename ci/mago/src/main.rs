use mago_allocator::LocalArena;
use mago_database::file::FileId;
use mago_names::resolver::NameResolver;
use mago_span::HasSpan;
use mago_syntax::cst::{Node, TriviaSequenceExt};
use mago_syntax::parser::parse_file_content;
use serde_json::{Value, json};
use std::io::{self, BufRead};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn walk(n: Node<'_, '_>, rows: &mut Vec<Value>) {
    let span = n.span();
    rows.push(json!([
        "node",
        span.start.offset,
        span.end.offset,
        n.kind().to_string()
    ]));
    let literal = match n {
        Node::LiteralString(s) => Some(json!(s.value.map(hex))),
        Node::LiteralStringPart(s) => Some(json!(s.value.map(hex))),
        Node::LiteralInteger(i) => Some(json!(i.value.map(|v| v.to_string()))),
        Node::LiteralFloat(f) => Some(json!(format!("{:016x}", f.value.0.to_bits()))),
        _ => None,
    };
    if let Some(value) = literal {
        rows.push(json!(["value", span.start.offset, span.end.offset, value]));
    }
    for child in n.children() {
        walk(child, rows)
    }
}

fn main() {
    for line in io::stdin().lock().lines() {
        let path = line.unwrap();
        let data = std::fs::read(&path).unwrap();
        let arena = LocalArena::new();
        let tree = parse_file_content(&arena, FileId::zero(), &data);
        let mut rows = Vec::new();
        if tree.has_errors() {
            println!("{}", json!({"error":format!("{:?}",tree.errors)}));
            continue;
        }
        let names = NameResolver::new(&arena).resolve(tree);
        for (start, end, name, _) in names.iter() {
            rows.push(json!(["name", start, end, hex(name)]));
        }
        for comment in tree.trivia.comments() {
            rows.push(json!([
                "comment",
                comment.span.start.offset,
                comment.span.end.offset,
                hex(comment.value)
            ]));
        }
        walk(Node::Program(tree), &mut rows);
        println!("{}", json!({"rows":rows}));
    }
}
