//! One door to the AI: Claude Code (the user's login, no key), or Google Gemini and OpenAI through their web APIs with the
//! user's own API key. The model is a string: `sonnet`/`haiku`/`opus` (Claude Code), `gemini:<model>` or `openai:<model>`.
//! Every call returns the same shape as `claude::run`: `{"result": text}` and, when a schema was given and the answer parsed,
//! `"structured_output"`. Gmail calls always go to Claude Code: only its Gmail connector is used, read-only.
use serde_json::{json, Map, Value};
use std::time::Duration;

pub use crate::claude::AiError;
use crate::claude::{self, SYSTEM_PROMPT};
use crate::secrets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider { Claude, Gemini, OpenAi }

impl Provider {
    pub fn name(self) -> &'static str { match self { Provider::Claude => "Claude", Provider::Gemini => "Google", Provider::OpenAi => "OpenAI" } }
    fn key_name(self) -> &'static str { match self { Provider::Gemini => "gemini", Provider::OpenAi => "openai", Provider::Claude => "" } }
}

/// "gemini:gemini-x" -> (Gemini, "gemini-x"); "openai:gpt-x" -> (OpenAi, "gpt-x"); anything else is a Claude model name.
pub fn split_spec(spec: &str) -> (Provider, &str) {
    if let Some(m) = spec.strip_prefix("gemini:") { (Provider::Gemini, m.trim()) }
    else if let Some(m) = spec.strip_prefix("openai:") { (Provider::OpenAi, m.trim()) }
    else { (Provider::Claude, spec) }
}

fn err<T>(m: impl Into<String>) -> Result<T, AiError> { Err(AiError(m.into())) }

fn base(var: &str, default: &str) -> String { std::env::var(var).ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| default.into()).trim_end_matches('/').to_string() }
fn gemini_base() -> String { base("JOBSOK_GEMINI_BASE", "https://generativelanguage.googleapis.com") }
fn openai_base() -> String { base("JOBSOK_OPENAI_BASE", "https://api.openai.com") }

// ---------------------------------------------------------------- HTTP

enum HttpError { Status(u16, String), Net(String) }

fn send(req: ureq::Request, body: Option<&Value>) -> Result<Value, HttpError> {
    let result = match body { Some(b) => req.send_json(b.clone()), None => req.call() };
    match result {
        Ok(r) => r.into_json::<Value>().map_err(|e| HttpError::Net(e.to_string())),
        Err(ureq::Error::Status(code, resp)) => Err(HttpError::Status(code, resp.into_string().unwrap_or_default())),
        Err(e) => Err(HttpError::Net(e.to_string())),
    }
}

/// Tries again on rate limits, server errors and network errors (twice, after one and two seconds).
fn with_retries(mut once: impl FnMut() -> Result<Value, HttpError>) -> Result<Value, HttpError> {
    let mut delay = 1;
    for attempt in 1..=3 {
        match once() {
            Err(HttpError::Status(code, _)) if (code == 429 || code >= 500) && attempt < 3 => {}
            Err(HttpError::Net(_)) if attempt < 3 => {}
            other => return other,
        }
        std::thread::sleep(Duration::from_secs(delay));
        delay *= 2;
    }
    unreachable!()
}

fn agent(timeout: Duration) -> ureq::Agent { ureq::AgentBuilder::new().timeout(timeout).user_agent("jobbsok/2.0").build() }

fn api_message(body: &str) -> String {
    serde_json::from_str::<Value>(body).ok().and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or_else(|| body.to_string())
}

