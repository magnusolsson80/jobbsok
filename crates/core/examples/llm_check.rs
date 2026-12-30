//! Tries Google Gemini or OpenAI with YOUR key, since it cannot be tried without one.
//! Usage:  GEMINI_API_KEY=... cargo run -p jobbsok-core --example llm_check -- gemini [model]
//!         OPENAI_API_KEY=... cargo run -p jobbsok-core --example llm_check -- openai [model]
//! It lists the models your key can use, then asks one small question with a JSON schema (what the app does for assessments).
use jobbsok_core::llm::{self, Provider};
use jobbsok_core::secrets;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let which = a.get(1).map(String::as_str).unwrap_or("");
    let (provider, key) = match which { "gemini" => (Provider::Gemini, secrets::key_for("gemini")), "openai" => (Provider::OpenAi, secrets::key_for("openai")), _ => { eprintln!("usage: llm_check gemini|openai [model]"); return } };
    println!("key found: {}", !key.is_empty());
    let models = match llm::list_models(provider, &key) { Ok(m) => m, Err(e) => { println!("MODEL LIST FAILED: {e}"); return } };
    println!("{} models; first ones: {:?}", models.len(), models.iter().take(8).collect::<Vec<_>>());
    let Some(model) = a.get(2).cloned().or_else(|| models.first().cloned()) else { println!("no model to try"); return };
    let spec = format!("{which}:{model}");
    let schema = serde_json::json!({"type": "object", "properties": {"svar": {"type": "string"}, "tal": {"type": "integer", "minimum": 0, "maximum": 100}}, "required": ["svar", "tal"]});
    println!("trying {spec} with a JSON schema ...");
    match llm::run("Svara med ordet ok i fältet svar och talet 42 i fältet tal.", &spec, Some(&schema), 60, "", false) {
        Ok(v) => println!("OK, structured answer: {}", v["structured_output"]),
        Err(e) => println!("FAILED: {e}"),
    }
}
