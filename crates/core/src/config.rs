//! `config.json`: typed settings with the same keys and defaults as the Python app.
//! Unknown keys are kept so a newer or older version never loses data on save.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::paths;

fn strs(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }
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
    pub nearby_municipalities: Vec<String>,
    pub commute_municipalities: Vec<String>,
    pub close_municipalities: Vec<String>,
    pub include_remote: bool,
    pub request_limit: usize,
    pub max_rows_per_term: usize,
    pub max_offset: usize,
    pub rate_sleep_ms: u64,
    pub full_scan: bool,
    pub ai_model: String,
    pub ai_provider: String,
    pub gemini_model: String,
    pub openai_model: String,
    pub claude_path: String,
    pub ai_top_n: i64,
    pub auto_refresh_hours: i64,
    pub sender_name: String,
    pub sender_address: String,
    pub sender_phone: String,
    pub sender_email: String,
    pub letter_include_date: bool,
    pub private_words: Vec<String>,
    pub goal_text: String,
    pub auto_ai_count: i64,
    pub auto_mail_check: bool,
    pub akassa_min_jobs: i64,
    pub akassa_registered_since: String,
    pub schedule_hour: i64,
    pub backup_dir: String,
    pub auto_backup: bool,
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
            nearby_municipalities: strs(&["Laholm"]),
            commute_municipalities: strs(&["Helsingborg", "Höganäs", "Landskrona", "Bjuv", "Åstorp", "Klippan", "Svalöv", "Ängelholm", "Båstad", "Perstorp", "Kävlinge", "Eslöv", "Lund", "Lomma", "Burlöv", "Staffanstorp", "Malmö", "Laholm"]),
            close_municipalities: strs(&["Helsingborg", "Ängelholm", "Höganäs", "Landskrona", "Bjuv", "Åstorp", "Klippan"]),
            include_remote: true,
            request_limit: 100,
            max_rows_per_term: 300,
            max_offset: 1000,
            rate_sleep_ms: 200,
            full_scan: true,
            ai_model: sonnet(),
            ai_provider: "claude".into(),
            gemini_model: String::new(),
            openai_model: String::new(),
            claude_path: String::new(),
            ai_top_n: top_n(),
            auto_refresh_hours: hours(),
            sender_name: String::new(),
            sender_address: String::new(),
            sender_phone: String::new(),
            sender_email: String::new(),
            letter_include_date: true,
            private_words: vec![],
            goal_text: String::new(),
            auto_ai_count: 0,
            auto_mail_check: false,
            akassa_min_jobs: 6,
            akassa_registered_since: String::new(),
            schedule_hour: 7,
            backup_dir: String::new(),
            auto_backup: true,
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

impl Config {
    /// The model to call, as `sonnet`/`haiku`/`opus` (Claude Code), `gemini:<model>` or `openai:<model>`.
    pub fn model_spec(&self) -> String {
        match self.ai_provider.as_str() {
            "gemini" => format!("gemini:{}", self.gemini_model.trim()),
            "openai" => format!("openai:{}", self.openai_model.trim()),
            _ => self.ai_model.clone(),
        }
    }

    /// A short name for messages: "Claude sonnet", "Gemini gemini-2.5-flash", "OpenAI gpt-…".
    pub fn ai_label(&self) -> String {
        match self.ai_provider.as_str() {
            "gemini" => format!("Gemini {}", self.gemini_model.trim()),
            "openai" => format!("OpenAI {}", self.openai_model.trim()),
            _ => format!("Claude {}", self.ai_model),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_spec_follows_the_chosen_provider() {
        let mut c = Config::default();
        assert_eq!((c.model_spec().as_str(), c.ai_label().as_str()), ("sonnet", "Claude sonnet"));
        c.ai_provider = "gemini".into();
        c.gemini_model = " gemini-x ".into();
        assert_eq!((c.model_spec().as_str(), c.ai_label().as_str()), ("gemini:gemini-x", "Gemini gemini-x"));
        c.ai_provider = "openai".into();
        c.openai_model = "gpt-y".into();
        assert_eq!(c.model_spec(), "openai:gpt-y");
        c.ai_provider = "okänd".into();
        assert_eq!(c.model_spec(), "sonnet", "an unknown value falls back to Claude");
    }

    #[test]
    fn old_config_files_without_the_new_keys_still_load() {
        let c: Config = serde_json::from_str(r#"{"ai_model": "haiku", "sender_name": "A"}"#).unwrap();
        assert_eq!((c.ai_provider.as_str(), c.ai_model.as_str(), c.sender_name.as_str()), ("claude", "haiku", "A"));
    }
}
