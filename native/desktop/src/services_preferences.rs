//! Native preferences stored under `%LOCALAPPDATA%/Harbor SSH/native`.

use std::cell::RefCell;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

const MAX_JSON_BYTES: u64 = 64 * 1024;
const FILE_NAME: &str = "download-directory.json";
const RECENT_FILE: &str = "recent-sessions.json";
const RECENT_PRESETS_FILE: &str = "recent-presets.json";
const LIBRARY_WIDTH_FILE: &str = "library-tree-width.json";
const LOCAL_SHELL_FILE: &str = "local-shell.json";
const TERMINAL_CONTRAST_FILE: &str = "terminal-contrast.json";
const TERMINAL_PALETTE_FILE: &str = "terminal-colors.json";
const CTRL_V_PASTE_FILE: &str = "terminal-ctrl-v-paste.json";
const SETTINGS_FILE: &str = "settings.json";
const RECENT_LIMIT: usize = 50;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Settings {
    pub powershell: bool,
    pub show_recent: bool,
    pub remember_recent: bool,
    pub confirm_close: bool,
    pub font_size: i32,
    pub contrast: bool,
    pub gpu_rendering: bool,
    pub ctrl_v_paste: bool,
    pub right_click_paste: bool,
    pub alternate_scroll: bool,
    pub ssh_port: u16,
    pub monitor_new_sessions: bool,
    pub download_folder: Option<PathBuf>,
    pub follow_directory: bool,
    pub auto_number_downloads: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            powershell: false,
            show_recent: true,
            remember_recent: true,
            confirm_close: true,
            font_size: 16,
            contrast: true,
            gpu_rendering: false,
            ctrl_v_paste: true,
            right_click_paste: true,
            alternate_scroll: true,
            ssh_port: 22,
            monitor_new_sessions: true,
            download_folder: None,
            follow_directory: false,
            auto_number_downloads: false,
        }
    }
}

pub(crate) const FONT_SIZE_RANGE: std::ops::RangeInclusive<i32> = 10..=32;

thread_local! {
    static SETTINGS: RefCell<Settings> = RefCell::new(
        app_dir().as_deref().map_or_else(Settings::default, load_settings)
    );
}

fn load_settings(dir: &Path) -> Settings {
    if let Some(value) = read_preference(dir, SETTINGS_FILE) {
        if let Ok(mut settings) = serde_json::from_value::<Settings>(value) {
            if !FONT_SIZE_RANGE.contains(&settings.font_size) {
                settings.font_size = Settings::default().font_size;
            }
            if settings.ssh_port == 0 {
                settings.ssh_port = 22;
            }
            settings.download_folder = settings.download_folder.filter(|path| path.is_absolute());
            return settings;
        }
    }
    let boolean = |file, default| {
        read_preference(dir, file)
            .and_then(|value| value.as_bool())
            .unwrap_or(default)
    };
    Settings {
        powershell: boolean(LOCAL_SHELL_FILE, false),
        contrast: boolean(TERMINAL_CONTRAST_FILE, true),
        ctrl_v_paste: boolean(CTRL_V_PASTE_FILE, true),
        download_folder: load_from_dir(dir),
        ..Settings::default()
    }
}

pub(crate) fn settings<R>(read: impl FnOnce(&Settings) -> R) -> R {
    SETTINGS.with(|value| read(&value.borrow()))
}

pub(crate) fn save_settings(value: Settings) -> Result<(), String> {
    if let Some(folder) = &value.download_folder {
        if settings(|previous| previous.download_folder.as_ref() != Some(folder)) {
            validate_target(folder)?;
        }
    }
    let dir =
        app_dir().ok_or_else(|| "Windows 사용자 설정 폴더를 찾을 수 없습니다.".to_string())?;
    let json = serde_json::to_value(&value).map_err(|error| error.to_string())?;
    write_preference(&dir, SETTINGS_FILE, &json)?;
    SETTINGS.with(|current| current.replace(value));
    Ok(())
}

/// Returns the persisted download directory, if present and valid.
pub fn saved_download_folder() -> Option<PathBuf> {
    settings(|value| value.download_folder.clone())
}

