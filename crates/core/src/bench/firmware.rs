//! Comprobación opcional del firmware Betaflight frente a las releases de GitHub.
//!
//! Nunca corre en segundo plano al abrir el banco: solo cuando el usuario pulsa
//! «Comprobar última versión». Guarda una caché en disco de 24 h para respetar
//! el límite de 60 consultas/h sin credenciales de la API de GitHub. Cometa no
//! flashea nada: enlaza al Betaflight Configurator oficial.

use super::proto;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Últimas versiones conocidas de referencia (13-dic-2026, anexo C §3.10).
pub const REF_LATEST_45: (u8, u8, u8) = (4, 5, 5);
pub const REF_LATEST_GENERAL: (u8, u8, u8) = (26, 12, 2);

pub const RELEASES_URL: &str =
    "https://api.github.com/repos/betaflight/betaflight/releases?per_page=30";
pub const CONFIGURATOR_URL: &str = "https://github.com/betaflight/betaflight-configurator/releases";
/// Vigencia de la caché en disco: 24 horas.
pub const CACHE_TTL_SECS: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseCatalog {
    /// Última versión estable de la rama 4.5.x (ej. `(4, 5, 5)`).
    pub latest_45: Option<(u8, u8, u8)>,
    /// Última versión estable general (ej. `(26, 12, 2)` = `2026.12.2`).
    pub latest_general: Option<(u8, u8, u8)>,
    /// Marca temporal Unix (segundos) de la consulta a GitHub.
    pub fetched_at_unix: u64,
}

