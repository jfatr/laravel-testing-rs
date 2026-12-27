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
//!
//! It also records the files the code reads or asks about and the folders it lists, under
//! LARAVEL_TIA_REPOSITORY: PHP opens them through its plain files wrapper, whose operations `startup`
//! replaces with ones that take note and go on. The functions that do not go through the wrapper, such
//! as glob(), are observed by name. The code `include` runs is not a read: its functions tell more.
//! Each read carries the functions of the application that made it: what one test read and a static
//! property kept, a later test of the process uses without reading it, but it runs those functions.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{CStr, c_char, c_int};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;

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
    /// The files read, the folders listed (with a slash at the end) and PROCESS, by the functions that did.
    /// False: the code only asked about the file (whether it exists, its size).
    reads: BTreeMap<String, (BTreeSet<u32>, bool)>,
}

/// Stands for every file: a process the test starts can read any, and nothing here sees it.
const PROCESS: &str = "*";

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
        reads: BTreeMap::new(),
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
    static ROOT: OnceLock<Option<(String, String)>> = OnceLock::new();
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

fn key(op_array: &ffi::zend_op_array) -> Key {
    (op_array.opcodes as usize, op_array.filename as usize, op_array.line_start, op_array.line_end)
}

/// The path without its `.`, `..` and repeated slashes, absolute; None when it is not one of the
/// repository, or is in the application's vendor/.
fn tracked(path: &str) -> Option<String> {
    static REPOSITORY: OnceLock<Option<String>> = OnceLock::new();
    let repository = REPOSITORY
        .get_or_init(|| {
            let path = std::env::var("LARAVEL_TIA_REPOSITORY").ok().filter(|path| !path.is_empty())?;
            Some(format!("{}/", path.trim_end_matches('/')))
        })
        .as_ref()?;
    let path = path.strip_prefix("file://").unwrap_or(path);
    let absolute = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{}/{path}", std::env::current_dir().ok()?.display())
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in absolute.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let path = format!("/{}", parts.join("/"));
    let vendor = root().as_ref().is_some_and(|(_, vendor)| path.starts_with(vendor));
    (!vendor && format!("{path}/").starts_with(repository)).then_some(path)
}

/// The functions of the application that are reading: the innermost one, with those of its file that
/// called it, directly or through a package.
unsafe fn readers(seen: &Seen) -> BTreeSet<u32> {
    let mut readers = BTreeSet::new();
    let mut file: *mut ffi::zend_string = std::ptr::null_mut();
    let mut frame = unsafe { ffi::ext_php_rs_executor_globals().as_ref() }
        .map_or(std::ptr::null_mut(), |globals| globals.current_execute_data);
    while let Some(ex) = unsafe { frame.as_ref() } {
        frame = ex.prev_execute_data;
        if ex.func.is_null() || u32::from(unsafe { (*ex.func).common.type_ }) != ffi::ZEND_USER_FUNCTION {
            continue;
        }
        let op_array = unsafe { &(*ex.func).op_array };
        if !unsafe { observed(op_array) } {
            continue;
        }
        if file.is_null() {
            file = op_array.filename;
        }
        if op_array.filename != file {
            break;
        }
        readers.extend(seen.ids.get(&key(op_array)));
    }
    readers
}

/// Whether a package reads for a purpose of its own, which says nothing of what the test depends on:
/// Composer looks for the file of a class before it includes it, and the reporters of exceptions copy
/// the lines around each call.
unsafe fn incidental() -> bool {
    const READERS: [&[u8]; 3] = [b"Composer\\Autoload\\", b"Sentry\\", b"Spatie\\Backtrace\\"];
    let mut frame = unsafe { ffi::ext_php_rs_executor_globals().as_ref() }
        .map_or(std::ptr::null_mut(), |globals| globals.current_execute_data);
    while let Some(ex) = unsafe { frame.as_ref() } {
        frame = ex.prev_execute_data;
        let Some(function) = (unsafe { ex.func.as_ref() }) else { continue };
        if u32::from(unsafe { function.common.type_ }) != ffi::ZEND_USER_FUNCTION {
            continue;
        }
        let name = unsafe { function.common.scope.as_ref() }.and_then(|class| unsafe { class.name.as_ref() });
        return name.is_some_and(|name| {
            let name = unsafe { std::slice::from_raw_parts(name.val.as_ptr().cast::<u8>(), name.len) };
            READERS.iter().any(|reader| name.starts_with(reader))
        });
    }
    false
}

fn note(path: String, read: bool) {
    if unsafe { incidental() } {
        return;
    }
    SEEN.with(|seen| {
        // PHP can open a file while it runs this extension's own code: that is no read of a test.
        let Ok(mut seen) = seen.try_borrow_mut() else { return };
        let readers = unsafe { readers(&seen) };
        let known = seen.reads.entry(path).or_default();
        known.0.extend(readers);
        known.1 |= read;
    });
}

