//! Drafts an application mail and a follow-up for one ad with the real `claude -p`. Usage: mails_one <job id>
use jobbsok_core::{config, paths, runner::{generate_doc, Doc}, Store};
fn main() {
    let id = std::env::args().nth(1).expect("job id");
    let store = Store::open(&paths::db_path()).unwrap();
    let cfg = config::load();
    for (doc, label) in [(Doc::Apply, "ANSÖKNINGSMEJL"), (Doc::FollowUp, "UPPFÖLJNING")] {
        match generate_doc(&store, &cfg, &id, doc, "") {
            Ok(t) => println!("===== {label} ({} ord) =====\n{t}\n", t.split_whitespace().count()),
            Err(e) => println!("===== {label} FEL: {e}"),
        }
    }
}
