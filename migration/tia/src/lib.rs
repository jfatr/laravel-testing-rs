//! laravel_tia: the PHP functions each test case runs, for the runner's Test Impact Analysis.
//!
//! The Zend Observer API calls `begin` on every call of a user function, method, closure or included
//! file. The first call of each function since the last `laravel_tia_take()` copies its file, lines and
//! name; the others cost one comparison with the last function seen and one probe of a map. PHP frees
//! code it compiled for a while (eval, generated files), so the map keeps copies, keyed by the function's
//! address with its file name's address and its lines: code compiled later at the same address is a new
//! key unless all of them match.
//!
//! A file's own code (what `include` runs) is reported with lines 0-0: a class file runs it once per
//! process, when it is autoloaded, so its lines say nothing about the test that happened to load it.

use std::cell::RefCell;
use std::collections::HashMap;

use ext_php_rs::ffi;
use ext_php_rs::prelude::*;

type Key = (usize, usize, u32, u32);

struct Seen {
    last: usize,
    functions: HashMap<Key, String>,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::new(Seen { last: 0, functions: HashMap::with_capacity(16384) });
}

unsafe fn text(name: *const ffi::zend_string) -> Option<String> {
    let name = unsafe { name.as_ref() }?;
    let bytes = unsafe { std::slice::from_raw_parts(name.val.as_ptr().cast::<u8>(), name.len) };
    Some(String::from_utf8_lossy(bytes).into_owned())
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
    let address = ex.func as usize;
    if address == 0 {
        return;
    }
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        if seen.last == address {
            return;
        }
        seen.last = address;
        let op_array = unsafe { &(*ex.func).op_array };
        let key = (address, op_array.filename as usize, op_array.line_start, op_array.line_end);
        if !seen.functions.contains_key(&key)
            && let Some(described) = unsafe { describe(op_array) }
        {
            seen.functions.insert(key, described);
        }
    });
}

unsafe extern "C" fn init(execute_data: *mut ffi::zend_execute_data) -> ffi::zend_observer_fcall_handlers {
    let mut handlers = ffi::zend_observer_fcall_handlers { begin: None, end: None };
    if let Some(ex) = unsafe { execute_data.as_ref() }
        && !ex.func.is_null()
        && u32::from(unsafe { (*ex.func).common.type_ }) == ffi::ZEND_USER_FUNCTION
    {
        handlers.begin = Some(begin);
    }
    handlers
}

extern "C" fn startup(_ty: i32, _module: i32) -> i32 {
    unsafe { ffi::zend_observer_fcall_register(Some(init)) };
    0
}

/// The functions run since the last call, as `file\tstart\tend\tname`; the next call starts from none.
#[php_function]
pub fn laravel_tia_take() -> Vec<String> {
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        seen.last = 0;
        let mut functions: Vec<String> = seen.functions.drain().map(|(_, function)| function).collect();
        functions.sort_unstable();
        functions.dedup();
        functions
    })
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    module.startup_function(startup).function(wrap_function!(laravel_tia_take))
}