/// A readable message in Swedish for a failed call.
fn explain(provider: Provider, model: &str, e: HttpError) -> AiError {
    let who = provider.name();
    match e {
        HttpError::Net(m) => AiError(format!("Kunde inte nå {who}: {}", m.chars().take(200).collect::<String>())),
        HttpError::Status(code, body) => {
            let msg = api_message(&body);
            let low = msg.to_lowercase();
            let text = if code == 401 || code == 403 || low.contains("api key not valid") || low.contains("incorrect api key") || low.contains("api_key_invalid") {
                format!("API-nyckeln avvisades av {who}. Kontrollera nyckeln i Inställningar › AI.")
            } else if code == 429 {
                format!("Din gräns hos {who} är nådd just nu ({}). Försök igen senare eller kontrollera din kvot.", msg.chars().take(120).collect::<String>())
            } else if code == 404 || (code == 400 && low.contains("model") && (low.contains("not found") || low.contains("does not exist") || low.contains("not supported"))) {
                format!("Modellen “{model}” finns inte hos {who} eller får inte användas med din nyckel. Välj en annan modell i Inställningar › AI.")
            } else { format!("{who} svarade med fel {code}: {}", msg.chars().take(300).collect::<String>()) };
            AiError(text)
        }
    }
}

// ---------------------------------------------------------------- schemas

/// Removes what the web APIs do not take in structured-output schemas (value ranges are checked by the program itself).
fn clean_schema(v: &Value, upper_types: bool, strict_objects: bool) -> Value {
    match v {
        Value::Object(o) => {
            let mut out = Map::new();
            for (k, val) in o {
                if k == "minimum" || k == "maximum" { continue; }
                if k == "type" {
                    if let Some(t) = val.as_str() { out.insert(k.clone(), if upper_types { t.to_uppercase().into() } else { t.into() }); continue; }
                }
                out.insert(k.clone(), clean_schema(val, upper_types, strict_objects));
            }
            if strict_objects && o.get("type").and_then(Value::as_str) == Some("object") {
                out.insert("additionalProperties".into(), false.into());
                if let Some(props) = o.get("properties").and_then(Value::as_object) {
                    out.insert("required".into(), props.keys().map(|k| Value::String(k.clone())).collect());      // strict mode wants every field required
                }
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| clean_schema(x, upper_types, strict_objects)).collect()),
        other => other.clone(),
    }
}

// ---------------------------------------------------------------- Gemini

pub fn gemini_request(prompt: &str, schema: Option<&Value>) -> Value {
    let mut body = json!({"systemInstruction": {"parts": [{"text": SYSTEM_PROMPT}]}, "contents": [{"role": "user", "parts": [{"text": prompt}]}]});
    if let Some(s) = schema { body["generationConfig"] = json!({"responseMimeType": "application/json", "responseSchema": clean_schema(s, true, false)}); }
    body
}

pub fn gemini_text(resp: &Value) -> Result<String, AiError> {
    let parts = resp["candidates"][0]["content"]["parts"].as_array();
    let text: String = parts.into_iter().flatten().filter_map(|p| p["text"].as_str()).collect();
    if !text.trim().is_empty() { return Ok(text); }
    if let Some(reason) = resp["promptFeedback"]["blockReason"].as_str() { return err(format!("Google blockerade förfrågan ({reason}).")); }
    match resp["candidates"][0]["finishReason"].as_str() {
        Some("SAFETY") => err("Googles säkerhetsfilter stoppade svaret."),
        Some("MAX_TOKENS") => err("Svaret blev för långt för modellen. Försök igen eller välj en annan modell."),
        _ => err("Google returnerade ingen text."),
    }
}

fn gemini_run(prompt: &str, model: &str, schema: Option<&Value>, timeout: Duration, key: &str) -> Result<Value, AiError> {
    if key.is_empty() { return err("Ingen API-nyckel för Google. Lägg in den i Inställningar › AI."); }
    if model.is_empty() { return err("Välj en Google-modell i Inställningar › AI (hämta listan med din nyckel)."); }
    let url = format!("{}/v1beta/models/{}:generateContent", gemini_base(), urlencoding::encode(model));
    let body = gemini_request(prompt, schema);
    let a = agent(timeout);
    let resp = with_retries(|| send(a.post(&url).set("x-goog-api-key", key).set("Content-Type", "application/json"), Some(&body))).map_err(|e| explain(Provider::Gemini, model, e))?;
    Ok(wrap(gemini_text(&resp)?, schema))
}