/// Persists `path` as the user's download directory.
pub fn save_download_folder(path: &Path) -> Result<(), String> {
    let mut value = settings(Clone::clone);
    value.download_folder = Some(path.to_owned());
    save_settings(value)
}

pub fn recent_sessions() -> Vec<String> {
    recent(RECENT_FILE)
}

pub fn recent_presets() -> Vec<String> {
    recent(RECENT_PRESETS_FILE)
}

fn recent(file: &str) -> Vec<String> {
    app_dir()
        .and_then(|dir| read_preference(&dir, file))
        .and_then(|value| value.as_array().cloned())
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .filter(|id| !id.is_empty() && id.len() <= 128)
        .take(RECENT_LIMIT)
        .collect()
}

pub fn remember_session(id: &str) {
    remember(RECENT_FILE, id);
}

pub fn remember_preset(id: &str) {
    remember(RECENT_PRESETS_FILE, id);
}

fn remember(file: &str, id: &str) {
    if !settings(|value| value.remember_recent) {
        return;
    }
    let Some(dir) = app_dir() else { return };
    let mut recent = recent(file);
    if recent.first().is_some_and(|first| first == id) {
        return;
    }
    recent.retain(|previous| previous != id);
    recent.insert(0, id.to_owned());
    recent.truncate(RECENT_LIMIT);
    let _ = write_preference(&dir, file, &serde_json::json!(recent));
}

pub fn forget_recent(id: &str, preset: bool) -> Result<(), String> {
    let dir = app_dir().ok_or("최근 기록을 저장할 위치를 찾을 수 없습니다.")?;
    let file = if preset {
        RECENT_PRESETS_FILE
    } else {
        RECENT_FILE
    };
    let mut items = recent(file);
    items.retain(|item| item != id);
    write_preference(&dir, file, &serde_json::json!(items))
}

pub fn library_tree_width() -> i32 {
    app_dir()
        .and_then(|dir| read_preference(&dir, LIBRARY_WIDTH_FILE))
        .and_then(|width| width.as_i64())
        .unwrap_or(228)
        .clamp(155, 540) as i32
}

pub fn save_library_tree_width(width: i32) {
    if let Some(dir) = app_dir() {
        let _ = write_preference(
            &dir,
            LIBRARY_WIDTH_FILE,
            &serde_json::json!(width.clamp(155, 540)),
        );
    }
}

fn app_dir() -> Option<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    if !local.is_absolute() {
        return None;
    }
    Some(local.join("Harbor SSH").join("native"))
}

pub fn terminal_palette() -> Option<serde_json::Value> {
    read_preference(&app_dir()?, TERMINAL_PALETTE_FILE)
}

pub fn save_terminal_palette(value: &serde_json::Value) -> Result<(), String> {
    let dir =
        app_dir().ok_or_else(|| "Windows 사용자 설정 폴더를 찾을 수 없습니다.".to_string())?;
    write_preference(&dir, TERMINAL_PALETTE_FILE, value)
}

fn validate_target(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("path must be absolute".to_string());
    }
    match fs::metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err("path is not a directory".to_string()),
        Err(e) => Err(format!("cannot access directory: {e}")),
    }
}

fn load_from_dir(dir: &Path) -> Option<PathBuf> {
    let stored = read_preference(dir, FILE_NAME)?;
    let path = PathBuf::from(stored.as_str()?);
    // The persisted destination can be on a disconnected drive.
    path.is_absolute().then_some(path)
}

