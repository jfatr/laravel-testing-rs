#![cfg(unix)]
//! The first order of a case reaches an Octane slot that closes its input at that moment, as one
//! does when the PHP of the previous case died.
use std::{fs, path::Path, process::Command};

// The slot opens its input and closes it at once, which races with the order, and then opens it again.
const RACE: &str = r#"
#![allow(dead_code, unused)]
include!("runtime.rs");
fn main() -> Result<()> {
    let path = std::path::PathBuf::from(std::env::args().nth(1).ok_or("path")?);
    // A lost order leaves both ends waiting.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        eprintln!("no answer after 60 s");
        std::process::exit(1);
    });
    for round in 0..2000 {
        let order = format!("keep 0 case_f0_{round}\n");
        let slot = path.clone();
        let slot = std::thread::spawn(move || -> std::io::Result<String> {
            drop(std::fs::File::open(&slot)?);
            // As octane.php: the end of an earlier writer is not an order.
            let mut line = String::new();
            while line.is_empty() {
                BufReader::new(std::fs::File::open(&slot)?).read_line(&mut line)?;
            }
            Ok(line)
        });
        let input = send_order(&path, &order)?;
        let line = slot.join().map_err(|_| "slot")??;
        if line != order {
            return Err(format!("round {round}: {line:?}").into());
        }
        drop(input);
    }
    Ok(())
}
"#;

#[test]
fn an_order_survives_a_slot_that_closes_its_input() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    fs::copy(
        root.join("migration/unit/runtime.rs"),
        base.join("runtime.rs"),
    )
    .unwrap();
    fs::write(base.join("main.rs"), RACE).unwrap();
    let run = |command: &mut Command| {
        let output = command.output().unwrap();
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}");
    };
    run(Command::new("rustc")
        .args(["--edition=2021", "-Awarnings", "-o"])
        .arg(base.join("run"))
        .arg(base.join("main.rs")));
    run(Command::new("mkfifo").arg(base.join("in")));
    run(Command::new(base.join("run")).arg(base.join("in")));
}
