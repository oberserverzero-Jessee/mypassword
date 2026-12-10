//! Read-only VeraCrypt mount identity checks. No password or arbitrary command is exposed.
use std::{ffi::c_void, io, os::windows::ffi::OsStrExt, path::{Path, PathBuf}};

const TC_MAX_PATH: usize = 260;
const VOLUME_ID_SIZE: usize = 32;
const GET_MOUNTED_VOLUMES: u32 = (0x22 << 16) | ((0x800 + 6) << 2);
const GET_VOLUME_PROPERTIES: u32 = (0x22 << 16) | ((0x800 + 7) << 2);

#[repr(C)]
struct MountList {
    drives: u32,
    volume: [[u16; TC_MAX_PATH]; 26],
    label: [[u16; 33]; 26],
    id: [[u16; VOLUME_ID_SIZE]; 26],
    disk_length: [u64; 26],
    ea: [i32; 26],
    volume_type: [i32; 26],
    reserved: [i32; 26],
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateFileW(path: *const u16, access: u32, share: u32, security: *const c_void,
        creation: u32, flags: u32, template: isize) -> isize;
    fn DeviceIoControl(handle: isize, code: u32, input: *mut c_void, input_size: u32,
        output: *mut c_void, output_size: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
    fn GetFinalPathNameByHandleW(handle: isize, output: *mut u16, size: u32, flags: u32) -> u32;
    fn CloseHandle(handle: isize) -> i32;
}

struct Handle(isize);
impl Drop for Handle { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
// Keep the driver loaded while a vault session or its pending unmount exists.
// VeraCrypt's mount instance counter resets when the last volume unloads the driver.
pub struct DriverPin { _handle: Handle }
pub fn pin_driver() -> io::Result<DriverPin> {
    let name = wide(std::ffi::OsStr::new(r"\\.\VeraCrypt"));
    let raw = unsafe { CreateFileW(name.as_ptr(), 0, 3, std::ptr::null(), 3, 0, 0) };
    if raw == -1 { return Err(io::Error::last_os_error()); }
    Ok(DriverPin { _handle: Handle(raw) })
}
fn wide(path: &std::ffi::OsStr) -> Vec<u16> { path.encode_wide().chain(Some(0)).collect() }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountedVolume { pub id: [u16; VOLUME_ID_SIZE], pub instance_id: u32, pub container: String }

fn driver_is_absent(error: &io::Error) -> bool { error.raw_os_error() == Some(2) }

pub fn mounted(letter: char) -> io::Result<Option<MountedVolume>> {
    let index = (letter.to_ascii_uppercase() as u8).wrapping_sub(b'A') as usize;
    if index >= 26 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid drive letter")); }
    let name = wide(std::ffi::OsStr::new(r"\\.\VeraCrypt"));
    let raw = unsafe { CreateFileW(name.as_ptr(), 0, 3, std::ptr::null(), 3, 0, 0) };
    if raw == -1 {
        let error = io::Error::last_os_error();
        // VeraCrypt removes its device when the final volume is dismounted.
        // Other driver errors remain indeterminate and must not mean success.
        if driver_is_absent(&error) { return Ok(None); }
        return Err(error);
    }
    let handle = Handle(raw);
    // VeraCrypt's public MOUNT_LIST_STRUCT is ~19 KiB and uses METHOD_BUFFERED.
    let mut list: Box<MountList> = Box::new(unsafe { std::mem::zeroed() });
    let mut returned = 0u32;
    let size = std::mem::size_of::<MountList>() as u32;
    let ok = unsafe { DeviceIoControl(handle.0, GET_MOUNTED_VOLUMES,
        (&mut *list as *mut MountList).cast(), size,
        (&mut *list as *mut MountList).cast(), size,
        &mut returned, std::ptr::null_mut()) };
    if ok == 0 { return Err(io::Error::last_os_error()); }
    if returned < size || list.drives >> 26 != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid VeraCrypt mount list"));
    }
    if list.drives & (1 << index) == 0 { return Ok(None); }
    let end = list.volume[index].iter().position(|&c| c == 0)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unterminated volume path"))?;
    let container = String::from_utf16(&list.volume[index][..end])
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid volume path"))?;
    if container.is_empty() || list.id[index].iter().all(|&c| c == 0) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "missing volume identity"));
    }
    // The driver's per-mount UniqueVolumeId changes when the same container is remounted.
    // A generous buffer avoids depending on the rest of VOLUME_PROPERTIES_STRUCT's layout.
    let mut properties = [0u32; 1024];
    properties[0] = index as u32;
    returned = 0;
    let ok = unsafe { DeviceIoControl(handle.0, GET_VOLUME_PROPERTIES,
        properties.as_mut_ptr().cast(), 4096,
        properties.as_mut_ptr().cast(), 4096,
        &mut returned, std::ptr::null_mut()) };
    if ok == 0 { return Err(io::Error::last_os_error()); }
    if returned < 8 { return Err(io::Error::new(io::ErrorKind::InvalidData, "missing mount instance identity")); }
    Ok(Some(MountedVolume { id: list.id[index], instance_id: properties[1], container }))
}

