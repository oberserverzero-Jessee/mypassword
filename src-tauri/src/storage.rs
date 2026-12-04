use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use tauri::State;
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
}

impl AppError {
    fn invalid(message: &str) -> Self {
        Self {
            name: "InvalidPathError",
            message: message.into(),
        }
    }
    fn conflict(message: &str) -> Self {
        Self {
            name: "ConflictError",
            message: message.into(),
        }
    }
    fn exists(message: &str) -> Self {
        Self {
            name: "AlreadyExistsError",
            message: message.into(),
        }
    }
    fn io(error: io::Error) -> Self {
        Self {
            name: "StorageError",
            message: format!("文件操作失败（{:?}）。", error.kind()),
        }
    }
}

type Result<T> = std::result::Result<T, AppError>;

#[derive(Clone)]
struct VaultSession {
    root: PathBuf,
    marker_id: String,
    device: String,
    token: String,
}

#[derive(Default)]
pub struct VaultState(Mutex<Option<VaultSession>>);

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

fn require_veracrypt(device: &str) -> Result<()> {
    if !device
        .to_ascii_lowercase()
        .starts_with("\\device\\veracryptvolume")
    {
        return Err(AppError::invalid("所选目录不在已挂载的 VeraCrypt 卷中。"));
    }
    Ok(())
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
    if !plain_metadata(&session.root)?.is_dir() {
        return Err(AppError::invalid("密码库根目录已不可用。"));
    }
    let current = fs::canonicalize(&session.root).map_err(AppError::io)?;
    if current != session.root {
        return Err(AppError::invalid("密码库根目录已改变。"));
    }
    let device = volume_device(&session.root)?;
    if device != session.device {
        return Err(AppError::invalid("挂载卷已改变，请重新选择密码库。"));
    }
    require_veracrypt(&device)?;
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
        .map_err(AppError::io)?;
    file.write_all(source.as_bytes()).map_err(AppError::io)?;
    file.sync_all().map_err(AppError::io)?;
    drop(file);
    if replace {
        plain_metadata(target)?;
        replace_existing(&temp, target).map_err(AppError::io)?;
    } else {
        if target.exists() {
            return Err(AppError::exists("目标目录中已有同名文件。"));
        }
        rename_new(&temp, target).map_err(AppError::io)?;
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

#[tauri::command]
pub async fn vault_choose(
    app: tauri::AppHandle,
    state: State<'_, VaultState>,
) -> Result<Option<String>> {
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
    if !plain_metadata(&selected)?.is_dir() {
        return Err(AppError::invalid("请选择已有的密码库目录。"));
    }
    let root = fs::canonicalize(&selected).map_err(AppError::io)?;
    let device = volume_device(&root)?;
    require_veracrypt(&device)?;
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
        root,
        marker_id: marker.id,
        device,
        token: Uuid::new_v4().to_string(),
    };
    validate_root(&session)?;
    let token = session.token.clone();
    *state
        .0
        .lock()
        .map_err(|_| AppError::conflict("密码库正忙，请重试。"))? = Some(session);
    Ok(Some(token))
}

#[tauri::command]
pub async fn vault_close(state: State<'_, VaultState>, session: String) -> Result<()> {
    let mut guard = state
        .0
        .lock()
        .map_err(|_| AppError::conflict("密码库正忙，请重试。"))?;
    if guard.as_ref().is_some_and(|value| value.token == session) {
        *guard = None;
    }
    Ok(())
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
            ));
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
            ));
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
            ));
        }
        let new = record_path(vault, &to_path, true)?;
        let verified = write_atomic(&new, &source, false, MAX_RECORD)?;
        if read_limited(&old, MAX_RECORD)? != expected {
            let _ = fs::remove_file(&new);
            return Err(AppError::conflict("迁移期间原文件被修改，操作已停止。"));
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
            return Err(AppError::conflict("删除前原文件被修改，操作已停止。"));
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
                device: "test-only".into(),
                token: Uuid::new_v4().to_string(),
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
    fn rejects_escape_and_non_veracrypt_device() {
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
        assert!(require_veracrypt("\\Device\\HarddiskVolume1").is_err());
        assert!(require_veracrypt("\\Device\\VeraCryptVolumeA").is_ok());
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
}
