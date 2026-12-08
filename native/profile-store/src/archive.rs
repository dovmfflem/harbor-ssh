use std::{collections::HashMap, fs, io, path::Path};

use serde_json::{json, Value};

use crate::{disk, local_forwards, HarborStore, LocalForward};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn folder_path<'a>(by_id: &HashMap<&str, &'a Value>, mut id: &'a str) -> io::Result<Vec<&'a str>> {
    let mut parts = Vec::new();
    while !id.is_empty() {
        let folder = by_id
            .get(id)
            .filter(|_| parts.len() < by_id.len())
            .ok_or_else(|| invalid("저장된 폴더 경로를 읽을 수 없습니다."))?;
        parts.push(
            folder["name"]
                .as_str()
                .ok_or_else(|| invalid("폴더 이름이 없습니다."))?,
        );
        id = folder["parentId"].as_str().unwrap_or("");
    }
    parts.reverse();
    Ok(parts)
}

impl HarborStore {
    pub fn export_sessions(&self, path: &Path) -> io::Result<(usize, usize)> {
        let parent = path
            .parent()
            .ok_or_else(|| invalid("저장 경로가 없습니다."))?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if name
            .trim_end_matches(['.', ' '])
            .eq_ignore_ascii_case("sessions.json")
            && fs::canonicalize(parent)? == fs::canonicalize(self.dir())?
        {
            return Err(invalid("앱의 세션 데이터 파일과 다른 이름으로 저장하세요."));
        }

        let data = self.read()?;
        let folders = data["folders"].as_array().map_or(&[][..], Vec::as_slice);
        let mut by_id = HashMap::new();
        for folder in folders {
            let id = folder["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or_else(|| invalid("저장된 폴더를 읽을 수 없습니다."))?;
            if by_id.insert(id, folder).is_some() {
                return Err(invalid("중복된 폴더 ID가 있습니다."));
            }
        }
        let folder_paths: Vec<_> = folders
            .iter()
            .map(|folder| folder_path(&by_id, folder["id"].as_str().unwrap()))
            .collect::<io::Result<_>>()?;
        let rows: Vec<_> = data["sessions"].as_array()
            .ok_or_else(|| invalid("저장된 세션 목록을 읽을 수 없습니다."))?
            .iter().map(|profile| {
                let host = profile["host"].as_str().filter(|host| !host.is_empty())
                    .ok_or_else(|| invalid("호스트가 없는 저장된 세션이 있습니다."))?;
                let forwards = local_forwards(profile.get("localForwards"))?;
                Ok(json!({
                    "group": folder_path(&by_id, profile["folderId"].as_str().unwrap_or(""))?,
                    "name": profile["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(host),
                    "host": host,
                    "port": profile.get("port").cloned().unwrap_or(json!(22)),
                    "user": profile["user"].as_str().unwrap_or(""),
                    "keyFile": profile["keyFile"].as_str().unwrap_or(""),
                    "monitor": crate::monitors_server(profile),
                    "localForwards": forwards.iter().map(LocalForward::to_value).collect::<Vec<_>>()
                }))
            }).collect::<io::Result<_>>()?;
        let counts = (rows.len(), folder_paths.len());
        disk::write_json(
            path,
            &json!({
                "format": "harbor-ssh.sessions",
                "version": 1,
                "folders": folder_paths,
                "sessions": rows
            }),
        )?;
        Ok(counts)
    }
}