// ---------------------------------------------------------------- OpenAI

/// `strict`: ask for a guaranteed JSON-schema answer. Without it the schema goes into the prompt and the answer is a JSON object.
pub fn openai_request(model: &str, prompt: &str, schema: Option<&Value>, strict: bool) -> Value {
    let mut system = SYSTEM_PROMPT.to_string();
    let mut body = json!({"model": model});
    match schema {
        Some(s) if strict => { body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "svar", "strict": true, "schema": clean_schema(s, false, true)}}); }
        Some(s) => {
            body["response_format"] = json!({"type": "json_object"});
            system.push_str(&format!("\nSvara med ett JSON-objekt som följer exakt detta JSON-schema: {}", clean_schema(s, false, false)));
        }
        None => {}
    }
    body["messages"] = json!([{"role": "system", "content": system}, {"role": "user", "content": prompt}]);
    body
}

pub fn openai_text(resp: &Value) -> Result<String, AiError> {
    let msg = &resp["choices"][0]["message"];
    if let Some(r) = msg["refusal"].as_str().filter(|r| !r.is_empty()) { return err(format!("OpenAI avböjde att svara: {}", r.chars().take(200).collect::<String>())); }
    match msg["content"].as_str().filter(|t| !t.trim().is_empty()) {
        Some(t) => Ok(t.to_string()),
        None => err(if resp["choices"][0]["finish_reason"] == "length" { "Svaret blev för långt för modellen. Försök igen eller välj en annan modell." } else { "OpenAI returnerade ingen text." }),
    }
}

fn openai_run(prompt: &str, model: &str, schema: Option<&Value>, timeout: Duration, key: &str) -> Result<Value, AiError> {
    if key.is_empty() { return err("Ingen API-nyckel för OpenAI. Lägg in den i Inställningar › AI."); }
    if model.is_empty() { return err("Välj en OpenAI-modell i Inställningar › AI (hämta listan med din nyckel)."); }
    let url = format!("{}/v1/chat/completions", openai_base());
    let a = agent(timeout);
    let call = |strict: bool| {
        let body = openai_request(model, prompt, schema, strict);
        with_retries(|| send(a.post(&url).set("Authorization", &format!("Bearer {key}")).set("Content-Type", "application/json"), Some(&body)))
    };
    let resp = match call(true) {
        // Some models or schemas are refused in strict mode: try once more with a plain JSON answer.
        Err(HttpError::Status(400, body)) if schema.is_some() && { let l = api_message(&body).to_lowercase(); l.contains("schema") || l.contains("response_format") || l.contains("structured") } => call(false),
        other => other,
    }.map_err(|e| explain(Provider::OpenAi, model, e))?;
    Ok(wrap(openai_text(&resp)?, schema))
}

// ---------------------------------------------------------------- shared

/// The answer in the shape the rest of the program reads: `result` text, plus `structured_output` when a schema was asked for.
fn wrap(text: String, schema: Option<&Value>) -> Value {
    let mut out = json!({"result": text});
    if schema.is_some() {
        let trimmed = text.trim().trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
        if let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(trimmed) { out["structured_output"] = v; }
    }
    out
}

/// The Claude model to use for a call that must go to Claude Code (Gmail), whatever provider is chosen.
fn claude_model(spec: &str) -> &str { match split_spec(spec) { (Provider::Claude, m) => m, _ => "sonnet" } }

/// Runs one AI call. Same arguments as `claude::run`; `model` is a model spec (see the module text).
pub fn run(prompt: &str, model: &str, schema: Option<&Value>, timeout_s: u64, claude_path: &str, gmail: bool) -> Result<Value, AiError> {
    run_keyed(prompt, model, schema, timeout_s, claude_path, gmail, None)
}

