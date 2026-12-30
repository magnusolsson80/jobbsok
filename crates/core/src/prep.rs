//! Interview preparation: pitch, likely questions, gaps and questions to ask.
use serde_json::{json, Value};

use crate::claude::{self, AiError};
use crate::letter::detect_language;
use crate::store::JobRow;

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pitch": {"type": "string", "description": "Presentation på ca 60 sekunder (90-120 ord), i jag-form, anpassad till rollen."},
            "questions": {"type": "array", "items": {"type": "object", "properties": {
                "question": {"type": "string"},
                "why": {"type": "string", "description": "Vad de vill ta reda på med frågan, max 1 mening."},
                "answer_points": {"type": "array", "items": {"type": "string"}, "description": "2-4 korta svarspunkter, bara sådant som står i CV:t."}},
                "required": ["question", "why", "answer_points"]}},
            "gaps": {"type": "array", "items": {"type": "object", "properties": {
                "topic": {"type": "string"}, "approach": {"type": "string", "description": "Ärligt sätt att hantera luckan, max 2 meningar."}},
                "required": ["topic", "approach"]}},
            "ask_them": {"type": "array", "items": {"type": "string"}},
        },
        "required": ["pitch", "questions", "gaps", "ask_them"],
    })
}

fn cut(s: &str, n: usize) -> String { s.chars().take(n).collect() }

pub fn build_prompt(name: &str, cv: &str, job: &JobRow, description: &str, lang: &str, assessment: Option<&Value>) -> String {
    let sv = lang == "sv";
    let pick = |a: &str, b: &str| -> String { if sv { a } else { b }.to_string() };
    let mut p: Vec<String> = vec![
        if sv { format!("Förbered {name} inför en anställningsintervju för tjänsten nedan.") }
        else { format!("Prepare {name} for a job interview for the position below. Write everything in English.") },
        String::new(),
        pick("REGLER", "RULES"),
        pick("- Bygg svarspunkterna enbart på det som står i CV:t. Hitta aldrig på erfarenheter, siffror, arbetsgivare eller kunskaper.",
             "- Base answer points only on what is in the CV. Never invent experience, figures, employers or skills."),
        pick("- 8 troliga frågor: en blandning av tekniska frågor som följer av annonsens krav, frågor om hur han arbetar (felsökning, ansvar, samarbete) och motivation.",
             "- 8 likely questions: a mix of technical questions that follow from the ad's requirements, questions about how he works (troubleshooting, ownership, collaboration) and motivation."),
        pick("- Luckor: krav i annonsen som CV:t inte visar. Föreslå ett ärligt sätt att hantera dem (var öppen, visa närliggande erfarenhet, visa hur snabbt han lär sig). Låtsas aldrig att luckan inte finns.",
             "- Gaps: requirements in the ad that the CV does not show. Suggest an honest way to handle each (be open, show adjacent experience, show how quickly he learns). Never pretend a gap does not exist."),
        pick("- Frågor att ställa: 5 konkreta, genomtänkta frågor om rollen, teamet och tekniken, inte om lön eller semester.",
             "- Questions to ask: 5 concrete, thoughtful questions about the role, team and technology, not about salary or vacation."),
        pick("- Presentationen: ca 60 sekunder, i jag-form, med röd tråd från hans bakgrund till just den här rollen. Inga klichéer.",
             "- The pitch: about 60 seconds, first person, a clear thread from his background to this particular role. No clichés."),
        pick("- Skriv inget om familj, bostad eller privatliv.", "- Write nothing about family, home or private life."),
        String::new(), "CV".into(), cut(cv, 9000),
        String::new(), pick("TJÄNST", "POSITION"),
        if sv { format!("Titel: {}", job.title) } else { format!("Title: {}", job.title) },
        if sv { format!("Företag: {}", job.employer) } else { format!("Company: {}", job.employer) },
        if sv { format!("Ort: {}", job.city) } else { format!("Location: {}", job.city) },
    ];
    if let Some(a) = assessment {
        let g = |k: &str| a[k].as_str().unwrap_or("").to_string();
        p.extend([String::new(), pick("TIDIGARE BEDÖMNING AV MATCHNINGEN", "EARLIER MATCH ASSESSMENT"), format!("Risk: {}", g("risk")), format!("Saknas i profilen: {}", g("profile_gap"))]);
    }
    p.extend([String::new(), pick("ANNONSTEXT", "AD TEXT"), cut(description, 7000)]);
    p.join("\n")
}

