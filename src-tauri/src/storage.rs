use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use uuid::Uuid;

const MARKER_NAME: &str = ".mypassword-root.json";
const MAX_RECORD: u64 = 2_000_000;
const MAX_LAYOUT: u64 = 1_000_000;
const MAX_CSV: u64 = 20_000_000;

#[derive(Serialize, Debug)]
pub struct AppError {
    name: &'static str,
    message: String,
    code: &'static str,
    stage: Option<&'static str>,
    native_code: Option<i32>,
    process_exit_code: Option<u32>,
    retryable: bool,
    cleanup_code: Option<&'static str>,
}

impl AppError {
    fn new(name: &'static str, code: &'static str, message: &str, retryable: bool) -> Self {
        Self { name, code, message: message.into(), stage: None, native_code: None, process_exit_code: None, retryable, cleanup_code: None }
    }
    fn staged(mut self, stage: &'static str, code: &'static str) -> Self {
        self.stage = Some(stage);
        self.code = code;
        self
    }
    fn at_stage(mut self, stage: &'static str) -> Self { self.stage = Some(stage); self }
    fn with_message(mut self, message: &str) -> Self { self.message = message.into(); self }
    fn diagnostic(stage: &'static str, code: &'static str, message: &str, retryable: bool) -> Self {
        Self::new("VaultError", code, message, retryable).staged(stage, code)
    }
    fn invalid(message: &str) -> Self {
        Self::new("InvalidPathError", "INVALID_PATH", message, false)
    }
    fn conflict(message: &str) -> Self {
        Self::new("ConflictError", "CONFLICT", message, true)
    }
    fn exists(message: &str) -> Self {
        Self::new("AlreadyExistsError", "ALREADY_EXISTS", message, false)
    }
    fn io(error: io::Error) -> Self {
        let (code, message) = match error.kind() {
            io::ErrorKind::NotFound => ("FILE_NOT_FOUND", "找不到指定文件或目录。"),
            io::ErrorKind::PermissionDenied => ("ACCESS_DENIED", "无权访问指定文件或目录。"),
            _ => ("IO_FAILED", "文件操作失败。"),
        };
        let mut result = Self::new("StorageError", code, message, true);
        result.native_code = error.raw_os_error();
        result
    }
    fn write_io(error: io::Error) -> Self {
        Self::io(error).staged("FILE_WRITE", "WRITE_FAILED")
    }
    fn missing_at(self, stage: &'static str, code: &'static str, message: &str) -> Self {
        if self.code == "FILE_NOT_FOUND" { self.staged(stage, code).with_message(message) }
        else { self.at_stage(stage) }
    }
}

fn emit_stage(app: &tauri::AppHandle, stage: &'static str) {
    let _ = app.emit("mypassword-open-stage", stage);
}

type Result<T> = std::result::Result<T, AppError>;

#[derive(Clone)]
struct VaultSession {
    root: PathBuf,
    marker_id: String,
    letter: char,
    mount_id: [u16; 32],
    mount_instance: u32,
    token: String,
    owned: Option<OwnedMount>,
    _driver_pin: Option<Arc<crate::mounts::DriverPin>>,
}

#[derive(Clone)]
struct OwnedMount { exe: PathBuf, letter: char, mount_id: [u16; 32], mount_instance: u32, container_id: (u32, u64), _driver_pin: Option<Arc<crate::mounts::DriverPin>> }

enum PendingUnmount { Verified(OwnedMount) }

#[derive(Default)]
pub struct VaultState(Mutex<Option<VaultSession>>, AtomicBool, Mutex<Option<PendingUnmount>>);

pub fn session_active(state: &VaultState) -> bool {
    state.1.load(Ordering::SeqCst)
        || state.0.lock().map(|guard| guard.is_some()).unwrap_or(true)
        || state.2.lock().map(|guard| guard.is_some()).unwrap_or(true)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    schema_version: u8,
    mode: String,
    veracrypt_path: String,
    container_path: String,
    mount_letter: String,
    vault_directory: String,
}

#[derive(Serialize)]
pub struct OpenedVault { session: String, path: String }

fn portable_settings_path(exe: &Path) -> Result<PathBuf> {
    let exe = fs::canonicalize(exe).map_err(|_| AppError::invalid("无法定位程序所在目录。"))?;
    let root = exe.parent().ok_or_else(|| AppError::invalid("程序所在目录无效。"))?;
    Ok(root.join("config").join("config.json"))
}

fn settings_path() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|_| AppError::invalid("无法定位程序所在目录。"))?;
    let path = portable_settings_path(&exe)?;
    if let Some(parent) = path.parent() { plain_exists(parent)?; }
    Ok(path)
}

fn executable_root() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|_| AppError::invalid("无法定位程序所在目录。"))?;
    let exe = fs::canonicalize(exe).map_err(AppError::io)?;
    Ok(exe.parent().ok_or_else(|| AppError::invalid("程序所在目录无效。"))?.to_path_buf())
}

fn validate_config_path(value: &str) -> Result<()> {
    let path = Path::new(value);
    if value.is_empty() || value.trim() != value || value.contains('\0') {
        return Err(AppError::invalid("程序或容器路径无效。"));
    }
    if path.is_absolute() { return Ok(()); }
    if value.split(|ch| ch == '/' || ch == '\\').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(AppError::invalid("相对路径不得越界或包含歧义段。"));
    }
    if !path.components().all(|part| match part {
        Component::Normal(name) => {
            let text = name.to_string_lossy();
            !text.contains(':') && !text.ends_with(' ') && !text.ends_with('.') && !text.is_empty()
        },
        _ => false,
    }) { return Err(AppError::invalid("相对路径不得越界或包含盘符。")); }
    Ok(())
}

fn resolve_config_path_at(root: &Path, value: &str) -> Result<PathBuf> {
    validate_config_path(value)?;
    let path = Path::new(value);
    if path.is_absolute() { return Ok(path.to_path_buf()); }
    let root = fs::canonicalize(root).map_err(AppError::io)?;
    let mut resolved = root.clone();
    for part in path.components() {
        resolved.push(part);
        plain_metadata(&resolved)?;
    }
    let canonical = fs::canonicalize(&resolved).map_err(AppError::io)?;
    if !canonical.starts_with(&root) { return Err(AppError::invalid("相对路径超出程序目录。")); }
    Ok(canonical)
}

fn resolve_config_path(value: &str) -> Result<PathBuf> {
    resolve_config_path_at(&executable_root()?, value)
}