pub fn run_keyed(prompt: &str, model: &str, schema: Option<&Value>, timeout_s: u64, claude_path: &str, gmail: bool, key: Option<&str>) -> Result<Value, AiError> {
    let (provider, name) = split_spec(model);
    if gmail || provider == Provider::Claude { return claude::run(prompt, claude_model(model), schema, timeout_s, claude_path, gmail); }
    let key = match key { Some(k) => k.trim().to_string(), None => secrets::key_for(provider.key_name()) };
    if !key.is_empty() && !key.chars().all(|c| c.is_ascii_graphic()) {
        return err(format!("API-nyckeln för {} innehåller mellanslag eller tecken som inte hör hemma i en nyckel. Kopiera den på nytt från leverantörens sida.", provider.name()));
    }
    let timeout = Duration::from_secs(timeout_s);
    match provider { Provider::Gemini => gemini_run(prompt, name, schema, timeout, &key), _ => openai_run(prompt, name, schema, timeout, &key) }
}

/// (ready, message): is the chosen provider usable? Claude: Claude Code is installed and logged in. Gemini/OpenAI: a tiny real
/// request with the key (`key` overrides the saved key, so a key can be tried before it is saved).
pub fn check_available(model: &str, claude_path: &str, key: Option<&str>) -> (bool, String) {
    let (provider, name) = split_spec(model);
    if provider == Provider::Claude { return claude::check_available(claude_path); }
    match run_keyed("Svara bara med ordet ok.", model, None, 30, claude_path, false, key) {
        Ok(_) => (true, format!("{} fungerar (modell {name}).", provider.name())),
        Err(e) => (false, e.0),
    }
}

/// The models the key may use, from the provider's own list.
pub fn list_models(provider: Provider, key: &str) -> Result<Vec<String>, AiError> {
    let key = key.trim();
    if key.is_empty() { return err(format!("Ingen API-nyckel för {}. Lägg in den först.", provider.name())); }
    if !key.chars().all(|c| c.is_ascii_graphic()) {
        return err(format!("API-nyckeln för {} innehåller mellanslag eller tecken som inte hör hemma i en nyckel. Kopiera den på nytt från leverantörens sida.", provider.name()));
    }
    let a = agent(Duration::from_secs(30));
    match provider {
        Provider::Gemini => {
            let mut ids: Vec<String> = vec![];
            let mut page = String::new();
            for _ in 0..5 {
                let url = format!("{}/v1beta/models?pageSize=200{}", gemini_base(), if page.is_empty() { String::new() } else { format!("&pageToken={}", urlencoding::encode(&page)) });
                let resp = with_retries(|| send(a.get(&url).set("x-goog-api-key", key), None)).map_err(|e| explain(provider, "", e))?;
                ids.extend(parse_gemini_models(&resp));
                page = resp["nextPageToken"].as_str().unwrap_or("").to_string();
                if page.is_empty() { break; }
            }
            ids.sort();
            ids.dedup();
            ids.reverse();
            Ok(ids)
        }
        Provider::OpenAi => {
            let url = format!("{}/v1/models", openai_base());
            let resp = with_retries(|| send(a.get(&url).set("Authorization", &format!("Bearer {key}")), None)).map_err(|e| explain(provider, "", e))?;
            Ok(parse_openai_models(&resp))
        }
        Provider::Claude => Ok(vec!["sonnet".into(), "haiku".into(), "opus".into()]),
    }
}

/// Gemini models that can write text (generateContent), without the prefix `models/`.
pub fn parse_gemini_models(resp: &Value) -> Vec<String> {
    resp["models"].as_array().into_iter().flatten()
        .filter(|m| m["supportedGenerationMethods"].as_array().is_some_and(|a| a.iter().any(|x| x == "generateContent")))
        .filter_map(|m| m["name"].as_str().map(|n| n.trim_start_matches("models/").to_string()))
        .filter(|n| n.starts_with("gemini") && !["embedding", "image", "tts", "live", "audio", "vision"].iter().any(|bad| n.contains(bad)))
        .collect()
}