fn read_preference(dir: &Path, name: &str) -> Option<serde_json::Value> {
    let file_path = dir.join(name);
    let meta = fs::metadata(&file_path).ok()?;
    if !meta.is_file() || meta.len() > MAX_JSON_BYTES {
        return None;
    }
    let file = File::open(&file_path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_JSON_BYTES + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_JSON_BYTES {
        return None;
    }
    serde_json::from_slice(&buf).ok()
}

#[cfg(test)]
fn save_to_dir(dir: &Path, path: &Path) -> Result<(), String> {
    validate_target(path)?;
    let path_str = path
        .to_str()
        .ok_or_else(|| "path is not valid Unicode".to_string())?;
    write_preference(dir, FILE_NAME, &serde_json::json!(path_str))
}

fn write_preference(dir: &Path, name: &str, value: &serde_json::Value) -> Result<(), String> {
    let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    let bytes = json.as_bytes();
    if bytes.len() as u64 > MAX_JSON_BYTES {
        return Err("serialized path exceeds size limit".to_string());
    }

    fs::create_dir_all(dir).map_err(|e| format!("cannot create app dir: {e}"))?;

    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!("{name}.{pid}.{seq}.tmp");
    let tmp_path = dir.join(tmp_name);
    let final_path = dir.join(name);

    let mut tmp: File = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp_path)
        .map_err(|e| format!("cannot create temp file: {e}"))?;

    let write_result = (|| -> Result<(), String> {
        tmp.write_all(bytes)
            .map_err(|e| format!("write failed: {e}"))?;
        tmp.sync_all().map_err(|e| format!("sync failed: {e}"))?;
        Ok(())
    })();

    drop(tmp);

    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    replace_file(&tmp_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("rename failed: {e}")
    })
}

fn replace_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    let src_w = wide(src.as_os_str());
    let dst_w = wide(dst.as_os_str());
    let flags = MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH;
    let ok = unsafe { MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), flags) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let mut v: Vec<u16> = s.encode_wide().collect();
    v.push(0);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let base = std::env::temp_dir();
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let p = base.join(format!(
            "harbor-prefs-test-{tag}-{}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn roundtrip_unicode() {
        let root = temp_root("unicode");
        let app = root.join("app");
        let target = root.join("Downloads \u{65e5}\u{672c}\u{8a9e}");
        fs::create_dir_all(&target).unwrap();
        save_to_dir(&app, &target).unwrap();
        let loaded = load_from_dir(&app).expect("load");
        assert_eq!(loaded, target);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn overwrite_existing() {
        let root = temp_root("overwrite");
        let app = root.join("app");
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        save_to_dir(&app, &a).unwrap();
        save_to_dir(&app, &b).unwrap();
        assert_eq!(load_from_dir(&app).unwrap(), b);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn malformed_and_missing() {
        let root = temp_root("malformed");
        let app = root.join("app");
        fs::create_dir_all(&app).unwrap();
        assert!(load_from_dir(&app).is_none());
        let f = app.join(FILE_NAME);
        fs::write(&f, b"{not json").unwrap();
        assert!(load_from_dir(&app).is_none());
        fs::write(&f, b"\"relative\\path\"").unwrap();
        assert!(load_from_dir(&app).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn consolidated_settings_read_legacy_then_use_saved_values() {
        let root = temp_root("settings");
        let downloads = root.join("Downloads");
        for (name, value) in [
            (LOCAL_SHELL_FILE, serde_json::json!(true)),
            (TERMINAL_CONTRAST_FILE, serde_json::json!(false)),
            (CTRL_V_PASTE_FILE, serde_json::json!(false)),
            (FILE_NAME, serde_json::json!(&downloads)),
        ] {
            write_preference(&root, name, &value).unwrap();
        }
        let mut settings = load_settings(&root);
        assert!(settings.powershell);
        assert!(!settings.contrast);
        assert!(!settings.ctrl_v_paste);
        assert!(settings.alternate_scroll);
        assert_eq!(settings.download_folder.as_ref(), Some(&downloads));
        settings.ssh_port = 2201;
        settings.font_size = 21;
        settings.follow_directory = true;
        settings.download_folder = None;
        write_preference(
            &root,
            SETTINGS_FILE,
            &serde_json::to_value(settings).unwrap(),
        )
        .unwrap();
        let settings = load_settings(&root);
        assert_eq!(settings.ssh_port, 2201);
        assert_eq!(settings.font_size, 21);
        assert!(settings.follow_directory);
        assert!(settings.download_folder.is_none());
        for file in [
            LOCAL_SHELL_FILE,
            TERMINAL_CONTRAST_FILE,
            CTRL_V_PASTE_FILE,
            FILE_NAME,
            SETTINGS_FILE,
        ] {
            fs::remove_file(root.join(file)).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
