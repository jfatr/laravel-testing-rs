// Parsing benchmark. One arena and one resolver result per file. No CST export.
use mago_allocator::LocalArena;
use mago_database::file::FileId;
use mago_names::resolver::NameResolver;
use mago_syntax::parser::parse_file_content;
use std::{env, fs, hint::black_box, thread};

fn main() {
    let mut args = env::args().skip(1);
    let list = fs::read_to_string(args.next().unwrap()).unwrap();
    let files: Vec<_> = list.lines().collect();
    let jobs: usize = args.next().unwrap().parse().unwrap();
    assert!(jobs > 0);
    thread::scope(|scope| {
        for lane in 0..jobs {
            let paths = files.iter().skip(lane).step_by(jobs);
            scope.spawn(move || {
                for path in paths {
                    let source = fs::read(path).unwrap();
                    let arena = LocalArena::new();
                    let tree = parse_file_content(&arena, FileId::zero(), &source);
                    assert!(!tree.has_errors(), "{path}");
                    black_box(NameResolver::new(&arena).resolve(tree));
                }
            });
        }
    });
}
