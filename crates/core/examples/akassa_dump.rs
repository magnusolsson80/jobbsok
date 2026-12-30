//! Prints the a-kassa figures for a month as JSON and writes the exports, for comparing with Python.
//! Usage: akassa_dump <month> <today> <out dir>
use jobbsok_core::{akassa, config, paths, Store};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (month, today, out) = (&a[1], chrono::NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap(), std::path::PathBuf::from(&a[3]));
    let store = Store::open(&paths::db_path()).unwrap();
    let cfg = config::load();
    let s = akassa::summary(&store, month, &cfg);
    let sender = [cfg.sender_name.clone(), cfg.sender_address.clone(), cfg.sender_phone.clone(), cfg.sender_email.clone()];
    akassa::journal_docx(&out.join("rs_journal.docx"), &s, &sender).unwrap();
    akassa::evidence_zip(&store, &s, &cfg.sender_name, &out.join("rs_evidence.zip")).unwrap();
    let prev = akassa::shift_month(&akassa::month_key(today), -1);
    let has = !akassa::applications(&store, &prev).is_empty() || !akassa::activities_in(&store, &prev).is_empty();
    let st = akassa::report_status(today, &akassa::reported_months(&store), has, &cfg.akassa_registered_since);
    println!("{}", serde_json::json!({
        "total": s.total, "minimum": s.minimum, "missing": s.missing, "met": s.met, "apps": s.applications.len(), "counting": s.counting.len(), "other": s.other.len(),
        "text": akassa::journal_text(&s), "csv": akassa::journal_csv(&s), "pace": akassa::pace_text(&s, today),
        "report": format!("{:?} {} {}", st.state, st.days_left, st.label),
        "todo": akassa::todo_lines(&store, &cfg, Some(today)).iter().map(|t| format!("{}|{}", t.kind, t.text)).collect::<Vec<_>>(),
    }));
}
