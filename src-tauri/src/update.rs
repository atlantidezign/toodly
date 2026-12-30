//! Aggiornamento dell'app (solo desktop). Il controllo parte solo quando lo chiede l'utente
//! (Impostazioni → Applicazione): confronta l'ultima release pubblicata su GitHub con la versione
//! in esecuzione. L'installazione usa `tauri-plugin-updater` con il `latest.json` allegato alla
//! release; il pacchetto si installa solo se la firma corrisponde a `plugins.updater.pubkey` di
//! `tauri.conf.json` (docs/UPDATES.md).

#![cfg_attr(mobile, allow(dead_code, unused_imports))]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::AppHandle;

/// Deve coincidere con `plugins.updater.endpoints` di `tauri.conf.json` (lo controlla un test).
const REPO: &str = "atlantidezign/toodly";

#[derive(Serialize, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// "available" | "up-to-date" | "none" (nessuna release) | "offline" | "error"
    status: &'static str,
    version: Option<String>,
    url: Option<String>,
    /// "RATE_LIMIT" | "BAD_ANSWER" | "HTTP <codice>"
    error: Option<String>,
    /// Perché l'installazione dall'app non è possibile ("NO_KEY" | "LINUX_PACKAGE"); None = possibile.
    blocker: Option<&'static str>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: Option<String>,
}

fn parse_version(text: &str) -> Option<Vec<u64>> {
    let core = text.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    core.split('.').map(|p| p.parse().ok()).collect()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(mut a), Some(mut b)) => {
            let len = a.len().max(b.len());
            a.resize(len, 0);
            b.resize(len, 0);
            a > b
        }
        _ => false,
    }
}

fn failed(error: impl Into<String>) -> Check {
    Check { status: "error", error: Some(error.into()), ..Default::default() }
}

/// Traduce la risposta dell'API di GitHub nello stato mostrato in Impostazioni.
fn classify(current: &str, status: u16, body: &str) -> Check {
    match status {
        200 => {
            let Ok(release) = serde_json::from_str::<Release>(body) else { return failed("BAD_ANSWER") };
            if parse_version(&release.tag_name).is_none() {
                return failed("BAD_ANSWER");
            }
            let page = format!("https://github.com/{REPO}/releases");
            let url = release.html_url.filter(|u| u.starts_with(&format!("https://github.com/{REPO}/"))).unwrap_or(page);
            Check {
                status: if is_newer(&release.tag_name, current) { "available" } else { "up-to-date" },
                version: Some(release.tag_name.trim().trim_start_matches(['v', 'V']).to_string()),
                url: Some(url),
                ..Default::default()
            }
        }
        // nessuna release pubblicata (bozze e pre-release non contano)
        404 => Check { status: "none", ..Default::default() },
        403 | 429 => failed("RATE_LIMIT"),
        other => failed(format!("HTTP {other}")),
    }
}

#[cfg(desktop)]
mod desktop {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use tauri::Emitter;
    #[cfg(target_os = "linux")]
    use tauri::Manager;
    use tauri_plugin_updater::UpdaterExt;

    static BUSY: AtomicBool = AtomicBool::new(false);

    #[derive(Serialize, Clone)]
    struct Progress {
        /// "downloading" | "installing" | "failed"
        state: &'static str,
        percent: Option<u8>,
    }

    fn progress(app: &AppHandle, state: &'static str, percent: Option<u8>) {
        let _ = app.emit("update-progress", Progress { state, percent });
    }

