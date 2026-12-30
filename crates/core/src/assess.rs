//! AI assessment of one ad: prompt, JSON schema, result checks and the consistency guard.
use regex::Regex;
use serde_json::{json, Map, Value};

use crate::claude::{self, AiError};
use crate::store::JobRow;

pub const REQUIRED: [&str; 11] = ["source_quality", "score", "match", "category", "blocker", "recommendation",
    "strength", "risk", "profile_gap", "why_now", "reason"];

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "source_quality": {"type": "string", "enum": ["Fullständigt", "Delvis", "Extern hänvisning"]},
            "score": {"type": "integer", "minimum": 0, "maximum": 100},
            "match": {"type": "string", "enum": ["Hög", "Medel", "Låg"]},
            "category": {"type": "string", "enum": ["Kärnjobb", "Närliggande", "Stretch", "Avstå"]},
            "blocker": {"type": "string", "enum": ["Ja", "Nej", "Osäker"]},
            "recommendation": {"type": "string", "enum": ["SÖK", "UNDERSÖK", "AVSTÅ"]},
            "strength": {"type": "string", "description": "Kandidatens starkaste match mot annonsen, max 1 mening."},
            "risk": {"type": "string", "description": "Största risken eller luckan, max 1 mening."},
            "profile_gap": {"type": "string", "description": "Profilfakta med status Okänt som annonsen uttryckligen kräver, annars tom sträng."},
            "why_now": {"type": "string", "description": "Varför det är läge att söka nu, max 1 mening."},
            "reason": {"type": "string", "description": "Sammanfattande motivering, max 2 meningar."},
        },
        "required": REQUIRED,
    })
}

/// Used when the user has not written a goal in Settings.
pub const DEFAULT_GOAL: &str = "Hitta jobb som passar kandidatens profil och CV inom pendlingsavstånd från hemorten. \
Kandidaten vill ha praktiskt arbete som matchar sin erfarenhet, inte roller som ligger klart utanför den.";

pub fn build_prompt(name: &str, goal: &str, profile: &str, job: &JobRow, description: &str) -> String {
    let goal = if goal.trim().is_empty() { DEFAULT_GOAL } else { goal.trim() };
    [
        format!("Bedöm detta jobb för {name}."),
        String::new(),
        "MÅL".into(),
        goal.into(),
        "Bedöm faktisk möjlighet att bli kallad och om rollen är ett rimligt nästa steg, inte bara om titeln låter rätt.".into(),
        "Kategorier: Kärnjobb = matchar CV och mål direkt. Närliggande = angränsande roller. Stretch = möjligt men med tydliga luckor. (Står kategorierna definierade i målet ovan gäller de.)".into(),
        String::new(),
        "KANDIDATPROFIL".into(),
        profile.into(),
        String::new(),
        "BEDÖMNINGSREGLER".into(),
        "- Hitta aldrig på erfarenheter, utbildning, språk, körkort eller andra meriter.".into(),
        "- Kandidatprofilens Status Ja/Nej/Okänt ska följas strikt.".into(),
        "- Skilj strikt på KRAV och MERITERANDE/ÖNSKVÄRT.".into(),
        "- Sätt blocker = Ja endast när annonsen innehåller ett uttryckligt skallkrav som kandidatprofilen dokumenterat med Status Nej eller på annat sätt tydligt säger att kandidaten inte uppfyller.".into(),
        "- Meriterande, önskvärda eller föredragna kvalifikationer får aldrig ensamma ge blocker = Ja.".into(),
        "- Om ett uttryckligt krav finns men kandidatprofilen har Status Okänt eller saknar uppgiften, sätt blocker = Osäker och ange faktumet i profile_gap.".into(),
        "- Om inga centrala profiluppgifter behöver verifieras ska profile_gap vara en tom sträng.".into(),
        "- Avsaknad av exakt branschbakgrund är inte automatiskt en spärr.".into(),
        "- AVSTÅ bör normalt användas när ett tydligt obligatoriskt krav saknas eller när rollen ligger klart utanför realistisk profil.".into(),
        "- SÖK kan användas även vid en ofullständig matchning om inga tydliga skallkrav blockerar och överförbara erfarenheter är rimliga.".into(),
        "- UNDERSÖK används när ett viktigt krav är oklart och behöver verifieras innan ansökan.".into(),
        "- Den regelbaserade bedömningen nedan är en datapunkt, inte facit. Full annonstext väger tyngre än jobbtiteln.".into(),
        "- Om annonstexten i huvudsak hänvisar till en extern webbplats, sätt source_quality = Extern hänvisning. Om viktiga delar saknas, Delvis. Annars Fullständigt.".into(),
        "- Svara på svenska. Varje textfält är 1–2 korta meningar. Upprepa dig inte. Hitta inte på fakta om kandidaten eller annonsen.".into(),
        "- strength = den starkaste matchen, risk = största luckan eller risken. Skriv inte kategorinamn eller ordet Okänt som värde.".into(),
        String::new(),
        "JOBB".into(),
        format!("Titel: {}", job.title),
        format!("Företag: {}", job.employer),
        format!("Ort: {}", job.city),
        format!("GeoMatch: {}", job.geo),
        String::new(),
        "REGELMOTORNS BEDÖMNING".into(),
        format!("Status: {}", job.status),
        format!("Motivering: {}", job.reason),
        String::new(),
        "ANNONSTEXT".into(),
        description.into(),
    ].join("\n")
}

