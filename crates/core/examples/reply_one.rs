//! Drafts a reply for one application (reads the mail in Gmail, read-only; nothing is sent). Usage: reply_one <job id>
use jobbsok_core::{config, paths, runner, Store};
fn main() {
    let id = std::env::args().nth(1).expect("job id");
    let store = Store::open(&paths::db_path()).unwrap();
    match runner::draft_reply_for(&store, &config::load(), &id) {
        Ok(r) => {
            println!("to={:?} subject={:?} lang={} missing={:?} has_other={}", r.to, r.subject, r.lang, r.missing, r.has_other);
            for q in &r.questions { println!("  q[{}] answered={} {}", q.topic, q.answered, q.question); }
            println!("--- body ({} words) ---\n{}", r.body.split_whitespace().count(), r.body);
        }
        Err(e) => println!("ERROR: {e}"),
    }
}
