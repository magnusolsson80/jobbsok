//! Generates letter, interview prep and tailored CV for one ad with the real `claude -p`. Usage: docs_one <job id>
use jobbsok_core::{config, paths, runner::{generate_doc, Doc}, Store};
fn main() {
    let id = std::env::args().nth(1).expect("job id");
    let store = Store::open(&paths::db_path()).unwrap();
    let cfg = config::load();
    for (doc, label) in [(Doc::Letter, "BREV"), (Doc::Prep, "INTERVJU"), (Doc::Cv, "CV")] {
        match generate_doc(&store, &cfg, &id, doc, "") {
            Ok(t) => println!("===== {label} ({} tecken) =====\n{}\n", t.chars().count(), t.chars().take(900).collect::<String>()),
            Err(e) => println!("===== {label} FEL: {e}"),
        }
    }
    let j = store.get_job(&id).unwrap().unwrap();
    println!("saved: letter={} prep={} cv={} warnings={:?}", !j.letter.is_empty(), j.prep.is_some(), j.cv.is_some(), j.cv.as_ref().map(|c| c["warnings"].clone()));
}
