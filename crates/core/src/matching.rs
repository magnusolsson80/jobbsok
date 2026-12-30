//! Title filters, CV assessment and ranking. Pure functions over a Jobtech ad (`serde_json::Value`).
use chrono::{Local, NaiveDate};
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

use crate::config::Config;
use crate::rules::Rules;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CvMatch { pub status: &'static str, pub reason: String, pub os: usize, pub stack: usize }

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex { cell.get_or_init(|| Regex::new(pat).unwrap()) }

pub fn s<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    let mut cur = v;
    for p in path { cur = &cur[*p]; }
    cur.as_str().unwrap_or("")
}

pub fn normalize_title(t: &str) -> String {
    static P: OnceLock<Regex> = OnceLock::new();
    static W: OnceLock<Regex> = OnceLock::new();
    let lower = t.to_lowercase();
    let a = re(&P, r"[/(),:;|–—\-&]+").replace_all(&lower, " ");
    let b = re(&W, r"\s+").replace_all(&a, " ");
    format!(" {} ", b.trim())
}

fn term_pattern(raw: &str) -> String {
    let core = normalize_title(raw).trim().to_string();
    let lead = raw.chars().next().is_some_and(char::is_whitespace);
    let trail = raw.chars().last().is_some_and(char::is_whitespace);
    format!("{}{}{}", if lead { " " } else { "" }, core, if trail { " " } else { "" })
}

pub fn first_title_match<'a>(title: &str, terms: &'a [String]) -> Option<&'a str> {
    let t = normalize_title(title);
    terms.iter().find(|raw| !raw.is_empty() && t.contains(&term_pattern(raw))).map(String::as_str)
}

pub fn title_matches_any(title: &str, terms: &[String]) -> bool { first_title_match(title, terms).is_some() }

const NOISE: &[&str] = &["ab", "aktiebolag", "aktiebolaget", "ltd", "gmbh", "inc", "as", "oy", "group", "sweden", "sverige", "nordic", "the", "i", "och"];

pub fn company_key(name: &str) -> String {
    static W: OnceLock<Regex> = OnceLock::new();
    let lower = name.to_lowercase();
    re(&W, r"[a-zåäö0-9]+").find_iter(&lower).map(|m| m.as_str()).filter(|w| !NOISE.contains(w)).collect::<Vec<_>>().join(" ")
}

/// Watch list entries may be "Name" or "Name | career page link". This returns the name.
pub fn entry_name(entry: &str) -> &str { entry.split('|').next().unwrap_or("").trim() }

/// The career-page link of a watch-list entry ("Name | link"), or empty.
pub fn entry_url(entry: &str) -> &str { entry.split_once('|').map(|x| x.1.trim()).unwrap_or("") }

pub fn watched_match(employer: &str, watched: &[String]) -> String {
    let ek = format!(" {} ", company_key(employer));
    for entry in watched {
        let wk = company_key(entry_name(entry));
        if !wk.is_empty() && ek.contains(&format!(" {wk} ")) { return entry_name(entry).to_string(); }
    }
    String::new()
}

fn is_word(c: char) -> bool { c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, 'å' | 'ä' | 'ö') }

/// Terms present as whole words (so "rust" is not found in "trust").
pub fn matched_words(text: &str, terms: &[String]) -> Vec<String> {
    terms.iter().filter(|term| {
        let t = term.to_lowercase();
        text.match_indices(&t).any(|(i, m)| {
            let before = text[..i].chars().next_back().is_none_or(|c| !is_word(c));
            let after = text[i + m.len()..].chars().next().is_none_or(|c| !is_word(c));
            before && after
        })
    }).cloned().collect()
}

pub fn contains_any(text: &str, terms: &[String]) -> bool { terms.iter().any(|t| text.contains(&t.to_lowercase())) }

fn first_rule_match(text: &str, rules: &[(String, Vec<String>)]) -> String {
    rules.iter().find(|(_, terms)| contains_any(text, terms)).map(|(l, _)| l.clone()).unwrap_or_default()
}