/// OpenAI chat models, newest names first; speech, image, embedding and moderation models are left out.
pub fn parse_openai_models(resp: &Value) -> Vec<String> {
    let skip = ["audio", "realtime", "tts", "transcribe", "image", "embedding", "moderation", "whisper", "search", "instruct", "dall-e", "babbage", "davinci", "computer-use"];
    let is_o_series = |n: &str| { let b = n.as_bytes(); b.len() > 1 && b[0] == b'o' && b[1].is_ascii_digit() };
    let mut ids: Vec<String> = resp["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from))
        .filter(|n| (n.starts_with("gpt-") || is_o_series(n) || n.starts_with("chatgpt")) && !skip.iter().any(|s| n.contains(s))).collect();
    ids.sort();
    ids.dedup();
    ids.reverse();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::Mutex;

    /// The tests that set JOBSOK_*_BASE share process-wide state.
    static ENV: Mutex<()> = Mutex::new(());

    fn schema() -> Value {
        json!({"type": "object", "properties": {"score": {"type": "integer", "minimum": 0, "maximum": 100, "description": "poäng"},
            "kind": {"type": "string", "enum": ["a", "b"]}, "items": {"type": "array", "items": {"type": "object", "properties": {"x": {"type": "string"}, "y": {"type": "string"}}, "required": ["x"]}}},
            "required": ["score", "kind"]})
    }

    /// Serves the given (status, body) pairs, one per connection, and returns the base URL plus the received requests.
    fn mock(replies: Vec<(u16, String)>) -> (String, std::sync::Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = vec![0u8; 65536];
                let mut got = 0;
                // read headers, then the body as far as Content-Length says
                loop {
                    let n = s.read(&mut buf[got..]).unwrap();
                    got += n;
                    let text = String::from_utf8_lossy(&buf[..got]).to_string();
                    if let Some(h) = text.find("\r\n\r\n") {
                        let len = text[..h].lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                        if got >= h + 4 + len || n == 0 { break; }
                    } else if n == 0 { break; }
                }
                log.lock().unwrap().push(String::from_utf8_lossy(&buf[..got]).to_string());
                let reply = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = s.write_all(reply.as_bytes());
            }
        });
        (url, seen)
    }

    #[test]
    fn model_specs_pick_the_provider() {
        assert_eq!(split_spec("sonnet"), (Provider::Claude, "sonnet"));
        assert_eq!(split_spec("gemini: gemini-2.5-flash "), (Provider::Gemini, "gemini-2.5-flash"));
        assert_eq!(split_spec("openai:gpt-x"), (Provider::OpenAi, "gpt-x"));
        assert_eq!(claude_model("gemini:x"), "sonnet");
        assert_eq!(claude_model("haiku"), "haiku");
    }

    #[test]
    fn schemas_are_adapted_to_each_api() {
        let g = clean_schema(&schema(), true, false);
        assert_eq!(g["type"], "OBJECT");
        assert_eq!(g["properties"]["score"], json!({"type": "INTEGER", "description": "poäng"}), "ranges are dropped, descriptions kept");
        assert_eq!(g["properties"]["items"]["items"]["type"], "OBJECT");
        let o = clean_schema(&schema(), false, true);
        assert_eq!(o["additionalProperties"], false);
        assert_eq!(o["properties"]["items"]["items"]["additionalProperties"], false);
        let req: Vec<&str> = o["properties"]["items"]["items"]["required"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(req, ["x", "y"], "strict mode needs every field required");
        assert_eq!(o["properties"]["score"]["type"], "integer", "OpenAI keeps lower-case types");
    }

    #[test]
    fn requests_have_the_documented_shape() {
        let g = gemini_request("hej", Some(&schema()));
        assert_eq!(g["contents"][0]["parts"][0]["text"], "hej");
        assert_eq!(g["systemInstruction"]["parts"][0]["text"], SYSTEM_PROMPT);
        assert_eq!(g["generationConfig"]["responseMimeType"], "application/json");
        assert!(gemini_request("hej", None).get("generationConfig").is_none());
        let o = openai_request("gpt-x", "hej", Some(&schema()), true);
        assert_eq!(o["model"], "gpt-x");
        assert_eq!(o["messages"][1], json!({"role": "user", "content": "hej"}));
        assert_eq!((o["response_format"]["type"].as_str(), o["response_format"]["json_schema"]["strict"].as_bool()), (Some("json_schema"), Some(true)));
        let plain = openai_request("gpt-x", "hej", Some(&schema()), false);
        assert_eq!(plain["response_format"]["type"], "json_object");
        assert!(plain["messages"][0]["content"].as_str().unwrap().contains("JSON-schema"), "json mode needs the word JSON and the schema in the prompt");
        assert!(openai_request("gpt-x", "hej", None, true).get("response_format").is_none());
    }

    #[test]
    fn answers_are_read_and_problems_explained() {
        assert_eq!(gemini_text(&json!({"candidates": [{"content": {"parts": [{"text": "a"}, {"text": "b"}]}}]})).unwrap(), "ab");
        assert!(gemini_text(&json!({"promptFeedback": {"blockReason": "SAFETY"}})).unwrap_err().0.contains("blockerade"));
        assert!(gemini_text(&json!({"candidates": [{"finishReason": "MAX_TOKENS"}]})).unwrap_err().0.contains("för långt"));
        assert_eq!(openai_text(&json!({"choices": [{"message": {"content": "hej"}}]})).unwrap(), "hej");
        assert!(openai_text(&json!({"choices": [{"message": {"refusal": "nej"}}]})).unwrap_err().0.contains("avböjde"));
        let key = explain(Provider::Gemini, "m", HttpError::Status(400, r#"{"error": {"message": "API key not valid. Please pass a valid API key."}}"#.into()));
        assert!(key.0.contains("API-nyckeln avvisades av Google"));
        assert!(explain(Provider::OpenAi, "m", HttpError::Status(401, "{}".into())).0.contains("avvisades av OpenAI"));
        let quota = explain(Provider::OpenAi, "m", HttpError::Status(429, r#"{"error": {"message": "You exceeded your current quota"}}"#.into()));
        assert!(quota.0.contains("gräns"), "batches stop on limit errors");
        assert!(explain(Provider::Gemini, "gemini-zzz", HttpError::Status(404, "{}".into())).0.contains("gemini-zzz"));
        assert!(explain(Provider::Gemini, "m", HttpError::Net("timeout".into())).0.starts_with("Kunde inte nå Google"));
    }

    #[test]
    fn structured_output_is_parsed_also_from_fenced_json() {
        let w = wrap("```json\n{\"a\": 1}\n```".into(), Some(&schema()));
        assert_eq!(w["structured_output"]["a"], 1);
        assert!(wrap("inte json".into(), Some(&schema())).get("structured_output").is_none());
        assert!(wrap("{\"a\":1}".into(), None).get("structured_output").is_none());
        assert_eq!(claude::structured(&wrap("{\"a\":1}".into(), Some(&schema()))).unwrap()["a"], 1, "the rest of the program reads it as before");
    }

    #[test]
    fn model_lists_keep_only_text_models() {
        let g = parse_gemini_models(&json!({"models": [
            {"name": "models/gemini-2.5-flash", "supportedGenerationMethods": ["generateContent", "countTokens"]},
            {"name": "models/gemini-2.5-pro", "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/text-embedding-004", "supportedGenerationMethods": ["embedContent"]},
            {"name": "models/gemini-2.0-flash-image", "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/imagen-3", "supportedGenerationMethods": ["predict"]}]}));
        assert_eq!(g, ["gemini-2.5-flash", "gemini-2.5-pro"]);
        let o = parse_openai_models(&json!({"data": [{"id": "gpt-4o"}, {"id": "gpt-4o-mini"}, {"id": "text-embedding-3-small"}, {"id": "whisper-1"}, {"id": "o3-mini"}, {"id": "gpt-4o-realtime-preview"}, {"id": "gpt-image-1"}, {"id": "dall-e-3"}, {"id": "gpt-4o"}]}));
        assert_eq!(o, ["o3-mini", "gpt-4o-mini", "gpt-4o"]);
    }

    #[test]
    fn gemini_call_end_to_end_against_a_local_server() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let body = json!({"candidates": [{"content": {"parts": [{"text": "{\"score\": 77, \"kind\": \"a\"}"}]}}]}).to_string();
        let (url, seen) = mock(vec![(200, body)]);
        std::env::set_var("JOBSOK_GEMINI_BASE", &url);
        let r = run_keyed("Bedöm", "gemini:gemini-x", Some(&schema()), 10, "", false, Some("hemlig-nyckel")).unwrap();
        std::env::remove_var("JOBSOK_GEMINI_BASE");
        assert_eq!(r["structured_output"]["score"], 77);
        let req = seen.lock().unwrap()[0].clone();
        assert!(req.starts_with("POST /v1beta/models/gemini-x:generateContent"), "{req}");
        assert!(req.to_lowercase().contains("x-goog-api-key: hemlig-nyckel"), "the key goes in a header, not in the address");
        assert!(!req.lines().next().unwrap().contains("hemlig-nyckel"));
        assert!(req.contains("\"responseSchema\"") && req.contains("Bedöm"));
    }

    #[test]
    fn openai_call_falls_back_when_strict_schemas_are_refused() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let refuse = json!({"error": {"message": "Invalid schema for response_format 'svar'"}}).to_string();
        let ok = json!({"choices": [{"message": {"content": "{\"score\": 5, \"kind\": \"b\"}"}}]}).to_string();
        let (url, seen) = mock(vec![(400, refuse), (200, ok)]);
        std::env::set_var("JOBSOK_OPENAI_BASE", &url);
        let r = run_keyed("Bedöm", "openai:gpt-x", Some(&schema()), 10, "", false, Some("sk-test"));
        std::env::remove_var("JOBSOK_OPENAI_BASE");
        assert_eq!(r.unwrap()["structured_output"]["kind"], "b");
        let reqs = seen.lock().unwrap().clone();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[0].contains("json_schema") && reqs[1].contains("json_object"), "second try is plain JSON mode");
        assert!(reqs[0].contains("Bearer sk-test"));
    }

    #[test]
    fn missing_keys_and_models_give_clear_messages_without_any_call() {
        let odd = run_keyed("x", "openai:m", None, 5, "", false, Some("sk-på mellanslag")).unwrap_err().0;
        assert!(odd.contains("innehåller mellanslag eller tecken"), "{odd}");
        assert!(run_keyed("x", "gemini:m", None, 5, "", false, Some("")).unwrap_err().0.contains("API-nyckel"));
        assert!(run_keyed("x", "openai:", None, 5, "", false, Some("k")).unwrap_err().0.contains("Välj en OpenAI-modell"));
        assert!(list_models(Provider::OpenAi, "  ").unwrap_err().0.contains("API-nyckel"));
        let (ok, msg) = check_available("gemini:", "", Some(""));
        assert!(!ok && msg.contains("API-nyckel"));
    }

    #[test]
    fn a_rejected_key_is_reported_and_models_are_listed() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (url, _) = mock(vec![(401, json!({"error": {"message": "Incorrect API key provided"}}).to_string()),
                                 (200, json!({"data": [{"id": "gpt-4o"}, {"id": "whisper-1"}]}).to_string())]);
        std::env::set_var("JOBSOK_OPENAI_BASE", &url);
        let bad = list_models(Provider::OpenAi, "fel");
        let good = list_models(Provider::OpenAi, "ratt");
        std::env::remove_var("JOBSOK_OPENAI_BASE");
        assert!(bad.unwrap_err().0.contains("avvisades av OpenAI"));
        assert_eq!(good.unwrap(), ["gpt-4o"]);
    }
}