fn portable_config_path_at(root: &Path, value: &str) -> Result<String> {
    validate_config_path(value)?;
    let input = Path::new(value);
    if !input.is_absolute() {
        resolve_config_path_at(root, value)?;
        return Ok(value.replace('\\', "/"));
    }
    let root = fs::canonicalize(root).map_err(AppError::io)?;
    let canonical = fs::canonicalize(input).map_err(AppError::io)?;
    let display_root = root.to_string_lossy();
    let display_input = input.to_string_lossy();
    let lexical_root = Path::new(display_root.trim_start_matches(r"\\?\"));
    let lexical_input = Path::new(display_input.trim_start_matches(r"\\?\"));
    if let Ok(relative) = lexical_input.strip_prefix(lexical_root) {
        resolve_config_path_at(&root, &relative.to_string_lossy())?;
    }
    if let Ok(relative) = canonical.strip_prefix(&root) {
        let relative = relative.to_string_lossy();
        resolve_config_path_at(&root, &relative)?;
        return Ok(relative.replace('\\', "/"));
    }
    Ok(value.to_string())
}

fn legacy_settings_path(app: &tauri::AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_config_dir().map_err(|_| AppError::invalid("无法定位旧配置目录。"))?.join("config.json"))
}

fn plain_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => { plain_metadata(path)?; Ok(true) }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(AppError::io(error)),
    }
}

fn pending_settings() -> Settings {
    Settings { schema_version: 1, mode: String::new(), veracrypt_path: String::new(),
        container_path: String::new(), mount_letter: String::new(), vault_directory: String::new() }
}

fn parse_settings(source: &str, allow_pending: bool) -> Result<Settings> {
    let value: Settings = serde_json::from_str(source)
        .map_err(|_| AppError::invalid("应用配置格式无效；原文件已保留。"))?;
    if allow_pending && value.schema_version == 1 && value.mode.is_empty()
        && value.veracrypt_path.is_empty() && value.container_path.is_empty()
        && value.mount_letter.is_empty() && value.vault_directory.is_empty() {
        return Ok(value);
    }
    validate_settings(&value)?;
    Ok(value)
}

fn validate_settings(value: &Settings) -> Result<()> {
    if value.schema_version != 1 || !matches!(value.mode.as_str(), "manual" | "managed") {
        return Err(AppError::invalid("工作模式配置无效。"));
    }
    if value.mode == "managed" {
        parse_mount_letter(&value.mount_letter)?;
        validate_config_path(&value.veracrypt_path)?;
        validate_config_path(&value.container_path)?;
        if !is_veracrypt_program(Path::new(&value.veracrypt_path)) {
            return Err(AppError::invalid("请选择有效的 VeraCrypt 程序。"));
        }
        let relative = Path::new(&value.vault_directory);
        if relative.is_absolute() || value.vault_directory.trim().is_empty()
            || !relative.components().all(|part| matches!(part, Component::Normal(_))) {
            return Err(AppError::invalid("卷内密码库目录必须是相对路径。"));
        }
    }
    Ok(())
}

fn validate_managed_files(value: &Settings) -> Result<()> {
    if value.mode == "managed" {
        let exe_path = resolve_config_path(&value.veracrypt_path)?;
        let container_path = resolve_config_path(&value.container_path)?;
        let exe = plain_metadata(&exe_path)
            .map_err(|error| error.missing_at("VC_LAUNCH", "VERACRYPT_NOT_FOUND", "找不到 VeraCrypt 程序。"))?;
        if !exe.is_file() { return Err(AppError::diagnostic("VC_LAUNCH", "VERACRYPT_NOT_FOUND", "找不到 VeraCrypt 程序。", true)); }
        let container = plain_metadata(&container_path)
            .map_err(|error| error.missing_at("VC_LAUNCH", "CONTAINER_NOT_FOUND", "找不到加密容器。"))?;
        if !container.is_file() { return Err(AppError::diagnostic("VC_LAUNCH", "CONTAINER_NOT_FOUND", "找不到加密容器。", true)); }
    }
    Ok(())
}

fn settings_mount_conflict(value: &Settings) -> Result<()> {
    if value.mode != "managed" { return Ok(()); }
    let target = parse_mount_letter(&value.mount_letter)?;
    let resolved = resolve_config_path(&value.container_path)?;
    let expected = resolved.to_string_lossy();
    let expected = expected.trim_start_matches(r"\\?\");
    for letter in 'D'..='Z' {
        let mounted = crate::mounts::mounted(letter).map_err(|error| AppError::io(error)
            .staged("SETTINGS", "MOUNT_QUERY_FAILED"))?;
        if let Some(mounted) = mounted {
            let same = crate::mounts::container_path(&mounted.container)
                .is_some_and(|path| path.to_string_lossy().trim_start_matches(r"\\?\")
                    .eq_ignore_ascii_case(expected));
            if same {
                return Err(AppError::diagnostic("SETTINGS", "CONTAINER_ALREADY_MOUNTED",
                    "该卷已挂载，请先卸载后重试，或切换为 Manual 模式。", true));
            }
            if letter == target {
                return Err(AppError::diagnostic("SETTINGS", "DRIVE_OCCUPIED",
                    "目标盘符已被其他卷占用；请改用空闲盘符。", true));
            }
        }
    }
    let drive = PathBuf::from(format!("{target}:\\"));
    if drive.exists() || volume_device(&drive).is_ok() {
        return Err(AppError::diagnostic("SETTINGS", "DRIVE_OCCUPIED",
            "目标盘符已被占用；请改用空闲盘符。", true));
    }
    Ok(())
}

fn load_settings() -> Result<Option<Settings>> {
    let path = settings_path()?;
    if !plain_exists(&path)? { return Ok(None); }
    let source = read_limited(&path, 4096)?;
    Ok(Some(parse_settings(&source, true)?))
}

#[tauri::command]
pub fn settings_get() -> Result<Option<Settings>> { load_settings() }

#[tauri::command]
pub fn settings_bootstrap_status(app: tauri::AppHandle) -> Result<&'static str> {
    let path = settings_path()?;
    if plain_exists(&path)? { return Ok("portable"); }
    if plain_exists(&legacy_settings_path(&app)?)? { Ok("legacy") } else { Ok("new") }
}

#[tauri::command]
pub fn settings_initialize(app: tauri::AppHandle, state: State<'_, VaultState>, migrate: bool) -> Result<Settings> {
    if state.1.swap(true, Ordering::SeqCst) {
        return Err(AppError::conflict("另一项授权或设置操作正在进行。"));
    }
    let _opening = OpeningGuard(&state.1);
    if state.0.lock().map_err(|_| AppError::conflict("会话状态不可用。"))?.is_some()
        || state.2.lock().map_err(|_| AppError::conflict("卸载状态不可用。"))?.is_some() {
        return Err(AppError::conflict("请先锁定密码库并完成卸载。"));
    }
    let path = settings_path()?;
    let legacy = if migrate { Some(legacy_settings_path(&app)?) } else { None };
    initialize_settings_at(&path, legacy.as_deref())
}

fn initialize_settings_at(path: &Path, legacy: Option<&Path>) -> Result<Settings> {
    if plain_exists(&path)? { return Err(AppError::exists("Portable 配置已经存在，不会覆盖。")); }
    let (source, settings) = if let Some(legacy) = legacy {
        if let Some(parent) = legacy.parent() { plain_metadata(parent)?; }
        let source = read_limited(legacy, 4096)?;
        let settings = parse_settings(&source, false)?;
        (source, settings)
    } else {
        let settings = pending_settings();
        let source = serde_json::to_string_pretty(&settings)
            .map_err(|_| AppError::invalid("配置序列化失败。"))? + "\n";
        (source, settings)
    };
    let parent = path.parent().ok_or_else(|| AppError::invalid("配置路径无效。"))?;
    fs::create_dir_all(parent).map_err(AppError::io)?;
    plain_metadata(parent)?;
    write_atomic(&path, &source, false, 4096)?;
    let reloaded = read_limited(&path, 4096)?;
    parse_settings(&reloaded, true)?;
    Ok(settings)
}

#[tauri::command]
pub fn settings_save(state: State<'_, VaultState>, mut settings: Settings) -> Result<()> {
    if state.1.swap(true, Ordering::SeqCst) {
        return Err(AppError::conflict("另一项授权或设置操作正在进行。"));
    }
    let _opening = OpeningGuard(&state.1);
    let active = state.0.lock().map_err(|_| AppError::conflict("会话状态不可用。"))?.is_some();
    let pending = state.2.lock().map_err(|_| AppError::conflict("卸载状态不可用。"))?.is_some();
    if active || pending { return Err(AppError::conflict("请先锁定密码库并完成卸载。")); }
    validate_settings(&settings)?;
    if settings.mode == "managed" {
        let root = executable_root()?;
        settings.veracrypt_path = portable_config_path_at(&root, &settings.veracrypt_path)?;
        settings.container_path = portable_config_path_at(&root, &settings.container_path)?;
    }
    settings_mount_conflict(&settings)?;
    validate_managed_files(&settings)?;
    let path = settings_path()?;
    let parent = path.parent().ok_or_else(|| AppError::invalid("配置路径无效。"))?;
    fs::create_dir_all(parent).map_err(AppError::io)?;
    plain_metadata(parent)?;
    let source = serde_json::to_string_pretty(&settings)
        .map_err(|_| AppError::invalid("配置序列化失败。"))? + "\n";
    write_atomic(&path, &source, plain_exists(&path)?, 4096)?;
    Ok(())
}

#[tauri::command]
pub async fn settings_pick_program(app: tauri::AppHandle, state: State<'_, VaultState>) -> Result<Option<String>> {
    if session_active(&state) { return Err(AppError::conflict("请先锁定密码库。")); }
    let selected = app.dialog().file().set_title("选择 VeraCrypt 程序").blocking_pick_file();
    let Some(selected) = selected else { return Ok(None); };
    let path = selected.into_path().map_err(|_| AppError::invalid("程序路径无效。"))?;
    if !is_veracrypt_program(&path) || !plain_metadata(&path)?.is_file() {
        return Err(AppError::invalid("请选择 VeraCrypt.exe 或 VeraCrypt-x64.exe。"));
    }
    Ok(Some(fs::canonicalize(path).map_err(AppError::io)?.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn settings_pick_container(app: tauri::AppHandle, state: State<'_, VaultState>) -> Result<Option<String>> {
    if session_active(&state) { return Err(AppError::conflict("请先锁定密码库。")); }
    let selected = app.dialog().file().set_title("选择 VeraCrypt 加密容器").blocking_pick_file();
    let Some(selected) = selected else { return Ok(None); };
    let path = selected.into_path().map_err(|_| AppError::invalid("容器路径无效。"))?;
    if !plain_metadata(&path)?.is_file() { return Err(AppError::invalid("请选择普通容器文件。")); }
    Ok(Some(fs::canonicalize(path).map_err(AppError::io)?.to_string_lossy().into_owned()))
}

fn parse_mount_letter(value: &str) -> Result<char> {
    let mut chars = value.chars();
    let letter = chars.next().ok_or_else(|| AppError::invalid("请选择单个挂载盘符。"))?.to_ascii_uppercase();
    if chars.next().is_some() || !letter.is_ascii_alphabetic() || matches!(letter, 'A' | 'B' | 'C') {
        return Err(AppError::invalid("挂载盘符无效。"));
    }
    Ok(letter)
}

fn is_veracrypt_program(path: &Path) -> bool {
    matches!(path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
        "veracrypt.exe" | "veracrypt-x64.exe")
}

struct OpeningGuard<'a>(&'a AtomicBool);
impl Drop for OpeningGuard<'_> {
    fn drop(&mut self) { self.0.store(false, Ordering::SeqCst); }
}

#[derive(Serialize, Deserialize)]
struct Marker {
    schema_version: u8,
    product: String,
    id: String,
}

#[derive(Serialize)]
struct ScanEntry {
    path: Vec<String>,
    source: String,
}

#[derive(Serialize)]
pub struct ScanResult {
    entries: Vec<ScanEntry>,
    categories: Vec<String>,
    warnings: Vec<String>,
}

fn plain_metadata(path: &Path) -> Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path).map_err(AppError::io)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(AppError::invalid(
                "不允许符号链接或 Windows reparse point。",
            ));
        }
        if metadata.is_file() && number_of_links(path)? > 1 {
            return Err(AppError::invalid("不允许指向其他位置的硬链接文件。"));
        }
    }
    #[cfg(not(windows))]
    if metadata.file_type().is_symlink() {
        return Err(AppError::invalid("不允许符号链接。"));
    }
    Ok(metadata)
}

#[cfg(windows)]
#[repr(C)]
struct ByHandleFileInformation {
    attributes: u32,
    created: [u32; 2],
    accessed: [u32; 2],
    written: [u32; 2],
    volume_serial: u32,
    size_high: u32,
    size_low: u32,
    links: u32,
    index_high: u32,
    index_low: u32,
}

#[cfg(windows)]
fn number_of_links(path: &Path) -> Result<u32> {
    use std::os::windows::io::AsRawHandle;
    let file = File::open(path).map_err(AppError::io)?;
    let mut info: ByHandleFileInformation = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    if ok == 0 {
        return Err(AppError::io(io::Error::last_os_error()));
    }
    Ok(info.links)
}

