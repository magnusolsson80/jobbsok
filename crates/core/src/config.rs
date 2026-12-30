//! `config.json`: typed settings with the same keys and defaults as the Python app.
//! Unknown keys are kept so a newer or older version never loses data on save.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::paths;

fn t() -> bool { true }
fn region() -> String { "Skåne län".into() }
fn sonnet() -> String { "sonnet".into() }
fn follow() -> i64 { 7 }
fn hours() -> i64 { 12 }
fn top_n() -> i64 { 10 }
fn breadth() -> String { "smal".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub region_label: String,
    pub ai_model: String,
    pub claude_path: String,
    pub ai_top_n: i64,
    pub auto_refresh_hours: i64,
    pub sender_name: String,
    pub sender_address: String,
    pub sender_phone: String,
    pub sender_email: String,
    pub answer_salary: String,
    pub answer_start: String,
    pub answer_security: String,
    pub watched_companies: Vec<String>,
    pub akassa_mode: bool,
    pub search_breadth: String,
    pub follow_up_days: i64,
    pub remind_deadlines: bool,
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            region_label: region(),
            ai_model: sonnet(),
            claude_path: String::new(),
            ai_top_n: top_n(),
            auto_refresh_hours: hours(),
            sender_name: String::new(),
            sender_address: String::new(),
            sender_phone: String::new(),
            sender_email: String::new(),
            answer_salary: String::new(),
            answer_start: String::new(),
            answer_security: String::new(),
            watched_companies: vec![],
            akassa_mode: false,
            search_breadth: breadth(),
            follow_up_days: follow(),
            remind_deadlines: t(),
            other: BTreeMap::new(),
        }
    }
}

pub fn load() -> Config {
    std::fs::read_to_string(paths::config_dir().join("config.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(cfg: &Config) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(cfg).map_err(std::io::Error::other)?;
    std::fs::write(paths::config_dir().join("config.json"), text)
}
