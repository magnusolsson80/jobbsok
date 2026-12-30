//! Runs the career-page pipeline for the watch list in config.json and prints the resulting ads as JSON lines.
use jobbsok_core::{careers, config, rules::Rules};
use std::{collections::HashSet, sync::atomic::AtomicBool};
fn main() {
    let cfg = config::load();
    let rules = Rules::load(cfg.search_breadth == "bred");
    let (jobs, failures) = careers::fetch_all(&cfg, &rules, &mut HashSet::new(), &AtomicBool::new(false)).unwrap();
    for j in &jobs { println!("{}", serde_json::json!({"id": j.id, "title": j.title, "status": j.status, "score": j.score, "geo": j.geo, "source": j.source, "watched": j.watched, "filtered": !j.filtered.is_empty(), "city": j.city, "desc": j.description.chars().count(), "fmt": j.description_fmt.chars().count()})); }
    println!("FAILURES {failures}");
}
