//! The client of the bridge for tests in Rust. It needs the standard library only, so a test program links no
//! framework, no HTTP client and no browser engine: those are in the host.
#[allow(dead_code, unused, clippy::all)]
#[path = "../../../migration/unit/runtime.rs"]
mod runtime;
pub use runtime::Value::{self, *};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn text(value: &str) -> Value {
    runtime::text(value)
}

pub trait At {
    fn at(&self, key: &str) -> Result<Value>;
}

impl At for Value {
    fn at(&self, key: &str) -> Result<Value> {
        let Array(entries) = self else {
            return Err(format!("no key {key}").into());
        };
        entries
            .iter()
            .find(|(name, _)| *name == text(key))
            .map(|(_, value)| value.clone())
            .ok_or_else(|| format!("no key {key}").into())
    }
}

/// One case: a connection.
pub struct App(BufReader<UnixStream>);

impl App {
    pub fn open() -> Result<Self> {
        let path =
            std::env::var("BRIDGE_SOCKET").unwrap_or_else(|_| "/tmp/bridge-host.sock".into());
        Ok(Self(BufReader::new(UnixStream::connect(path)?)))
    }

    pub fn call(&mut self, step: &str, args: &[Value]) -> Result<Value> {
        let mut frame = format!("{step} ");
        args.iter().for_each(|arg| arg.encode(&mut frame));
        frame.push('\n');
        self.0.get_mut().write_all(frame.as_bytes())?;
        let mut answer = String::new();
        self.0.read_line(&mut answer)?;
        let mut words = answer.trim_end().split(' ');
        if let Some(rest) = answer.strip_prefix("! ") {
            words = rest.trim_end().split(' ');
            let _classes = Value::decode(&mut words, 0)?;
            let Text(message) = Value::decode(&mut words, 0)? else {
                return Err("unknown failure".into());
            };
            return Err(format!("{step}: {}", String::from_utf8_lossy(&message)).into());
        }
        Value::decode(&mut words, 0)
    }
}
