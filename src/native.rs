use std::ffi::CString;
use std::mem::transmute;
use std::os::raw::c_void;

pub static mut LIB_HANDLE: *mut c_void = std::ptr::null_mut();
pub static mut FUNC: *mut c_void = std::ptr::null_mut();

pub fn load_native_join_so() -> bool {
    unsafe {
        if LIB_HANDLE.is_null() {
            let dir = std::env::current_dir().unwrap();
            let path = dir.join("work").join("libnative_join.so");
            let cpath = CString::new(path.to_string_lossy().to_string()).unwrap();
            LIB_HANDLE = libc::dlopen(cpath.as_ptr(), 1 /* RTLD_LAZY */);
            if LIB_HANDLE.is_null() {
                return false;
            }
            let sym = CString::new("oracle_join_int").unwrap();
            FUNC = libc::dlsym(LIB_HANDLE, sym.as_ptr());
            if FUNC.is_null() {
                libc::dlclose(LIB_HANDLE);
                LIB_HANDLE = std::ptr::null_mut();
                return false;
            }
        }
        true
    }
}

#[no_mangle]
pub extern "C" fn native_join_wrapper(
    npt_rows: i32,
    npt_cols: i32,
    pt_rows: *mut i32,
    njt_rows: i32,
    njt_cols: i32,
    jt_rows: *mut i32,
    lhs_col: i32,
    rhs_col: i32,
    out: *mut i32,
    out_ncols: i32,
) -> i32 {
    unsafe {
        let f = transmute::<*mut c_void, unsafe extern "C" fn(i32, i32, *mut i32, i32, i32, *mut i32, i32, i32, *mut i32, i32) -> i32>(FUNC);
        f(npt_rows, npt_cols, pt_rows, njt_rows, njt_cols, jt_rows, lhs_col, rhs_col, out, out_ncols)
    }
}
