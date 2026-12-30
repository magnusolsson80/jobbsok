//! Jobs that combine the store, the search and Claude: assessing a batch of ads.
use std::sync::atomic::{AtomicBool, Ordering};

use crate::assess;
use crate::claude::AiError;
use crate::config::Config;
use crate::jobtech::{self, Api};
use crate::{profile, Store};

/// Errors that retrying will not fix (logged out, limit reached, Claude missing): the batch stops.
const FATAL: [&str; 3] = ["inte inloggat", "hittades inte", "gräns"];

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
            let result = assess::assess_job(&cfg.ai_model, name, &cfg.goal_text, &profile, &job, &description, &cfg.claude_path)?;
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
pub enum Doc { Letter, Prep, Cv }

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
            let text = crate::letter::write_letter(&cfg.ai_model, &name, &cv, &sample, &job, &description, &cfg.claude_path, None)?;
            store.set_letter(id, &text).map_err(save)?;
            Ok(text)
        }
        Doc::Prep => {
            let prep = crate::prep::prepare_interview(&cfg.ai_model, &name, &cv, &job, &description, &cfg.claude_path, None, job.ai.as_ref())?;
            store.save_prep(id, &prep).map_err(save)?;
            Ok(crate::prep::to_text(&prep, Some(&job)))
        }
        Doc::Cv => {
            let tailored = crate::tailor::tailor_cv(&cfg.ai_model, &name, &cv, &job, &description, &cfg.claude_path, None, instruction)?;
            store.save_cv(id, &tailored).map_err(save)?;
            Ok(crate::tailor::to_text(&tailored, &name))
        }
    }
}
