use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Serialize;

#[derive(Serialize)]
pub struct Exe {
    pub name: String,
    pub path: String,
    pub size: u64,
}

// helpers that ship with most games and are never the thing you want to start
const IGNORED: [&str; 9] = [
    "unins",
    "crashhandler",
    "crashreport",
    "vcredist",
    "vc_redist",
    "dxsetup",
    "dotnet",
    "redist",
    "unitycrash",
];

pub fn dir_size(dir: &Path) -> u64 {
    let Ok(reader) = fs::read_dir(dir) else {
        return 0;
    };
    reader
        .flatten()
        .map(|item| {
            let path = item.path();
            if path.is_dir() {
                dir_size(&path)
            } else {
                item.metadata().map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

fn collect(root: &Path, dir: &Path, depth: u8, found: &mut Vec<Exe>) {
    if depth > 4 {
        return;
    }
    let Ok(reader) = fs::read_dir(dir) else {
        return;
    };
    for item in reader.flatten() {
        let path = item.path();
        let file_name = item.file_name().to_string_lossy().to_lowercase();

        if path.is_dir() {
            if file_name == "steamapps" || file_name.starts_with("_commonredist") {
                continue;
            }
            collect(root, &path, depth + 1, found);
        } else if file_name.ends_with(".exe") && !IGNORED.iter().any(|w| file_name.contains(w)) {
            let shown = path.strip_prefix(root).unwrap_or(&path);
            found.push(Exe {
                name: shown.to_string_lossy().into_owned(),
                path: path.to_string_lossy().into_owned(),
                size: item.metadata().map(|m| m.len()).unwrap_or(0),
            });
        }
    }
}

#[tauri::command]
pub fn find_executables(dir: String) -> Vec<Exe> {
    let root = PathBuf::from(dir);
    let mut found = Vec::new();
    collect(&root, &root, 0, &mut found);
    // the biggest binary is usually the actual game
    found.sort_by(|a, b| b.size.cmp(&a.size));
    found
}

#[tauri::command]
pub fn launch(path: String) -> Result<(), String> {
    let exe = PathBuf::from(&path);
    if !exe.is_file() {
        return Err("missing".to_string());
    }
    let mut cmd = Command::new(&exe);
    if let Some(parent) = exe.parent() {
        cmd.current_dir(parent);
    }
    cmd.spawn().map(|_| ()).map_err(|_| "launch_failed".to_string())
}

/// Opens a folder or a link with whatever the system uses by default.
#[tauri::command]
pub fn open_target(target: String) -> Result<(), String> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(program)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
