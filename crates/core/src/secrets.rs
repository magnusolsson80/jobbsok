//! API keys for Google (Gemini) and OpenAI. They are kept in `secrets.json` in the settings folder (readable only by the user on
//! Linux and macOS) and are never part of `config.json`, so they do not end up in backups. The environment variables
//! GEMINI_API_KEY (or GOOGLE_API_KEY) and OPENAI_API_KEY take precedence, for people who prefer to keep keys out of files.
use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Secrets { pub google_api_key: String, pub openai_api_key: String }

fn file() -> std::path::PathBuf { paths::config_dir().join("secrets.json") }

/// What is in the file (for editing in Settings).
pub fn load_file() -> Secrets {
    std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save(s: &Secrets) -> std::io::Result<()> { save_to(&file(), s) }

/// Writes the keys (readable only by the owner on Linux and macOS); with no keys the file is removed.
pub fn save_to(path: &std::path::Path, s: &Secrets) -> std::io::Result<()> {
    if s == &Secrets::default() { let _ = std::fs::remove_file(path); return Ok(()); }
    let text = serde_json::to_string_pretty(s).map_err(std::io::Error::other)?;
    #[cfg(unix)]
    {
        // created with the owner-only mode from the start, so the keys are never readable by others even for a moment
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
        std::io::Write::write_all(&mut f, text.as_bytes())?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    std::fs::write(path, text)?;
    Ok(())
}

fn env(names: &[&str]) -> String {
    names.iter().filter_map(|n| std::env::var(n).ok()).map(|v| v.trim().to_string()).find(|v| !v.is_empty()).unwrap_or_default()
}

/// The key to use for a provider ("gemini" or "openai"): the environment first, then the file.
pub fn key_for(provider: &str) -> String {
    match provider {
        "gemini" => { let e = env(&["GEMINI_API_KEY", "GOOGLE_API_KEY"]); if e.is_empty() { load_file().google_api_key.trim().to_string() } else { e } }
        "openai" => { let e = env(&["OPENAI_API_KEY"]); if e.is_empty() { load_file().openai_api_key.trim().to_string() } else { e } }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_private_and_removed_when_the_keys_are_cleared() {
        let dir = std::env::temp_dir().join(format!("jobbsok-sec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("secrets.json");
        // a file that already exists with open permissions must end up private too
        std::fs::write(&path, "{}").unwrap();
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap(); }
        save_to(&path, &Secrets { google_api_key: "g".into(), openai_api_key: String::new() }).unwrap();
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600); }
        assert_eq!(serde_json::from_str::<Secrets>(&std::fs::read_to_string(&path).unwrap()).unwrap().google_api_key, "g");
        save_to(&path, &Secrets::default()).unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn serialises_with_stable_names_and_ignores_unknown_fields() {
        let s: Secrets = serde_json::from_str(r#"{"google_api_key": "g", "openai_api_key": "o", "other": 1}"#).unwrap();
        assert_eq!((s.google_api_key.as_str(), s.openai_api_key.as_str()), ("g", "o"));
        assert_eq!(serde_json::from_str::<Secrets>("{}").unwrap(), Secrets::default());
    }
}
