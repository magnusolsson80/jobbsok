//! Cover letter: prompt, language detection and the guards against private details and copied sample text.
use regex::Regex;
use std::collections::HashSet;

use crate::claude::{self, AiError};
use crate::store::JobRow;

/// Words that mark a paragraph of a sample letter as private (family, home life). Paragraphs with them are not used as a style reference.
/// People add their own words (a place name, a name) in Settings; they are kept in `private_words` in the config file.
const PRIVATE_WORDS: [&str; 14] = ["gift ", "fru", "dotter", "söner", "sonen", "familj", "barn", "bor ", "bor,", "privat", "pendl", "hustru", "make ", "fritid"];
const STYLE_FALLBACK: &str = "Tonen är personlig, rak och konkret, i jag-form, utan klichéer. Brevet börjar med vad som driver dig \
(att göra det manuella och krångliga stabilt, automatiserat och förutsägbart), kopplar sedan till rollen och avslutar kort.";
const SV_WORDS: [&str; 18] = ["och", "att", "som", "för", "med", "det", "på", "vi", "du", "är", "en", "av", "till", "har", "inom", "dig", "oss", "kan"];
const EN_WORDS: [&str; 18] = ["the", "and", "to", "of", "for", "with", "you", "we", "our", "is", "are", "in", "will", "be", "your", "as", "on", "have"];

/// Drops paragraphs with private details before the sample is used as a style reference.
pub fn sanitize_sample(sample: &str, extra: &[String]) -> String {
    let extra: Vec<String> = extra.iter().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
    sample.split('\n').filter(|p| !p.trim().is_empty())
        .filter(|p| { let l = p.to_lowercase(); !PRIVATE_WORDS.iter().any(|w| l.contains(w)) && !extra.iter().any(|w| l.contains(w.as_str())) })
        .collect::<Vec<_>>().join("\n\n")
}

fn ngrams(text: &str, n: usize) -> HashSet<Vec<String>> {
    let words: Vec<String> = Regex::new(r"[\wåäö]+").unwrap().find_iter(&text.to_lowercase()).map(|m| m.as_str().to_string()).collect();
    if words.len() < n { return HashSet::new(); }
    words.windows(n).map(|w| w.to_vec()).collect()
}

/// True when the letter has word-for-word runs from the style sample that are not in the CV.
pub fn copies_sample(letter: &str, sample: &str, cv: &str, n: usize) -> bool {
    let cvg = ngrams(cv, n);
    ngrams(letter, n).intersection(&ngrams(sample, n)).any(|g| !cvg.contains(g))
}

/// "en" when the ad is written in English, else "sv".
pub fn detect_language(text: &str) -> &'static str {
    let head: String = text.chars().take(2500).collect::<String>().to_lowercase();
    let words: Vec<&str> = Regex::new(r"[a-zåäö]+").unwrap().find_iter(&head).map(|m| m.as_str()).collect();
    let sv = words.iter().filter(|w| SV_WORDS.contains(w)).count();
    let en = words.iter().filter(|w| EN_WORDS.contains(w)).count();
    if en as f64 > sv as f64 * 1.2 && en >= 5 { "en" } else { "sv" }
}

fn cut(s: &str, n: usize) -> String { s.chars().take(n).collect() }

