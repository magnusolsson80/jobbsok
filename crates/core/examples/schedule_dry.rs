//! Writes the scheduler files for this system into $XDG_CONFIG_HOME (with JOBSOK_SCHEDULE_DRY_RUN=1 nothing is started).
fn main() {
    let exe = std::env::current_exe().unwrap();
    jobbsok_core::schedule::enable(&exe, 7).unwrap();
    println!("enabled (files only): {}", jobbsok_core::schedule::is_enabled());
    if std::env::args().nth(1).as_deref() == Some("off") { jobbsok_core::schedule::disable().unwrap(); println!("after disable: {}", jobbsok_core::schedule::is_enabled()); }
}
