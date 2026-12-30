//! Fetches a page (or uses a text file), reads out the details with the real claude -p, and adds the ad. Usage: add_manual <url|file>
use jobbsok_core::{config, manual, paths, rules::Rules, Store};
fn main() {
    let arg = std::env::args().nth(1).unwrap();
    let (link, text) = if arg.starts_with("http") {
        match manual::fetch_page_text(&arg) { Ok(t) => { println!("fetched {} chars", t.chars().count()); (arg, t) } Err(e) => { println!("FETCH ERROR: {e}"); return } }
    } else { (String::new(), std::fs::read_to_string(&arg).unwrap()) };
    let cfg = config::load();
    match manual::extract_ad(&cfg.ai_model, &text, &cfg.claude_path) {
        Ok(i) => {
            println!("extracted: title={:?} employer={:?} city={:?} deadline={:?}", i.title, i.employer, i.city, i.deadline);
            let job = manual::make_manual_job(&i.title, &i.employer, &i.city, &link, &text, &i.deadline, &cfg, &Rules::load(false));
            let store = Store::open(&paths::db_path()).unwrap();
            println!("added {} status={} score={}", store.add_manual(&job).unwrap(), job.status, job.score);
            println!("added again (same id): {}", store.add_manual(&job).unwrap());
        }
        Err(e) => println!("EXTRACT ERROR: {e}"),
    }
}