fn actual_nt_path(path: &Path) -> io::Result<String> {
    let path = wide(path.as_os_str());
    let raw = unsafe { CreateFileW(path.as_ptr(), 0x80, 7, std::ptr::null(), 3, 0x02000000, 0) };
    if raw == -1 { return Err(io::Error::last_os_error()); }
    let handle = Handle(raw);
    let mut output = vec![0u16; 32768];
    // VOLUME_NAME_NT resolves the handle to its actual device, not a DOS alias.
    let length = unsafe { GetFinalPathNameByHandleW(handle.0, output.as_mut_ptr(), output.len() as u32, 2) };
    if length == 0 || length as usize >= output.len() { return Err(io::Error::last_os_error()); }
    String::from_utf16(&output[..length as usize])
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid NT path"))
}

fn nt_path_on_mount(nt_path: &str, letter: char) -> bool {
    let device = format!(r"\Device\VeraCryptVolume{}", letter.to_ascii_uppercase());
    nt_path.eq_ignore_ascii_case(&device)
        || nt_path.get(..device.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(&device))
            && nt_path.as_bytes().get(device.len()) == Some(&b'\\')
}

pub fn directory_on_mount(path: &Path, letter: char) -> io::Result<bool> {
    Ok(nt_path_on_mount(&actual_nt_path(path)?, letter))
}

pub fn container_path(driver_name: &str) -> Option<PathBuf> {
    let path = driver_name.strip_prefix(r"\??\")
        .or_else(|| driver_name.strip_prefix(r"\\?\"))
        .unwrap_or(driver_name);
    let bytes = path.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return None;
    }
    Some(PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absent_driver_is_distinct_from_other_query_failures() {
        assert!(driver_is_absent(&io::Error::from_raw_os_error(2)));
        assert!(!driver_is_absent(&io::Error::from_raw_os_error(5)));
        assert!(!driver_is_absent(&io::Error::from_raw_os_error(32)));
    }
    #[test]
    fn parses_only_drive_based_container_names() {
        assert_eq!(std::mem::size_of::<MountList>(), 17_424);
        assert_eq!(GET_MOUNTED_VOLUMES, 0x222018);
        assert_eq!(GET_VOLUME_PROPERTIES, 0x22201c);
        assert_eq!(container_path(r"\??\D:\fictional\test.hc"), Some(PathBuf::from(r"D:\fictional\test.hc")));
        assert_eq!(container_path(r"\\?\D:\fictional\test.hc"), Some(PathBuf::from(r"D:\fictional\test.hc")));
        assert!(container_path(r"\Device\Harddisk1\Partition2").is_none());
    }
    #[test]
    fn matches_exact_volume_device_and_children_only() {
        assert!(nt_path_on_mount(r"\Device\VeraCryptVolumeV\mypassword", 'V'));
        assert!(nt_path_on_mount(r"\device\veracryptvolumev", 'V'));
        assert!(!nt_path_on_mount(r"\Device\VeraCryptVolumeT\mypassword", 'V'));
        assert!(!nt_path_on_mount(r"\Device\VeraCryptVolumeVextra\mypassword", 'V'));
        assert!(!nt_path_on_mount(r"\Device\HarddiskVolume1\mypassword", 'V'));
    }
}
