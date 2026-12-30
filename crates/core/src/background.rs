//! The headless daily run (`jobbsok --search`): search, optionally assess the best new ads, check Gmail for replies,
//! and collect the reminders. The caller shows the result as desktop notifications.
use serde_json::Value;
use std::sync::atomic::AtomicBool;

use crate::config::Config;
use crate::{assess_pick, jobtech, paths, reminders, rules::Rules, runner, Store};

pub struct Report {
    /// Text for the "search done" notification.
    pub search: String,
    /// Lines for the reminders notification (replies found, follow-ups, deadlines). Empty = no notification.
    pub reminders: Vec<String>,
    pub exit_code: i32,
}

/// One search, saved. Returns (kept ads, new ads, failed API calls).
pub fn search_and_store(store: &Store, cfg: &Config, rules: &Rules, cancel: &AtomicBool, progress: Option<jobtech::Progress>) -> Result<(usize, i64, u32), String> {
    let run = store.start_run().map_err(|e| e.to_string())?;
    let mut cache = store.get_json("taxonomy").and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let (jobs, failures) = jobtech::run_search(cfg, rules, &mut cache, progress, cancel).map_err(|e| e.to_string())?;
    let _ = store.set_json("taxonomy", &Value::Object(cache));
    store.finish_run(run, &jobs, failures as i64).map_err(|e| e.to_string())?;
    Ok((jobs.iter().filter(|j| j.filtered.is_empty()).count(), store.counts().map(|c| c.new).unwrap_or(0), failures))
}

fn watched_new_text(store: &Store) -> String {
    let fresh: Vec<_> = store.list_jobs("hitta", "", "nya").unwrap_or_default().into_iter().filter(|j| !j.watched.is_empty()).collect();
    if fresh.is_empty() { return String::new(); }
    let mut names: Vec<&str> = fresh.iter().map(|j| j.watched.as_str()).collect();
    names.sort();
    names.dedup();
    format!(" · {} nya hos bevakade företag ({}{})", fresh.len(), names.iter().take(3).cloned().collect::<Vec<_>>().join(", "), if names.len() > 3 { "…" } else { "" })
}

/// Assesses the best new ads when the user turned that on. Returns text for the notification.
fn auto_assess(store: &Store, cfg: &Config) -> String {
    let n = cfg.auto_ai_count.max(0) as usize;
    if n == 0 { return String::new(); }
    let (ok, why) = crate::llm::check_available(&cfg.model_spec(), &cfg.claude_path, None);
    if !ok { return format!("\nAutomatisk bedömning hoppades över: {why}"); }
    let ids = assess_pick::pick_for_auto_ai(store, n);
    if ids.is_empty() { return String::new(); }
    let b = runner::assess_jobs(store, cfg, &ids, &AtomicBool::new(false), &|_, _, _| {});
    let jobs: Vec<_> = ids.iter().filter_map(|i| store.get_job(i).ok().flatten()).collect();
    let worth: Vec<_> = jobs.iter().filter(|j| j.ai.as_ref().is_some_and(|a| a["recommendation"] == "SÖK")).collect();
    let mut out = format!("\n{} bedömda, {} värda att söka", b.done, worth.len());
    if let Some(best) = worth.iter().max_by_key(|j| j.score) { out += &format!(". Bäst: {} ({}) – {}", best.title, best.employer, best.score); }
    if b.errors > 0 { out += &format!("\nAI-fel: {}", b.last_error.chars().take(120).collect::<String>()); }
    out
}

/// Lines about new replies (confirmations are skipped).
pub fn mail_lines(replies: &[Value]) -> Vec<String> {
    replies.iter().filter(|r| r["kind"] != "bekräftelse").map(|r| {
        let who = r["employer"].as_str().filter(|e| !e.is_empty()).or(r["title"].as_str()).unwrap_or("");
        format!("Svar i Gmail från {who}: {} – {}", r["kind"].as_str().unwrap_or(""), r["title"].as_str().unwrap_or(""))
    }).collect()
}

pub fn reminder_lines(store: &Store, cfg: &Config) -> Vec<String> {
    let today = chrono::Local::now().date_naive();
    let jobs = store.list_jobs("lista", "", "").unwrap_or_default();
    let due = reminders::due_reminders(&jobs, cfg.follow_up_days, cfg.remind_deadlines, today);
    // a-kassa lines (the activity report, the month's goal) come first, like in the Python app
    let mut lines: Vec<String> = crate::akassa::todo_lines(store, cfg, Some(today)).into_iter().map(|t| t.text).collect();
    lines.extend(reminders::summary_lines(&due, today));
    lines
}

/// Runs the whole daily job. Only one runs at a time (a lock file); a second one returns at once.
pub fn run() -> Report {
    let lock = match std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(paths::data_dir().join("background.lock")) {
        Ok(f) => f,
        Err(e) => return Report { search: format!("Kunde inte starta: {e}"), reminders: vec![], exit_code: 1 },
    };
    if lock.try_lock().is_err() { return Report { search: "En bakgrundssökning pågår redan.".into(), reminders: vec![], exit_code: 0 }; }

    let cfg = crate::config::load();
    crate::backup::apply_pending_restore(&cfg);       // a staged restore is applied before the database is opened
    let store = match Store::open(&paths::db_path()) {
        Ok(s) => s,
        Err(e) => return Report { search: format!("Kunde inte öppna databasen: {e}"), reminders: vec![], exit_code: 1 },
    };
    let rules = Rules::load(cfg.search_breadth == "bred");
    let (mut search, exit_code) = match search_and_store(&store, &cfg, &rules, &AtomicBool::new(false), None) {
        Ok((count, new, failures)) => {
            let mut m = format!("{count} annonser, {new} nya{}", watched_new_text(&store));
            if failures > 0 { m += &format!(" – {failures} API-anrop misslyckades"); }
            m += &auto_assess(&store, &cfg);
            (m, 0)
        }
        Err(e) => (format!("Sökningen misslyckades: {e}"), 1),
    };
    if let Err(e) = crate::backup::maybe_auto_backup(&cfg) { search.push_str(&format!("\nSäkerhetskopian misslyckades: {e}")); }
    let mut lines: Vec<String> = vec![];
    if cfg.auto_mail_check {
        let run = runner::check_mail_for(&store, &cfg, None, &|_, _| {});
        lines.extend(mail_lines(&run.new_replies));
        if !run.error.is_empty() { lines.push(format!("Gmail-kontrollen misslyckades: {}", run.error.chars().take(120).collect::<String>())); }
    }
    // After the Gmail check, so that applications with a reply do not get a follow-up reminder.
    lines.extend(reminder_lines(&store, &cfg));
    search = search.trim_end().to_string();
    Report { search, reminders: lines, exit_code }
}
