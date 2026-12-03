use std::{
    fs,
    io::Cursor,
    path::PathBuf,
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use regex::Regex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{io::AsyncReadExt, process::Command, sync::oneshot};

use crate::{games, storage, store};

const STEAMCMD_ZIP: &str = "https://steamcdn-a.akamaihd.net/client/installer/steamcmd.zip";

static PROGRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"progress:\s*([0-9.]+)\s*\((\d+)\s*/\s*(\d+)\)").unwrap());
static STAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Update state \(0x[0-9a-f]+\)\s*([a-z ]+),").unwrap());

#[derive(Default)]
pub struct Downloads {
    cancel: Mutex<Option<oneshot::Sender<()>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    app_id: u32,
    lang: String,
    username: Option<String>,
    password: Option<String>,
    guard_code: Option<String>,
}

impl Request {
    fn has_account(&self) -> bool {
        let user = self.username.as_deref().unwrap_or("");
        let pass = self.password.as_deref().unwrap_or("");
        !user.is_empty() && !pass.is_empty()
    }
}

#[derive(Serialize, Clone)]
struct Progress {
    percent: f64,
    done: u64,
    total: u64,
    stage: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Finished {
    ok: bool,
    code: String,
    app_id: u32,
}

fn tool_path() -> PathBuf {
    let dir = storage::data_dir().join("steamcmd");
    if cfg!(windows) {
        dir.join("steamcmd.exe")
    } else {
        dir.join("steamcmd.sh")
    }
}

fn stage(app: &AppHandle, name: &str) {
    let _ = app.emit(
        "download-progress",
        Progress {
            percent: 0.0,
            done: 0,
            total: 0,
            stage: name.to_string(),
        },
    );
}

/// Makes sure we have a SteamCMD binary. On Windows it is fetched from Valve
/// on first use, elsewhere we expect it on PATH.
async fn ensure_tool(app: &AppHandle) -> Result<PathBuf, String> {
    let path = tool_path();
    if path.exists() {
        return Ok(path);
    }
    if !cfg!(windows) {
        return Ok(PathBuf::from("steamcmd"));
    }

    stage(app, "tool");
    let bytes = reqwest::get(STEAMCMD_ZIP)
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| "network".to_string())?
        .bytes()
        .await
        .map_err(|_| "network".to_string())?;

    let target = path.parent().map(PathBuf::from).unwrap_or_default();
    fs::create_dir_all(&target).map_err(|_| "tool".to_string())?;
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "tool".to_string())?;
    archive.extract(&target).map_err(|_| "tool".to_string())?;

    if path.exists() {
        Ok(path)
    } else {
        Err("tool".to_string())
    }
}

