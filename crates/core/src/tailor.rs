//! Tailored CV. The model may reorder and rephrase, never add. `validate_cv` checks the result against the original
//! CV: unknown skills are removed and anything else suspicious (employers, periods, figures, names) becomes a warning.
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

use crate::claude::{self, AiError};
use crate::letter::detect_language;
use crate::store::JobRow;

pub fn schema() -> Value {
    let strs = json!({"type": "array", "items": {"type": "string"}});
    json!({
        "type": "object",
        "properties": {
            "headline": {"type": "string", "description": "En rad under namnet som beskriver profilen mot rollen, utan att hitta på titlar."},
            "profile": {"type": "string", "description": "Profiltext, 3-5 meningar, anpassad till annonsen men bara med fakta ur CV:t."},
            "skills": {"type": "array", "items": {"type": "object", "properties": {"group": {"type": "string"}, "items": strs}, "required": ["group", "items"]}},
            "experience": {"type": "array", "items": {"type": "object", "properties": {"title": {"type": "string"}, "employer": {"type": "string"},
                "period": {"type": "string"}, "bullets": strs}, "required": ["title", "employer", "period", "bullets"]}},
            "international": strs,
            "languages": {"type": "string"},
            "projects": {"type": "array", "items": {"type": "object", "properties": {"name": {"type": "string"}, "description": {"type": "string"}}, "required": ["name", "description"]}},
            "references": {"type": "array", "items": {"type": "string"}, "description": "Referensraderna, en per rad, exakt som i CV:t."},
            "changes": {"type": "array", "items": {"type": "string"}, "description": "4-8 punkter: vad som flyttats upp, betonats, kortats eller formulerats om, och varför."},
            "gaps": {"type": "array", "items": {"type": "string"}, "description": "Krav i annonsen som CV:t inte visar. De läggs ALDRIG till i CV:t."},
        },
        "required": ["headline", "profile", "skills", "experience", "international", "languages", "projects", "references", "changes", "gaps"],
    })
}

fn cut(s: &str, n: usize) -> String { s.chars().take(n).collect() }

pub fn build_prompt(name: &str, cv: &str, job: &JobRow, description: &str, lang: &str, instruction: &str) -> String {
    let sv = lang == "sv";
    let pick = |a: &str, b: &str| -> String { if sv { a } else { b }.to_string() };
    let mut p: Vec<String> = vec![
        if sv { format!("Anpassa {name}s CV till tjänsten nedan. Skriv resultatet på svenska.") }
        else { format!("Tailor {name}'s CV to the position below. Write the result in English (translate the Swedish CV).") },
        String::new(),
        pick("REGLER (de är absoluta)", "RULES (these are absolute)"),
        pick("- Använd ENBART fakta som står i CV:t. Lägg aldrig till kompetenser, verktyg, arbetsgivare, titlar, perioder, siffror, certifieringar eller utbildning som inte finns där, även om annonsen efterfrågar dem.",
             "- Use ONLY facts that are in the CV. Never add skills, tools, employers, titles, periods, figures, certifications or education that are not there, even if the ad asks for them."),
        pick("- Du får: ändra ordning, lyfta fram det mest relevanta, korta ned det mindre relevanta, formulera om och använda annonsens ord där CV:t verkligen visar samma sak.",
             "- You may: reorder, emphasise the most relevant, shorten the less relevant, rephrase, and use the ad's wording where the CV truly shows the same thing."),
        pick("- Behåll ALLA anställningar med exakt arbetsgivare, titel och period som i CV:t. Äldre och mindre relevanta roller får kortas till en eller två punkter.",
             "- Keep ALL positions with the exact employer, title and period from the CV. Older, less relevant roles may be cut to one or two bullets."),
        pick("- Kompetenser: bara sådant som står i CV:t, med det mest relevanta för rollen först. Gruppnamnen får anpassas.",
             "- Skills: only what is in the CV, most relevant for the role first. Group names may be adapted."),
        pick("- Ta inte med kontaktuppgifter (adress, telefon, e-post). De läggs till separat.", "- Do not include contact details (address, phone, e-mail). They are added separately."),
        pick("- Räkna aldrig ut antal år själv. Skriv 'sedan 1996' eller 'sedan 2006' exakt som i CV:t.", "- Never calculate years yourself. Write 'since 1996' or 'since 2006' exactly as in the CV."),
        pick("- Referenser: kopiera exakt som i CV:t. Internationell erfarenhet, språk och egna projekt: kopiera eller korta, lägg inte till.",
             "- References: copy exactly as in the CV. International experience, languages and personal projects: copy or shorten, never add."),
        pick("- Högst två A4-sidor, och det är ett hårt krav: högst 7 punkter för den nuvarande rollen, högst 3 för den näst senaste och en kort punkt för varje äldre roll. Skriv konkret, utan klichéer.",
             "- At most two A4 pages, and this is a hard limit: at most 7 bullets for the current role, at most 3 for the one before, and one short bullet for each older role. Be concrete, no clichés."),
        pick("- 'changes': förklara kort vad du gjort och varför. 'gaps': de krav i annonsen som CV:t inte visar (de ska INTE läggas till).",
             "- 'changes': briefly explain what you did and why. 'gaps': requirements in the ad that the CV does not show (they must NOT be added)."),
        pick("- Skriv inget om familj, bostad eller privatliv.", "- Write nothing about family, home or private life."),
    ];
    if !instruction.trim().is_empty() {
        p.extend([String::new(),
            if sv { format!("EXTRA ÖNSKEMÅL FRÅN {} (följ dem, men aldrig på bekostnad av reglerna ovan)", name.to_uppercase()) }
            else { format!("EXTRA REQUEST FROM {} (follow it, but never at the expense of the rules above)", name.to_uppercase()) },
            cut(instruction.trim(), 500)]);
    }
    p.extend([String::new(), "CV".into(), cut(cv, 9000), String::new(), pick("TJÄNST", "POSITION"),
        format!("{}: {}", if sv { "Titel" } else { "Title" }, job.title), format!("{}: {}", if sv { "Företag" } else { "Company" }, job.employer),
        format!("{}: {}", if sv { "Ort" } else { "Location" }, job.city), String::new(), pick("ANNONSTEXT", "AD TEXT"), cut(description, 7000)]);
    p.join("\n")
}

