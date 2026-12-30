//! Runs one real search and stores it (use JOBSOK_DATA_DIR/JOBSOK_CONFIG_DIR to keep it away from real data).
use jobbsok_core::{config, jobtech, paths, rules::Rules, Store};
use std::sync::atomic::AtomicBool;

fn main() {
    let store = Store::open(&paths::db_path()).unwrap();
    let cfg = config::load();
    let rules = Rules::load(cfg.search_breadth == "bred");
    let mut cache = store.get_json("taxonomy").and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let run = store.start_run().unwrap();
    let progress = |d: usize, t: usize, term: &str, n: usize| eprintln!("{d}/{t} {term} ({n})");
    let (jobs, failures) = jobtech::run_search(&cfg, &rules, &mut cache, Some(&progress), &AtomicBool::new(false)).unwrap();
    store.set_json("taxonomy", &serde_json::Value::Object(cache)).unwrap();
    store.finish_run(run, &jobs, failures as i64).unwrap();
    let kept = jobs.iter().filter(|j| j.filtered.is_empty()).count();
    println!("{} ads ({} kept, {} filtered), {} failed calls", jobs.len(), kept, jobs.len() - kept, failures);
}
