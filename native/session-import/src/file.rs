use std::{fs::File, io::Read, path::Path};

use crate::{decoding, preview, Outcome};
use serde_json::{json, Value};

const LIMIT: u64 = 64 * 1024 * 1024;
const SIZE_ERROR: &str = "64 MiB 이하의 세션 파일을 선택하세요.";
const INVALID: &str =
    "Harbor SSH JSON, MobaXterm 북마크 또는 WindTerm의 user.sessions 파일을 선택하세요.";

/// Preview a selected file without applying changes to the session library.
pub fn preview_file(path: &Path) -> Result<Value, String> {
    let file = File::open(path).map_err(|e| format!("파일을 열 수 없습니다. {e}"))?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > LIMIT {
        return Err(SIZE_ERROR.into());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err(SIZE_ERROR.into());
    }
    let name = path.file_name().ok_or(INVALID)?.to_string_lossy();
    file_preview(&decoding::decode(&bytes), &name)
}

fn result(outcome: Outcome) -> Result<Value, String> {
    match outcome {
        Outcome::Ok(mut envelope) => Ok(envelope["result"].take()),
        Outcome::Domain("missing-sessions") => Err("WindTerm 세션 목록을 찾을 수 없습니다.".into()),
        Outcome::Domain(_) => Err(INVALID.into()),
        Outcome::Fatal => Err("세션 파일을 처리할 수 없습니다.".into()),
    }
}

fn file_preview(text: &str, filename: &str) -> Result<Value, String> {
    if text.trim_start().starts_with('{') {
        if let Ok(mut archive) = serde_json::from_str::<Value>(text) {
            if archive["format"] == "harbor-ssh.sessions" {
                if archive["version"] != 1 {
                    return Err("이 버전의 Harbor SSH에서 열 수 없는 세션 백업입니다.".into());
                }
                if !archive["folders"].is_array() || !archive["sessions"].is_array() {
                    return Err("세션 백업 파일의 형식이 올바르지 않습니다.".into());
                }
                return Ok(json!({
                    "source": "Harbor SSH",
                    "filename": filename,
                    "rows": archive["sessions"].take(),
                    "archiveFolders": archive["folders"].take(),
                    "skipped": 0
                }));
            }
        }
    }
    let mut value = match preview::import(text, filename) {
        Outcome::Fatal => {
            let Some(first) = replace_unpaired(text, '\u{e000}') else {
                return Err("세션 파일을 처리할 수 없습니다.".into());
            };
            // Two different markers distinguish affected fields from legitimate
            // private-use characters, including ones originally written as JSON escapes.
            let mut a = result(preview::import(&first, filename))?;
            drop(first);
            let second = replace_unpaired(text, '\u{e001}').ok_or(INVALID)?;
            let b = result(preview::import(&second, filename))?;
            let rows = a["rows"].as_array_mut().ok_or(INVALID)?;
            let other = b["rows"].as_array().ok_or(INVALID)?;
            if rows.len() != other.len() {
                return Err(INVALID.into());
            }
            let original_len = rows.len();
            let mut right = other.iter();
            rows.retain(|row| Some(row) == right.next());
            let skipped = original_len - rows.len();
            a["skipped"] = json!(a["skipped"].as_u64().unwrap_or(0) + skipped as u64);
            a["unicodeSkipped"] = json!(skipped);
            a
        }
        other => result(other)?,
    };
    value["filename"] = json!(filename);
    Ok(value)
}

// JSON permits unpaired UTF-16 escapes. Rust strings cannot represent them.
// Skip escaped backslashes and valid pairs while scanning JSON string bodies.
fn replace_unpaired(input: &str, replacement: char) -> Option<String> {
    let bytes = input.as_bytes();
    let code_unit = |i: usize| -> Option<u16> {
        let escape = bytes.get(i..i + 6)?;
        if !escape.starts_with(b"\\u") {
            return None;
        }
        u16::from_str_radix(std::str::from_utf8(&escape[2..]).ok()?, 16).ok()
    };
    let (mut in_string, mut i, mut start) = (false, 0, 0);
    let mut output = String::new();
    while i < bytes.len() {
        if bytes[i] == b'"' {
            in_string = !in_string;
            i += 1;
            continue;
        }
        if !in_string || bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        let Some(unit) = code_unit(i) else {
            i += 2;
            continue;
        };
        if (0xd800..=0xdbff).contains(&unit)
            && code_unit(i + 6).is_some_and(|v| (0xdc00..=0xdfff).contains(&v))
        {
            i += 12;
            continue;
        }
        if (0xd800..=0xdfff).contains(&unit) {
            output.push_str(&input[start..i]);
            output.push(replacement);
            start = i + 6;
        }
        i += 6;
    }
    if start == 0 {
        return None;
    }
    output.push_str(&input[start..]);
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harbor_archive_previews_empty_folders_and_checks_version() {
        let backup =
            r#"{"format":"harbor-ssh.sessions","version":1,"folders":[["Empty"]],"sessions":[]}"#;
        let preview = file_preview(backup, "backup.json").unwrap();
        assert_eq!(preview["source"], "Harbor SSH");
        assert_eq!(preview["rows"], json!([]));
        assert_eq!(preview["archiveFolders"], json!([["Empty"]]));
        assert!(file_preview(
            &backup.replace("\"version\":1", "\"version\":2"),
            "backup.json"
        )
        .is_err());
    }

    #[test]
    fn unusable_host_does_not_hide_other_sessions() {
        let value = file_preview(r#"[{"session.protocol":"SSH","session.target":"bad\ud800.example"},{"session.protocol":"SSH","session.target":"ok.example","comment":"\udc00"},{"session.protocol":"SSH","session.target":"\ue000.example","session.label":"\ud83d\ude80"}]"#, "user.sessions").unwrap();
        assert_eq!(value["rows"].as_array().unwrap().len(), 2);
        assert_eq!(value["rows"][0]["host"], "ok.example");
        assert_eq!(value["rows"][1]["name"], "🚀");
        assert_eq!(value["rows"][1]["host"], "\u{e000}.example");
        assert_eq!(value["unicodeSkipped"], 1);
        assert_eq!(value["skipped"], 1);
    }
}