fn rx(cell: &'static OnceLock<Regex>, p: &str) -> &'static Regex { cell.get_or_init(|| Regex::new(p).unwrap()) }

fn tokens(s: &str) -> Vec<&str> {
    static T: OnceLock<Regex> = OnceLock::new();
    rx(&T, r"[A-Za-zÅÄÖåäö][A-Za-zÅÄÖåäö0-9+#.]*").find_iter(s).map(|m| m.as_str()).collect()
}

fn norm(s: &str) -> String {
    static A: OnceLock<Regex> = OnceLock::new();
    static B: OnceLock<Regex> = OnceLock::new();
    let a = rx(&A, r"[^\w\s+#./åäöÅÄÖ-]").replace_all(&s.to_lowercase(), " ").into_owned();
    rx(&B, r"\s+").replace_all(&a, " ").trim().to_string()
}

fn is_upper(t: &str) -> bool { t.chars().any(char::is_alphabetic) && !t.chars().any(char::is_lowercase) }
fn first_upper(t: &str) -> bool { t.chars().next().is_some_and(char::is_uppercase) }

/// Words that cannot be translated and so can be compared with the original: tool and product names, acronyms.
fn distinctive_tokens(item: &str) -> Vec<String> {
    let toks = tokens(item);
    let n = toks.len();
    toks.iter().enumerate().filter(|(i, t)| {
        if t.chars().count() < 2 { return false; }
        let special = is_upper(t) || t.chars().any(|c| c.is_ascii_digit() || c == '+' || c == '#') || (first_upper(t) && t.chars().skip(1).any(char::is_uppercase));
        // Short entries ("Terraform") are names: the first word counts too. In longer phrases it is capitalised only for starting the phrase.
        let capitalised = first_upper(t) && (*i > 0 || n <= 2);
        special || capitalised
    }).map(|(_, t)| t.to_string()).collect()
}

const TRANSLATED_NAMES: [&str; 12] = ["china", "india", "sweden", "swedish", "english", "swedes", "chinese", "indian", "scandinavian", "nordic", "europe", "european"];

/// Names and acronyms in running text (not the sentence's first word, which is always capitalised).
fn prose_names(text: &str) -> Vec<String> {
    static S: OnceLock<Regex> = OnceLock::new();
    let split = rx(&S, r"(?:[.!?]\s+|\n)");
    let mut out = vec![];
    for sentence in split.split(text) {
        for t in tokens(sentence).into_iter().skip(1) {
            if t.chars().count() > 2 && (first_upper(t) || t.chars().any(|c| c.is_ascii_digit() || c == '+' || c == '#')) { out.push(t.to_string()); }
        }
    }
    out
}

fn strs(v: &Value) -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }
fn st(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }

