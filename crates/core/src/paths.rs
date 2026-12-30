//! Where the app keeps its files. On Linux this is the same place the Python app uses
//! (`~/.config/jobbsok`, `~/.local/share/jobbsok`), so existing data is picked up as it is.
use directories::ProjectDirs;
use std::path::PathBuf;

fn dirs() -> ProjectDirs {
    ProjectDirs::from("", "", "jobbsok").expect("no home directory")
}

fn ensure(p: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn config_dir() -> PathBuf {
    match std::env::var_os("JOBSOK_CONFIG_DIR") {
        Some(p) => ensure(p.into()),
        None => ensure(dirs().config_dir().to_path_buf()),
    }
}

pub fn data_dir() -> PathBuf {
    match std::env::var_os("JOBSOK_DATA_DIR") {
        Some(p) => ensure(p.into()),
        None => ensure(dirs().data_dir().to_path_buf()),
    }
}

pub fn db_path() -> PathBuf {
    data_dir().join("jobs.db")
}
