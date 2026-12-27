//! `SecTrustEvaluateWithError` for macOS 10.13.
//!
//! The TLS stack checks server certificates with this function, which only
//! exists since 10.14; on 10.13 the first HTTPS request would abort the app.
//! Defining the symbol here makes the linker use this version. It forwards to
//! the system function and falls back to its predecessor where it is missing.
//! Lives in the binary crate so that the object file is always linked.

use std::ffi::{c_char, c_int, c_long, c_void};

type Evaluate = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> bool;

const RTLD_LAZY: c_int = 1;
const SECURITY: *const c_char = c"/System/Library/Frameworks/Security.framework/Security".as_ptr();

const ERR_SEC_NOT_TRUSTED: c_long = -67843;
const RESULT_PROCEED: u32 = 1;
const RESULT_UNSPECIFIED: u32 = 4;

extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFErrorDomainOSStatus: *const c_void;
    fn CFErrorCreate(
        allocator: *const c_void,
        domain: *const c_void,
        code: c_long,
        user_info: *const c_void,
    ) -> *mut c_void;
}

#[link(name = "Security", kind = "framework")]
extern "C" {
    fn SecTrustEvaluate(trust: *mut c_void, result: *mut u32) -> i32;
}

/// # Safety
/// Same contract as the system function: `trust` is a valid `SecTrustRef`,
/// `error` is null or writable, and the caller releases the returned error.
#[no_mangle]
pub unsafe extern "C" fn SecTrustEvaluateWithError(
    trust: *mut c_void,
    error: *mut *mut c_void,
) -> bool {
    let security = dlopen(SECURITY, RTLD_LAZY);
    if !security.is_null() {
        let system = dlsym(security, c"SecTrustEvaluateWithError".as_ptr());
        if !system.is_null() {
            return std::mem::transmute::<*mut c_void, Evaluate>(system)(trust, error);
        }
    }
    let mut result = 0;
    let status = SecTrustEvaluate(trust, &mut result);
    if status == 0 && matches!(result, RESULT_PROCEED | RESULT_UNSPECIFIED) {
        return true;
    }
    if !error.is_null() {
        let code = if status == 0 {
            ERR_SEC_NOT_TRUSTED
        } else {
            status.into()
        };
        *error = CFErrorCreate(
            std::ptr::null(),
            kCFErrorDomainOSStatus,
            code,
            std::ptr::null(),
        );
    }
    false
}