fn text(r: &Map<String, Value>, k: &str) -> String { r.get(k).and_then(Value::as_str).unwrap_or("").to_string() }

/// Stops contradictory SÖK decisions when the model's own profile gap shows that a requirement must be verified.
pub fn enforce_consistency(r: &mut Map<String, Value>) {
    let gap = text(r, "profile_gap").to_lowercase();
    let has = |p: &str| Regex::new(p).unwrap().is_match(&gap);
    let unknown = has(r"(okänt|inte verifier|ej verifier|saknas|behöver.{0,40}(kontroller|verifier))");
    let explicit = has(r"(uttryckligt krav|uttryckligt skallkrav|skallkrav)");
    let negated = has(r"(inte|ej|snarare än).{0,45}(uttryckligt krav|skallkrav)");
    let unclear_edu = has(r"utbildning") && has(r"behöver.{0,40}(kontroller|verifier)");

    if text(r, "recommendation") == "SÖK" && (text(r, "blocker") == "Osäker" || (explicit && !negated && unknown) || unclear_edu) {
        r.insert("blocker".into(), "Osäker".into());
        r.insert("recommendation".into(), "UNDERSÖK".into());
        let reason = format!("Automatisk konsekvenskontroll: ett centralt krav behöver verifieras före ansökan. {}", text(r, "reason"));
        r.insert("reason".into(), reason.into());
    }
    if text(r, "blocker") == "Ja" && text(r, "recommendation") != "AVSTÅ" {
        r.insert("recommendation".into(), "AVSTÅ".into());
        let reason = format!("Automatisk konsekvenskontroll: ett dokumenterat skallkrav saknas. {}", text(r, "reason"));
        r.insert("reason".into(), reason.into());
    }
}

/// Reads the structured result from a `claude -p` response and checks that every field is present.
pub fn parse_result(data: &Value, model: &str) -> Result<Value, AiError> {
    let mut obj = match data.get("structured_output") {
        Some(Value::Object(o)) => o.clone(),
        _ => match serde_json::from_str::<Value>(data["result"].as_str().unwrap_or("")) {
            Ok(Value::Object(o)) => o,
            _ => return Err(AiError("Svaret var inte giltig JSON.".into())),
        },
    };
    let missing: Vec<&str> = REQUIRED.iter().copied().filter(|k| !obj.contains_key(*k)).collect();
    if !missing.is_empty() { return Err(AiError(format!("Svaret saknar fält: {}", missing.join(", ")))); }
    enforce_consistency(&mut obj);
    obj.insert("_model".into(), model.into());
    Ok(Value::Object(obj))
}

pub fn assess_job(model: &str, name: &str, goal: &str, profile: &str, job: &JobRow, description: &str, configured: &str) -> Result<Value, AiError> {
    let desc: String = description.chars().take(12000).collect();
    let data = claude::run(&build_prompt(name, goal, profile, job, &desc), model, Some(&schema()), 240, configured, false)?;
    parse_result(&data, model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(extra: Value) -> Value {
        let mut base = json!({"source_quality": "Fullständigt", "score": 80, "match": "Hög", "category": "Kärnjobb", "blocker": "Nej",
            "recommendation": "SÖK", "strength": "s", "risk": "r", "profile_gap": "", "why_now": "w", "reason": "bra"});
        base.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        base
    }

    #[test]
    fn clean_result_passes_unchanged() {
        let r = parse_result(&json!({"structured_output": ok(json!({}))}), "sonnet").unwrap();
        assert_eq!(r["recommendation"], "SÖK");
        assert_eq!(r["_model"], "sonnet");
    }

    #[test]
    fn unverified_requirement_turns_sok_into_undersok() {
        let r = parse_result(&json!({"structured_output": ok(json!({"profile_gap": "Uttryckligt krav på examen som saknas i profilen (Okänt)"}))}), "m").unwrap();
        assert_eq!((r["recommendation"].as_str(), r["blocker"].as_str()), (Some("UNDERSÖK"), Some("Osäker")));
        assert!(r["reason"].as_str().unwrap().starts_with("Automatisk konsekvenskontroll"));
    }

    #[test]
    fn blocker_yes_forces_avsta() {
        let r = parse_result(&json!({"structured_output": ok(json!({"blocker": "Ja"}))}), "m").unwrap();
        assert_eq!(r["recommendation"], "AVSTÅ");
    }

    #[test]
    fn json_in_result_text_is_accepted_and_missing_fields_rejected() {
        let good = parse_result(&json!({"result": ok(json!({})).to_string()}), "m");
        assert!(good.is_ok());
        let bad = parse_result(&json!({"structured_output": {"score": 5}}), "m").unwrap_err();
        assert!(bad.0.starts_with("Svaret saknar fält"));
        assert!(parse_result(&json!({"result": "inte json"}), "m").is_err());
    }

    #[test]
    fn prompt_carries_profile_job_and_ad_text() {
        let job = JobRow { title: "Linux".into(), employer: "Acme".into(), city: "Lund".into(), geo: "Skåne".into(), status: "BEHÅLL".into(), reason: "r".into(), ..Default::default() };
        let p = build_prompt("Test Person", "MITT-MÅL", "PROFIL-RAD", &job, "ANNONS-TEXT");
        for want in ["Bedöm detta jobb för Test Person.", "MITT-MÅL", "PROFIL-RAD", "Titel: Linux", "Företag: Acme", "ANNONS-TEXT"] { assert!(p.contains(want), "{want}"); }
    }
}
