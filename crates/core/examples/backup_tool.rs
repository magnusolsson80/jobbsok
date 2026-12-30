//! backup_tool create | validate <zip> | restore <zip>  (uses JOBSOK_DATA_DIR / JOBSOK_CONFIG_DIR)
use jobbsok_core::{backup, config};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cfg = config::load();
    match a[1].as_str() {
        "create" => println!("{}", backup::create_backup(&cfg).unwrap().display()),
        "validate" => println!("{:?}", backup::validate_backup(std::path::Path::new(&a[2]))),
        "restore" => { backup::stage_restore(std::path::Path::new(&a[2])).unwrap(); println!("applied: {}", backup::apply_pending_restore(&cfg)); }
        _ => {}
    }
}
