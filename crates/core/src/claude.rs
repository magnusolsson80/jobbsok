//! Runs `claude -p` (Claude Code) with the user's own login. No API key, nothing is sent anywhere but Claude.
//! Every call is isolated: no tools, no hooks/plugins/memory, an empty working directory, no saved session.
//! Gmail calls additionally allow exactly three read tools; every write tool is removed and unlisted tools are denied.
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::paths;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct AiError(pub String);

fn err<T>(m: impl Into<String>) -> Result<T, AiError> { Err(AiError(m.into())) }

pub const SYSTEM_PROMPT: &str = "Du är en noggrann svensk jobbsökarassistent. Svara bara med det som efterfrågas, utan inledning.";
pub const GMAIL_NOT_CONNECTED: &str = "Gmail är inte ansluten till ditt Claude-konto. Anslut den på claude.ai under Inställningar → Kopplingar.";
const GMAIL_PREFIX: &str = "mcp__claude_ai_Gmail__";
const GMAIL_READ: &[&str] = &["search_threads", "get_thread", "get_message"];
const GMAIL_BLOCKED: &[&str] = &["apply_sensitive_message_label", "apply_sensitive_thread_label", "create_draft", "create_label", "delete_draft",
    "delete_label", "download_gmail_attachment", "forward", "get_draft", "label_message", "label_thread", "list_drafts",
    "list_labels", "mark_message_spam", "mark_thread_spam", "reply", "send_message", "trash_message", "trash_thread",
    "unlabel_message", "unlabel_thread", "unmark_message_spam", "unmark_thread_spam", "untrash_message", "untrash_thread",
    "update_draft", "update_label", "update_message_labels"];
const OTHER_BLOCKED: &[&str] = &["mcp__claude_ai_Claude_Docs", "mcp__claude_ai_Google_Drive"];

fn gmail_read_tools() -> Vec<String> { GMAIL_READ.iter().map(|n| format!("{GMAIL_PREFIX}{n}")).collect() }

/// Finds Claude Code. Desktop-launched apps often lack `~/.local/bin` in PATH, so it is checked explicitly.
pub fn find_claude(configured: &str) -> Option<PathBuf> {
    if !configured.is_empty() && is_executable(Path::new(configured)) { return Some(configured.into()); }
    if let Ok(p) = which::which("claude") { return Some(p); }
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    let mut candidates: Vec<PathBuf> = vec![];
    if let Some(h) = &home {
        candidates.push(h.join(".local/bin/claude"));
        candidates.push(h.join(".claude/local/claude"));
        candidates.push(h.join(".local/bin/claude.exe"));
    }
    candidates.push("/usr/local/bin/claude".into());
    candidates.push("/opt/homebrew/bin/claude".into());
    candidates.into_iter().find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) }
    #[cfg(not(unix))]
    { p.is_file() }
}

/// (ready, message): checks that Claude Code exists and is logged in.
pub fn check_available(configured: &str) -> (bool, String) {
    let Some(exe) = find_claude(configured) else {
        return (false, "Claude Code hittades inte. Installera det och kör “claude” i en terminal för att logga in.".into());
    };
    match run_process(&exe, &["auth", "status"], "", Duration::from_secs(15), &paths::data_dir(), &[]) {
        Ok(out) => match serde_json::from_str::<Value>(&out) {
            Ok(v) if v["loggedIn"].as_bool().unwrap_or(false) => (true, "Claude Code är inloggat".into()),
            Ok(_) => (false, "Claude Code är inte inloggat. Kör “claude” i en terminal och logga in.".into()),
            Err(_) => (false, "Kunde inte läsa inloggningsstatus från Claude Code.".into()),
        },
        Err(_) => (false, "Kunde inte läsa inloggningsstatus från Claude Code.".into()),
    }
}

/// Runs a process with stdin text, returns stdout. Kills it when the deadline passes.
fn run_process(exe: &Path, args: &[&str], stdin: &str, timeout: Duration, cwd: &Path, env: &[(&str, &str)]) -> Result<String, AiError> {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    run_process_owned(exe, &owned, stdin, timeout, cwd, env).map(|(o, _)| o)
}

