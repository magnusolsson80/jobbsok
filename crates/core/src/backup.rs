//! Backups: the database (ads, notes, letters, CVs, preparations) plus settings, CV and letter sample in one zip.
//! A restore is staged and applied at the next start, so the database is never replaced while the app has it open.
use chrono::{DateTime, Duration, Local, NaiveDateTime};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::paths;

pub const KEEP: usize = 8;
pub const CONFIG_FILES: [&str; 5] = ["config.json", "rules.json", "profile.csv", "cv.txt", "brevmall.txt"];
pub const PREFIX: &str = "jobbsok-backup-";

/// The folders a backup reads from and writes to. `Dirs::current()` uses the app's own folders.
#[derive(Debug, Clone)]
pub struct Dirs { pub data: PathBuf, pub config: PathBuf }

impl Dirs {
    pub fn current() -> Self { Self { data: paths::data_dir(), config: paths::config_dir() } }
    fn db(&self) -> PathBuf { self.data.join("jobs.db") }
    fn pending(&self) -> PathBuf { self.data.join("restore-pending") }
}

pub fn backup_dir(cfg: &Config, dirs: &Dirs) -> PathBuf {
    let p = if cfg.backup_dir.trim().is_empty() { dirs.data.join("backups") } else { PathBuf::from(cfg.backup_dir.trim()) };
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Newest first.
pub fn list_backups(cfg: &Config, dirs: &Dirs) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(backup_dir(cfg, dirs)).into_iter().flatten().filter_map(Result::ok).map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(PREFIX) && n.ends_with(".zip"))).collect();
    v.sort();
    v.reverse();
    v
}

fn io(e: impl std::fmt::Display) -> std::io::Error { std::io::Error::other(e.to_string()) }