impl ReleaseCatalog {
    /// Catálogo de referencia embebido (13-dic-2026), sin acceso a red.
    pub fn reference() -> Self {
        Self {
            latest_45: Some(REF_LATEST_45),
            latest_general: Some(REF_LATEST_GENERAL),
            fetched_at_unix: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub enum FirmwareCheckState {
    #[default]
    NotChecked,
    Checking,
    Checked {
        catalog: ReleaseCatalog,
        from_cache: bool,
    },
    Offline,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmwareComparison {
    /// Versión más nueva dentro de la misma rama (ej. `4.5.3 -> 4.5.5`).
    pub same_branch_update: Option<(u8, u8, u8)>,
    /// Salto mayor a una rama nueva (ej. `4.5.x -> 2026.12.2`).
    pub major_jump: Option<(u8, u8, u8)>,
    /// Salto de API MSP estimado cuando hay salto mayor (ej. `1.46 -> 1.49`).
    pub api_jump: Option<((u8, u8), (u8, u8))>,
}

/// Parsea una etiqueta de release estable de Betaflight (`4.5.5`, `v4.5.5`,
/// `2026.12.2`). Rechaza pre-releases (`-RC1`, `-alpha`, etc.).
pub fn parse_bf_tag(tag: &str) -> Option<(u8, u8, u8)> {
    let clean = tag.trim().trim_start_matches('v');
    if clean.contains('-') {
        return None;
    }
    let mut parts = clean.split('.');
    let raw_major: u16 = parts.next()?.parse().ok()?;
    let minor: u8 = parts.next()?.parse().ok()?;
    let patch: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let major = if raw_major >= 2000 {
        u8::try_from(raw_major - 2000).ok()?
    } else {
        u8::try_from(raw_major).ok()?
    };
    Some((major, minor, patch))
}

/// Extrae del JSON de `GET /repos/betaflight/betaflight/releases` la última
/// estable de la rama 4.5.x y la última estable general.
pub fn parse_releases_json(
    json: &serde_json::Value,
    now_unix: u64,
) -> Result<ReleaseCatalog, String> {
    let arr = json
        .as_array()
        .ok_or("respuesta de GitHub no es una lista")?;
    let mut latest_45: Option<(u8, u8, u8)> = None;
    let mut latest_general: Option<(u8, u8, u8)> = None;
    for item in arr {
        if item["draft"].as_bool().unwrap_or(false) || item["prerelease"].as_bool().unwrap_or(false)
        {
            continue;
        }
        let Some(tag) = item["tag_name"].as_str() else {
            continue;
        };
        let Some(v) = parse_bf_tag(tag) else {
            continue;
        };
        if v.0 == 4 && v.1 == 5 && latest_45.is_none_or(|cur| v > cur) {
            latest_45 = Some(v);
        }
        if latest_general.is_none_or(|cur| v > cur) {
            latest_general = Some(v);
        }
    }
    if latest_45.is_none() && latest_general.is_none() {
        return Err("sin versiones estables en la respuesta de GitHub".into());
    }
    Ok(ReleaseCatalog {
        latest_45,
        latest_general,
        fetched_at_unix: now_unix,
    })
}

/// Compara el firmware instalado contra un catálogo, separando actualización
/// dentro de la misma rama (`4.5.x`) de un salto mayor (`2026.12.x`).
pub fn compare_firmware(
    installed: (u8, u8, u8),
    installed_api: Option<(u8, u8)>,
    catalog: &ReleaseCatalog,
) -> FirmwareComparison {
    let same_branch_update = if installed.0 == 4 && installed.1 == 5 {
        catalog.latest_45.filter(|&v| v > installed)
    } else {
        catalog
            .latest_general
            .filter(|&v| v.0 == installed.0 && v.1 == installed.1 && v > installed)
    };

    let major_jump = catalog.latest_general.filter(|&v| {
        if installed.0 == 4 {
            v.0 > 4
        } else {
            (v.0, v.1) > (installed.0, installed.1)
        }
    });

    let api_jump = major_jump.and_then(|target| {
        let from = installed_api.unwrap_or(if installed.0 == 4 && installed.1 == 5 {
            (1, 46)
        } else {
            (1, 47)
        });
        let to = estimated_api_for(target)?;
        (to > from).then_some((from, to))
    });

    FirmwareComparison {
        same_branch_update,
        major_jump,
        api_jump,
    }
}

fn estimated_api_for(v: (u8, u8, u8)) -> Option<(u8, u8)> {
    if v.0 >= 26 && v.1 >= 12 {
        Some((1, 49))
    } else if v.0 >= 26 {
        Some((1, 48))
    } else if v.0 >= 25 {
        Some((1, 47))
    } else if v.0 == 4 && v.1 == 5 {
        Some((1, 46))
    } else {
        None
    }
}

/// Etiqueta corta de comparación para la UI y el informe.
pub fn summary_line(installed: (u8, u8, u8), cmp: &FirmwareComparison) -> String {
    let cur = proto::version_text(installed);
    match (cmp.same_branch_update, cmp.major_jump) {
        (Some(branch), Some(major)) => format!(
            "{cur} → {} ({})",
            proto::version_text(branch),
            proto::version_text(major)
        ),
        (Some(branch), None) => format!("{cur} → {}", proto::version_text(branch)),
        (None, Some(major)) => format!("{cur} · {}", proto::version_text(major)),
        (None, None) => cur,
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn cache_path() -> PathBuf {
    crate::cred::config_dir().join("betaflight-releases-cache.json")
}

/// Lee la caché en disco si existe y tiene menos de 24 h.
pub fn load_fresh_cache(path: &Path, now_unix: u64) -> Option<ReleaseCatalog> {
    let raw = std::fs::read_to_string(path).ok()?;
    let cat: ReleaseCatalog = serde_json::from_str(&raw).ok()?;
    let age = now_unix.saturating_sub(cat.fetched_at_unix);
    (cat.fetched_at_unix > 0 && age < CACHE_TTL_SECS).then_some(cat)
}

pub fn save_cache(path: &Path, catalog: &ReleaseCatalog) -> Result<(), String> {
    let json = serde_json::to_string_pretty(catalog).map_err(|e| e.to_string())?;
    crate::cred::atomic_write_text(path, &json).map_err(|e| e.to_string())
}

async fn fetch_releases_online() -> Result<ReleaseCatalog, FetchError> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("cometa/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| FetchError::Other(e.to_string()))?;

    let resp = client.get(RELEASES_URL).send().await.map_err(|e| {
        if e.is_connect() || e.is_timeout() || e.is_request() {
            FetchError::Offline
        } else {
            FetchError::Other(e.to_string())
        }
    })?;

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let msg = match code {
            403 | 429 => "GitHub limita las consultas (60/h): inténtalo más tarde.".into(),
            _ => format!("GitHub respondió HTTP {code}"),
        };
        return Err(FetchError::Other(msg));
    }

    let body = resp.bytes().await.map_err(|_| FetchError::Offline)?;
    let json: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| FetchError::Other(e.to_string()))?;
    parse_releases_json(&json, now_unix_secs()).map_err(FetchError::Other)
}

enum FetchError {
    Offline,
    Other(String),
}

/// Estado asíncrono de la consulta a GitHub. No consulta nada hasta pulsar el botón.
#[derive(Clone, Default)]
pub struct FirmwareChecker {
    state: Arc<Mutex<FirmwareCheckState>>,
}

impl FirmwareChecker {
    pub fn state(&self) -> FirmwareCheckState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Lanza la comprobación bajo petición del usuario. Usa la caché de 24 h si
    /// está vigente y `force_refresh == false`.
    pub fn check(&self, force_refresh: bool) {
        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*s, FirmwareCheckState::Checking) {
                return;
            }
            let path = cache_path();
            if !force_refresh {
                if let Some(cat) = load_fresh_cache(&path, now_unix_secs()) {
                    *s = FirmwareCheckState::Checked {
                        catalog: cat,
                        from_cache: true,
                    };
                    return;
                }
            }
            *s = FirmwareCheckState::Checking;
        }
        let state = self.state.clone();
        let _ = std::thread::Builder::new()
            .name("bench-fw-check".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let next = match rt {
                    Ok(rt) => match rt.block_on(fetch_releases_online()) {
                        Ok(cat) => {
                            let _ = save_cache(&cache_path(), &cat);
                            FirmwareCheckState::Checked {
                                catalog: cat,
                                from_cache: false,
                            }
                        }
                        Err(FetchError::Offline) => FirmwareCheckState::Offline,
                        Err(FetchError::Other(e)) => FirmwareCheckState::Error(e),
                    },
                    Err(e) => FirmwareCheckState::Error(e.to_string()),
                };
                *state.lock().unwrap_or_else(|e| e.into_inner()) = next;
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_semver_and_calver_tags_and_rejects_prereleases() {
        assert_eq!(parse_bf_tag("4.5.3"), Some((4, 5, 3)));
        assert_eq!(parse_bf_tag("v4.5.5"), Some((4, 5, 5)));
        assert_eq!(parse_bf_tag("2026.12.2"), Some((26, 12, 2)));
        assert_eq!(parse_bf_tag("2025.12.5"), Some((25, 12, 5)));
        assert_eq!(parse_bf_tag("4.5.5-RC1"), None);
        assert_eq!(parse_bf_tag("2026.12.2-beta"), None);
        assert_eq!(parse_bf_tag("nightly"), None);
    }

    #[test]
    fn parses_github_releases_payload_and_separates_branch_and_major() {
        let json = serde_json::json!([
            {"tag_name": "2026.12.3-RC1", "prerelease": true, "draft": false},
            {"tag_name": "2026.12.2", "prerelease": false, "draft": false},
            {"tag_name": "2026.6.2", "prerelease": false, "draft": false},
            {"tag_name": "4.5.5", "prerelease": false, "draft": false},
            {"tag_name": "4.5.4", "prerelease": false, "draft": false},
            {"tag_name": "4.5.3", "prerelease": false, "draft": false}
        ]);
        let cat = parse_releases_json(&json, 1_797_200_000).unwrap();
        assert_eq!(cat.latest_45, Some((4, 5, 5)));
        assert_eq!(cat.latest_general, Some((26, 12, 2)));

        // 4.5.3 -> actualización en rama 4.5.5 + salto mayor 2026.12.2 (API 1.46 -> 1.49).
        let cmp = compare_firmware((4, 5, 3), Some((1, 46)), &cat);
        assert_eq!(cmp.same_branch_update, Some((4, 5, 5)));
        assert_eq!(cmp.major_jump, Some((26, 12, 2)));
        assert_eq!(cmp.api_jump, Some(((1, 46), (1, 49))));

        // 4.5.5 -> al día en su rama, solo queda salto mayor.
        let cmp455 = compare_firmware((4, 5, 5), Some((1, 46)), &cat);
        assert_eq!(cmp455.same_branch_update, None);
        assert_eq!(cmp455.major_jump, Some((26, 12, 2)));

        // 2026.12.2 -> completamente al día.
        let cmp_latest = compare_firmware((26, 12, 2), Some((1, 49)), &cat);
        assert_eq!(cmp_latest.same_branch_update, None);
        assert_eq!(cmp_latest.major_jump, None);
        assert_eq!(cmp_latest.api_jump, None);
    }

    #[test]
    fn cache_roundtrip_respects_24h_ttl() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bf-cache.json");
        let t0 = 1_800_000_000;
        let cat = ReleaseCatalog {
            latest_45: Some((4, 5, 5)),
            latest_general: Some((26, 12, 2)),
            fetched_at_unix: t0,
        };
        save_cache(&path, &cat).unwrap();
        // 12 h después sigue fresca.
        assert_eq!(load_fresh_cache(&path, t0 + 12 * 3600), Some(cat));
        // 24 h después caduca.
        assert_eq!(load_fresh_cache(&path, t0 + CACHE_TTL_SECS), None);
    }
}
