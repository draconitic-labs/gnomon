//! gnomon for a web page. The page writes a request into a buffer, calls [`call`], and reads
//! the answer back: three exported functions and no bindings generator.

mod app;
mod draw;

use app::App;
use std::cell::RefCell;

thread_local! {
    static APP: RefCell<App> = RefCell::new(App::default());
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Room for `len` bytes of request.
#[unsafe(no_mangle)]
pub extern "C" fn input(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|b| {
        b.clear();
        b.resize(len, 0);
        b.as_mut_ptr()
    })
}

/// Run request `op` on the bytes in the input buffer. Returns the length of the answer,
/// negative when the answer is an error message.
#[unsafe(no_mangle)]
pub extern "C" fn call(op: u32) -> i32 {
    let req = INPUT.with_borrow_mut(std::mem::take);
    let r = APP.with_borrow_mut(|a| a.call(op, &req));
    let (bytes, sign) = match r {
        Ok(b) => (b, 1),
        Err(e) => (e.into_bytes(), -1),
    };
    let n = bytes.len() as i32;
    OUTPUT.with_borrow_mut(|o| *o = bytes);
    if n == 0 && sign < 0 { -1 } else { n * sign }
}

/// Where the last answer starts.
#[unsafe(no_mangle)]
pub extern "C" fn output() -> *const u8 {
    OUTPUT.with_borrow(|o| o.as_ptr())
}