fn run_process_owned(exe: &Path, args: &[String], stdin: &str, timeout: Duration, cwd: &Path, env: &[(&str, &str)]) -> Result<(String, String), AiError> {
    let mut cmd = Command::new(exe);
    cmd.args(args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in env { cmd.env(k, v); }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); } // no console window
    let mut child = cmd.spawn().map_err(|e| AiError(format!("Kunde inte starta Claude Code: {e}")))?;
    let mut sin = child.stdin.take().unwrap();
    let input = stdin.to_string();
    let writer = std::thread::spawn(move || { let _ = sin.write_all(input.as_bytes()); });
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let out = std::thread::spawn(move || { let mut s = String::new(); let _ = so.read_to_string(&mut s); s });
    let errt = std::thread::spawn(move || { let mut s = String::new(); let _ = se.read_to_string(&mut s); s });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return err("Claude svarade inte i tid. Försök igen.");
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return err(format!("Kunde inte starta Claude Code: {e}")),
        }
    }
    let _ = writer.join();
    Ok((out.join().unwrap_or_default(), errt.join().unwrap_or_default()))
}

/// The JSON object from a schema call: `structured_output`, else the `result` text parsed as JSON.
pub fn structured(data: &Value) -> Result<serde_json::Map<String, Value>, AiError> {
    match data.get("structured_output") {
        Some(Value::Object(o)) => Ok(o.clone()),
        _ => match serde_json::from_str::<Value>(data["result"].as_str().unwrap_or("")) {
            Ok(Value::Object(o)) => Ok(o),
            _ => Err(AiError("Svaret var inte giltig JSON.".into())),
        },
    }
}

fn check_result(data: Value) -> Result<Value, AiError> {
    if data["is_error"].as_bool().unwrap_or(false) {
        let msg = data["result"].as_str().filter(|s| !s.is_empty()).unwrap_or("Okänt fel").to_string();
        let low = msg.to_lowercase();
        let msg = if low.contains("login") || low.contains("authenticate") {
            "Claude Code är inte inloggat. Kör “claude” i en terminal och logga in.".to_string()
        } else if low.contains("limit") {
            format!("Din Claude-gräns är nådd just nu ({}). Försök igen senare.", msg.chars().take(120).collect::<String>())
        } else { msg };
        return err(msg.chars().take(300).collect::<String>());
    }
    Ok(data)
}

/// Builds the isolated command line. `gmail` additionally allows the three Gmail read tools and nothing else.
pub fn build_args(model: &str, schema: Option<&Value>, gmail: bool) -> Vec<String> {
    let mut a: Vec<String> = ["-p", "--model", model, "--tools", "", "--no-session-persistence", "--disable-slash-commands",
        "--output-format", if gmail { "stream-json" } else { "json" }, "--system-prompt", SYSTEM_PROMPT].iter().map(|s| s.to_string()).collect();
    if gmail {
        a.extend(["--setting-sources", "user", "--settings", &json!({"disableAllHooks": true}).to_string(), "--allowedTools"].map(String::from));
        a.extend(gmail_read_tools());
        a.push("--disallowedTools".into());
        a.extend(GMAIL_BLOCKED.iter().map(|n| format!("{GMAIL_PREFIX}{n}")));
        a.extend(OTHER_BLOCKED.iter().map(|s| s.to_string()));
        a.push("--verbose".into());
    } else {
        a.extend(["--strict-mcp-config", "--setting-sources", ""].map(String::from));
    }
    if let Some(s) = schema { a.extend(["--json-schema".to_string(), s.to_string()]); }
    a
}

