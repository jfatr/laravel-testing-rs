// Narrow experiment for the generated Pest workload only. prototype.py verifies
// every exported record against #63 before measuring. Never feed this to a suite.
use mago_allocator::LocalArena;
use mago_database::file::FileId;
use mago_names::resolver::NameResolver;
use mago_span::HasSpan;
use mago_syntax::cst::{Argument, ClassLikeConstantSelector, ClassLikeMemberSelector, Node};
use mago_syntax::parser::parse_file_content;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::str::from_utf8;

fn facts(data: &[u8]) -> Option<Value> {
    let arena = LocalArena::new();
    let tree = parse_file_content(&arena, FileId::zero(), data);
    if tree.has_errors() {
        return None;
    }
    let names = NameResolver::new(&arena).resolve(tree);
    let mut ordered = names.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|r| r.0);
    let mut unique = Vec::new();
    for (_, _, name, _) in ordered {
        let name = from_utf8(name).ok()?;
        unique.retain(|prev| *prev != name);
        unique.push(name);
    }

    let mut reads = Vec::new();
    let mut pending = vec![Node::Program(tree)];
    while let Some(node) = pending.pop() {
        pending.extend(node.children().into_iter().rev());
        let read = match node {
            Node::ClassConstantAccess(c) => {
                let ClassLikeConstantSelector::Identifier(member) = &c.constant else {
                    return None;
                };
                let class = names.resolve(&c.class.span().start)?;
                json!([
                    "member",
                    from_utf8(class).ok()?,
                    from_utf8(member.value).ok()?
                ])
            }
            Node::MethodCall(m) => {
                let mut keys = Vec::new();
                for arg in m.argument_list.arguments.iter() {
                    if let Argument::Named(arg) = arg {
                        keys.push(from_utf8(arg.name.value).ok()?);
                    }
                }
                if keys.is_empty() {
                    continue;
                }
                let ClassLikeMemberSelector::Identifier(method) = &m.method else {
                    return None;
                };
                json!(["method", null, from_utf8(method.value).ok()?, keys])
            }
            Node::Class(_)
            | Node::Trait(_)
            | Node::Namespace(_)
            | Node::Function(_)
            | Node::Try(_)
            | Node::Constant(_)
            | Node::ConstantAccess(_)
            | Node::Instantiation(_) => return None,
            _ => continue,
        };
        if !reads.contains(&read) {
            reads.push(read);
        }
    }
    Some(json!({"names":unique, "constants":[], "reads":reads, "functions":false}))
}

fn main() {
    let mut rows = BTreeMap::new();
    for entry in std::fs::read_dir(std::env::args_os().nth(1).unwrap()).unwrap() {
        let file = entry.unwrap().path();
        if let Some(record) = facts(&std::fs::read(&file).unwrap()) {
            rows.insert(file, record);
        }
    }
    serde_json::to_writer(std::io::stdout().lock(), &rows).unwrap();
}
