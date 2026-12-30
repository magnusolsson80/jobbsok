//! Jobs that combine the store, the search and Claude: assessing a batch of ads.
use std::sync::atomic::{AtomicBool, Ordering};

use crate::assess;
use crate::claude::AiError;
use crate::config::Config;
use crate::jobtech::{self, Api};
use crate::{profile, Store};

/// Errors that retrying will not fix (logged out, limit reached, Claude missing): the batch stops.
const FATAL: [&str; 5] = ["inte inloggat", "hittades inte", "gräns", "API-nyckel", "Välj en"];

pub struct Batch { pub done: usize, pub errors: usize, pub last_error: String }

/// Assesses ads with Claude one at a time. Fetches the full ad text first when the stored text is short.
pub fn assess_jobs(store: &Store, cfg: &Config, ids: &[String], cancel: &AtomicBool, progress: &dyn Fn(usize, usize, &str)) -> Batch {
    let name = if cfg.sender_name.is_empty() { "kandidaten" } else { &cfg.sender_name };
    let profile = profile::prompt_text(name);
    let mut api = Api::new();
    let mut batch = Batch { done: 0, errors: 0, last_error: String::new() };
    for (n, id) in ids.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) { break; }
        let outcome: Result<(), AiError> = (|| {
            let job = store.get_job(id).ok().flatten().ok_or_else(|| AiError("Annonsen finns inte längre.".into()))?;
            let mut description = job.description.clone();
            if description.chars().count() < 400 && jobtech::has_remote_ad(id) {
                if let Some(full) = jobtech::fetch_ad(&mut api, id).map(|ad| jobtech::ad_description(&ad)).filter(|t| !t.is_empty()) {
                    let _ = store.save_description(id, &full);
                    description = full;
                }
            }
            let result = assess::assess_job(&cfg.model_spec(), name, &cfg.goal_text, &profile, &job, &description, &cfg.claude_path)?;
            store.save_ai(id, &result).map_err(|e| AiError(format!("Kunde inte spara: {e}")))
        })();
        match outcome {
            Ok(()) => batch.done += 1,
            Err(e) => {
                batch.errors += 1;
                batch.last_error = e.0;
                if FATAL.iter().any(|k| batch.last_error.contains(k)) { progress(n + 1, ids.len(), id); break; }
            }
        }
        progress(n + 1, ids.len(), id);
    }
    batch
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doc { Letter, Prep, Cv, Apply, FollowUp }

/// Everything a document needs, read from the user's files and settings.
fn inputs(cfg: &Config) -> (String, String) {
    let name = if cfg.sender_name.is_empty() { "kandidaten".to_string() } else { cfg.sender_name.clone() };
    (name, profile::read_text(&profile::cv_path()))
}

/// Generates one document for an ad (letter, interview preparation or tailored CV), saves it and returns its text.
/// The ad text is fetched in full first when the stored text is short.
pub fn generate_doc(store: &Store, cfg: &Config, id: &str, doc: Doc, instruction: &str) -> Result<String, AiError> {
    let (name, cv) = inputs(cfg);
    if cv.is_empty() { return Err(AiError("Importera ditt CV först (Inställningar › Material).".into())); }
    let job = store.get_job(id).ok().flatten().ok_or_else(|| AiError("Annonsen finns inte längre.".into()))?;
    let mut description = job.description.clone();
    if description.chars().count() < 400 && jobtech::has_remote_ad(id) {
        if let Some(full) = jobtech::fetch_ad(&mut Api::new(), id).map(|ad| jobtech::ad_description(&ad)).filter(|t| !t.is_empty()) {
            let _ = store.save_description(id, &full);
            description = full;
        }
    }
    let save = |e: rusqlite::Error| AiError(format!("Kunde inte spara: {e}"));
    match doc {
        Doc::Letter => {
            let sample = profile::read_text(&crate::paths::config_dir().join("brevmall.txt"));
            let text = crate::letter::write_letter(&cfg.model_spec(), &name, &cv, &sample, &job, &description, &cfg.claude_path, None, &cfg.private_words)?;
            store.set_letter(id, &text).map_err(save)?;
            Ok(text)
        }
        Doc::Prep => {
            let prep = crate::prep::prepare_interview(&cfg.model_spec(), &name, &cv, &job, &description, &cfg.claude_path, None, job.ai.as_ref())?;
            store.save_prep(id, &prep).map_err(save)?;
            Ok(crate::prep::to_text(&prep, Some(&job)))
        }
        Doc::Apply => {
            let sender = [cfg.sender_name.clone(), cfg.sender_address.clone(), cfg.sender_phone.clone(), cfg.sender_email.clone()];
            let sender: Vec<String> = sender.into_iter().enumerate().filter(|(i, _)| *i != 1).map(|(_, v)| v).collect();   // no street address in a mail signature
            let apply = job.apply.clone().unwrap_or_else(|| serde_json::json!({}));
            let mail = crate::compose::draft_apply_mail(&cfg.model_spec(), &name, &cv, &job, &description, &apply, &sender, &cfg.claude_path)?;
            store.save_apply_mail(id, &mail).map_err(save)?;
            Ok(format!("Ämne: {}\n\n{}", mail["subject"].as_str().unwrap_or(""), mail["body"].as_str().unwrap_or("")))
        }
        Doc::FollowUp => {
            let thanks = job.user_state == "intervju";
            let days = chrono::NaiveDateTime::parse_from_str(&job.stage_at, "%Y-%m-%dT%H:%M:%S").ok().map(|t| (chrono::Local::now().naive_local() - t).num_days());
            let kind = if thanks { crate::compose::FollowUp::Thanks } else { crate::compose::FollowUp::FollowUp };
            let text = crate::compose::draft_followup(&cfg.model_spec(), &name, &job, kind, days, &job.notes, &cfg.claude_path)?;
            store.set_json(&format!("followup:{id}"), &serde_json::json!(text)).map_err(save)?;
            Ok(text)
        }
        Doc::Cv => {
            let tailored = crate::tailor::tailor_cv(&cfg.model_spec(), &name, &cv, &job, &description, &cfg.claude_path, None, instruction)?;
            store.save_cv(id, &tailored).map_err(save)?;
            Ok(crate::tailor::to_text(&tailored, &name))
        }
    }
}