#[cfg(windows)]
fn file_identity(path: &Path) -> Result<(u32, u64)> {
    use std::os::windows::{ffi::OsStrExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // VeraCrypt holds a mounted container exclusively. Metadata requires no read access.
    let raw = unsafe { CreateFileW(wide.as_ptr(), 0, 0x1 | 0x2 | 0x4,
        std::ptr::null(), 3, 0, 0) };
    if raw == -1 { return Err(AppError::io(io::Error::last_os_error())); }
    let file = unsafe { OwnedHandle::from_raw_handle(raw as *mut std::ffi::c_void) };
    let mut info: ByHandleFileInformation = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(AppError::io(io::Error::last_os_error()));
    }
    Ok((info.volume_serial, ((info.index_high as u64) << 32) | info.index_low as u64))
}

#[cfg(windows)]
fn volume_device(root: &Path) -> Result<String> {
    use std::os::windows::ffi::OsStrExt;
    let letter = match root.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(value) | Prefix::VerbatimDisk(value) => value as char,
            _ => return Err(AppError::invalid("请选择带盘符的 VeraCrypt 挂载卷。")),
        },
        _ => return Err(AppError::invalid("请选择带盘符的 VeraCrypt 挂载卷。")),
    };
    let drive = format!("{}:", letter.to_ascii_uppercase());
    let wide: Vec<u16> = std::ffi::OsStr::new(&drive)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut output = vec![0u16; 4096];
    let count = unsafe { QueryDosDeviceW(wide.as_ptr(), output.as_mut_ptr(), output.len() as u32) };
    if count == 0 {
        return Err(AppError::io(io::Error::last_os_error()));
    }
    let end = output
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(count as usize);
    Ok(String::from_utf16_lossy(&output[..end]))
}

#[cfg(not(windows))]
fn volume_device(_: &Path) -> Result<String> {
    Err(AppError::invalid(
        "此桌面版仅支持 Windows VeraCrypt 挂载卷。",
    ))
}

fn mount_letter(path: &Path) -> Result<char> {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(value) | Prefix::VerbatimDisk(value) => Ok((value as char).to_ascii_uppercase()),
            _ => Err(AppError::invalid("请选择带盘符的 VeraCrypt 挂载卷。")),
        },
        _ => Err(AppError::invalid("请选择带盘符的 VeraCrypt 挂载卷。")),
    }
}

#[cfg(windows)]
fn verified_mount(root: &Path) -> Result<(char, crate::mounts::MountedVolume)> {
    let letter = mount_letter(root)?;
    let mount = crate::mounts::mounted(letter).map_err(AppError::io)?
        .ok_or_else(|| AppError::invalid("所选目录不在已挂载的 VeraCrypt 卷中。"))?;
    if !crate::mounts::directory_on_mount(root, letter).map_err(AppError::io)? {
        return Err(AppError::invalid("所选目录与 VeraCrypt 挂载卷不一致。"));
    }
    Ok((letter, mount))
}

#[cfg(not(windows))]
fn verified_mount(_: &Path) -> Result<(char, ())> {
    Err(AppError::invalid("此桌面版仅支持 Windows VeraCrypt 挂载卷。"))
}

fn read_marker(root: &Path) -> Result<Option<Marker>> {
    let path = root.join(MARKER_NAME);
    if !path.exists() {
        return Ok(None);
    }
    let metadata = plain_metadata(&path)?;
    if !metadata.is_file() || metadata.len() > 1024 {
        return Err(AppError::invalid("密码库根目录标识无效。"));
    }
    let text = fs::read_to_string(path).map_err(AppError::io)?;
    let marker: Marker =
        serde_json::from_str(&text).map_err(|_| AppError::invalid("密码库根目录标识无效。"))?;
    if marker.schema_version != 1
        || marker.product != "Mypassword."
        || Uuid::parse_str(&marker.id).is_err()
    {
        return Err(AppError::invalid("密码库根目录标识无效。"));
    }
    Ok(Some(marker))
}

fn validate_marker(root: &Path, expected_id: &str) -> Result<()> {
    let marker = read_marker(root)?.ok_or_else(|| AppError::invalid("密码库根目录标识已消失。"))?;
    if marker.id != expected_id {
        return Err(AppError::invalid("密码库根目录标识已改变。"));
    }
    Ok(())
}

fn validate_root(session: &VaultSession) -> Result<()> {
    if session._driver_pin.is_none() { return Err(AppError::invalid("VeraCrypt 驱动会话已失效。")); }
    if !plain_metadata(&session.root)?.is_dir() {
        return Err(AppError::invalid("密码库根目录已不可用。"));
    }
    let current = fs::canonicalize(&session.root).map_err(AppError::io)?;
    if current != session.root {
        return Err(AppError::invalid("密码库根目录已改变。"));
    }
    let (letter, mount) = verified_mount(&session.root)?;
    if letter != session.letter || mount.id != session.mount_id || mount.instance_id != session.mount_instance {
        return Err(AppError::invalid("挂载卷已改变，请重新选择密码库。"));
    }
    validate_marker(&session.root, &session.marker_id)?;
    Ok(())
}

fn with_session<T>(
    state: &State<'_, VaultState>,
    token: &str,
    operation: impl FnOnce(&VaultSession) -> Result<T>,
) -> Result<T> {
    let guard = state
        .0
        .lock()
        .map_err(|_| AppError::conflict("密码库正忙，请重试。"))?;
    let session = guard
        .as_ref()
        .ok_or_else(|| AppError::invalid("请先重新选择密码库目录。"))?;
    if session.token != token {
        return Err(AppError::invalid("目录授权已失效，请重新选择。"));
    }
    validate_root(session)?;
    operation(session)
}

fn valid_segment(part: &str) -> bool {
    if part.is_empty()
        || part == "."
        || part == ".."
        || part.starts_with('.')
        || part.ends_with(' ')
        || part.ends_with('.')
        || part
            .chars()
            .any(|ch| ch.is_control() || "\\/:*?\"<>|".contains(ch))
    {
        return false;
    }
    let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn valid_record_path(parts: &[String]) -> Result<()> {
    if parts.is_empty()
        || parts.iter().any(|part| !valid_segment(part))
        || !parts.last().unwrap().to_ascii_lowercase().ends_with(".md")
        || parts[..parts.len() - 1]
            .iter()
            .any(|part| matches!(part.as_str(), "Attachments" | "Exports" | ".Trash"))
    {
        return Err(AppError::invalid("记录路径无效。"));
    }
    Ok(())
}

fn directory_for(session: &VaultSession, parts: &[String], create: bool) -> Result<PathBuf> {
    let mut path = session.root.clone();
    for part in parts {
        if !valid_segment(part) || matches!(part.as_str(), "Attachments" | "Exports" | ".Trash") {
            return Err(AppError::invalid("分类目录无效。"));
        }
        path.push(part);
        if path.exists() {
            if !plain_metadata(&path)?.is_dir() {
                return Err(AppError::invalid("分类路径不是目录。"));
            }
        } else if create {
            fs::create_dir(&path).map_err(AppError::io)?;
        } else {
            return Err(AppError::invalid("分类目录不存在。"));
        }
        let canonical = fs::canonicalize(&path).map_err(AppError::io)?;
        if !canonical.starts_with(&session.root) {
            return Err(AppError::invalid("路径超出密码库根目录。"));
        }
    }
    Ok(path)
}

fn record_path(session: &VaultSession, parts: &[String], create_parent: bool) -> Result<PathBuf> {
    valid_record_path(parts)?;
    let mut path = directory_for(session, &parts[..parts.len() - 1], create_parent)?;
    path.push(parts.last().unwrap());
    if path.exists() {
        if !plain_metadata(&path)?.is_file() {
            return Err(AppError::invalid("目标不是普通文件。"));
        }
        let canonical = fs::canonicalize(&path).map_err(AppError::io)?;
        if !canonical.starts_with(&session.root) {
            return Err(AppError::invalid("路径超出密码库根目录。"));
        }
    }
    Ok(path)
}

fn read_limited(path: &Path, limit: u64) -> Result<String> {
    let metadata = plain_metadata(path)?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(AppError::invalid("文件类型或大小不受支持。"));
    }
    fs::read_to_string(path).map_err(AppError::io)
}

