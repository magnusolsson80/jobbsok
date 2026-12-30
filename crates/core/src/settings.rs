//! Settings helpers: search-term lists in `rules.json`, comma lists, profile validation and CV import.
use regex::Regex;
use serde_json::{json, Map, Value};
use std::io::Read;
use std::path::Path;

use crate::{paths, rules::Rules};

/// "Lund, Malmö" -> ["Lund", "Malmö"].
pub fn split_list(text: &str) -> Vec<String> {
    text.split([',', '\n']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Whole-word terms (a space around them) are shown as |word| so the convention is visible.
pub fn to_display(terms: &[String]) -> String {
    terms.iter().map(|t| {
        let lead = t.chars().next().is_some_and(char::is_whitespace);
        let trail = t.chars().last().is_some_and(char::is_whitespace);
        format!("{}{}{}", if lead { "|" } else { "" }, t.trim(), if trail { "|" } else { "" })
    }).collect::<Vec<_>>().join("\n")
}

pub fn from_display(text: &str) -> Vec<String> {
    text.lines().filter_map(|line| {
        let line = line.trim();
        if line.is_empty() { return None; }
        let (lead, trail) = (line.starts_with('|'), line.ends_with('|') && line.len() > 1);
        let core = line.trim_matches('|').trim();
        (!core.is_empty()).then(|| format!("{}{}{}", if lead { " " } else { "" }, core, if trail { " " } else { "" }))
    }).collect()
}

fn rules_file() -> std::path::PathBuf { paths::config_dir().join("rules.json") }

fn read_rules_json() -> Map<String, Value> {
    std::fs::read_to_string(rules_file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned())
        .unwrap_or_else(|| serde_json::from_str::<Value>(include_str!("../data/default_rules.json")).unwrap().as_object().unwrap().clone())
}

fn write_rules_json(m: &Map<String, Value>) -> std::io::Result<()> {
    std::fs::write(rules_file(), serde_json::to_string_pretty(&Value::Object(m.clone())).map_err(std::io::Error::other)?)
}

/// Saves the three editable lists and leaves the other rules (CV rules etc.) alone.
pub fn save_rule_overrides(search_terms: &[String], include: &[String], exclude: &[String]) -> std::io::Result<()> {
    let mut m = read_rules_json();
    m.insert("search_terms".into(), json!(search_terms));
    m.insert("include_title_terms".into(), json!(include));
    m.insert("exclude_categories".into(), json!({"Uteslut": exclude}));
    write_rules_json(&m)
}

pub fn reset_rule_lists() -> std::io::Result<()> {
    let d = Rules::defaults();
    let mut m = read_rules_json();
    m.insert("search_terms".into(), json!(d.search_terms));
    m.insert("include_title_terms".into(), json!(d.include_title_terms));
    m.insert("exclude_categories".into(), Value::Object(d.exclude_categories));
    write_rules_json(&m)
}

/// Returns an error message, or None when the profile CSV is valid.
pub fn validate_profile_csv(text: &str) -> Option<String> {
    let mut rdr = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_reader(text.as_bytes());
    let mut rows: Vec<csv::StringRecord> = vec![];
    for r in rdr.records() {
        match r { Ok(r) => if r.iter().any(|c| !c.is_empty()) { rows.push(r) }, Err(e) => return Some(e.to_string()) }
    }
    // A profile with only the header row (or nothing at all) is fine: it simply says nothing about you yet.
    for (n, row) in rows.iter().enumerate().skip(1) {
        if !matches!(row.get(2).map(str::trim), Some("Ja" | "Nej" | "Okänt")) {
            return Some(format!("Rad {}: kolumn 3 (Status) måste vara Ja, Nej eller Okänt.", n + 1));
        }
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Plain text from a .docx (it is a zip with `word/document.xml`).
pub fn docx_to_text(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut xml = String::new();
    zip.by_name("word/document.xml").map_err(|e| e.to_string())?.read_to_string(&mut xml).map_err(|e| e.to_string())?;
    let xml = Regex::new(r"</w:p>").unwrap().replace_all(&xml, "\n").into_owned();
    let xml = Regex::new(r"<w:(?:tab|br)[^>]*/>").unwrap().replace_all(&xml, " ").into_owned();
    let text = unescape(&Regex::new(r"<[^>]+>").unwrap().replace_all(&xml, ""));
    Ok(Regex::new(r"\n{3,}").unwrap().replace_all(&text, "\n\n").trim().to_string())
}

/// Imports .docx/.txt/.md into `target`. Returns the number of characters.
pub fn import_document(path: &Path, target: &Path) -> Result<usize, String> {
    let is_docx = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("docx"));
    let text = if is_docx { docx_to_text(path)? } else { std::fs::read_to_string(path).map_err(|e| e.to_string())? };
    let text = text.trim();
    if text.is_empty() { return Err("Filen innehåller ingen text.".into()); }
    std::fs::write(target, format!("{text}\n")).map_err(|e| e.to_string())?;
    Ok(text.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn whole_word_terms_round_trip() {
        let terms = vec![" sre ".to_string(), "linux".to_string(), " rust".to_string()];
        assert_eq!(to_display(&terms), "|sre|\nlinux\n|rust");
        assert_eq!(from_display(&to_display(&terms)), terms);
        assert_eq!(from_display("  \n|\n  ansible  \n"), ["ansible"]);
    }

    #[test]
    fn comma_lists_are_trimmed() { assert_eq!(split_list("Lund, Malmö ,, Höganäs\nÅstorp"), ["Lund", "Malmö", "Höganäs", "Åstorp"]); }

    #[test]
    fn profile_needs_a_valid_status_column() {
        assert!(validate_profile_csv("Område,Faktum,Status,Detalj\nSpråk,Svenska,Ja,Modersmål\n").is_none());
        assert!(validate_profile_csv("Område,Faktum,Status,Detalj\nSpråk,Svenska,Kanske,\n").unwrap().starts_with("Rad 2"));
        assert!(validate_profile_csv("Område,Faktum,Status,Detalj\n").is_none(), "a new, empty profile can be saved");
        assert!(validate_profile_csv("").is_none());
    }

    #[test]
    fn docx_text_is_extracted() {
        let dir = std::env::temp_dir().join(format!("jobbsok-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cv.docx");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all("<w:document><w:p><w:r><w:t>Hej &amp; hå</w:t></w:r></w:p><w:p><w:r><w:t>Linux</w:t></w:r></w:p></w:document>".as_bytes()).unwrap();
        z.finish().unwrap();
        let target = dir.join("out.txt");
        assert_eq!(import_document(&path, &target).unwrap(), "Hej & hå\nLinux".chars().count());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "Hej & hå\nLinux\n");
        let _ = std::fs::remove_dir_all(dir);
    }
}
