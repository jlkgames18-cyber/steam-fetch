use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub lang: String,
    pub install_dir: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub app_id: u32,
    pub name: String,
    pub image: String,
    pub dir: String,
    pub installed_at: u64,
    #[serde(default)]
    pub size: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            lang: "en".to_string(),
            install_dir: data_dir().join("games").to_string_lossy().into_owned(),
        }
    }
}

/// Folder where we keep settings, the library index and SteamCMD itself.
pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("SteamDock");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn load_settings() -> Settings {
    fs::read_to_string(data_dir().join("settings.json"))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn load_entries() -> Vec<Entry> {
    fs::read_to_string(data_dir().join("library.json"))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_entries(entries: &[Entry]) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(entries).map_err(|e| e.to_string())?;
    fs::write(data_dir().join("library.json"), raw).map_err(|e| e.to_string())
}

pub fn upsert_entry(entry: Entry) -> Result<(), String> {
    let mut entries = load_entries();
    entries.retain(|e| e.app_id != entry.app_id);
    entries.insert(0, entry);
    save_entries(&entries)
}

#[tauri::command]
pub fn get_settings() -> Settings {
    load_settings()
}

#[tauri::command]
pub fn set_settings(settings: Settings) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(data_dir().join("settings.json"), raw).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_library() -> Vec<Entry> {
    // drop entries whose folder was deleted by hand
    let entries: Vec<Entry> = load_entries()
        .into_iter()
        .filter(|e| PathBuf::from(&e.dir).exists())
        .collect();
    let _ = save_entries(&entries);
    entries
}

#[tauri::command]
pub fn remove_game(app_id: u32, delete_files: bool) -> Result<(), String> {
    let mut entries = load_entries();
    if delete_files {
        if let Some(found) = entries.iter().find(|e| e.app_id == app_id) {
            let dir = PathBuf::from(&found.dir);
            if dir.exists() {
                fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
            }
        }
    }
    entries.retain(|e| e.app_id != app_id);
    save_entries(&entries)
}