#[cfg(windows)]
fn rename_new(source: &Path, target: &Path) -> io::Result<()> {
    let source = wide_path(source);
    let target = wide_path(target);
    if unsafe { MoveFileW(source.as_ptr(), target.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn replace_existing(source: &Path, target: &Path) -> io::Result<()> {
    let source = wide_path(source);
    let target = wide_path(target);
    if unsafe {
        ReplaceFileW(
            target.as_ptr(),
            source.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

#[cfg(not(windows))]
fn rename_new(source: &Path, target: &Path) -> io::Result<()> {
    fs::rename(source, target)
}
#[cfg(not(windows))]
fn replace_existing(source: &Path, target: &Path) -> io::Result<()> {
    fs::rename(source, target)
}

struct TempFile(PathBuf);
impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn write_atomic(target: &Path, source: &str, replace: bool, limit: u64) -> Result<String> {
    if source.len() as u64 > limit {
        return Err(AppError::invalid("文件内容超过大小限制。"));
    }
    let parent = target
        .parent()
        .ok_or_else(|| AppError::invalid("目标路径无效。"))?;
    plain_metadata(parent)?;
    if replace {
        if !plain_metadata(target)?.is_file() {
            return Err(AppError::invalid("目标不是普通文件。"));
        }
    } else if target.exists() {
        return Err(AppError::exists("目标目录中已有同名文件。"));
    }
    let temp = parent.join(format!(".mypassword-tmp-{}", Uuid::new_v4()));
    let cleanup = TempFile(temp.clone());
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(AppError::write_io)?;
    file.write_all(source.as_bytes()).map_err(AppError::write_io)?;
    file.sync_all().map_err(AppError::write_io)?;
    drop(file);
    if replace {
        plain_metadata(target)?;
        replace_existing(&temp, target).map_err(AppError::write_io)?;
    } else {
        if target.exists() {
            return Err(AppError::exists("目标目录中已有同名文件。"));
        }
        rename_new(&temp, target).map_err(AppError::write_io)?;
    }
    drop(cleanup);
    let verified = read_limited(target, limit)?;
    if verified != source {
        return Err(AppError::conflict("写入后重读校验失败。"));
    }
    Ok(verified)
}

fn scan_directory(
    session: &VaultSession,
    relative: Vec<String>,
    result: &mut ScanResult,
) -> Result<()> {
    let directory = directory_for(session, &relative, false)?;
    for entry in fs::read_dir(&directory).map_err(AppError::io)? {
        let entry = entry.map_err(AppError::io)?;
        let name = entry.file_name().to_string_lossy().to_string();
        let mut path = relative.clone();
        path.push(name.clone());
        let metadata = match plain_metadata(&entry.path()) {
            Ok(value) => value,
            Err(_) => {
                result
                    .warnings
                    .push(format!("{}: 跳过链接或不可访问项", path.join("/")));
                continue;
            }
        };
        if metadata.is_dir() {
            if name.starts_with('.') || matches!(name.as_str(), "Attachments" | "Exports") {
                continue;
            }
            if !valid_segment(&name) {
                result
                    .warnings
                    .push(format!("{}: 无效目录名", path.join("/")));
                continue;
            }
            result.categories.push(path.join("/"));
            scan_directory(session, path, result)?;
        } else if metadata.is_file() && name.to_ascii_lowercase().ends_with(".md") {
            match record_path(session, &path, false)
                .and_then(|file| read_limited(&file, MAX_RECORD))
            {
                Ok(source) => result.entries.push(ScanEntry { path, source }),
                Err(error) => {
                    result
                        .warnings
                        .push(format!("{}: {}", path.join("/"), error.message))
                }
            }
        }
    }
    Ok(())
}

fn backup(
    session: &VaultSession,
    path: &[String],
    expected: &str,
    reason: &str,
    id: &str,
) -> Result<String> {
    if !matches!(reason, "record" | "field")
        || id.is_empty()
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(AppError::invalid("备份参数无效。"));
    }
    let target = record_path(session, path, false)?;
    if read_limited(&target, MAX_RECORD)? != expected {
        return Err(AppError::conflict(
            "文件已被其他程序修改，请重新打开密码库。",
        ));
    }
    let trash = session.root.join(".Trash");
    if trash.exists() {
        if !plain_metadata(&trash)?.is_dir() {
            return Err(AppError::invalid(".Trash 不是普通目录。"));
        }
    } else {
        fs::create_dir(&trash).map_err(AppError::io)?;
    }
    let name = format!("{reason}-{id}-{}.md", Uuid::new_v4());
    let backup_path = trash.join(&name);
    write_atomic(&backup_path, expected, false, MAX_RECORD)?;
    Ok(name)
}

async fn vault_choose(
    app: tauri::AppHandle,
    state: &VaultState,
) -> Result<Option<OpenedVault>> {
    let selected = match app
        .dialog()
        .file()
        .set_title("选择已挂载 VeraCrypt 卷中的密码库根目录")
        .blocking_pick_folder()
    {
        Some(value) => value
            .into_path()
            .map_err(|_| AppError::invalid("目录选择结果无效。"))?,
        None => return Ok(None),
    };
    authorize_root(app, state, selected, None)
}

fn authorize_root(app: tauri::AppHandle, state: &VaultState, selected: PathBuf, owned: Option<OwnedMount>) -> Result<Option<OpenedVault>> {
    if !plain_metadata(&selected)?.is_dir() {
        return Err(AppError::invalid("请选择已有的密码库目录。"));
    }
    let root = fs::canonicalize(&selected).map_err(AppError::io)?;
    let driver_pin = match &owned {
        Some(mount) => mount._driver_pin.clone().ok_or_else(|| AppError::invalid("VeraCrypt 驱动会话已失效。"))?,
        None => Arc::new(crate::mounts::pin_driver().map_err(AppError::io)?),
    };
    let (letter, mount) = verified_mount(&root)?;
    if let Some(owned_mount) = &owned {
        if letter != owned_mount.letter || mount.id != owned_mount.mount_id || mount.instance_id != owned_mount.mount_instance {
            return Err(AppError::invalid("所选密码库不在本次挂载的卷中。"));
        }
    }
    let marker = match read_marker(&root)? {
        Some(value) => value,
        None => {
            let confirmed = app.dialog().message("此目录没有 Mypassword. 根目录标识。确认它是已挂载加密卷中的密码库根目录，并在其中创建标识？")
                .title("初始化密码库标识").buttons(MessageDialogButtons::OkCancel).blocking_show();
            if !confirmed {
                return Ok(None);
            }
            let value = Marker {
                schema_version: 1,
                product: "Mypassword.".into(),
                id: Uuid::new_v4().to_string(),
            };
            let source = serde_json::to_string_pretty(&value)
                .map_err(|_| AppError::invalid("无法创建密码库标识。"))?
                + "\n";
            write_atomic(&root.join(MARKER_NAME), &source, false, 1024)?;
            read_marker(&root)?.ok_or_else(|| AppError::invalid("密码库标识写入后校验失败。"))?
        }
    };
    let session = VaultSession {
        root: root.clone(),
        marker_id: marker.id,
        letter,
        mount_id: mount.id,
        mount_instance: mount.instance_id,
        token: Uuid::new_v4().to_string(),
        owned,
        _driver_pin: Some(driver_pin),
    };
    validate_root(&session)?;
    let token = session.token.clone();
    *state
        .0
        .lock()
        .map_err(|_| AppError::conflict("密码库正忙，请重试。"))? = Some(session);
    let path = root.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    Ok(Some(OpenedVault { session: token, path }))
}

fn owned_is_current(owned: &OwnedMount) -> Result<bool> {
    let mounted = crate::mounts::mounted(owned.letter).map_err(|error|
        AppError::io(error).staged("VC_UNMOUNT", "MOUNT_QUERY_FAILED"))?;
    let Some(mounted) = mounted else { return Ok(false); };
    let mapped = crate::mounts::container_path(&mounted.container)
        .ok_or_else(|| AppError::invalid("挂载容器路径无法核实。"))?;
    if mounted.id != owned.mount_id || mounted.instance_id != owned.mount_instance
        || file_identity(&mapped)? != owned.container_id {
        return Err(AppError::invalid("挂载盘符身份已改变；不会卸载其他卷。"));
    }
    Ok(true)
}

fn unmount_owned_with<C, U>(owned: &OwnedMount, mut is_current: C, unmount: U) -> Result<()>
where
    C: FnMut(&OwnedMount) -> Result<bool>,
    U: FnOnce(&OwnedMount) -> std::result::Result<(), crate::veracrypt::OperationError>,
{
    if !is_current(owned)? { return Ok(()); }
    let result = unmount(owned);
    for _ in 0..40 {
        if !is_current(owned)? { return Ok(()); }
        if result.is_err() { break; }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    if let Err(error) = result {
        return Err({
            let mut result = AppError::diagnostic("VC_UNMOUNT", "UNMOUNT_FAILED",
                "加密卷仍处于挂载状态，请检查占用程序后重试。", true);
            result.native_code = error.native_code();
            result.process_exit_code = error.exit_code();
            result
        });
    }
    Err(AppError::diagnostic("VC_UNMOUNT", "UNMOUNT_FAILED", "VeraCrypt 未确认卸载，请检查占用该卷的程序后重试。", true))
}

fn unmount_owned(owned: &OwnedMount) -> Result<()> {
    unmount_owned_with(owned, owned_is_current, |owned|
        crate::veracrypt::unmount(&owned.exe, owned.letter))
}

fn classify_failed_mount(observed: io::Result<Option<crate::mounts::MountedVolume>>, expected_container: (u32, u64)) -> AppError {
    match observed {
        Ok(None) => AppError::diagnostic("VC_MOUNT_RESULT", "MOUNT_FAILED_OR_CANCELLED", "VeraCrypt 未完成挂载；可能已取消或未能解锁容器。", true),
        Ok(Some(mount)) => {
            let matches_container = crate::mounts::container_path(&mount.container)
                .and_then(|path| file_identity(&path).ok()) == Some(expected_container);
            if matches_container {
                AppError::diagnostic("VC_MOUNT_QUERY", "MOUNT_RESULT_UNCERTAIN", "VeraCrypt 报告挂载失败，但目标盘符出现已配置容器。应用未获得授权，也不会自动卸载；请在 VeraCrypt 手动核实。", true)
            } else {
                AppError::diagnostic("VC_MOUNT_QUERY", "MOUNT_IDENTITY_UNKNOWN", "挂载失败后目标盘符出现无法确认归属的卷。应用未获得授权，也不会自动卸载；请在 VeraCrypt 手动核实。", true)
            }
        }
        Err(error) => AppError::io(error).staged("VC_MOUNT_QUERY", "MOUNT_QUERY_FAILED")
            .with_message("挂载失败，且无法查询 VeraCrypt 的实际挂载状态。应用不会自动卸载；请在 VeraCrypt 手动核实。"),
    }
}

fn failed_mount_message(letter: char, expected_container: (u32, u64)) -> AppError {
    classify_failed_mount(crate::mounts::mounted(letter), expected_container)
}

async fn managed_open(app: tauri::AppHandle, state: &VaultState, settings: Settings) -> Result<Option<OpenedVault>> {
    validate_settings(&settings).map_err(|error| error.staged("VC_LAUNCH", "CONFIG_INVALID"))?;
    settings_mount_conflict(&settings)?;
    validate_managed_files(&settings)?;
    let letter = parse_mount_letter(&settings.mount_letter)?;
    let exe = fs::canonicalize(resolve_config_path(&settings.veracrypt_path)?).map_err(|error| AppError::io(error)
        .missing_at("VC_LAUNCH", "VERACRYPT_NOT_FOUND", "找不到 VeraCrypt 程序。"))?;
    let container = fs::canonicalize(resolve_config_path(&settings.container_path)?).map_err(|error| AppError::io(error)
        .missing_at("VC_LAUNCH", "CONTAINER_NOT_FOUND", "找不到加密容器。"))?;
    let drive = PathBuf::from(format!("{letter}:\\"));
    if drive.exists() || volume_device(&drive).is_ok() {
        return Err(AppError::diagnostic("VC_LAUNCH", "DRIVE_OCCUPIED", "目标盘符已被占用；没有启动挂载。", true));
    }
    let container_id = file_identity(&container).map_err(|error| error.at_stage("VC_LAUNCH"))?;
    emit_stage(&app, "VC_LAUNCH");
    if let Err(mount_error) = crate::veracrypt::mount(&exe, &container, letter) {
        emit_stage(&app, "VC_MOUNT_RESULT");
        let mut error = failed_mount_message(letter, container_id);
        error.native_code = mount_error.native_code();
        error.process_exit_code = mount_error.exit_code();
        if mount_error.is_launch() {
            if error.native_code == Some(1223) {
                error = error.staged("VC_LAUNCH", "USER_CANCELLED").with_message("操作已取消。");
            } else {
                error = error.staged("VC_LAUNCH", "VC_LAUNCH_FAILED").with_message("无法启动 VeraCrypt 挂载操作。");
            }
        } else if matches!(mount_error, crate::veracrypt::OperationError::Wait(_)) {
            error = error.staged("VC_MOUNT_RESULT", "VC_PROCESS_WAIT_FAILED")
                .with_message("无法确认 VeraCrypt 进程结果；请检查实际挂载状态。");
        }
        return Err(error);
    }
    let driver_pin = Arc::new(crate::mounts::pin_driver().map_err(|error|
        AppError::io(error).staged("VC_MOUNT_QUERY", "MOUNT_QUERY_FAILED"))?);
    emit_stage(&app, "VC_MOUNT_RESULT");
    emit_stage(&app, "VC_MOUNT_QUERY");
    let mut mount = None;
    let mut query_error = None;
    for _ in 0..40 {
        match crate::mounts::mounted(letter) {
            Ok(Some(value)) => { mount = Some(value); break; }
            Err(error) => query_error = Some(error),
            Ok(None) => {},
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let mount = match mount {
        Some(value) => value,
        None => {
            return Err(query_error.map(|error| AppError::io(error).staged("VC_MOUNT_QUERY", "MOUNT_QUERY_FAILED"))
                .unwrap_or_else(|| AppError::diagnostic("VC_MOUNT_QUERY", "MOUNT_NOT_FOUND", "VeraCrypt 已结束，但目标盘符未显示已挂载卷。", true)));
        }
    };
    emit_stage(&app, "VC_IDENTITY_VERIFY");
    let mapped = match crate::mounts::container_path(&mount.container) {
        Some(path) => path,
        None => {
            return Err(AppError::diagnostic("VC_IDENTITY_VERIFY", "MOUNT_IDENTITY_UNKNOWN", "已挂载，但无法确认卷身份；请在 VeraCrypt 手动核实。", true));
        }
    };
    let mapped_id = match file_identity(&mapped) {
        Ok(id) => id,
        Err(error) => {
            let mut result = AppError::diagnostic("VC_IDENTITY_VERIFY", "MOUNT_IDENTITY_UNKNOWN", "已挂载，但无法确认卷身份；请在 VeraCrypt 手动核实。", true);
            result.native_code = error.native_code;
            return Err(result);
        }
    };
    if mapped_id != container_id {
        return Err(AppError::diagnostic("VC_IDENTITY_VERIFY", "MOUNT_IDENTITY_MISMATCH", "目标盘符挂载的不是已配置容器；不会操作该卷。", false));
    }
    let owned = OwnedMount { exe, letter, mount_id: mount.id, mount_instance: mount.instance_id, container_id,
        _driver_pin: Some(driver_pin) };
    let selected = drive.join(&settings.vault_directory);
    let outcome = (|| {
        emit_stage(&app, "VAULT_DIRECTORY_CHECK");
        if !plain_metadata(&selected).map_err(|error| error.missing_at("VAULT_DIRECTORY_CHECK", "VAULT_DIRECTORY_NOT_FOUND",
            "已解锁加密卷，但找不到指定密码库目录。"))?.is_dir() {
            return Err(AppError::diagnostic("VAULT_DIRECTORY_CHECK", "VAULT_DIRECTORY_NOT_FOUND", "已解锁加密卷，但找不到指定密码库目录。", true));
        }
        emit_stage(&app, "VAULT_ROOT_AUTH");
        authorize_root(app, state, selected, Some(owned.clone()))
            .map_err(|error| error.at_stage("VAULT_ROOT_AUTH"))
    })();
    if outcome.as_ref().map_or(true, |value| value.is_none()) {
        if let Err(_cleanup_error) = unmount_owned(&owned) {
            *state.2.lock().map_err(|_| AppError::conflict("卸载状态不可用。"))? = Some(PendingUnmount::Verified(owned));
            let mut original = outcome.err().unwrap_or_else(|| AppError::diagnostic("VAULT_ROOT_AUTH", "ROOT_AUTH_CANCELLED", "已取消密码库根目录确认。", true));
            original.cleanup_code = Some("UNMOUNT_FAILED");
            return Err(original);
        }
    }
    outcome.and_then(|opened| opened.ok_or_else(||
        AppError::diagnostic("VAULT_ROOT_AUTH", "ROOT_AUTH_CANCELLED", "已取消密码库根目录确认。", true)).map(Some))
}

#[tauri::command]
pub async fn vault_open(app: tauri::AppHandle, state: State<'_, VaultState>) -> Result<Option<OpenedVault>> {
    if session_active(&state) { return Err(AppError::conflict("请先完成当前会话的锁定或卸载。")); }
    if state.1.swap(true, Ordering::SeqCst) { return Err(AppError::conflict("另一项授权或设置操作正在进行。")); }
    let _opening = OpeningGuard(&state.1);
    let settings = load_settings()?.ok_or_else(|| AppError::invalid("请先在 Settings 选择工作模式。"))?;
    match settings.mode.as_str() {
        "manual" => vault_choose(app, &state).await,
        "managed" => managed_open(app, &state, settings).await,
        _ => Err(AppError::invalid("工作模式配置无效。")),
    }
}

#[tauri::command]
pub async fn vault_close(state: State<'_, VaultState>, session: String) -> Result<()> {
    close_session(&state, &session)
}

fn close_session(state: &VaultState, session: &str) -> Result<()> {
    let mut guard = state.0.lock().map_err(|_| AppError::conflict("密码库正忙，请重试。"))?;
    let Some(current) = guard.as_ref() else { return Err(AppError::invalid("目录授权已失效。")); };
    if current.token != session { return Err(AppError::invalid("目录授权已失效。")); }
    let mut pending = state.2.lock().map_err(|_| AppError::conflict("卸载状态不可用。"))?;
    let previous = guard.take().unwrap();
    if let Some(owned) = previous.owned {
        *pending = Some(PendingUnmount::Verified(owned.clone()));
        unmount_owned(&owned)?;
        *pending = None;
    }
    Ok(())
}

#[tauri::command]
pub fn vault_unmount_pending(state: State<'_, VaultState>) -> Result<bool> {
    Ok(state.2.lock().map_err(|_| AppError::conflict("卸载状态不可用。"))?.is_some())
}

#[tauri::command]
pub fn vault_pending_status(state: State<'_, VaultState>) -> Result<&'static str> {
    let mut pending = state.2.lock().map_err(|_| AppError::conflict("卸载状态不可用。"))?;
    let Some(PendingUnmount::Verified(owned)) = pending.as_ref() else { return Ok("none"); };
    match owned_is_current(owned) {
        Ok(false) => { *pending = None; Ok("gone") }
        Ok(true) => Ok("mounted"),
        Err(_) => Ok("unknown"),
    }
}

#[tauri::command]
pub async fn vault_retry_unmount(state: State<'_, VaultState>) -> Result<()> {
    let mut pending = state.2.lock().map_err(|_| AppError::conflict("卸载状态不可用。"))?;
    retry_pending_with(&mut pending, unmount_owned)
}

fn retry_pending_with<F>(pending: &mut Option<PendingUnmount>, unmount: F) -> Result<()>
where F: FnOnce(&OwnedMount) -> Result<()>,
{
    match pending.as_ref().ok_or_else(|| AppError::invalid("没有待核实的挂载卷。"))? {
        PendingUnmount::Verified(owned) => unmount(owned)?,
    }
    *pending = None;
    Ok(())
}

#[tauri::command]
pub fn vault_abandon_pending(state: State<'_, VaultState>) -> Result<()> {
    if state.1.load(Ordering::SeqCst)
        || state.0.lock().map_err(|_| AppError::conflict("会话状态不可用。"))?.is_some() {
        return Err(AppError::conflict("文件操作尚未结束，不能关闭。"));
    }
    let mut pending = state.2.lock().map_err(|_| AppError::conflict("卸载状态不可用。"))?;
    if pending.is_none() { return Err(AppError::invalid("没有待核实的挂载卷。")); }
    *pending = None;
    Ok(())
}

#[tauri::command]
pub async fn vault_open_url(state: State<'_, VaultState>, session: String, url: String) -> Result<()> {
    with_session(&state, &session, |_| {
        let parsed = tauri::Url::parse(&url).map_err(|_| AppError::invalid("网址无效。"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none()
            || !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(AppError::invalid("只允许打开不含登录信息的 HTTP(S) 网址。"));
        }
        crate::external::open_http_url(&url).map_err(AppError::io)
    })
}

#[tauri::command]
pub async fn vault_scan(state: State<'_, VaultState>, session: String) -> Result<ScanResult> {
    with_session(&state, &session, |vault| {
        let mut result = ScanResult {
            entries: Vec::new(),
            categories: Vec::new(),
            warnings: Vec::new(),
        };
        scan_directory(vault, Vec::new(), &mut result)?;
        Ok(result)
    })
}

#[tauri::command]
pub async fn vault_read_layout(
    state: State<'_, VaultState>,
    session: String,
) -> Result<Option<String>> {
    with_session(&state, &session, |vault| {
        let path = vault.root.join("layout.json");
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(read_limited(&path, MAX_LAYOUT)?))
    })
}

#[tauri::command]
pub async fn vault_write_layout(
    state: State<'_, VaultState>,
    session: String,
    expected: Option<String>,
    source: String,
) -> Result<String> {
    with_session(&state, &session, |vault| {
        let path = vault.root.join("layout.json");
        let current = if path.exists() {
            Some(read_limited(&path, MAX_LAYOUT)?)
        } else {
            None
        };
        if current != expected {
            return Err(AppError::conflict(
                "layout.json 已在其他程序中修改，请重新打开密码库。",
            ).staged("FILE_WRITE", "EXTERNAL_CHANGE"));
        }
        let data: serde_json::Value = serde_json::from_str(&source)
            .map_err(|_| AppError::invalid("layout.json 格式无效。"))?;
        let order = data
            .get("order")
            .and_then(|value| value.as_array())
            .ok_or_else(|| AppError::invalid("layout.json 格式无效。"))?;
        if data.get("schema_version").and_then(|value| value.as_u64()) != Some(1)
            || order.iter().any(|value| value.as_str().is_none())
            || order
                .iter()
                .filter_map(|value| value.as_str())
                .collect::<HashSet<_>>()
                .len()
                != order.len()
        {
            return Err(AppError::invalid("layout.json 格式无效。"));
        }
        write_atomic(&path, &source, current.is_some(), MAX_LAYOUT)
    })
}

#[tauri::command]
pub async fn vault_read_record(
    state: State<'_, VaultState>,
    session: String,
    path: Vec<String>,
) -> Result<String> {
    with_session(&state, &session, |vault| {
        read_limited(&record_path(vault, &path, false)?, MAX_RECORD)
    })
}

#[tauri::command]
pub async fn vault_write_record(
    state: State<'_, VaultState>,
    session: String,
    path: Vec<String>,
    expected: String,
    source: String,
) -> Result<String> {
    with_session(&state, &session, |vault| {
        let target = record_path(vault, &path, false)?;
        if read_limited(&target, MAX_RECORD)? != expected {
            return Err(AppError::conflict(
                "文件已被其他程序修改，请重新打开密码库后再编辑。",
            ).staged("FILE_WRITE", "EXTERNAL_CHANGE"));
        }
        write_atomic(&target, &source, true, MAX_RECORD)
    })
}

#[tauri::command]
pub async fn vault_create_record(
    state: State<'_, VaultState>,
    session: String,
    path: Vec<String>,
    source: String,
) -> Result<String> {
    with_session(&state, &session, |vault| {
        let target = record_path(vault, &path, true)?;
        write_atomic(&target, &source, false, MAX_RECORD)
    })
}

#[tauri::command]
pub async fn vault_move_record(
    state: State<'_, VaultState>,
    session: String,
    from_path: Vec<String>,
    to_path: Vec<String>,
    expected: String,
    source: String,
) -> Result<String> {
    with_session(&state, &session, |vault| {
        if from_path == to_path || from_path.last() != to_path.last() {
            return Err(AppError::invalid("分类迁移路径无效。"));
        }
        let old = record_path(vault, &from_path, false)?;
        if read_limited(&old, MAX_RECORD)? != expected {
            return Err(AppError::conflict(
                "文件已被其他程序修改，请重新打开密码库后再编辑。",
            ).staged("FILE_WRITE", "EXTERNAL_CHANGE"));
        }
        let new = record_path(vault, &to_path, true)?;
        let verified = write_atomic(&new, &source, false, MAX_RECORD)?;
        if read_limited(&old, MAX_RECORD)? != expected {
            let _ = fs::remove_file(&new);
            return Err(AppError::conflict("迁移期间原文件被修改，操作已停止。").staged("FILE_WRITE", "EXTERNAL_CHANGE"));
        }
        if let Err(error) = fs::remove_file(&old) {
            let _ = fs::remove_file(&new);
            return Err(AppError::io(error));
        }
        Ok(verified)
    })
}

#[tauri::command]
pub async fn vault_backup_record(
    state: State<'_, VaultState>,
    session: String,
    path: Vec<String>,
    expected: String,
    reason: String,
    id: String,
) -> Result<String> {
    with_session(&state, &session, |vault| {
        backup(vault, &path, &expected, &reason, &id)
    })
}

#[tauri::command]
pub async fn vault_delete_record(
    state: State<'_, VaultState>,
    session: String,
    path: Vec<String>,
    expected: String,
    id: String,
) -> Result<String> {
    with_session(&state, &session, |vault| {
        let saved = backup(vault, &path, &expected, "record", &id)?;
        let target = record_path(vault, &path, false)?;
        if read_limited(&target, MAX_RECORD)? != expected {
            return Err(AppError::conflict("删除前原文件被修改，操作已停止。").staged("FILE_WRITE", "EXTERNAL_CHANGE"));
        }
        fs::remove_file(target).map_err(AppError::io)?;
        Ok(saved)
    })
}

#[tauri::command]
pub async fn vault_write_export(
    state: State<'_, VaultState>,
    session: String,
    name: String,
    source: String,
) -> Result<String> {
    with_session(&state, &session, |vault| {
        if !name.starts_with("records-")
            || !name.ends_with(".csv")
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        {
            return Err(AppError::invalid("CSV 文件名无效。"));
        }
        let folder = vault.root.join("Exports");
        if folder.exists() {
            if !plain_metadata(&folder)?.is_dir() {
                return Err(AppError::invalid("Exports 不是普通目录。"));
            }
        } else {
            fs::create_dir(&folder).map_err(AppError::io)?;
        }
        write_atomic(&folder.join(&name), &source, false, MAX_CSV)?;
        Ok(format!("Exports/{name}"))
    })
}

#[tauri::command]
pub async fn vault_pick_csv(
    app: tauri::AppHandle,
    state: State<'_, VaultState>,
    session: String,
) -> Result<Option<String>> {
    with_session(&state, &session, |_| Ok(()))?;
    let selected = match app
        .dialog()
        .file()
        .set_title("选择要导入的单个 CSV 文件")
        .add_filter("CSV", &["csv"])
        .blocking_pick_file()
    {
        Some(value) => value
            .into_path()
            .map_err(|_| AppError::invalid("CSV 选择结果无效。"))?,
        None => return Ok(None),
    };
    with_session(&state, &session, |_| read_selected_csv(&selected).map(Some))
}

fn read_selected_csv(selected: &Path) -> Result<String> {
    if selected
        .extension()
        .and_then(|value| value.to_str())
        .is_none_or(|value| !value.eq_ignore_ascii_case("csv"))
    {
        return Err(AppError::invalid("只能读取选中的 CSV 文件。"));
    }
    let metadata = plain_metadata(&selected)?;
    if !metadata.is_file() || metadata.len() > MAX_CSV {
        return Err(AppError::invalid("CSV 文件类型或大小不受支持。"));
    }
    let file = File::open(&selected).map_err(AppError::io)?;
    let mut source = String::new();
    file.take(MAX_CSV + 1)
        .read_to_string(&mut source)
        .map_err(AppError::io)?;
    if source.len() as u64 > MAX_CSV {
        return Err(AppError::invalid("CSV 文件超过大小限制。"));
    }
    Ok(source)
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn CreateFileW(path: *const u16, access: u32, share: u32,
        security: *const std::ffi::c_void, creation: u32, flags: u32, template: isize) -> isize;
    fn QueryDosDeviceW(name: *const u16, target: *mut u16, max: u32) -> u32;
    fn GetFileInformationByHandle(
        file: *mut std::ffi::c_void,
        info: *mut ByHandleFileInformation,
    ) -> i32;
    fn MoveFileW(source: *const u16, target: *const u16) -> i32;
    fn ReplaceFileW(
        target: *const u16,
        source: *const u16,
        backup: *const u16,
        flags: u32,
        exclude: *mut std::ffi::c_void,
        reserved: *mut std::ffi::c_void,
    ) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("mypassword-phase2-test-{}", Uuid::new_v4()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn session(&self) -> VaultSession {
            VaultSession {
                root: fs::canonicalize(&self.0).unwrap(),
                marker_id: String::new(),
                letter: 'T',
                mount_id: [0; 32],
                mount_instance: 0,
                token: Uuid::new_v4().to_string(),
                owned: None,
                _driver_pin: None,
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn isolated_record_lifecycle_and_reopen() {
        let fixture = Fixture::new();
        let session = fixture.session();
        let marker = Marker {
            schema_version: 1,
            product: "Mypassword.".into(),
            id: Uuid::new_v4().to_string(),
        };
        let marker_text = serde_json::to_string(&marker).unwrap();
        write_atomic(&session.root.join(MARKER_NAME), &marker_text, false, 1024).unwrap();
        assert_eq!(read_marker(&session.root).unwrap().unwrap().id, marker.id);

        let original = "---\nschema_version: 1\nid: fictional\ntitle: Fictional\ncategory: digital-assets\nfields:\n  - key: username\n    id: f_one\n    label: User\n    value: sample\n    secret: false\n---\n\n## 备注\n\nFictional only.\n";
        let first = vec!["digital-assets".into(), "fictional.md".into()];
        let first_file = record_path(&session, &first, true).unwrap();
        write_atomic(&first_file, original, false, MAX_RECORD).unwrap();
        let mut scanned = ScanResult {
            entries: Vec::new(),
            categories: Vec::new(),
            warnings: Vec::new(),
        };
        scan_directory(&session, Vec::new(), &mut scanned).unwrap();
        assert_eq!(scanned.entries.len(), 1);
        assert_eq!(scanned.entries[0].source, original);

        let edited = original.replace("value: sample", "value: changed\n  - key: recovery_code\n    id: f_two\n    label: Recovery\n    value: fictional-code\n    secret: true");
        assert_eq!(
            write_atomic(&first_file, &edited, true, MAX_RECORD).unwrap(),
            edited
        );
        let backup_name = backup(&session, &first, &edited, "field", "fictional").unwrap();
        assert_eq!(
            read_limited(&session.root.join(".Trash").join(&backup_name), MAX_RECORD).unwrap(),
            edited
        );

        let second = vec!["moved".into(), "fictional.md".into()];
        let second_file = record_path(&session, &second, true).unwrap();
        write_atomic(&second_file, &edited, false, MAX_RECORD).unwrap();
        assert_eq!(read_limited(&second_file, MAX_RECORD).unwrap(), edited);
        fs::remove_file(&first_file).unwrap();
        assert!(!first_file.exists());
        let delete_backup = backup(&session, &second, &edited, "record", "fictional").unwrap();
        fs::remove_file(&second_file).unwrap();
        assert!(!second_file.exists());
        let restored =
            read_limited(&session.root.join(".Trash").join(delete_backup), MAX_RECORD).unwrap();
        write_atomic(&second_file, &restored, false, MAX_RECORD).unwrap();

        let layout = "{\"schema_version\":1,\"order\":[\"fictional\"]}\n";
        let layout_path = session.root.join("layout.json");
        write_atomic(&layout_path, layout, false, MAX_LAYOUT).unwrap();
        assert_eq!(read_limited(&layout_path, MAX_LAYOUT).unwrap(), layout);
        let csv = "id,title\r\nfictional,Fictional\r\n";
        let exports = session.root.join("Exports");
        fs::create_dir(&exports).unwrap();
        write_atomic(&exports.join("records-fictional.csv"), csv, false, MAX_CSV).unwrap();
        assert_eq!(
            read_limited(&exports.join("records-fictional.csv"), MAX_CSV).unwrap(),
            csv
        );

        let reopened = fixture.session();
        assert_eq!(read_marker(&reopened.root).unwrap().unwrap().id, marker.id);
        let mut after_reopen = ScanResult {
            entries: Vec::new(),
            categories: Vec::new(),
            warnings: Vec::new(),
        };
        scan_directory(&reopened, Vec::new(), &mut after_reopen).unwrap();
        assert_eq!(after_reopen.entries.len(), 1);
        assert_eq!(after_reopen.entries[0].source, edited);
        assert_eq!(
            read_limited(&reopened.root.join("layout.json"), MAX_LAYOUT).unwrap(),
            layout
        );
    }

    #[test]
    fn rejects_escape_and_normalizes_drive_prefixes() {
        let fixture = Fixture::new();
        let session = fixture.session();
        for bad in [
            vec!["..".into(), "escape.md".into()],
            vec!["C:".into(), "escape.md".into()],
            vec!["Exports".into(), "escape.md".into()],
            vec!["junction".into(), "..".into(), "escape.md".into()],
        ] {
            assert!(record_path(&session, &bad, true).is_err());
        }
        assert_eq!(mount_letter(Path::new(r"V:\mypassword")).unwrap(), 'V');
        assert_eq!(mount_letter(Path::new(r"\\?\V:\mypassword")).unwrap(), 'V');
        assert!(mount_letter(Path::new(r"\\server\share\mypassword")).is_err());
        #[cfg(windows)]
        {
            let outside = Fixture::new();
            let link = session.root.join("linked");
            if std::os::windows::fs::symlink_dir(&outside.0, &link).is_ok() {
                let linked = vec!["linked".into(), "escape.md".into()];
                assert!(record_path(&session, &linked, true).is_err());
            }
        }
    }

    #[test]
    fn failed_replacement_keeps_existing_record() {
        let fixture = Fixture::new();
        let target = fixture.0.join("unchanged.md");
        write_atomic(&target, "before", false, MAX_RECORD).unwrap();
        let error = write_atomic(&target, "after", false, MAX_RECORD).unwrap_err();
        assert_eq!(error.name, "AlreadyExistsError");
        assert_eq!(read_limited(&target, MAX_RECORD).unwrap(), "before");
        let orphan = fixture.0.join(".mypassword-tmp-interrupted");
        fs::write(&orphan, "partial").unwrap();
        assert_eq!(read_limited(&target, MAX_RECORD).unwrap(), "before");
    }

    #[test]
    fn selected_external_csv_is_one_time_read_only() {
        let fixture = Fixture::new();
        let selected = fixture.0.join("selected.csv");
        fs::write(
            &selected,
            "name,url,username,password\nFictional,https://example.invalid,user,example\n",
        )
        .unwrap();
        assert!(read_selected_csv(&selected).unwrap().contains("Fictional"));
        assert_eq!(
            fs::read_to_string(&selected).unwrap(),
            read_selected_csv(&selected).unwrap()
        );
        let wrong_type = fixture.0.join("unselected.txt");
        fs::write(&wrong_type, "ignored").unwrap();
        assert!(read_selected_csv(&wrong_type).is_err());
        #[cfg(windows)]
        {
            let link = fixture.0.join("linked.csv");
            if std::os::windows::fs::symlink_file(&selected, &link).is_ok() {
                assert!(read_selected_csv(&link).is_err());
            }
        }
    }

    #[test]
    fn invalid_root_marker_cannot_authorize_a_directory() {
        let fixture = Fixture::new();
        assert!(read_marker(&fixture.0).unwrap().is_none());
        fs::write(
            fixture.0.join(MARKER_NAME),
            "{\"schema_version\":1,\"product\":\"other\",\"id\":\"bad\"}",
        )
        .unwrap();
        assert!(read_marker(&fixture.0).is_err());
    }

    #[test]
    fn changed_or_missing_marker_revokes_the_session() {
        let fixture = Fixture::new();
        let first = Marker {
            schema_version: 1,
            product: "Mypassword.".into(),
            id: Uuid::new_v4().to_string(),
        };
        let marker_path = fixture.0.join(MARKER_NAME);
        fs::write(&marker_path, serde_json::to_string(&first).unwrap()).unwrap();
        assert!(validate_marker(&fixture.0, &first.id).is_ok());
        let second = Marker {
            schema_version: 1,
            product: "Mypassword.".into(),
            id: Uuid::new_v4().to_string(),
        };
        fs::write(&marker_path, serde_json::to_string(&second).unwrap()).unwrap();
        assert!(validate_marker(&fixture.0, &first.id).is_err());
        fs::remove_file(marker_path).unwrap();
        assert!(validate_marker(&fixture.0, &first.id).is_err());
    }

    #[test]
    fn rejects_hard_linked_record() {
        let fixture = Fixture::new();
        let session = fixture.session();
        let outside = fixture.0.join("outside.md");
        fs::write(&outside, "fictional").unwrap();
        let linked = fixture.0.join("linked.md");
        if fs::hard_link(&outside, &linked).is_ok() {
            let path = vec!["linked.md".into()];
            assert!(record_path(&session, &path, false).is_err());
        }
    }

    #[test]
    fn mount_input_cannot_name_a_system_drive_or_arbitrary_executable() {
        assert_eq!(parse_mount_letter("t").unwrap(), 'T');
        for invalid in ["", "C", "T:", "../T", "1", "TT"] {
            assert!(parse_mount_letter(invalid).is_err());
        }
        assert!(is_veracrypt_program(Path::new(r"C:\tools\VeraCrypt-x64.exe")));
        assert!(!is_veracrypt_program(Path::new(r"C:\tools\powershell.exe")));
    }

    #[test]
    fn opening_state_blocks_window_close_and_resets() {
        let state = VaultState::default();
        assert!(!session_active(&state));
        state.1.store(true, Ordering::SeqCst);
        {
            let _guard = OpeningGuard(&state.1);
            assert!(session_active(&state));
        }
        assert!(!session_active(&state));
        *state.2.lock().unwrap() = Some(PendingUnmount::Verified(OwnedMount {
            exe: PathBuf::from(r"C:\fictional\VeraCrypt.exe"), letter: 'T',
            mount_id: [1; 32], mount_instance: 7, container_id: (1, 2),
            _driver_pin: None,
        }));
        assert!(session_active(&state));
        *state.2.lock().unwrap() = None;
        assert!(!session_active(&state));
    }

    #[test]
    fn manual_close_revokes_session_without_unmount_request() {
        let fixture = Fixture::new();
        let state = VaultState::default();
        let session = fixture.session();
        let token = session.token.clone();
        *state.0.lock().unwrap() = Some(session);
        assert!(session_active(&state));
        close_session(&state, &token).unwrap();
        assert!(!session_active(&state));
        assert!(state.2.lock().unwrap().is_none());
    }

    #[test]
    fn structured_errors_keep_stage_code_and_native_number() {
        let error = AppError::io(io::Error::from_raw_os_error(5))
            .staged("VC_MOUNT_QUERY", "MOUNT_QUERY_FAILED");
        let value = serde_json::to_value(error).unwrap();
        assert_eq!(value["stage"], "VC_MOUNT_QUERY");
        assert_eq!(value["code"], "MOUNT_QUERY_FAILED");
        assert_eq!(value["native_code"], 5);
        assert_eq!(value["retryable"], true);
        let exit = crate::veracrypt::OperationError::Exit(7);
        assert_eq!(exit.exit_code(), Some(7));
        let denied = AppError::io(io::Error::from(io::ErrorKind::PermissionDenied))
            .missing_at("VAULT_DIRECTORY_CHECK", "VAULT_DIRECTORY_NOT_FOUND", "找不到目录。");
        assert_eq!(denied.code, "ACCESS_DENIED");
        assert_eq!(denied.stage, Some("VAULT_DIRECTORY_CHECK"));
    }

    #[test]
    fn settings_rejects_traversal_and_invalid_modes_without_real_files() {
        let mut settings = Settings {
            schema_version: 1, mode: "managed".into(),
            veracrypt_path: r"C:\fictional\VeraCrypt.exe".into(),
            container_path: r"C:\fictional\test.hc".into(),
            mount_letter: "T".into(), vault_directory: "mypassword".into(),
        };
        assert!(validate_settings(&settings).is_ok());
        settings.vault_directory = r"..\outside".into();
        assert!(validate_settings(&settings).is_err());
        settings.vault_directory = "mypassword".into();
        settings.mount_letter = "C".into();
        assert!(validate_settings(&settings).is_err());
        settings.mode = "manual".into();
        assert!(validate_settings(&settings).is_ok());
        settings.mode = "unknown".into();
        assert!(validate_settings(&settings).is_err());
    }

    #[test]
    fn portable_settings_follow_executable_and_copies_are_independent() {
        let fixture = Fixture::new();
        let original = fixture.0.join("original");
        let moved = fixture.0.join("moved");
        let copy = fixture.0.join("copy");
        fs::create_dir(&original).unwrap();
        let exe = original.join("mypassword.exe");
        fs::write(&exe, b"fictional executable").unwrap();
        let first = portable_settings_path(&exe).unwrap();
        assert_eq!(first, fs::canonicalize(&exe).unwrap().parent().unwrap().join("config/config.json"));
        let pending = initialize_settings_at(&first, None).unwrap();
        assert!(pending.mode.is_empty());
        assert!(initialize_settings_at(&first, None).is_err());
        let before_move = fs::read_to_string(&first).unwrap();
        fs::rename(&original, &moved).unwrap();
        let moved_path = portable_settings_path(&moved.join("mypassword.exe")).unwrap();
        assert_eq!(fs::read_to_string(&moved_path).unwrap(), before_move);
        fs::create_dir(&copy).unwrap();
        fs::copy(moved.join("mypassword.exe"), copy.join("mypassword.exe")).unwrap();
        fs::create_dir(copy.join("config")).unwrap();
        fs::copy(&moved_path, copy.join("config/config.json")).unwrap();
        let copy_path = portable_settings_path(&copy.join("mypassword.exe")).unwrap();
        let mut configured = pending;
        configured.mode = "manual".into();
        let source = serde_json::to_string(&configured).unwrap();
        write_atomic(&copy_path, &source, true, 4096).unwrap();
        assert_eq!(parse_settings(&fs::read_to_string(&copy_path).unwrap(), true).unwrap().mode, "manual");
        assert!(parse_settings(&fs::read_to_string(&moved_path).unwrap(), true).unwrap().mode.is_empty());
    }

    #[test]
    fn portable_migration_copies_without_overwriting_legacy_or_bad_json() {
        let fixture = Fixture::new();
        let legacy = fixture.0.join("legacy.json");
        let portable = fixture.0.join("config/config.json");
        fs::write(&legacy, b"broken json").unwrap();
        assert!(initialize_settings_at(&portable, Some(&legacy)).is_err());
        assert!(!portable.exists());
        assert_eq!(fs::read(&legacy).unwrap(), b"broken json");
        let valid = serde_json::to_string(&Settings {
            schema_version: 1, mode: "manual".into(), veracrypt_path: String::new(),
            container_path: String::new(), mount_letter: String::new(), vault_directory: String::new()
        }).unwrap();
        fs::write(&legacy, &valid).unwrap();
        let migrated = initialize_settings_at(&portable, Some(&legacy)).unwrap();
        assert_eq!(migrated.mode, "manual");
        assert_eq!(fs::read_to_string(&portable).unwrap(), valid);
        assert_eq!(fs::read_to_string(&legacy).unwrap(), valid);
        assert!(initialize_settings_at(&portable, Some(&legacy)).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn container_identity_uses_file_id_instead_of_path_spelling() {
        let fixture = Fixture::new();
        let first = fixture.0.join("first.bin");
        let second = fixture.0.join("second.bin");
        fs::write(&first, "fictional").unwrap();
        fs::write(&second, "fictional").unwrap();
        assert_eq!(file_identity(&first).unwrap(), file_identity(&first).unwrap());
        assert_ne!(file_identity(&first).unwrap(), file_identity(&second).unwrap());
        let missing = file_identity(&fixture.0.join("missing.bin")).unwrap_err();
        assert_eq!(missing.code, "FILE_NOT_FOUND");
        assert_eq!(missing.native_code, Some(2));
    }

    #[cfg(windows)]
    #[test]
    fn failed_mount_never_creates_an_unmount_request() {
        let fixture = Fixture::new();
        let container = fixture.0.join("fictional.hc");
        fs::write(&container, "fictional").unwrap();
        let identity = file_identity(&container).unwrap();
        let observed = crate::mounts::MountedVolume {
            id: [1; 32], instance_id: 7,
            container: container.to_string_lossy().into_owned(),
        };
        let absent = classify_failed_mount(Ok(None), identity);
        let matching = classify_failed_mount(Ok(Some(observed.clone())), identity);
        let different = classify_failed_mount(Ok(Some(observed)), (identity.0, identity.1.wrapping_add(1)));
        let unreadable = classify_failed_mount(Err(io::Error::other("synthetic query failure")), identity);
        assert_eq!(absent.code, "MOUNT_FAILED_OR_CANCELLED");
        for result in [matching, different, unreadable] {
            assert!(result.message.contains("不会自动卸载"));
        }
    }

    #[test]
    fn retry_after_successful_unmount_and_failed_query_never_unmounts_again() {
        use std::{cell::Cell, collections::VecDeque};
        let owned = OwnedMount {
            exe: PathBuf::from(r"C:\fictional\VeraCrypt.exe"), letter: 'T',
            mount_id: [1; 32], mount_instance: 7, container_id: (1, 2),
            _driver_pin: None,
        };
        let unmount_calls = Cell::new(0);
        let mut checks = VecDeque::from([
            Ok(true),
            Err(AppError::io(io::Error::from_raw_os_error(5))
                .staged("VC_UNMOUNT", "MOUNT_QUERY_FAILED")),
        ]);
        let first = unmount_owned_with(&owned,
            |_| checks.pop_front().expect("unexpected identity query"),
            |_| { unmount_calls.set(unmount_calls.get() + 1); Ok(()) });
        assert_eq!(first.unwrap_err().code, "MOUNT_QUERY_FAILED");
        assert_eq!(unmount_calls.get(), 1);

        let mut pending = Some(PendingUnmount::Verified(owned.clone()));
        let retry = retry_pending_with(&mut pending, |owned| unmount_owned_with(owned,
            |_| Ok(false),
            |_| { unmount_calls.set(unmount_calls.get() + 1); Ok(()) }));
        assert!(retry.is_ok());
        assert!(pending.is_none());
        assert_eq!(unmount_calls.get(), 1);

        let mut changed_mount = Some(PendingUnmount::Verified(owned));
        let retry = retry_pending_with(&mut changed_mount, |owned| unmount_owned_with(owned,
            |_| Err(AppError::diagnostic("VC_UNMOUNT", "MOUNT_IDENTITY_MISMATCH",
                "挂载盘符身份已改变；不会卸载其他卷。", false)),
            |_| { unmount_calls.set(unmount_calls.get() + 1); Ok(()) }));
        assert_eq!(retry.unwrap_err().code, "MOUNT_IDENTITY_MISMATCH");
        assert!(changed_mount.is_some());
        assert_eq!(unmount_calls.get(), 1);
    }

    #[test]
    fn portable_managed_paths_move_with_executable_and_reject_ambiguous_inputs() {
        if let Some(root) = std::env::var_os("MYPASSWORD_PORTABLE_PATH_CHILD") {
            let root = PathBuf::from(root);
            assert_eq!(resolve_config_path_at(&root, "测试 Vault.hc").unwrap(),
                fs::canonicalize(root.join("测试 Vault.hc")).unwrap());
            return;
        }
        let base = std::env::temp_dir().join(format!("mypassword-路径 测试-{}", Uuid::new_v4()));
        let first = base.join("first copy");
        let second = base.join("second copy");
        let external = base.join("external.hc");
        fs::create_dir_all(first.join("VeraCrypt")).unwrap();
        fs::create_dir_all(second.join("VeraCrypt")).unwrap();
        for root in [&first, &second] {
            fs::write(root.join("VeraCrypt/VeraCrypt-x64.exe"), b"fictional").unwrap();
            fs::write(root.join("测试 Vault.hc"), b"fictional").unwrap();
        }
        fs::write(&external, b"fictional").unwrap();
        let internal = fs::canonicalize(first.join("VeraCrypt/VeraCrypt-x64.exe")).unwrap();
        let stored = portable_config_path_at(&first, internal.to_str().unwrap()).unwrap();
        assert_eq!(stored, "VeraCrypt/VeraCrypt-x64.exe");
        let ordinary_windows_path = internal.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        assert_eq!(portable_config_path_at(&first, &ordinary_windows_path).unwrap(), stored);
        assert_eq!(resolve_config_path_at(&second, &stored).unwrap(),
            fs::canonicalize(second.join("VeraCrypt/VeraCrypt-x64.exe")).unwrap());
        let vault = fs::canonicalize(first.join("测试 Vault.hc")).unwrap();
        let vault_stored = portable_config_path_at(&first, vault.to_str().unwrap()).unwrap();
        assert_eq!(vault_stored, "测试 Vault.hc");
        assert_eq!(resolve_config_path_at(&second, &vault_stored).unwrap(),
            fs::canonicalize(second.join("测试 Vault.hc")).unwrap());
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact").arg("storage::tests::portable_managed_paths_move_with_executable_and_reject_ambiguous_inputs")
            .current_dir(&base).env("MYPASSWORD_PORTABLE_PATH_CHILD", &second).status().unwrap();
        assert!(child.success());
        let outside = fs::canonicalize(&external).unwrap();
        assert_eq!(portable_config_path_at(&first, outside.to_str().unwrap()).unwrap(), outside.to_str().unwrap());
        assert_eq!(resolve_config_path_at(&second, outside.to_str().unwrap()).unwrap(), outside);
        for invalid in [r"..\external.hc", r"C:external.hc", r"\external.hc", "VeraCrypt//VeraCrypt-x64.exe",
            "VeraCrypt/./VeraCrypt-x64.exe", "VeraCrypt/../external.hc", "VeraCrypt:other"] {
            assert!(resolve_config_path_at(&first, invalid).is_err(), "accepted {invalid}");
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn portable_config_reparse_fixture_cannot_escape() {
        let Some(root) = std::env::var_os("MYPASSWORD_CONFIG_REPARSE_FIXTURE") else { return; };
        let root = PathBuf::from(root);
        assert!(resolve_config_path_at(&root, "junction/sentinel.md").is_err());
        let absolute = root.join("junction/sentinel.md");
        assert!(portable_config_path_at(&root, absolute.to_str().unwrap()).is_err());
    }
}
