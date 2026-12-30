//! Prints the overview figures as JSON for comparing with Python. Usage: overview_dump <today>
use jobbsok_core::{config, overview, paths, Store};
fn main() {
    let today = chrono::NaiveDate::parse_from_str(&std::env::args().nth(1).unwrap(), "%Y-%m-%d").unwrap();
    let store = Store::open(&paths::db_path()).unwrap();
    let o = overview::build(&store, &config::load(), Some(today));
    let s = &o.stats;
    println!("{}", serde_json::json!({"applied": s.applied, "last7": s.last7, "last30": s.last30, "responded": s.responded, "response_rate": s.response_rate, "median_days": s.median_days,
        "interviews": s.interviews, "offers": s.offers, "rejected": s.rejected, "waiting": s.waiting,
        "weeks": s.weeks.iter().map(|w| (w.start.to_string(), w.week, w.count)).collect::<Vec<_>>(),
        "todo": o.todo.iter().map(|t| format!("{}|{}|{}", t.job_id, t.kind, t.text)).collect::<Vec<_>>(),
        "pipeline": o.pipeline, "search": o.search_lines, "akassa": o.akassa.iter().map(|t| format!("{}|{}", t.kind, t.text)).collect::<Vec<_>>()}));
}
