use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const CACHE_TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McVersionEntry {
    pub id: String,
    pub version_type: String,
    pub release_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoaderVersionEntry {
    pub version: String,
    pub stable: bool,
    pub recommended: bool,
}

fn fetch_cached_json(cache_name: &str, url: &str) -> Result<Value, String> {
    let path: PathBuf = crate::cache_dir().join(cache_name);
    let fresh = fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|age| age < CACHE_TTL)
        .unwrap_or(false);

    if fresh {
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                return Ok(val);
            }
        }
    }

    match crate::run_curl_get_text(url, None) {
        Ok((200..=299, body)) => {
            let val: Value =
                serde_json::from_str(&body).map_err(|e| format!("JSON inválido de {url}: {e}"))?;
            let _ = fs::write(&path, &body);
            Ok(val)
        }
        Ok((code, _)) => {
            // Fall back to stale cache if available
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(val) = serde_json::from_str::<Value>(&text) {
                    return Ok(val);
                }
            }
            Err(format!("Error HTTP {code} consultando {url}"))
        }
        Err(e) => {
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(val) = serde_json::from_str::<Value>(&text) {
                    return Ok(val);
                }
            }
            Err(e)
        }
    }
}

pub fn parse_mc_manifest(val: &Value, include_snapshots: bool) -> Vec<McVersionEntry> {
    let mut out = Vec::new();
    if let Some(arr) = val.get("versions").and_then(|v| v.as_array()) {
        for item in arr {
            let vtype = item.get("type").and_then(|t| t.as_str()).unwrap_or("");
            let keep = if include_snapshots {
                vtype == "release" || vtype == "snapshot"
            } else {
                vtype == "release"
            };
            if !keep {
                continue;
            }
            let id = item.get("id").and_then(|s| s.as_str()).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let release_time = item
                .get("releaseTime")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            out.push(McVersionEntry {
                id: id.to_string(),
                version_type: vtype.to_string(),
                release_time,
            });
        }
    }
    out
}

pub fn filter_prism_loader_index(val: &Value, mc_version: &str) -> Vec<LoaderVersionEntry> {
    let mut out = Vec::new();
    if let Some(arr) = val.get("versions").and_then(|v| v.as_array()) {
        for item in arr {
            let reqs = item.get("requires").and_then(|r| r.as_array());
            let matches = reqs
                .map(|list| {
                    list.iter().any(|r| {
                        r.get("uid").and_then(|u| u.as_str()) == Some("net.minecraft")
                            && r.get("equals").and_then(|e| e.as_str()) == Some(mc_version)
                    })
                })
                .unwrap_or(false);
            if !matches {
                continue;
            }
            let version = item
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if version.is_empty() {
                continue;
            }
            let recommended = item
                .get("recommended")
                .and_then(|b| b.as_bool())
                .unwrap_or(false);
            out.push(LoaderVersionEntry {
                version,
                stable: true,
                recommended,
            });
        }
    }
    out.sort_by(|a, b| b.recommended.cmp(&a.recommended));
    out
}

pub fn fetch_loader_versions_sync(
    mc_version: &str,
    loader: &str,
) -> Result<Vec<LoaderVersionEntry>, String> {
    let mc = mc_version.trim();
    match loader.trim().to_lowercase().as_str() {
        "vanilla" | "" => Ok(Vec::new()),
        "fabric" => {
            let url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc}");
            let (code, body) = crate::run_curl_get_text(&url, None)?;
            if !(200..=299).contains(&code) {
                return Err(format!("Fabric no disponible para Minecraft {mc} (HTTP {code})"));
            }
            let val: Value =
                serde_json::from_str(&body).map_err(|e| format!("Respuesta Fabric inválida: {e}"))?;
            let mut out = Vec::new();
            if let Some(arr) = val.as_array() {
                for item in arr {
                    let version = item
                        .pointer("/loader/version")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if version.is_empty() {
                        continue;
                    }
                    let stable = item
                        .pointer("/loader/stable")
                        .and_then(|b| b.as_bool())
                        .unwrap_or(false);
                    out.push(LoaderVersionEntry {
                        version,
                        stable,
                        recommended: stable,
                    });
                }
            }
            Ok(out)
        }
        "quilt" => {
            let url = format!("https://meta.quiltmc.org/v3/versions/loader/{mc}");
            let (code, body) = crate::run_curl_get_text(&url, None)?;
            if !(200..=299).contains(&code) {
                return Err(format!("Quilt no disponible para Minecraft {mc} (HTTP {code})"));
            }
            let val: Value =
                serde_json::from_str(&body).map_err(|e| format!("Respuesta Quilt inválida: {e}"))?;
            let mut out = Vec::new();
            if let Some(arr) = val.as_array() {
                for item in arr {
                    let version = item
                        .pointer("/loader/version")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if version.is_empty() {
                        continue;
                    }
                    let stable = !version.contains("beta") && !version.contains("alpha");
                    out.push(LoaderVersionEntry {
                        version,
                        stable,
                        recommended: stable,
                    });
                }
            }
            Ok(out)
        }
        "forge" => {
            let val = fetch_cached_json(
                "forge_index.json",
                "https://meta.prismlauncher.org/v1/net.minecraftforge/index.json",
            )?;
            Ok(filter_prism_loader_index(&val, mc))
        }
        "neoforge" => {
            let val = fetch_cached_json(
                "neoforge_index.json",
                "https://meta.prismlauncher.org/v1/net.neoforged/index.json",
            )?;
            Ok(filter_prism_loader_index(&val, mc))
        }
        other => Err(format!("Loader desconocido: {other}")),
    }
}

#[tauri::command]
pub async fn fetch_mc_versions(include_snapshots: bool) -> Result<Vec<McVersionEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let val = fetch_cached_json(
            "version_manifest_v2.json",
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
        )?;
        Ok(parse_mc_manifest(&val, include_snapshots))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn fetch_loader_versions(
    mc_version: String,
    loader: String,
) -> Result<Vec<LoaderVersionEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || fetch_loader_versions_sync(&mc_version, &loader))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mc_manifest() {
        let manifest: Value = serde_json::from_str(
            r#"{
                "versions": [
                    { "id": "1.21.4", "type": "release", "releaseTime": "2024-12-03T00:00:00+00:00" },
                    { "id": "25w02a", "type": "snapshot", "releaseTime": "2025-01-08T00:00:00+00:00" },
                    { "id": "b1.7.3", "type": "old_beta", "releaseTime": "2011-07-08T00:00:00+00:00" }
                ]
            }"#,
        )
        .unwrap();
        let rel = parse_mc_manifest(&manifest, false);
        assert_eq!(rel.len(), 1);
        assert_eq!(rel[0].id, "1.21.4");

        let with_snap = parse_mc_manifest(&manifest, true);
        assert_eq!(with_snap.len(), 2);
        assert_eq!(with_snap[1].id, "25w02a");
    }

    #[test]
    fn test_filter_prism_loader_index() {
        let idx: Value = serde_json::from_str(
            r#"{
                "versions": [
                    { "version": "47.3.0", "recommended": false, "requires": [{ "uid": "net.minecraft", "equals": "1.20.1" }] },
                    { "version": "47.4.0", "recommended": true, "requires": [{ "uid": "net.minecraft", "equals": "1.20.1" }] },
                    { "version": "52.0.1", "recommended": true, "requires": [{ "uid": "net.minecraft", "equals": "1.21.1" }] }
                ]
            }"#,
        )
        .unwrap();
        let list = filter_prism_loader_index(&idx, "1.20.1");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].version, "47.4.0");
        assert!(list[0].recommended);
    }
}
