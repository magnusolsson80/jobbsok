//! Checks Gmail (read-only, via claude -p) for replies to the applications in Sökt/Intervju, and prints a short summary.
use jobbsok_core::{config, paths, runner, Store};
fn main() {
    let store = Store::open(&paths::db_path()).unwrap();
    let cfg = config::load();
    let cands = runner::mail_candidates(&store, None);
    println!("{} applications to check", cands.len());
    let run = runner::check_mail_for(&store, &cfg, None, &|n, t| eprintln!("{n}/{t}"));
    println!("checked={} new_replies={} error={:?}", run.checked, run.new_replies.len(), run.error);
    for r in &run.new_replies { println!("- {} | {} | {}", r["kind"], r["date"], r["suggested_stage"]); }
}