fn note_file(path: &str) {
    if let Some(path) = tracked(path) {
        note(path, true);
    }
}

fn note_question(path: &str) {
    if let Some(path) = tracked(path) {
        note(path, false);
    }
}

fn note_folder(path: &str) {
    if let Some(path) = tracked(path) {
        note(format!("{path}/"), true);
    }
}

unsafe fn noted(path: *const c_char, note: fn(&str)) {
    if !path.is_null() {
        note(&unsafe { CStr::from_ptr(path) }.to_string_lossy());
    }
}

/// A file opened to read it, but for the PHP code that `include` runs.
unsafe fn opened(path: *const c_char, mode: *const c_char, options: c_int) {
    const FOR_INCLUDE: c_int = 0x80;
    let mode = if mode.is_null() { &[] } else { unsafe { CStr::from_ptr(mode) }.to_bytes() };
    let reads = mode.first() == Some(&b'r') || (mode.contains(&b'+') && !mode.starts_with(b"w") && !mode.starts_with(b"x"));
    let code = options & FOR_INCLUDE != 0 && !path.is_null() && unsafe { CStr::from_ptr(path) }.to_bytes().ends_with(b".php");
    if reads && !code {
        unsafe { noted(path, note_file) };
    }
}

/// The wrapper's operation that opens files, or folders, taking note of them. A debug build of PHP
/// passes five arguments more, so there is one for each of its two types.
trait Open: Copy {
    fn noting(self, folders: bool) -> Self;
}

macro_rules! open {
    ($($extra:ident: $type:ty),*) => {
        const _: () = {
            type Operation = unsafe extern "C" fn(
                *mut ffi::php_stream_wrapper, *const c_char, *const c_char, c_int,
                *mut *mut ffi::zend_string, *mut ffi::php_stream_context $(, $type)*
            ) -> *mut ffi::php_stream;
            static FILES: OnceLock<Operation> = OnceLock::new();
            static FOLDERS: OnceLock<Operation> = OnceLock::new();

            unsafe extern "C" fn file(
                wrapper: *mut ffi::php_stream_wrapper, path: *const c_char, mode: *const c_char, options: c_int,
                opened_path: *mut *mut ffi::zend_string, context: *mut ffi::php_stream_context $(, $extra: $type)*
            ) -> *mut ffi::php_stream {
                unsafe { opened(path, mode, options) };
                let Some(open) = FILES.get() else { return std::ptr::null_mut() };
                unsafe { open(wrapper, path, mode, options, opened_path, context $(, $extra)*) }
            }

            unsafe extern "C" fn folder(
                wrapper: *mut ffi::php_stream_wrapper, path: *const c_char, mode: *const c_char, options: c_int,
                opened_path: *mut *mut ffi::zend_string, context: *mut ffi::php_stream_context $(, $extra: $type)*
            ) -> *mut ffi::php_stream {
                unsafe { noted(path, note_folder) };
                let Some(open) = FOLDERS.get() else { return std::ptr::null_mut() };
                unsafe { open(wrapper, path, mode, options, opened_path, context $(, $extra)*) }
            }

            impl Open for Operation {
                fn noting(self, folders: bool) -> Self {
                    if folders {
                        FOLDERS.get_or_init(|| self);
                        folder
                    } else {
                        FILES.get_or_init(|| self);
                        file
                    }
                }
            }
        };
    };
}
open!();
open!(depth: c_int, file: *const c_char, line: u32, original_file: *const c_char, original_line: u32);

type Stat = unsafe extern "C" fn(
    *mut ffi::php_stream_wrapper,
    *const c_char,
    c_int,
    *mut ffi::php_stream_statbuf,
    *mut ffi::php_stream_context,
) -> c_int;
static STAT: OnceLock<Stat> = OnceLock::new();

unsafe extern "C" fn stat(
    wrapper: *mut ffi::php_stream_wrapper,
    path: *const c_char,
    flags: c_int,
    buffer: *mut ffi::php_stream_statbuf,
    context: *mut ffi::php_stream_context,
) -> c_int {
    unsafe { noted(path, note_question) };
    STAT.get().map_or(-1, |stat| unsafe { stat(wrapper, path, flags, buffer, context) })
}

unsafe extern "C" {
    /// PHP leaves it writable for the extensions that replace its operations.
    static mut php_plain_files_wrapper: ffi::php_stream_wrapper;
}