fn classify(line: &str) -> Option<&'static str> {
    let low = line.to_lowercase();
    if low.contains("invalid password") {
        Some("bad_password")
    } else if low.contains("two-factor") || low.contains("steam guard") || low.contains("logon denied") {
        Some("guard")
    } else if low.contains("no subscription") {
        Some("not_owned")
    } else if low.contains("rate limit") {
        Some("rate")
    } else if low.contains("error!") || low.contains("failed") {
        Some("failed")
    } else {
        None
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

async fn run(
    app: &AppHandle,
    req: &Request,
    mut cancel: oneshot::Receiver<()>,
) -> Result<(), String> {
    let tool = ensure_tool(app).await?;
    let root = PathBuf::from(storage::load_settings().install_dir);
    let target = root.join(req.app_id.to_string());
    fs::create_dir_all(&target).map_err(|_| "disk".to_string())?;

    let mut cmd = Command::new(&tool);
    cmd.arg("+force_install_dir").arg(&target);
    if req.has_account() {
        cmd.arg("+login")
            .arg(req.username.as_deref().unwrap_or(""))
            .arg(req.password.as_deref().unwrap_or(""));
        if let Some(code) = req.guard_code.as_deref().filter(|c| !c.is_empty()) {
            cmd.arg(code);
        }
    } else {
        cmd.args(["+login", "anonymous"]);
    }
    cmd.arg("+app_update")
        .arg(req.app_id.to_string())
        .arg("validate")
        .arg("+quit");
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let mut child = cmd.spawn().map_err(|_| "tool".to_string())?;
    let mut stdout = child.stdout.take().ok_or_else(|| "tool".to_string())?;

    stage(app, "starting");

    let mut chunk = [0u8; 4096];
    let mut pending = String::new();
    let mut installed = false;
    let mut error: Option<&'static str> = None;

    loop {
        tokio::select! {
            _ = &mut cancel => {
                let _ = child.kill().await;
                return Err("cancelled".to_string());
            }
            read = stdout.read(&mut chunk) => {
                let n = read.map_err(|_| "failed".to_string())?;
                if n == 0 {
                    break;
                }
                pending.push_str(&String::from_utf8_lossy(&chunk[..n]));

                // steamcmd redraws its progress line with \r, so split on both
                while let Some(pos) = pending.find(|c| c == '\n' || c == '\r') {
                    let raw: String = pending.drain(..=pos).collect();
                    let line = raw.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let _ = app.emit("download-log", line.to_string());

                    if let Some(caps) = PROGRESS.captures(line) {
                        let stage_name = STAGE
                            .captures(line)
                            .map(|s| s[1].trim().to_string())
                            .unwrap_or_else(|| "downloading".to_string());
                        let _ = app.emit("download-progress", Progress {
                            percent: caps[1].parse().unwrap_or(0.0),
                            done: caps[2].parse().unwrap_or(0),
                            total: caps[3].parse().unwrap_or(0),
                            stage: stage_name,
                        });
                    }
                    if line.contains("fully installed") {
                        installed = true;
                    }
                    if let Some(code) = classify(line) {
                        if error.is_none() || error == Some("failed") {
                            error = Some(code);
                        }
                    }
                }
            }
        }
    }

    let _ = child.wait().await;
    if installed {
        Ok(())
    } else {
        Err(error.unwrap_or("failed").to_string())
    }
}

async fn finish(req: &Request, target: PathBuf) {
    // the library entry is nice to have, don't fail the whole download over it
    let info = store::fetch_info(req.app_id, &req.lang).await.ok();
    let entry = storage::Entry {
        app_id: req.app_id,
        name: info
            .as_ref()
            .map(|i| i.name.clone())
            .unwrap_or_else(|| format!("App {}", req.app_id)),
        image: info.map(|i| i.image).unwrap_or_default(),
        dir: target.to_string_lossy().into_owned(),
        installed_at: now(),
        size: games::dir_size(&target),
    };
    let _ = storage::upsert_entry(entry);
}

#[tauri::command]
pub async fn start_download(
    app: AppHandle,
    state: State<'_, Downloads>,
    req: Request,
) -> Result<(), String> {
    if state.cancel.lock().unwrap().is_some() {
        return Err("busy".to_string());
    }

    // Anonymous logins can only ever fetch free apps. For anything with a
    // price we insist on an account, which Steam will check for ownership.
    let info = store::fetch_info(req.app_id, "en").await?;
    if !info.is_free && !req.has_account() {
        return Err("paid".to_string());
    }

    let (tx, rx) = oneshot::channel();
    *state.cancel.lock().unwrap() = Some(tx);

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let outcome = run(&handle, &req, rx).await;

        handle.state::<Downloads>().cancel.lock().unwrap().take();

        let payload = match outcome {
            Ok(()) => {
                let target = PathBuf::from(storage::load_settings().install_dir)
                    .join(req.app_id.to_string());
                finish(&req, target).await;
                Finished { ok: true, code: String::new(), app_id: req.app_id }
            }
            Err(code) => Finished { ok: false, code, app_id: req.app_id },
        };
        let _ = handle.emit("download-done", payload);
    });

    Ok(())
}

#[tauri::command]
pub fn cancel_download(state: State<'_, Downloads>) {
    if let Some(tx) = state.cancel.lock().unwrap().take() {
        let _ = tx.send(());
    }
}
