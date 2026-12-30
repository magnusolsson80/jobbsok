//! The overview page: what needs doing now, how the search is going (numbers, funnel, weekly chart) and where everything stands.
use chrono::{Local, NaiveDate, NaiveDateTime};
use std::collections::HashMap;

use crate::akassa::{self, Todo};
use crate::config::Config;
use crate::stats::{self, Stats, TodoItem};
use crate::store::{Store, STAGES};

#[derive(Debug, Clone)]
pub struct Overview {
    pub akassa: Vec<Todo>,
    pub todo: Vec<TodoItem>,
    pub stats: Stats,
    /// (stage, number of ads in "Min lista")
    pub pipeline: Vec<(&'static str, usize)>,
    pub search_lines: Vec<String>,
}

pub fn stage_label(stage: &str) -> &'static str {
    match stage { "intresserad" => "Intresserad", "sökt" => "Sökt", "intervju" => "Intervju", "erbjudande" => "Erbjudande", "avslag" => "Avslag", _ => "" }
}

pub fn build(store: &Store, cfg: &Config, today: Option<NaiveDate>) -> Overview {
    let today = today.unwrap_or_else(|| Local::now().date_naive());
    let events = store.stage_events();
    let mut jobs = HashMap::new();
    for e in &events {
        if !jobs.contains_key(&e.job_id) { if let Ok(Some(j)) = store.get_job(&e.job_id) { jobs.insert(e.job_id.clone(), j); } }
    }
    let stats = stats::compute(&events, &jobs, Some(today));
    let mine = store.list_jobs("lista", "", "").unwrap_or_default();
    let counts = store.counts().unwrap_or_default();
    let todo = stats::todo_items(&mine, cfg.follow_up_days, cfg.remind_deadlines, today);
    let pipeline = ["intresserad", "sökt", "intervju", "erbjudande", "avslag"].iter().map(|st| (*st, mine.iter().filter(|j| j.user_state == *st).count())).collect();

    let inbox = store.list_jobs("hitta", "", "").unwrap_or_default();
    let total_ai = inbox.iter().filter(|j| j.scored_by_ai).count();
    let good = store.list_jobs("hitta", "", "bra").unwrap_or_default().len();
    let when = store.latest_finished_run_time().and_then(|t| NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S").ok()).map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_else(|| "aldrig".into());
    let watched = cfg.watched_companies.iter().filter(|w| !w.trim().is_empty()).count();
    let mut lines = vec![format!("Senaste sökning: {when}"),
        format!("I Nya jobb: {} annonser, varav {good} bra matchningar och {} nya sedan förra sökningen", counts.inbox, counts.new),
        format!("AI-bedömda i inkorgen: {total_ai} · Utsorterade: {}", counts.filtered)];
    if watched > 0 { lines.push(format!("Bevakade företag: {watched} · {} annonser just nu", counts.watched)); }
    let _ = STAGES;
    Overview { akassa: akassa::todo_lines(store, cfg, Some(today)), todo, stats, pipeline, search_lines: lines }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Job;

    #[test]
    fn overview_collects_numbers_todo_and_pipeline() {
        let store = Store::in_memory().unwrap();
        let run = store.start_run().unwrap();
        let mk = |id: &str| Job { id: id.into(), title: format!("T{id}"), employer: "Acme".into(), status: "BEHÅLL".into(), score: 50, ..Default::default() };
        store.finish_run(run, &[mk("a"), mk("b")], 0).unwrap();
        store.set_user_state("a", "sökt").unwrap();
        store.set_user_state("b", "intresserad").unwrap();
        let o = build(&store, &Config::default(), None);
        assert_eq!((o.stats.applied, o.stats.waiting), (1, 1));
        assert_eq!(o.pipeline.iter().find(|p| p.0 == "sökt").unwrap().1, 1);
        assert_eq!(o.pipeline.iter().find(|p| p.0 == "intresserad").unwrap().1, 1);
        assert!(o.search_lines[0].starts_with("Senaste sökning: 20"));
        assert!(o.search_lines[1].starts_with("I Nya jobb: 0 annonser"), "both ads were handled: {}", o.search_lines[1]);
        assert!(o.akassa.is_empty(), "a-kassa mode is off by default");
    }
}
