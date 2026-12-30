//! Stages a restore without applying it (like the Settings window does). Usage: stage_only <zip>
fn main() { jobbsok_core::backup::stage_restore(std::path::Path::new(&std::env::args().nth(1).unwrap())).unwrap(); println!("staged"); }