/// Runs `claude -p` and returns the parsed result object (with `structured_output` when a schema was given).
pub fn run(prompt: &str, model: &str, schema: Option<&Value>, timeout_s: u64, configured: &str, gmail: bool) -> Result<Value, AiError> {
    let Some(exe) = find_claude(configured) else {
        return err("Claude Code hittades inte. Installera det och logga in med “claude” i en terminal.");
    };
    let args = build_args(model, schema, gmail);
    let sandbox = paths::data_dir().join("claude-sandbox");
    let _ = std::fs::create_dir_all(&sandbox);
    let timeout = Duration::from_secs(timeout_s);
    if gmail { return run_gmail_session(&exe, &args, prompt, timeout, &sandbox, 3); }
    let (out, errout) = run_process_owned(&exe, &args, prompt, timeout, &sandbox, &[])?;
    match serde_json::from_str::<Value>(&out) {
        Ok(v) => check_result(v),
        Err(_) => {
            let m = if !errout.trim().is_empty() { errout } else if !out.trim().is_empty() { out } else { "Okänt fel från Claude Code".into() };
            err(m.trim().chars().take(300).collect::<String>())
        }
    }
}

/// Gmail runs check at startup that the connector is connected. It sometimes connects too late (status "pending"),
/// and then the tools are missing entirely; that is detected here and retried instead of returning a misleading answer.
fn run_gmail_session(exe: &Path, args: &[String], prompt: &str, timeout: Duration, sandbox: &Path, attempts: u32) -> Result<Value, AiError> {
    let read = gmail_read_tools();
    let mut last_status = String::new();
    for attempt in 0..attempts {
        let (out, _) = run_process_owned(exe, args, prompt, timeout, sandbox, &[("MCP_CONNECTION_NONBLOCKING", "false")])?;
        let (mut init, mut result): (Option<Value>, Option<Value>) = (None, None);
        for line in out.lines() {
            let Ok(ev) = serde_json::from_str::<Value>(line) else { continue };
            match (ev["type"].as_str(), ev["subtype"].as_str()) {
                (Some("system"), Some("init")) => init = Some(ev),
                (Some("result"), _) => result = Some(ev),
                _ => {}
            }
        }
        let tools: Vec<&str> = init.as_ref().and_then(|i| i["tools"].as_array()).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if read.iter().any(|t| tools.contains(&t.as_str())) {
            if let Some(r) = result { return check_result(r); }
        }
        last_status = init.as_ref().and_then(|i| i["mcp_servers"].as_array()).and_then(|a| a.iter()
            .find(|s| s["name"].as_str().is_some_and(|n| n.contains("Gmail")))).and_then(|s| s["status"].as_str()).unwrap_or("saknas").to_string();
        if matches!(last_status.as_str(), "needs-auth" | "failed" | "saknas") && attempt >= 1 { break; }
        std::thread::sleep(Duration::from_secs(3 * (attempt as u64 + 1)));
    }
    if last_status == "pending" { return err("Gmail-kopplingen svarade inte i tid. Försök igen om en stund."); }
    err(GMAIL_NOT_CONNECTED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_call_is_isolated() {
        let a = build_args("sonnet", None, false);
        for want in ["--tools", "--no-session-persistence", "--disable-slash-commands", "--strict-mcp-config"] { assert!(a.iter().any(|x| x == want), "{want}"); }
        assert!(!a.iter().any(|x| x == "--allowedTools"));
    }

    #[test]
    fn gmail_call_allows_only_read_tools_and_blocks_the_rest() {
        let a = build_args("sonnet", None, true);
        let i = a.iter().position(|x| x == "--allowedTools").unwrap();
        let j = a.iter().position(|x| x == "--disallowedTools").unwrap();
        assert_eq!(&a[i + 1..j], gmail_read_tools().as_slice());
        let blocked = &a[j + 1..];
        for w in ["send_message", "create_draft", "reply", "forward", "trash_thread"] {
            assert!(blocked.contains(&format!("{GMAIL_PREFIX}{w}")), "{w} must be blocked");
        }
        assert!(blocked.iter().all(|b| !gmail_read_tools().contains(b)));
        assert!(a.iter().any(|x| x == "stream-json"));
    }

    #[test]
    fn error_results_are_translated() {
        let e = check_result(json!({"is_error": true, "result": "Please login again"})).unwrap_err();
        assert!(e.0.contains("inte inloggat"));
        let e = check_result(json!({"is_error": true, "result": "usage limit reached"})).unwrap_err();
        assert!(e.0.contains("gräns"));
    }
}