const MAIL_STAGES: [&str; 2] = ["sökt", "intervju"];
const MAIL_CHUNK: usize = 6;     // applications per Claude call

/// Applications worth checking for a reply: in Sökt or Intervju and with a date for the stage.
pub fn mail_candidates(store: &Store, ids: Option<&[String]>) -> Vec<crate::JobRow> {
    store.list_jobs("lista", "", "").unwrap_or_default().into_iter()
        .filter(|j| MAIL_STAGES.contains(&j.user_state.as_str()) && !j.stage_at.is_empty())
        .filter(|j| ids.is_none_or(|ids| ids.contains(&j.id)))
        .collect()
}

pub struct MailRun { pub new_replies: Vec<serde_json::Value>, pub checked: usize, pub error: String }

/// Looks for replies in Gmail (read-only) for applications in Sökt/Intervju. A new reply is one whose key differs from the
/// saved one. Stops at the first error and reports what was done so far.
pub fn check_mail_for(store: &Store, cfg: &Config, ids: Option<&[String]>, progress: &dyn Fn(usize, usize)) -> MailRun {
    let name = if cfg.sender_name.is_empty() { "kandidaten" } else { &cfg.sender_name };
    let jobs = mail_candidates(store, ids);
    let mut run = MailRun { new_replies: vec![], checked: 0, error: String::new() };
    for chunk in jobs.chunks(MAIL_CHUNK) {
        let results = match crate::mail::check_mail(&cfg.model_spec(), name, chunk, &cfg.claude_path) {
            Ok(r) => r,
            Err(e) => { run.error = e.0; return run; }
        };
        for job in chunk {
            let res = results.iter().find(|r| r["job_id"] == job.id.as_str());
            let previous = job.mail.as_ref().and_then(|m| m["key"].as_str()).unwrap_or("").to_string();
            let _ = store.save_mail(&job.id, res);
            if let Some(r) = res {
                if r["key"].as_str().unwrap_or("") != previous { run.new_replies.push(r.clone()); }
            }
        }
        run.checked += chunk.len();
        progress(run.checked, jobs.len());
    }
    run
}

/// A reply draft for an application whose mail was found in Gmail. Reads the employer's mail (read-only) and returns a proposal.
pub fn draft_reply_for(store: &Store, cfg: &Config, id: &str) -> Result<crate::mail::Reply, AiError> {
    let (name, cv) = inputs(cfg);
    let job = store.get_job(id).ok().flatten().ok_or_else(|| AiError("Annonsen finns inte längre.".into()))?;
    let answers = crate::mail::Answers { salary: cfg.answer_salary.clone(), start: cfg.answer_start.clone(), security: cfg.answer_security.clone() };
    let sender = [cfg.sender_name.clone(), cfg.sender_phone.clone(), cfg.sender_email.clone()];
    let mut description = job.description.clone();
    if description.chars().count() < 400 && jobtech::has_remote_ad(id) {
        if let Some(full) = jobtech::fetch_ad(&mut Api::new(), id).map(|ad| jobtech::ad_description(&ad)).filter(|t| !t.is_empty()) { description = full; }
    }
    crate::mail::draft_reply(&cfg.model_spec(), &name, &job, &answers, &sender, &cfg.claude_path, &cv, &profile::prompt_text(&name), &description)
}