/// Checks the tailored CV against the original. Returns the cleaned result and the warnings.
pub fn validate_cv(cv_text: &str, result: &mut Map<String, Value>, lang: &str) -> Vec<String> {
    static NUM: OnceLock<Regex> = OnceLock::new();
    static YEAR: OnceLock<Regex> = OnceLock::new();
    let number = rx(&NUM, r"\b\d{1,3}(?:[ \u{00a0},.]\d{3})+\b|\b\d+\b");
    let digits = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };

    let mut src_words: HashSet<String> = tokens(cv_text).iter().map(|w| w.to_lowercase()).collect();
    let extra: Vec<String> = src_words.iter().map(|w| w.trim_end_matches('.').to_string()).collect();
    src_words.extend(extra);
    let src = norm(cv_text);
    let src_numbers: HashSet<String> = number.find_iter(cv_text).map(|m| digits(m.as_str())).collect();
    let mut warnings: Vec<String> = vec![];

    let mut skills = vec![];
    for grp in result.get("skills").and_then(Value::as_array).cloned().unwrap_or_default() {
        let mut kept = vec![];
        for item in strs(&grp["items"]) {
            let unknown: Vec<String> = distinctive_tokens(&item).into_iter().filter(|t| !src_words.contains(t.to_lowercase().trim_end_matches('.'))).collect();
            if !unknown.is_empty() && !src.contains(&norm(&item)) {
                warnings.push(format!("Tog bort “{item}” eftersom {} inte finns i ditt CV.", unknown.join(", ")));
            } else { kept.push(item); }
        }
        if !kept.is_empty() { skills.push(json!({"group": grp["group"], "items": kept})); }
    }
    result.insert("skills".into(), Value::Array(skills));

    let year = rx(&YEAR, r"(?:19|20)\d\d");
    for pos in result.get("experience").and_then(Value::as_array).into_iter().flatten() {
        let (employer, period, title) = (st(&pos["employer"]), st(&pos["period"]), st(&pos["title"]));
        if !src.contains(&norm(&employer)) { warnings.push(format!("Arbetsgivaren “{employer}” finns inte i ditt CV. Kontrollera.")); }
        if year.find_iter(&period).any(|y| !cv_text.contains(y.as_str())) {
            warnings.push(format!("Perioden “{period}” för {employer} stämmer inte med ditt CV. Kontrollera."));
        }
        if lang == "sv" && !src.contains(&norm(&title)) { warnings.push(format!("Titeln “{title}” hos {employer} står inte ordagrant i ditt CV. Kontrollera.")); }
    }

    let mut texts: Vec<String> = vec![st(&result["profile"]), st(&result["headline"])];
    for p in result.get("experience").and_then(Value::as_array).into_iter().flatten() { texts.extend(strs(&p["bullets"])); }
    for g in result.get("skills").and_then(Value::as_array).into_iter().flatten() { texts.extend(strs(&g["items"])); }
    let mut found: Vec<String> = texts.iter().flat_map(|t| number.find_iter(t).map(|m| digits(m.as_str())).collect::<Vec<_>>())
        .collect::<HashSet<_>>().difference(&src_numbers).filter(|n| !n.is_empty()).cloned().collect();
    found.sort();
    warnings.extend(found.iter().map(|n| format!("Siffran {n} står inte i ditt CV. Kontrollera.")));
    let mut flagged: Vec<String> = vec![];
    for t in &texts {
        for tok in prose_names(t) {
            let low = tok.to_lowercase();
            if !src_words.contains(low.trim_end_matches('.')) && !TRANSLATED_NAMES.contains(&low.as_str()) && !flagged.contains(&tok) { flagged.push(tok); }
        }
    }
    warnings.extend(flagged.iter().map(|t| format!("“{t}” står inte i ditt CV. Kontrollera.")));
    warnings
}

pub fn tailor_cv(model: &str, name: &str, cv: &str, job: &JobRow, description: &str, configured: &str, lang: Option<&str>, instruction: &str) -> Result<Value, AiError> {
    let lang = lang.unwrap_or_else(|| detect_language(if description.is_empty() { &job.title } else { description }));
    let data = crate::llm::run(&build_prompt(name, cv, job, description, lang, instruction), model, Some(&schema()), 420, configured, false)?;
    let mut r = claude::structured(&data)?;
    let required = ["headline", "profile", "skills", "experience", "international", "languages", "projects", "references", "changes", "gaps"];
    let missing: Vec<&str> = required.into_iter().filter(|k| !r.contains_key(*k)).collect();
    let no_exp = r.get("experience").and_then(Value::as_array).is_none_or(|a| a.is_empty());
    if !missing.is_empty() || no_exp {
        return Err(AiError(format!("Svaret saknade {}.", if missing.is_empty() { "anställningar".to_string() } else { missing.join(", ") })));
    }
    let warnings = validate_cv(cv, &mut r, lang);
    r.insert("warnings".into(), json!(warnings));
    r.insert("_lang".into(), lang.into());
    r.insert("_model".into(), model.into());
    Ok(Value::Object(r))
}

