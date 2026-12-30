//! Assesses one ad with the real `claude -p` (uses your Claude login). Usage: assess_one <job id>
use jobbsok_core::{config, paths, runner, Store};
use std::sync::atomic::AtomicBool;

fn main() {
    let id = std::env::args().nth(1).expect("job id");
    let store = Store::open(&paths::db_path()).unwrap();
    let cfg = config::load();
    let b = runner::assess_jobs(&store, &cfg, &[id.clone()], &AtomicBool::new(false), &|n, t, _| eprintln!("{n}/{t}"));
    println!("done={} errors={} {}", b.done, b.errors, b.last_error);
    let j = store.get_job(&id).unwrap().unwrap();
    println!("score={} by_ai={}\n{}", j.score, j.scored_by_ai, serde_json::to_string_pretty(&j.ai).unwrap());
}
