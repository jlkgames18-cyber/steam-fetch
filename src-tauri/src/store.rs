use std::{sync::LazyLock, time::Duration};

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

static URL_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:/app/|/run/|/install/|/rungameid/|/details/|appid=)(\d{1,9})").unwrap()
});

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameInfo {
    pub app_id: u32,
    pub name: String,
    pub kind: String,
    pub is_free: bool,
    pub price: Option<String>,
    pub description: String,
    pub image: String,
    pub developers: Vec<String>,
    pub genres: Vec<String>,
    pub release: String,
    pub windows: bool,
}

/// Accepts a bare id, a store/community link or a steam:// link.
pub fn extract_app_id(input: &str) -> Option<u32> {
    let text = input.trim();
    if let Ok(id) = text.parse::<u32>() {
        return if id > 0 { Some(id) } else { None };
    }
    URL_ID
        .captures(text)
        .and_then(|caps| caps[1].parse::<u32>().ok())
}

fn clean_text(raw: &str) -> String {
    raw.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn text_list(value: &Value, key: Option<&str>) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| match key {
                    Some(k) => item[k].as_str(),
                    None => item.as_str(),
                })
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub async fn fetch_info(app_id: u32, lang: &str) -> Result<GameInfo, String> {
    let steam_lang = match lang {
        "ar" => "arabic",
        "fr" => "french",
        _ => "english",
    };

    let client = reqwest::Client::builder()
        .user_agent("SteamDock/1.0")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "network".to_string())?;

    let url = format!(
        "https://store.steampowered.com/api/appdetails?appids={app_id}&l={steam_lang}"
    );
    let body: Value = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| "network".to_string())?
        .json()
        .await
        .map_err(|_| "network".to_string())?;

    let entry = &body[app_id.to_string().as_str()];
    if !entry["success"].as_bool().unwrap_or(false) {
        return Err("not_found".to_string());
    }
    let data = &entry["data"];

    Ok(GameInfo {
        app_id,
        name: clean_text(data["name"].as_str().unwrap_or("")),
        kind: data["type"].as_str().unwrap_or("game").to_string(),
        is_free: data["is_free"].as_bool().unwrap_or(false),
        price: data["price_overview"]["final_formatted"]
            .as_str()
            .map(String::from),
        description: clean_text(data["short_description"].as_str().unwrap_or("")),
        image: data["header_image"].as_str().unwrap_or("").to_string(),
        developers: text_list(&data["developers"], None),
        genres: text_list(&data["genres"], Some("description")),
        release: data["release_date"]["date"].as_str().unwrap_or("").to_string(),
        windows: data["platforms"]["windows"].as_bool().unwrap_or(true),
    })
}

#[tauri::command]
pub fn parse_input(input: String) -> Option<u32> {
    extract_app_id(&input)
}

#[tauri::command]
pub async fn game_info(app_id: u32, lang: String) -> Result<GameInfo, String> {
    fetch_info(app_id, &lang).await
}

#[cfg(test)]
mod tests {
    use super::extract_app_id;

    #[test]
    fn plain_id() {
        assert_eq!(extract_app_id(" 570 "), Some(570));
    }

    #[test]
    fn store_link() {
        let link = "https://store.steampowered.com/app/440/Team_Fortress_2/";
        assert_eq!(extract_app_id(link), Some(440));
    }

    #[test]
    fn steam_protocol() {
        assert_eq!(extract_app_id("steam://run/730"), Some(730));
    }

    #[test]
    fn garbage() {
        assert_eq!(extract_app_id("hello"), None);
        assert_eq!(extract_app_id("0"), None);
    }
}