pub fn build_prompt(name: &str, cv: &str, sample: &str, job: &JobRow, description: &str, lang: &str) -> String {
    let mut p: Vec<String> = vec![];
    if lang == "en" {
        p.extend([
            format!("Write a cover letter in English for {name} applying for the position below. The CV is in Swedish; translate what you use."),
            String::new(), "RULES".into(),
            "- At most 250 words, four short paragraphs. No heading, no bullet points, no emojis.".into(),
            format!("- Start with 'Hello,' and end with 'Kind regards,' followed by '{name}'."),
            "- Use only experience that is in the CV. Never invent employers, titles, figures or skills.".into(),
            "- Never calculate years yourself. Write 'since 1996' or 'at <employer> since 2006' exactly as the CV says.".into(),
            "- Write nothing about family, home, free time or private life.".into(),
            "- Pick 2-3 concrete experiences from the CV that answer what the ad asks for, and show why this particular role appeals to you.".into(),
            "- Sound natural and personal, not like a template. Avoid 'passionate about' and 'dynamic environment'.".into(),
            "- Name the company and role from the ad, not any others.".into(),
            "- Tone: direct, concrete, first person, no clichés.".into(),
            String::new(), "CV".into(), cut(cv, 9000),
            String::new(), "POSITION".into(), format!("Title: {}", job.title), format!("Company: {}", job.employer), format!("Location: {}", job.city),
            String::new(), "AD TEXT".into(), cut(description, 7000),
        ]);
        return p.join("\n");
    }
    p.extend([
        format!("Skriv ett personligt brev på svenska för {name} till tjänsten nedan."),
        String::new(), "REGLER".into(),
        "- Högst 250 ord, fyra korta stycken. Ingen rubrik, inga punktlistor, inga emojis.".into(),
        format!("- Börja med 'Hej!' och avsluta med 'Vänliga hälsningar,' följt av '{name}'."),
        "- Använd bara erfarenheter som står i CV:t. Hitta aldrig på arbetsgivare, titlar, siffror eller kunskaper.".into(),
        "- Räkna aldrig ut antal år själv. Skriv 'sedan 1996' eller 'hos <arbetsgivare> sedan 2006' exakt så som det står i CV:t.".into(),
        "- Skriv inget om familj, bostad, fritid eller privatliv.".into(),
        "- Lyft 2–3 konkreta erfarenheter ur CV:t som svarar på det annonsen efterfrågar. Visa varför du söker just den här rollen.".into(),
        "- Skriv naturligt och personligt, inte som en mall. Undvik fraser som 'jag brinner för' och 'dynamisk miljö'.".into(),
        "- Nämn företaget och rollen från annonsen, inte några andra.".into(),
    ]);
    p.push(if sample.is_empty() { format!("- {STYLE_FALLBACK}") } else { "- Efterlikna tonen i exempelbrevet men kopiera ALDRIG meningar från det. Skriv helt nya meningar.".into() });
    p.extend([String::new(), "CV".into(), cut(cv, 9000)]);
    if !sample.is_empty() { p.extend([String::new(), "EXEMPELBREV (endast för ton, får inte kopieras)".into(), cut(sample, 3000)]); }
    p.extend([String::new(), "TJÄNST".into(), format!("Titel: {}", job.title), format!("Företag: {}", job.employer), format!("Ort: {}", job.city),
              String::new(), "ANNONSTEXT".into(), cut(description, 7000)]);
    p.join("\n")
}

/// Writes the letter in the ad's language (or the given "sv"/"en").
pub fn write_letter(model: &str, name: &str, cv: &str, sample: &str, job: &JobRow, description: &str, configured: &str, lang: Option<&str>, private_words: &[String]) -> Result<String, AiError> {
    let lang = lang.unwrap_or_else(|| detect_language(if description.is_empty() { &job.title } else { description }));
    let safe = if !sample.is_empty() && lang == "sv" { sanitize_sample(sample, private_words) } else { String::new() };
    let ask = |sample_text: &str| -> Result<String, AiError> {
        let data = claude::run(&build_prompt(name, cv, sample_text, job, description, lang), model, None, 240, configured, false)?;
        let text = data["result"].as_str().unwrap_or("").trim().to_string();
        if text.is_empty() { Err(AiError("Claude returnerade ingen text.".into())) } else { Ok(text) }
    };
    let text = ask(&safe)?;
    if !safe.is_empty() && copies_sample(&text, &safe, cv, 6) { return ask(""); }  // it copied the sample: once more without it
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> JobRow { JobRow { title: "Linux".into(), employer: "Acme".into(), city: "Lund".into(), ..Default::default() } }

    #[test]
    fn language_follows_the_ad() {
        assert_eq!(detect_language("We are looking for an engineer to join our team and you will work with the platform"), "en");
        assert_eq!(detect_language("Vi söker dig som har erfarenhet av Linux och som vill arbeta med automation"), "sv");
    }

    #[test]
    fn private_paragraphs_are_removed_from_the_sample() {
        let s = sanitize_sample("Jag älskar automation.\nMin familj bor i Lund.\nDrift är kul.\nVi åker till Sälen.", &["sälen".into()]);
        assert!(s.contains("automation") && s.contains("Drift") && !s.contains("familj") && !s.contains("Sälen"), "{s}");
        assert!(sanitize_sample("Vi åker till Sälen.\nDrift är kul.", &[]).contains("Sälen"), "only the generic words apply without extra words");
    }

    #[test]
    fn copied_sample_sentences_are_detected_unless_they_are_in_the_cv() {
        let sample = "jag brinner för att göra krångliga saker enkla och stabila varje dag";
        assert!(copies_sample("Hej! jag brinner för att göra krångliga saker enkla och stabila", sample, "annat cv", 6));
        assert!(!copies_sample("Hej! jag brinner för att göra krångliga saker enkla och stabila", sample, sample, 6));
    }

    #[test]
    fn prompts_carry_rules_and_the_name() {
        let p = build_prompt("Test Person", "CV-TEXT", "", &job(), "ANNONS", "sv");
        for w in ["för Test Person", "Hej!", "CV-TEXT", "Titel: Linux", "ANNONS", "Räkna aldrig ut antal år"] { assert!(p.contains(w), "{w}"); }
        assert!(p.contains("Tonen är personlig"));
        let en = build_prompt("Test Person", "CV", "", &job(), "AD", "en");
        assert!(en.contains("Kind regards,' followed by 'Test Person'"));
    }
}