    fn blocker(app: &AppHandle) -> Option<&'static str> {
        let key = app.config().plugins.0.get("updater").and_then(|u| u.get("pubkey")).and_then(Value::as_str);
        if key.map(str::trim).unwrap_or("").is_empty() {
            return Some("NO_KEY");
        }
        // su Linux si può sostituire da sé solo l'AppImage
        #[cfg(target_os = "linux")]
        if app.env().appimage.is_none() {
            return Some("LINUX_PACKAGE");
        }
        None
    }

    fn request() -> Check {
        let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
        let response = ureq::get(&url)
            .set("Accept", "application/vnd.github+json")
            .set("User-Agent", "toodly-update-check")
            .timeout(Duration::from_secs(20))
            .call();
        let current = env!("CARGO_PKG_VERSION");
        match response {
            Ok(r) => {
                let status = r.status();
                match r.into_string() {
                    Ok(body) => classify(current, status, &body),
                    Err(_) => failed("BAD_ANSWER"),
                }
            }
            Err(ureq::Error::Status(status, _)) => classify(current, status, ""),
            Err(_) => Check { status: "offline", ..Default::default() },
        }
    }

    pub async fn check(app: AppHandle) -> Result<Check, String> {
        let mut state = tauri::async_runtime::spawn_blocking(request).await.map_err(|e| e.to_string())?;
        state.blocker = blocker(&app);
        Ok(state)
    }

    async fn run(app: &AppHandle) -> Result<(), String> {
        let updater = app.updater().map_err(|e| e.to_string())?;
        let update = updater.check().await.map_err(|e| e.to_string())?.ok_or("NO_UPDATE")?;

        progress(app, "downloading", None);
        let (mut done, mut last) = (0u64, None);
        let bytes = update
            .download(
                |chunk, total| {
                    done += chunk as u64;
                    let percent = total.filter(|t| *t > 0).map(|t| (done * 100 / t).min(100) as u8);
                    if percent != last {
                        last = percent;
                        progress(app, "downloading", percent);
                    }
                },
                || {},
            )
            .await
            .map_err(|e| e.to_string())?;
        progress(app, "installing", None);

        // la nota aperta va salvata prima: su Windows l'installer chiude il processo subito
        let (tx, rx) = std::sync::mpsc::channel();
        crate::memos::commands::save_then(app, move || {
            let _ = tx.send(());
        });
        let _ = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10))).await;

        crate::windows::prepare_exit(app);
        if let Err(e) = update.install(bytes) {
            crate::windows::cancel_exit(app);
            return Err(e.to_string());
        }
        app.restart()
    }

    pub async fn install(app: AppHandle) -> Result<(), String> {
        if let Some(reason) = blocker(&app) {
            return Err(reason.into());
        }
        if BUSY.swap(true, Ordering::SeqCst) {
            return Err("BUSY".into());
        }
        let result = run(&app).await;
        BUSY.store(false, Ordering::SeqCst);
        if result.is_err() {
            progress(&app, "failed", None);
        }
        result
    }
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Check, String> {
    #[cfg(desktop)]
    return desktop::check(app).await;
    #[cfg(mobile)]
    {
        let _ = app;
        Err("UNSUPPORTED".into())
    }
}

/// Scarica l'aggiornamento firmato, lo installa e riavvia toodly.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    #[cfg(desktop)]
    return desktop::install(app).await;
    #[cfg(mobile)]
    {
        let _ = app;
        Err("UNSUPPORTED".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert!(is_newer("v1.6.2", "1.6.1"));
        assert!(is_newer("1.7", "1.6.9"));
        assert!(is_newer("v1.10.0", "1.9.0"));
        assert!(!is_newer("1.6.1", "1.6.1"));
        assert!(!is_newer("v1.6.0", "1.6.1"));
        assert!(!is_newer("nightly", "1.6.1"));
    }

    #[test]
    fn answers_become_states() {
        let body = |tag: &str, url: &str| format!(r#"{{"tag_name":"{tag}","html_url":"{url}"}}"#);
        let newer = classify("1.6.1", 200, &body("v1.7.0", "https://github.com/atlantidezign/toodly/releases/tag/v1.7.0"));
        assert_eq!(newer.status, "available");
        assert_eq!(newer.version.as_deref(), Some("1.7.0"));
        assert_eq!(newer.url.as_deref(), Some("https://github.com/atlantidezign/toodly/releases/tag/v1.7.0"));
        assert_eq!(classify("1.6.1", 200, &body("v1.6.1", "x")).status, "up-to-date");
        assert_eq!(classify("1.6.1", 404, "").status, "none");
        assert_eq!(classify("1.6.1", 403, "").error.as_deref(), Some("RATE_LIMIT"));
        assert_eq!(classify("1.6.1", 500, "").status, "error");
        assert_eq!(classify("1.6.1", 200, "<html>").status, "error");
    }

    #[test]
    fn release_links_stay_on_the_repository() {
        let c = classify("1.6.1", 200, r#"{"tag_name":"v9.0.0","html_url":"https://evil.example/x"}"#);
        assert_eq!(c.url.as_deref(), Some("https://github.com/atlantidezign/toodly/releases"));
    }

    #[test]
    fn config_points_at_the_same_repository() {
        let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(
            conf["plugins"]["updater"]["endpoints"][0],
            format!("https://github.com/{REPO}/releases/latest/download/latest.json")
        );
    }
}
