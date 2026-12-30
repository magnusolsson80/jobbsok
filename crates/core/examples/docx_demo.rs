//! Writes the saved letter and tailored CV of one ad as .docx files into a folder. Usage: docx_demo <job id> <out dir>
use jobbsok_core::{config, docx, paths, Store};
fn main() {
    let (id, out) = (std::env::args().nth(1).unwrap(), std::path::PathBuf::from(std::env::args().nth(2).unwrap()));
    let store = Store::open(&paths::db_path()).unwrap();
    let j = store.get_job(&id).unwrap().unwrap();
    let cfg = config::load();
    let sender = [cfg.sender_name.clone(), cfg.sender_address.clone(), cfg.sender_phone.clone(), cfg.sender_email.clone()];
    let date = docx::format_letter_date(chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(), "sv");
    docx::write_letter_docx(&out.join("rs_letter.docx"), &j.letter, Some(&format!("Ansökan: {}", j.title)), &sender, Some(&date)).unwrap();
    docx::write_cv_docx(&out.join("rs_cv.docx"), j.cv.as_ref().unwrap(), &sender).unwrap();
    println!("{}", serde_json::json!({"letter": j.letter, "cv": j.cv, "title": j.title, "sender": sender, "date": date}));
}