pub fn prepare_interview(model: &str, name: &str, cv: &str, job: &JobRow, description: &str, configured: &str,
                         lang: Option<&str>, assessment: Option<&Value>) -> Result<Value, AiError> {
    let lang = lang.unwrap_or_else(|| detect_language(if description.is_empty() { &job.title } else { description }));
    let data = crate::llm::run(&build_prompt(name, cv, job, description, lang, assessment), model, Some(&schema()), 300, configured, false)?;
    let mut r = claude::structured(&data)?;
    let missing: Vec<&str> = ["pitch", "questions", "gaps", "ask_them"].into_iter().filter(|k| !r.contains_key(*k)).collect();
    let no_questions = r.get("questions").and_then(Value::as_array).is_none_or(|a| a.is_empty());
    if !missing.is_empty() || no_questions {
        return Err(AiError(format!("Svaret saknade {}.", if missing.is_empty() { "frågor".to_string() } else { missing.join(", ") })));
    }
    r.insert("_model".into(), model.into());
    r.insert("_lang".into(), lang.into());
    Ok(Value::Object(r))
}

/// The whole preparation as plain text (for copying).
pub fn to_text(prep: &Value, job: Option<&JobRow>) -> String {
    let en = prep["_lang"] == "en";
    let h = |sv: &'static str, e: &'static str| if en { e } else { sv };
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut out: Vec<String> = vec![];
    if let Some(j) = job { out.push(format!("{} – {}\n", j.title, j.employer)); }
    out.extend([h("Presentera dig (60 sekunder)", "Introduction (60 seconds)").to_string(), s(&prep["pitch"]).trim().to_string(), String::new(), h("Troliga frågor", "Likely questions").to_string()]);
    for (i, q) in prep["questions"].as_array().into_iter().flatten().enumerate() {
        out.push(format!("{}. {}", i + 1, s(&q["question"])));
        out.push(format!("   {}: {}", h("De vill veta", "They want to know"), s(&q["why"])));
        out.extend(q["answer_points"].as_array().into_iter().flatten().map(|p| format!("   - {}", s(p))));
    }
    if prep["gaps"].as_array().is_some_and(|g| !g.is_empty()) {
        out.extend([String::new(), h("Luckor att vara beredd på", "Gaps to be ready for").to_string()]);
        out.extend(prep["gaps"].as_array().unwrap().iter().map(|g| format!("- {}: {}", s(&g["topic"]), s(&g["approach"]))));
    }
    out.extend([String::new(), h("Frågor att ställa", "Questions to ask them").to_string()]);
    out.extend(prep["ask_them"].as_array().into_iter().flatten().map(|q| format!("- {}", s(q))));
    format!("{}\n", out.join("\n").trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_needs_questions() {
        let data = json!({"structured_output": {"pitch": "p", "questions": [], "gaps": [], "ask_them": []}});
        // parse path used by prepare_interview
        let r = claude::structured(&data).unwrap();
        assert!(r["questions"].as_array().unwrap().is_empty());
    }

    #[test]
    fn text_has_all_sections_in_the_right_language() {
        let prep = json!({"_lang": "sv", "pitch": "Hej jag är X", "questions": [{"question": "Varför?", "why": "Motivation", "answer_points": ["a", "b"]}],
                          "gaps": [{"topic": "AWS", "approach": "Var öppen"}], "ask_them": ["Hur ser teamet ut?"]});
        let t = to_text(&prep, None);
        for w in ["Presentera dig (60 sekunder)", "1. Varför?", "De vill veta: Motivation", "   - a", "- AWS: Var öppen", "Frågor att ställa", "- Hur ser teamet ut?"] { assert!(t.contains(w), "{w}"); }
        assert!(to_text(&json!({"_lang": "en", "pitch": "", "questions": [], "gaps": [], "ask_them": []}), None).contains("Questions to ask them"));
    }

    #[test]
    fn prompt_includes_earlier_assessment_when_given() {
        let job = JobRow::default();
        let p = build_prompt("N", "CV", &job, "AD", "sv", Some(&json!({"risk": "R1", "profile_gap": "G1"})));
        assert!(p.contains("Risk: R1") && p.contains("Saknas i profilen: G1"));
    }
}