/// Readable preview / plain text of the tailored CV.
pub fn to_text(cv: &Value, name: &str) -> String {
    let en = cv["_lang"] == "en";
    let h = |sv: &'static str, e: &'static str| if en { e } else { sv }.to_string();
    let mut out: Vec<String> = vec![name.into(), st(&cv["headline"]), String::new(), h("Profil", "Profile"), st(&cv["profile"]), String::new(), h("Kärnkompetenser", "Core skills")];
    out.extend(cv["skills"].as_array().into_iter().flatten().map(|g| format!("{}: {}", st(&g["group"]), strs(&g["items"]).join(", "))));
    out.extend([String::new(), h("Arbetslivserfarenhet", "Work experience")]);
    for p in cv["experience"].as_array().into_iter().flatten() {
        out.push(format!("{} | {} ({})", st(&p["title"]), st(&p["employer"]), st(&p["period"])));
        out.extend(strs(&p["bullets"]).into_iter().map(|b| format!("  - {b}")));
        out.push(String::new());
    }
    let intl = strs(&cv["international"]);
    if !intl.is_empty() { out.push(h("Internationell erfarenhet", "International experience")); out.extend(intl.into_iter().map(|x| format!("  - {x}"))); out.push(String::new()); }
    if !st(&cv["languages"]).is_empty() { out.extend([h("Språk", "Languages"), st(&cv["languages"]), String::new()]); }
    if cv["projects"].as_array().is_some_and(|p| !p.is_empty()) {
        out.push(h("Egna projekt", "Personal projects"));
        out.extend(cv["projects"].as_array().unwrap().iter().map(|p| format!("  - {}: {}", st(&p["name"]), st(&p["description"]))));
        out.push(String::new());
    }
    let refs = match &cv["references"] { Value::String(s) => vec![s.clone()], v => strs(v) };
    if !refs.is_empty() { out.push(h("Referenser", "References")); out.extend(refs); }
    format!("{}\n", out.join("\n").trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CV: &str = "Test Person\nLinux-specialist sedan 1996. System Engineer hos Acme IT 2006–2026. Ansible, Terraform, RHEL, Bash. 12 000 servrar på Nutanix.";

    fn result(v: Value) -> Map<String, Value> { v.as_object().unwrap().clone() }

    #[test]
    fn invented_skills_are_removed_and_known_ones_kept() {
        let mut r = result(json!({"skills": [{"group": "Verktyg", "items": ["Ansible", "Kubernetes", "Bash/Ksh"]}], "experience": [], "profile": "", "headline": ""}));
        let w = validate_cv(CV, &mut r, "sv");
        let items = strs(&r["skills"][0]["items"]);
        assert_eq!(items, ["Ansible"]);
        assert!(w.iter().any(|x| x.contains("Kubernetes") && x.starts_with("Tog bort")));
        assert!(w.iter().any(|x| x.contains("Ksh")));
    }

    #[test]
    fn unknown_employer_period_and_figures_are_flagged() {
        let mut r = result(json!({"skills": [], "profile": "Ansvarade för 500 servrar och 12 000 noder.", "headline": "",
            "experience": [{"title": "System Engineer", "employer": "Spotify", "period": "2010–2012", "bullets": ["Drift hos Spotify"]}]}));
        let w = validate_cv(CV, &mut r, "sv");
        assert!(w.iter().any(|x| x.contains("Arbetsgivaren “Spotify”")), "{w:?}");
        assert!(w.iter().any(|x| x.contains("Perioden “2010–2012”")));
        assert!(w.iter().any(|x| x == "Siffran 500 står inte i ditt CV. Kontrollera."));
        assert!(!w.iter().any(|x| x.contains("Siffran 12000")), "figures that are in the CV are fine");
    }

    #[test]
    fn faithful_cv_has_no_warnings() {
        let mut r = result(json!({"skills": [{"group": "Automation", "items": ["Ansible", "Terraform"]}], "profile": "Linux-specialist sedan 1996.", "headline": "Linux",
            "experience": [{"title": "System Engineer", "employer": "Acme IT", "period": "2006–2026", "bullets": ["Drift av 12 000 servrar på Nutanix"]}]}));
        assert_eq!(validate_cv(CV, &mut r, "sv"), Vec::<String>::new());
    }

    #[test]
    fn prompt_forbids_additions_and_names_the_role() {
        let job = JobRow { title: "Linux".into(), employer: "Acme".into(), city: "Lund".into(), ..Default::default() };
        let p = build_prompt("Test Person", "CV-TEXT", &job, "AD", "sv", "Betona drift");
        for w in ["Anpassa Test Persons CV", "ENBART fakta", "Betona drift", "EXTRA ÖNSKEMÅL FRÅN TEST PERSON", "CV-TEXT"] { assert!(p.contains(w), "{w}"); }
    }
}