unsafe fn watch_files() {
    static OPERATIONS: OnceLock<usize> = OnceLock::new();
    OPERATIONS.get_or_init(|| {
        let wrapper = &raw mut php_plain_files_wrapper;
        let mut operations = unsafe { std::ptr::read((*wrapper).wops) };
        operations.stream_opener = operations.stream_opener.map(|open| open.noting(false));
        operations.dir_opener = operations.dir_opener.map(|open| open.noting(true));
        operations.url_stat = operations.url_stat.map(|original| {
            STAT.get_or_init(|| original);
            stat as Stat
        });
        let operations: &'static ffi::php_stream_wrapper_ops = Box::leak(Box::new(operations));
        unsafe { (*wrapper).wops = operations };
        std::ptr::from_ref(operations) as usize
    });
}

/// What PHP's own functions that do not open files through the wrapper do.
#[derive(Clone, Copy, PartialEq)]
enum Internal {
    File,
    Question,
    Glob,
    Process,
}

unsafe fn internal(function: &ffi::zend_function) -> Option<Internal> {
    let common = unsafe { &function.common };
    let name = unsafe { text(common.function_name) }?;
    match (unsafe { common.scope.as_ref() }, name.as_str()) {
        (None, "file_exists" | "is_readable" | "is_writable" | "is_writeable" | "is_executable" | "realpath") => Some(Internal::Question),
        (None, "php_strip_whitespace" | "highlight_file" | "show_source") => Some(Internal::File),
        (None, "glob") => Some(Internal::Glob),
        (None, "proc_open" | "popen" | "exec" | "shell_exec" | "system" | "passthru" | "pcntl_exec") => Some(Internal::Process),
        (Some(class), "open") if unsafe { text(class.name) }.as_deref() == Some("ZipArchive") => Some(Internal::File),
        _ => None,
    }
}

/// The first argument of a call, when it is a string; of a list, its first item, which is the program
/// of a command.
unsafe fn argument(ex: &ffi::zend_execute_data) -> Option<String> {
    let slots = size_of::<ffi::zend_execute_data>().div_ceil(size_of::<ffi::zval>());
    if unsafe { ex.This.u2.num_args } == 0 {
        return None;
    }
    let is = |value: &ffi::zval, kind: u32| u32::from(unsafe { value.u1.v.type_ }) == kind;
    let mut value = unsafe { &*std::ptr::from_ref(ex).cast::<ffi::zval>().add(slots) };
    if is(value, ffi::IS_ARRAY) {
        value = unsafe { ffi::zend_hash_index_find(value.value.arr, 0).as_ref() }?;
    }
    is(value, ffi::IS_STRING).then(|| unsafe { text(value.value.str_) }).flatten()
}

unsafe extern "C" fn begin_internal(execute_data: *mut ffi::zend_execute_data) {
    let Some(ex) = (unsafe { execute_data.as_ref() }) else { return };
    let Some(kind) = (unsafe { ex.func.as_ref() }).and_then(|function| unsafe { internal(function) }) else { return };
    let argument = unsafe { argument(ex) };
    match (kind, argument) {
        (Internal::File, Some(path)) => note_file(&path),
        (Internal::Question, Some(path)) => note_question(&path),
        // The folder before the first wildcard.
        (Internal::Glob, Some(pattern)) => {
            let fixed = &pattern[..pattern.find(['*', '?', '[', '{']).unwrap_or(pattern.len())];
            note_folder(fixed.rsplit_once('/').map_or(".", |(folder, _)| if folder.is_empty() { "/" } else { folder }));
        }
        // Symfony's console asks stty for the terminal's size.
        (Internal::Process, Some(command)) if command.trim_start().starts_with("stty") => {}
        (Internal::Process, _) => note(PROCESS.into(), true),
        _ => {}
    }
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
        let key = key(op_array);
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
    {
        if u32::from(unsafe { (*ex.func).common.type_ }) == ffi::ZEND_USER_FUNCTION {
            if unsafe { observed(&(*ex.func).op_array) } {
                handlers.begin = Some(begin);
            }
        } else if unsafe { internal(&*ex.func) }.is_some() {
            handlers.begin = Some(begin_internal);
        }
    }
    handlers
}

extern "C" fn startup(_ty: i32, _module: i32) -> i32 {
    unsafe {
        ffi::zend_observer_fcall_register(Some(init));
        watch_files();
    }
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

/// The files read since the last call, the folders listed, which end with a slash, and `*` when a
/// process was started: `path\tid,id`, with the ids of the functions that did. `?` goes before a file
/// that was only asked about, never opened. The next call starts from none.
#[php_function]
pub fn laravel_tia_reads() -> Vec<String> {
    let reads = SEEN.with(|seen| std::mem::take(&mut seen.borrow_mut().reads));
    reads
        .into_iter()
        .map(|(path, (functions, read))| {
            let functions: Vec<String> = functions.iter().map(u32::to_string).collect();
            format!("{}{path}\t{}", if read { "" } else { "?" }, functions.join(","))
        })
        .collect()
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
    module.startup_function(startup).function(wrap_function!(laravel_tia_take)).function(wrap_function!(laravel_tia_reads)).function(wrap_function!(laravel_tia_reset))
}
