//! Candidate profile (`profile.csv`: Område, Faktum, Status, Detalj) and the personal answers kept in Settings.
use regex::Regex;

use crate::{config, paths};

const HEADER: &str = "Område,Faktum,Status,Detalj\n";

pub fn profile_path() -> std::path::PathBuf {
    let p = paths::config_dir().join("profile.csv");
    if !p.exists() { let _ = std::fs::write(&p, HEADER); }
    p
}

pub fn load_rows() -> Vec<Vec<String>> {
    let Ok(mut rdr) = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_path(profile_path()) else { return vec![] };
    rdr.records().filter_map(Result::ok).map(|r| r.iter().map(str::to_string).collect::<Vec<_>>()).filter(|r| r.iter().any(|c| !c.is_empty())).collect()
}

/// Ja/Nej/Okänt from the user's free-text answer: it counts only when it starts with "ja" or "nej".
pub fn security_status(answer: &str) -> &'static str {
    let re = Regex::new(r"(?i)^\s*(ja|nej)\b").unwrap();
    match re.captures(answer).map(|c| c[1].to_lowercase()) {
        Some(w) if w == "ja" => "Ja",
        Some(_) => "Nej",
        None => "Okänt",
    }
}

pub fn prompt_text(name: &str) -> String {
    let cfg = config::load();
    text_from(name, &load_rows(), cfg.answer_security.trim())
}

pub fn text_from(name: &str, rows: &[Vec<String>], security: &str) -> String {
    let mut lines = vec![
        name.to_string(), String::new(), "Regler för kandidatprofilen:".into(),
        "- Status Ja = verifierad uppgift.".into(),
        "- Status Nej = verifierat att uppgiften inte är uppfylld.".into(),
        "- Status Okänt = uppgiften får inte antas vara Ja eller Nej.".into(),
        "- Om en annons har ett uttryckligt skallkrav och motsvarande profilfaktum är Okänt ska blocker normalt vara Osäker.".into(),
        String::new(),
    ];
    for row in rows.iter().skip(1) {
        let c = |i: usize| row.get(i).map(|s| s.trim().to_string()).unwrap_or_default();
        let (area, fact, mut status, mut detail) = (c(0), c(1), c(2), c(3));
        if fact.is_empty() { continue; }
        if !security.is_empty() && fact.to_lowercase().starts_with("säkerhetsklassning") {
            status = security_status(security).to_string();
            detail = format!("Kandidatens eget svar: {security}");
        }
        let mut line = format!("- [{}] {}: {}", if area.is_empty() { "Övrigt" } else { &area }, fact, if status.is_empty() { "Okänt" } else { &status });
        if !detail.is_empty() { line += &format!(" — {detail}"); }
        lines.push(line);
    }
    lines.join("\n")
}

pub fn read_text(path: &std::path::Path) -> String { std::fs::read_to_string(path).map(|s| s.trim().to_string()).unwrap_or_default() }
pub fn cv_path() -> std::path::PathBuf { paths::config_dir().join("cv.txt") }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_answer_needs_ja_or_nej_first() {
        assert_eq!(security_status("Ja, svensk medborgare"), "Ja");
        assert_eq!(security_status("nej"), "Nej");
        assert_eq!(security_status("Jag är svensk medborgare"), "Okänt");
        assert_eq!(security_status(""), "Okänt");
    }

    #[test]
    fn own_security_answer_overrides_only_that_row() {
        let rows: Vec<Vec<String>> = vec![
            vec!["Område", "Faktum", "Status", "Detalj"], vec!["Behörighet", "Säkerhetsklassning", "Okänt", ""], vec!["Språk", "Svenska", "Ja", "Modersmål."],
        ].into_iter().map(|r| r.into_iter().map(String::from).collect()).collect();
        let without = text_from("A", &rows, "");
        assert!(without.contains("Säkerhetsklassning: Okänt"));
        let with = text_from("A", &rows, "Ja, svensk medborgare");
        assert!(with.contains("Säkerhetsklassning: Ja — Kandidatens eget svar: Ja, svensk medborgare"));
        assert!(with.contains("[Språk] Svenska: Ja — Modersmål."));
    }
}
