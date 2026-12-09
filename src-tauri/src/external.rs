use std::{io, os::windows::ffi::OsStrExt};

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(hwnd: isize, verb: *const u16, file: *const u16,
        parameters: *const u16, directory: *const u16, show: i32) -> isize;
}

pub fn open_http_url(url: &str) -> io::Result<()> {
    let verb: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = std::ffi::OsStr::new(url).encode_wide().chain(Some(0)).collect();
    let result = unsafe { ShellExecuteW(0, verb.as_ptr(), target.as_ptr(),
        std::ptr::null(), std::ptr::null(), 1) };
    if result <= 32 { Err(io::Error::other("默认浏览器无法打开网址")) } else { Ok(()) }
}
