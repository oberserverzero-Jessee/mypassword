//! Only this module launches VeraCrypt. No password or arbitrary command is accepted.
use std::{ffi::c_void, io, os::windows::ffi::OsStrExt, path::Path};

#[derive(Debug)]
pub enum OperationError { Launch(io::Error), Wait(io::Error), Exit(u32) }
impl OperationError {
    pub fn native_code(&self) -> Option<i32> {
        match self { Self::Launch(error) | Self::Wait(error) => error.raw_os_error(), Self::Exit(_) => None }
    }
    pub fn exit_code(&self) -> Option<u32> {
        match self { Self::Exit(code) => Some(*code), _ => None }
    }
    pub fn is_launch(&self) -> bool { matches!(self, Self::Launch(_)) }
}

#[repr(C)]
struct ShellExecuteInfo {
    size: u32, mask: u32, hwnd: isize, verb: *const u16, file: *const u16,
    parameters: *const u16, directory: *const u16, show: i32, instance: isize,
    id_list: *mut c_void, class: *const u16, class_key: isize, hot_key: u32,
    icon: isize, process: isize,
}

#[link(name = "shell32")]
extern "system" { fn ShellExecuteExW(info: *mut ShellExecuteInfo) -> i32; }
#[link(name = "kernel32")]
extern "system" {
    fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(handle: isize, code: *mut u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

fn wide(value: &std::ffi::OsStr) -> Vec<u16> { value.encode_wide().chain(Some(0)).collect() }

fn run(exe: &Path, args: &str) -> Result<(), OperationError> {
    let verb = wide(std::ffi::OsStr::new("runas"));
    let file = wide(exe.as_os_str());
    let parameters = wide(std::ffi::OsStr::new(args));
    let mut info = ShellExecuteInfo {
        size: std::mem::size_of::<ShellExecuteInfo>() as u32, mask: 0x40,
        hwnd: 0, verb: verb.as_ptr(), file: file.as_ptr(), parameters: parameters.as_ptr(),
        directory: std::ptr::null(), show: 1, instance: 0, id_list: std::ptr::null_mut(),
        class: std::ptr::null(), class_key: 0, hot_key: 0, icon: 0, process: 0,
    };
    if unsafe { ShellExecuteExW(&mut info) } == 0 { return Err(OperationError::Launch(io::Error::last_os_error())); }
    if info.process == 0 { return Err(OperationError::Launch(io::Error::other("VeraCrypt did not return a process handle"))); }
    let waited = unsafe { WaitForSingleObject(info.process, u32::MAX) };
    let mut code = 0;
    let got_code = unsafe { GetExitCodeProcess(info.process, &mut code) };
    unsafe { CloseHandle(info.process); }
    if waited != 0 || got_code == 0 { return Err(OperationError::Wait(io::Error::last_os_error())); }
    if code != 0 { return Err(OperationError::Exit(code)); }
    Ok(())
}

pub fn mount(exe: &Path, container: &Path, letter: char) -> Result<(), OperationError> {
    // /q keeps VeraCrypt's native password prompt; no /p or /s is used.
    run(exe, &mount_args(container, letter))
}

pub fn unmount(exe: &Path, letter: char) -> Result<(), OperationError> {
    // A drive letter is mandatory: never unmount all volumes and never force unmount.
    run(exe, &unmount_args(letter))
}

fn mount_args(container: &Path, letter: char) -> String {
    format!("/q /v \"{}\" /l {} /a /c n /h n /secureDesktop y", container.display(), letter)
}
fn unmount_args(letter: char) -> String { format!("/q /u {}", letter) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mount_uses_native_password_prompt_without_cache_or_history() {
        let args = mount_args(Path::new(r"C:\synthetic\fictional.hc"), 'T');
        assert!(args.contains("/v \"C:\\synthetic\\fictional.hc\" /l T"));
        assert!(args.contains("/c n /h n /secureDesktop y"));
        assert!(!args.contains("/p "));
        assert!(!args.contains(" /s "));
    }
    #[test]
    fn unmount_targets_only_one_letter_and_is_not_forced() {
        assert_eq!(unmount_args('T'), "/q /u T");
    }
    #[test]
    fn operation_error_keeps_launch_wait_and_exit_outcomes_distinct() {
        let launch = OperationError::Launch(io::Error::from_raw_os_error(1223));
        assert!(launch.is_launch());
        assert_eq!(launch.native_code(), Some(1223));
        let wait = OperationError::Wait(io::Error::from_raw_os_error(5));
        assert!(!wait.is_launch());
        assert_eq!(wait.native_code(), Some(5));
        let exit = OperationError::Exit(7);
        assert_eq!(exit.exit_code(), Some(7));
        assert_eq!(exit.native_code(), None);
    }
}
