//! laravel_tia: the PHP files each test case runs, for the runner's Test Impact Analysis.
//!
//! The Zend Observer API calls `begin` on every call of a user function, method, closure or included
//! file. The first call of each file since the last `laravel_tia_take()` copies its name; the others
//! cost one comparison with the last file seen and one probe of a map. PHP frees the names of code it
//! compiled for a while (eval, generated files), so the map keeps copies, keyed by the name's address
//! and length: a name freed and another allocated at its address is a new key unless both lengths match.

use std::cell::RefCell;
use std::collections::HashMap;

use ext_php_rs::ffi;
use ext_php_rs::prelude::*;

struct Seen {
    last: usize,
    files: HashMap<(usize, usize), String>,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::new(Seen { last: 0, files: HashMap::with_capacity(4096) });
}

unsafe extern "C" fn begin(execute_data: *mut ffi::zend_execute_data) {
    let Some(ex) = (unsafe { execute_data.as_ref() }) else { return };
    if ex.func.is_null() {
        return;
    }
    let name = unsafe { (*ex.func).op_array.filename };
    if name.is_null() {
        return;
    }
    let address = name as usize;
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        if seen.last == address {
            return;
        }
        seen.last = address;
        let len = unsafe { (*name).len };
        seen.files.entry((address, len)).or_insert_with(|| {
            let bytes = unsafe { std::slice::from_raw_parts((*name).val.as_ptr().cast::<u8>(), len) };
            String::from_utf8_lossy(bytes).into_owned()
        });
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

/// The files run since the last call; the next call starts from none.
#[php_function]
pub fn laravel_tia_take() -> Vec<String> {
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        seen.last = 0;
        let mut files: Vec<String> = seen.files.drain().map(|(_, name)| name).collect();
        files.sort_unstable();
        files.dedup();
        files
    })
}

#[php_module]
pub fn module(module: ModuleBuilder) -> ModuleBuilder {
    module.startup_function(startup).function(wrap_function!(laravel_tia_take))
}
