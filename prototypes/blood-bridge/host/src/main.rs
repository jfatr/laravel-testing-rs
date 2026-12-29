//! bridge-host SOCKET: the application as a process that lives longer than the tests. One connection is one case.
use std::io::BufReader;
use std::os::unix::net::UnixListener;

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).expect("the path of the socket");
    let _ = std::fs::remove_file(&path);
    for stream in UnixListener::bind(path)?.incoming() {
        let stream = stream?;
        std::thread::spawn(move || {
            let reader = BufReader::new(stream.try_clone().expect("a second handle"));
            bridge_host::serve_stream(reader, stream);
        });
    }
    Ok(())
}