/// A consistent copy of the database even if the app writes at the same time.
fn snapshot_db(src: &Path, dst: &Path) -> std::io::Result<()> {
    let from = rusqlite::Connection::open_with_flags(src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(io)?;
    let mut to = rusqlite::Connection::open(dst).map_err(io)?;
    let b = rusqlite::backup::Backup::new(&from, &mut to).map_err(io)?;
    b.run_to_completion(64, std::time::Duration::from_millis(5), None).map_err(io)
}

pub fn create_backup_in(cfg: &Config, dirs: &Dirs, now: NaiveDateTime) -> std::io::Result<PathBuf> {
    let target = backup_dir(cfg, dirs).join(format!("{PREFIX}{}.zip", now.format("%Y%m%d-%H%M%S")));
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let unique = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("jobbsok-snap-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    let snapshot = tmp.join("jobs.db");
    if dirs.db().exists() { snapshot_db(&dirs.db(), &snapshot)?; }
    let result = (|| -> std::io::Result<()> {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&target)?);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        if snapshot.exists() { z.start_file("jobs.db", opts)?; z.write_all(&std::fs::read(&snapshot)?)?; }
        for name in CONFIG_FILES {
            let f = dirs.config.join(name);
            if f.exists() { z.start_file(format!("config/{name}"), opts)?; z.write_all(&std::fs::read(f)?)?; }
        }
        z.finish()?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result?;
    prune(cfg, dirs, KEEP);
    Ok(target)
}

pub fn create_backup(cfg: &Config) -> std::io::Result<PathBuf> { create_backup_in(cfg, &Dirs::current(), Local::now().naive_local()) }

pub fn prune(cfg: &Config, dirs: &Dirs, keep: usize) {
    for old in list_backups(cfg, dirs).into_iter().skip(keep) { let _ = std::fs::remove_file(old); }
}

pub fn last_backup_time(cfg: &Config, dirs: &Dirs) -> Option<DateTime<Local>> {
    let newest = list_backups(cfg, dirs).into_iter().next()?;
    std::fs::metadata(newest).ok()?.modified().ok().map(DateTime::<Local>::from)
}

pub fn last_backup_text(cfg: &Config) -> String {
    last_backup_time(cfg, &Dirs::current()).map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_else(|| "Ingen ännu".into())
}

/// Makes a copy when the newest is older than `max_age_days` (and automatic backup is not switched off).
pub fn maybe_auto_backup_in(cfg: &Config, dirs: &Dirs, max_age_days: i64) -> std::io::Result<Option<PathBuf>> {
    if !cfg.auto_backup || !dirs.db().exists() { return Ok(None); }
    let due = match last_backup_time(cfg, dirs) { None => true, Some(t) => Local::now() - t >= Duration::days(max_age_days) };
    if due { create_backup_in(cfg, dirs, Local::now().naive_local()).map(Some) } else { Ok(None) }
}

pub fn maybe_auto_backup(cfg: &Config) -> std::io::Result<Option<PathBuf>> { maybe_auto_backup_in(cfg, &Dirs::current(), 7) }

/// None when the file is a usable backup, else a message.
pub fn validate_backup(path: &Path) -> Option<String> {
    let file = match std::fs::File::open(path) { Ok(f) => f, Err(e) => return Some(format!("Kunde inte läsa filen som en säkerhetskopia ({e}).")) };
    let mut z = match zip::ZipArchive::new(file) { Ok(z) => z, Err(e) => return Some(format!("Kunde inte läsa filen som en säkerhetskopia ({e}).")) };
    let mut bytes = vec![];
    match z.by_name("jobs.db") {
        Ok(mut f) => { if let Err(e) = f.read_to_end(&mut bytes) { return Some(format!("Kunde inte läsa filen som en säkerhetskopia ({e}).")); } }
        Err(_) => return Some("Filen innehåller ingen databas (jobs.db). Det är inte en Jobbsök-kopia.".into()),
    }
    static VCOUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = std::env::temp_dir().join(format!("jobbsok-validate-{}-{}.db", std::process::id(), VCOUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    if std::fs::write(&tmp, &bytes).is_err() { return Some("Kunde inte läsa filen som en säkerhetskopia.".into()); }
    let verdict = (|| -> Option<String> {
        let db = match rusqlite::Connection::open(&tmp) { Ok(d) => d, Err(e) => return Some(format!("Kunde inte läsa filen som en säkerhetskopia ({e}).")) };
        match db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)) {
            Ok(r) if r == "ok" => {}
            Ok(_) => return Some("Databasen i kopian är skadad.".into()),
            Err(e) => return Some(format!("Kunde inte läsa filen som en säkerhetskopia ({e}).")),
        }
        let has_jobs: bool = db.query_row("SELECT 1 FROM sqlite_master WHERE name='jobs'", [], |_| Ok(true)).unwrap_or(false);
        if has_jobs { None } else { Some("Databasen i kopian saknar annonstabellen.".into()) }
    })();
    let _ = std::fs::remove_file(&tmp);
    verdict
}

/// Prepares a restore that is applied at the next start.
pub fn stage_restore_in(path: &Path, dirs: &Dirs) -> Result<(), String> {
    if let Some(err) = validate_backup(path) { return Err(err); }
    let pending = dirs.pending();
    let _ = std::fs::remove_dir_all(&pending);
    std::fs::create_dir_all(&pending).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().to_string();
        let keep = name == "jobs.db" || name.strip_prefix("config/").is_some_and(|n| CONFIG_FILES.contains(&n));
        if !keep { continue; }
        let target = pending.join(&name);      // the names are checked above, so nothing can point outside the folder
        if let Some(dir) = target.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
        let mut out = vec![];
        f.read_to_end(&mut out).map_err(|e| e.to_string())?;
        std::fs::write(target, out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn stage_restore(path: &Path) -> Result<(), String> { stage_restore_in(path, &Dirs::current()) }

/// Applies a staged restore. Today's data is saved as a backup first. Called before the database is opened.
pub fn apply_pending_restore_in(cfg: &Config, dirs: &Dirs) -> bool {
    let pending = dirs.pending();
    if !pending.join("jobs.db").exists() { return false; }
    let _ = create_backup_in(cfg, dirs, Local::now().naive_local());          // safety net: today's state stays as a copy
    if std::fs::copy(pending.join("jobs.db"), dirs.db()).is_err() { return false; }
    for wal in ["jobs.db-wal", "jobs.db-shm"] { let _ = std::fs::remove_file(dirs.data.join(wal)); }
    for name in CONFIG_FILES {
        let f = pending.join("config").join(name);
        if f.exists() { let _ = std::fs::copy(&f, dirs.config.join(name)); }
    }
    let _ = std::fs::remove_dir_all(&pending);
    true
}

pub fn apply_pending_restore(cfg: &Config) -> bool { apply_pending_restore_in(cfg, &Dirs::current()) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Job, Store};

    fn sandbox(name: &str) -> (Dirs, PathBuf) {
        let root = std::env::temp_dir().join(format!("jobbsok-bk-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (data, config) = (root.join("data"), root.join("config"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        (Dirs { data, config }, root)
    }

    fn make_db(dirs: &Dirs, id: &str) {
        let s = Store::open(&dirs.db()).unwrap();
        let run = s.start_run().unwrap();
        s.finish_run(run, &[Job { id: id.into(), title: format!("T-{id}"), status: "BEHÅLL".into(), ..Default::default() }], 0).unwrap();
        s.set_notes(id, "min anteckning").unwrap();
    }

    #[test]
    fn backup_contains_database_and_settings_and_old_ones_are_pruned() {
        let (dirs, root) = sandbox("create");
        make_db(&dirs, "a");
        std::fs::write(dirs.config.join("cv.txt"), "mitt cv").unwrap();
        std::fs::write(dirs.config.join("config.json"), "{}").unwrap();
        let cfg = Config::default();
        let first = create_backup_in(&cfg, &dirs, chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(8, 0, 0).unwrap()).unwrap();
        let z = zip::ZipArchive::new(std::fs::File::open(&first).unwrap()).unwrap();
        let mut names: Vec<_> = z.file_names().map(String::from).collect();
        names.sort();
        assert_eq!(names, ["config/config.json", "config/cv.txt", "jobs.db"]);
        assert!(validate_backup(&first).is_none());
        for day in 2..=12 { create_backup_in(&cfg, &dirs, chrono::NaiveDate::from_ymd_opt(2026, 1, day).unwrap().and_hms_opt(8, 0, 0).unwrap()).unwrap(); }
        let left = list_backups(&cfg, &dirs);
        assert_eq!(left.len(), KEEP);
        assert!(left[0].to_string_lossy().contains("20260112") && !left.iter().any(|p| p.to_string_lossy().contains("20260101")), "newest kept, oldest pruned");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn restore_round_trip_replaces_data_and_keeps_a_safety_copy() {
        let (dirs, root) = sandbox("restore");
        make_db(&dirs, "old");
        std::fs::write(dirs.config.join("cv.txt"), "gammalt cv").unwrap();
        let cfg = Config::default();
        let backup = create_backup_in(&cfg, &dirs, chrono::NaiveDate::from_ymd_opt(2026, 2, 1).unwrap().and_hms_opt(8, 0, 0).unwrap()).unwrap();
        // the state changes after the backup
        std::fs::remove_file(dirs.db()).unwrap();
        make_db(&dirs, "new");
        std::fs::write(dirs.config.join("cv.txt"), "nytt cv").unwrap();
        stage_restore_in(&backup, &dirs).unwrap();
        assert!(dirs.pending().join("jobs.db").exists(), "staged, not applied yet");
        assert!(Store::open(&dirs.db()).unwrap().get_job("new").unwrap().is_some());
        assert!(apply_pending_restore_in(&cfg, &dirs));
        let s = Store::open(&dirs.db()).unwrap();
        assert!(s.get_job("old").unwrap().is_some() && s.get_job("new").unwrap().is_none());
        assert_eq!(s.get_job("old").unwrap().unwrap().notes, "min anteckning");
        assert_eq!(std::fs::read_to_string(dirs.config.join("cv.txt")).unwrap(), "gammalt cv");
        assert!(!dirs.pending().exists());
        assert!(list_backups(&cfg, &dirs).len() >= 2, "today's state was saved before it was replaced");
        assert!(!apply_pending_restore_in(&cfg, &dirs), "nothing left to apply");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn bad_files_are_rejected_with_a_message() {
        let (dirs, root) = sandbox("bad");
        let not_zip = root.join("x.zip");
        std::fs::write(&not_zip, "inte en zip").unwrap();
        assert!(validate_backup(&not_zip).unwrap().starts_with("Kunde inte läsa filen"));
        let empty = root.join("e.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&empty).unwrap());
        z.start_file("config/cv.txt", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"x").unwrap();
        z.finish().unwrap();
        assert!(validate_backup(&empty).unwrap().contains("ingen databas"));
        let corrupt = root.join("c.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&corrupt).unwrap());
        z.start_file("jobs.db", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&[7u8; 5000]).unwrap();
        z.finish().unwrap();
        assert!(validate_backup(&corrupt).is_some());
        assert!(stage_restore_in(&corrupt, &dirs).is_err() && !dirs.pending().exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn automatic_backup_only_when_due_and_switched_on() {
        let (dirs, root) = sandbox("auto");
        let mut cfg = Config::default();
        assert!(maybe_auto_backup_in(&cfg, &dirs, 7).unwrap().is_none(), "no database yet");
        make_db(&dirs, "a");
        cfg.auto_backup = false;
        assert!(maybe_auto_backup_in(&cfg, &dirs, 7).unwrap().is_none(), "switched off");
        cfg.auto_backup = true;
        assert!(maybe_auto_backup_in(&cfg, &dirs, 7).unwrap().is_some(), "first backup");
        assert!(maybe_auto_backup_in(&cfg, &dirs, 7).unwrap().is_none(), "a fresh one exists");
        let _ = std::fs::remove_dir_all(root);
    }
}
