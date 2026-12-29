//! The host of `migration/unit/page.cjs` on the direct engine, as a program: it serves the pages of PHP on a
//! socket until its standard input ends. The checks put it in the place of Node.
//!
//! `cargo run --example page-host -- /tmp/pages/s`
#[cfg(unix)]
fn main() -> std::io::Result<()> {
    let socket = std::env::args_os().nth(1).expect("the path of a socket");
    let socket = std::path::PathBuf::from(socket);
    laravel_testing::direct::pages::serve(&socket)?;
    std::io::copy(&mut std::io::stdin(), &mut std::io::sink())?;
    // PHP knows by its directory that a host stopped. One with anything else in it isn't of this program.
    let _ = std::fs::remove_file(&socket);
    if let Some(directory) = socket.parent() {
        let _ = std::fs::remove_dir(directory);
    }
    Ok(())
}

#[cfg(not(unix))]
fn main() {}