fn mk(status: &'static str, reason: String, os: usize, stack: usize) -> CvMatch { CvMatch { status, reason, os, stack } }

fn join_n(v: &[String], n: usize) -> String { v.iter().take(n).cloned().collect::<Vec<_>>().join(", ") }

pub fn assess_cv_match(hit: &Value, rules: &Rules) -> CvMatch {
    let title = s(hit, &["headline"]).to_lowercase();
    let description = s(hit, &["description", "text"]).to_lowercase();
    let text = format!("{title}\n{description}");

    let reject = first_rule_match(&text, &rules.reject_rules);
    if !reject.is_empty() { return mk("TA BORT", reject, 0, 0); }

    let os_hits = matched_words(&text, &rules.os_words);
    let stack_hits = matched_words(&text, &rules.stack_words);
    let ms_hits = matched_words(&text, &rules.ms_words);
    let (os, stack) = (os_hits.len(), stack_hits.len());

    if os_hits.is_empty() && !ms_hits.is_empty() && rules.breadth_wide {
        return mk("MANUELL KONTROLL", format!("Microsoft-/Windows-miljö ({}): ligger utanför din kärnprofil men kan vara lämpligt arbete vid bred sökning", join_n(&ms_hits, 3)), os, stack);
    }
    if os_hits.is_empty() && !ms_hits.is_empty() {
        return mk("TA BORT", format!("Microsoft-/Windows-miljö ({}) utan Linux/Unix i annonsen", join_n(&ms_hits, 3)), os, stack);
    }
    let manual = first_rule_match(&text, &rules.manual_rules);
    if !manual.is_empty() { return mk("MANUELL KONTROLL", manual, os, stack); }

    if contains_any(&text, &rules.degree_terms) && !contains_any(&text, &rules.equivalent_terms) {
        return mk("MANUELL KONTROLL", "Utbildningskrav nämns utan alternativ – CV:t anger ingen utbildning, kontrollera om det är ett krav".into(), os, stack);
    }
    if os > 0 && stack >= 2 {
        let mut shown: Vec<String> = os_hits.iter().take(3).cloned().collect();
        shown.extend(stack_hits.iter().take(5).cloned());
        return mk("BEHÅLL", format!("Matchar CV: {}; ingen tydlig formell spärr.", shown.join(", ")), os, stack);
    }
    if os > 0 || stack >= 3 {
        let all: Vec<String> = os_hits.iter().chain(stack_hits.iter()).cloned().collect();
        return mk("MANUELL KONTROLL", format!("Delvis match ({}) – jämför annonsens krav med CV:t.", join_n(&all, 6)), os, stack);
    }
    mk("MANUELL KONTROLL", "Inga tydliga Linux/Unix- eller automationssignaler i annonstexten – läs annonsen.".into(), os, stack)
}

pub fn score_job(hit: &Value, geo: &str, cv: &CvMatch, cfg: &Config, rules: &Rules) -> i64 {
    let title = s(hit, &["headline"]);
    let mut score: f64 = match cv.status { "BEHÅLL" => 40.0, "MANUELL KONTROLL" => 10.0, _ => 0.0 };
    score += if title_matches_any(title, &rules.score_title_strong) { 25.0 }
             else if title_matches_any(title, &rules.score_title_medium) { 15.0 } else { 5.0 };
    score += (((if cv.os > 0 { 4 } else { 0 }) + cv.stack * 4).min(20)) as f64;
    let municipality = s(hit, &["workplace_address", "municipality"]).trim();
    score += if geo == "Distans" { 8.0 } else if cfg.close_municipalities.iter().any(|m| m == municipality) { 10.0 } else { 5.0 };
    if title_matches_any(title, &rules.score_title_senior) { score += 5.0; }
    let date: String = s(hit, &["publication_date"]).chars().take(10).collect();
    if let Ok(d) = NaiveDate::parse_from_str(&date, "%Y-%m-%d") {
        let age = (Local::now().naive_local() - d.and_hms_opt(0, 0, 0).unwrap()).num_seconds() as f64 / 86400.0;
        score += if age <= 3.0 { 5.0 } else if age <= 7.0 { 3.0 } else { 0.0 };
    }
    // Python's round() rounds half to even; scores are whole numbers except for a possible .5, which cannot occur here.
    (score.round() as i64).clamp(0, 100)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hit(title: &str, text: &str) -> Value { json!({"headline": title, "description": {"text": text}}) }

    #[test]
    fn title_terms_match_whole_phrases() {
        let t = |x: &str| vec![x.to_string()];
        assert!(title_matches_any("Senior Linux-tekniker (Lund)", &t("linux tekniker")));
        assert!(!title_matches_any("Rustic cook", &t("rust ")));
        assert!(title_matches_any("Rust developer", &t("rust ")));
    }

    #[test]
    fn whole_word_matching() {
        let terms = vec!["rust".to_string(), "cis".to_string()];
        assert_eq!(matched_words("we trust you, precis", &terms), Vec::<String>::new());
        assert_eq!(matched_words("we use rust and cis.", &terms), terms);
    }

    #[test]
    fn junior_ad_is_rejected_and_linux_ad_kept() {
        let rules = Rules::defaults();
        assert_eq!(assess_cv_match(&hit("Tekniker", "Linux och nyexaminerad är välkommen"), &rules).status, "TA BORT");
        let cv = assess_cv_match(&hit("Linux engineer", "Linux, ansible, kubernetes, terraform, git, docker"), &rules);
        assert_eq!(cv.status, "BEHÅLL", "{}", cv.reason);
    }

    #[test]
    fn windows_only_ad_is_removed_unless_broad() {
        let rules = Rules::defaults();
        let h = hit("IT-tekniker", "Windows och Microsoft 365 support");
        assert_eq!(assess_cv_match(&h, &rules).status, "TA BORT");
        assert_eq!(assess_cv_match(&h, &rules.widened()).status, "MANUELL KONTROLL");
    }

    #[test]
    fn watched_match_ignores_company_suffixes() {
        let w = vec!["Axis Communications | https://example.com".to_string()];
        assert_eq!(watched_match("Axis Communications Aktiebolag", &w), "Axis Communications");
        assert_eq!(watched_match("Axiom AB", &w), "");
    }
}
