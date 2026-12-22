//! laravel_tia: the PHP functions each test case runs, for the runner's Test Impact Analysis.
//!
//! The Zend Observer API calls `begin` on every call of a user function, method, closure or included
//! file of the application: `init` leaves out the ones outside it or in its vendor/, which PHP then
//! calls at their usual cost. Each call costs one comparison with the last function seen and one probe
//! of a map; the first call of a function in the process copies its file, lines and name and gives it
//! an id. PHP frees code it compiled for a while (eval, generated files), so the map is keyed by the
//! address of the function's opcodes (shared by every closure object made from it) with its file
//! name's address and its lines: code compiled later at the same address is a new function unless all
//! of them match.
//!
//! A file's own code (what `include` runs) is reported with lines 0-0: a class file runs it once per
//! process, when it is autoloaded, so its lines say nothing about the test that happened to load it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use ext_php_rs::ffi;
use ext_php_rs::prelude::*;

type Key = (usize, usize, u32, u32);

/// Function addresses are already spread: one multiplication hashes them, where SipHash costs a call's worth.
#[derive(Default)]
struct AddressHasher(u64);

impl Hasher for AddressHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
}

/// Ids are given per process: the first report of each in a process carries its description.
struct Seen {
    last: Key,
    generation: u32,
    pid: u32,
    ids: HashMap<Key, u32, BuildHasherDefault<AddressHasher>>,
    described: Vec<Option<String>>,
    stamp: Vec<u32>,
    reported: Vec<bool>,
    ran: Vec<u32>,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::new(Seen {
        last: Key::default(),
        generation: 1,
        pid: 0,
        ids: HashMap::with_capacity_and_hasher(65536, BuildHasherDefault::default()),
        described: Vec::new(),
        stamp: Vec::new(),
        reported: Vec::new(),
        ran: Vec::with_capacity(4096),
    });
}

unsafe fn text(name: *const ffi::zend_string) -> Option<String> {
    let name = unsafe { name.as_ref() }?;
    let bytes = unsafe { std::slice::from_raw_parts(name.val.as_ptr().cast::<u8>(), name.len) };
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// The application's root with a slash, from LARAVEL_TIA_ROOT: functions outside it, or under its
/// vendor/, are not observed.
fn root() -> &'static Option<(String, String)> {
    static ROOT: std::sync::OnceLock<Option<(String, String)>> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::var("LARAVEL_TIA_ROOT").ok().filter(|root| !root.is_empty())?;
        let root = format!("{}/", root.trim_end_matches('/'));
        Some((root.clone(), format!("{root}vendor/")))
    })
}

/// Whether the function's file is one the map reports.
unsafe fn observed(op_array: &ffi::zend_op_array) -> bool {
    let Some(file) = (unsafe { op_array.filename.as_ref() }) else { return false };
    let Some((root, vendor)) = root() else { return true };
    let file = unsafe { std::slice::from_raw_parts(file.val.as_ptr().cast::<u8>(), file.len) };
    file.starts_with(root.as_bytes()) && !file.starts_with(vendor.as_bytes())
}

/// `file\tstart\tend\tname`: the name is `Class::method`, `function` or `{closure}`, empty for a file's own code.
unsafe fn describe(op_array: &ffi::zend_op_array) -> Option<String> {
    let file = unsafe { text(op_array.filename) }?;
    let Some(function) = (unsafe { text(op_array.function_name) }) else {
        return Some(format!("{file}\t0\t0\t"));
    };
    let name = match unsafe { op_array.scope.as_ref() }.and_then(|scope| unsafe { text(scope.name) }) {
        Some(class) => format!("{class}::{function}"),
        None => function,
    };
    Some(format!("{file}\t{}\t{}\t{name}", op_array.line_start, op_array.line_end))
}

unsafe extern "C" fn begin(execute_data: *mut ffi::zend_execute_data) {
    let Some(ex) = (unsafe { execute_data.as_ref() }) else { return };
    if ex.func.is_null() {
        return;
    }
    // A closure object copies its function's op_array, not its opcodes: they name the function.
    let address = unsafe { (*ex.func).op_array.opcodes } as usize;
    if address == 0 {
        return;
    }
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        let op_array = unsafe { &(*ex.func).op_array };
        let key = (address, op_array.filename as usize, op_array.line_start, op_array.line_end);
        if seen.last == key {
            return;
        }
        seen.last = key;
        let next = seen.described.len() as u32;
        let id = *seen.ids.entry(key).or_insert(next);
        if id == next {
            let described = unsafe { describe(op_array) };
            seen.described.push(described);
            seen.stamp.push(0);
            seen.reported.push(false);
        }
        let generation = seen.generation;
        if seen.stamp[id as usize] != generation {
            seen.stamp[id as usize] = generation;
            seen.ran.push(id);
        }
    });
}

unsafe extern "C" fn init(execute_data: *mut ffi::zend_execute_data) -> ffi::zend_observer_fcall_handlers {
    let mut handlers = ffi::zend_observer_fcall_handlers { begin: None, end: None };
    if let Some(ex) = unsafe { execute_data.as_ref() }
        && !ex.func.is_null()
        && u32::from(unsafe { (*ex.func).common.type_ }) == ffi::ZEND_USER_FUNCTION
        && unsafe { observed(&(*ex.func).op_array) }
    {
        handlers.begin = Some(begin);
    }
    handlers
}

extern "C" fn startup(_ty: i32, _module: i32) -> i32 {
    unsafe { ffi::zend_observer_fcall_register(Some(init)) };
    0
}

/// The functions run since the last call, by id: `id`, or `id\tfile\tstart\tend\tname` the first time this
/// process reports it. The next call starts from none.
#[php_function]
pub fn laravel_tia_take() -> Vec<String> {
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        let seen = &mut *seen;
        // A forked worker reports every function again: its parent's reports went elsewhere.
        let pid = std::process::id();
        if seen.pid != pid {
            seen.pid = pid;
            seen.reported.iter_mut().for_each(|reported| *reported = false);
        }
        seen.last = Key::default();
        seen.generation = seen.generation.wrapping_add(1).max(1);
        let mut out = Vec::with_capacity(seen.ran.len());
        for id in seen.ran.drain(..) {
            let Some(described) = &seen.described[id as usize] else { continue };
            if seen.reported[id as usize] {
                out.push(id.to_string());
            } else {
                seen.reported[id as usize] = true;
                out.push(format!("{id}\t{described}"));
            }
        }
        out
    })
}

/// Forgets the functions run since the last call, without reporting them.
#[php_function]
pub fn laravel_tia_reset() {
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        seen.last = Key::default();
        seen.generation = seen.generation.wrapping_add(1).max(1);
        seen.ran.clear();
    });
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    module.startup_function(startup).function(wrap_function!(laravel_tia_take)).function(wrap_function!(laravel_tia_reset))
}
