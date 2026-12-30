//! The daily background search, installed with the operating system's own scheduler so it runs when the app is closed:
//! a systemd user timer on Linux, a launchd agent on macOS and a Task Scheduler task on Windows.
//! Every variant runs `<this binary> --search` on weekdays at the chosen hour, and catches up after a missed start.
use std::path::{Path, PathBuf};
use std::process::Command;

pub const UNIT: &str = "jobbsok-search";
pub const LABEL: &str = "io.github.magnusolsson80.Jobbsok.search";
pub const WIN_TASK: &str = "Jobbsok daglig sökning";

fn dry_run() -> bool { std::env::var_os("JOBSOK_SCHEDULE_DRY_RUN").is_some() }

fn home() -> PathBuf { directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()).unwrap_or_default() }

fn clamp_hour(h: i64) -> i64 { h.clamp(0, 23) }

// ---------------------------------------------------------------- file contents (pure, tested)

/// A path for use in a systemd `ExecStart=`: quoted when it contains a space.
fn systemd_exec(exe: &Path) -> String {
    let p = exe.display().to_string();
    if p.contains(' ') { format!("\"{p}\"") } else { p }
}

pub fn systemd_service(exe: &Path) -> String {
    format!("[Unit]\nDescription=Jobbsök: daglig bakgrundssökning\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=oneshot\nExecStart={} --search\n", systemd_exec(exe))
}

pub fn systemd_timer(hour: i64) -> String {
    format!("[Unit]\nDescription=Jobbsök: sök varje vardag kl {h:02}:00\n\n[Timer]\nOnCalendar=Mon..Fri {h:02}:00\nPersistent=true\nRandomizedDelaySec=120\n\n[Install]\nWantedBy=timers.target\n", h = clamp_hour(hour))
}

fn xml_escape(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }

pub fn launchd_plist(exe: &Path, hour: i64) -> String {
    let intervals: String = (1..=5).map(|d| format!("    <dict><key>Weekday</key><integer>{d}</integer><key>Hour</key><integer>{}</integer><key>Minute</key><integer>0</integer></dict>\n", clamp_hour(hour))).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  <array><string>{}</string><string>--search</string></array>\n  <key>StartCalendarInterval</key>\n  <array>\n{intervals}  </array>\n  <key>RunAtLoad</key><false/>\n</dict>\n</plist>\n", xml_escape(&exe.display().to_string()))
}

/// Task Scheduler XML. `StartWhenAvailable` runs a missed start as soon as possible; no administrator rights are needed.
pub fn windows_task_xml(exe: &Path, hour: i64) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n  <Triggers>\n    <CalendarTrigger>\n      <StartBoundary>2026-01-05T{h:02}:00:00</StartBoundary>\n      <Enabled>true</Enabled>\n      <ScheduleByWeek><DaysOfWeek><Monday/><Tuesday/><Wednesday/><Thursday/><Friday/></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>\n    </CalendarTrigger>\n  </Triggers>\n  <Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\n  <Settings>\n    <StartWhenAvailable>true</StartWhenAvailable>\n    <RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>\n    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\n    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\n    <ExecutionTimeLimit>PT1H</ExecutionTimeLimit>\n  </Settings>\n  <Actions Context=\"Author\"><Exec><Command>{}</Command><Arguments>--search</Arguments></Exec></Actions>\n</Task>\n", xml_escape(&exe.display().to_string()), h = clamp_hour(hour))
}

// ---------------------------------------------------------------- install / remove / status

fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(cmd);
    command.args(args);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; command.creation_flags(0x0800_0000); }   // no console window flashing up
    let out = command.output().map_err(|e| format!("{cmd}: {e}"))?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) }
    else { Err(format!("{cmd} {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim())) }
}

fn systemd_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("systemd/user")
}

fn plist_path() -> PathBuf { home().join("Library/LaunchAgents").join(format!("{LABEL}.plist")) }

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Turns the daily search on (or moves it to another hour).
pub fn enable(exe: &Path, hour: i64) -> Result<(), String> {
    if cfg!(target_os = "linux") {
        let dir = systemd_dir();
        write(&dir.join(format!("{UNIT}.service")), &systemd_service(exe))?;
        write(&dir.join(format!("{UNIT}.timer")), &systemd_timer(hour))?;
        if dry_run() { return Ok(()); }
        run("systemctl", &["--user", "daemon-reload"])?;
        run("systemctl", &["--user", "enable", "--now", &format!("{UNIT}.timer")])?;
        run("systemctl", &["--user", "restart", &format!("{UNIT}.timer")])?;
        Ok(())
    } else if cfg!(target_os = "macos") {
        let path = plist_path();
        write(&path, &launchd_plist(exe, hour))?;
        if dry_run() { return Ok(()); }
        let uid = run("id", &["-u"])?.trim().to_string();
        let _ = run("launchctl", &["bootout", &format!("gui/{uid}/{LABEL}")]);
        run("launchctl", &["bootstrap", &format!("gui/{uid}"), &path.display().to_string()]).map(|_| ())
    } else if cfg!(windows) {
        let xml = std::env::temp_dir().join("jobbsok-task.xml");
        let mut bytes: Vec<u8> = vec![0xFF, 0xFE];        // UTF-16 LE with BOM, as schtasks wants it
        bytes.extend(windows_task_xml(exe, hour).encode_utf16().flat_map(|u| u.to_le_bytes()));
        std::fs::write(&xml, bytes).map_err(|e| e.to_string())?;
        let r = run("schtasks", &["/Create", "/F", "/TN", WIN_TASK, "/XML", &xml.display().to_string()]).map(|_| ());
        let _ = std::fs::remove_file(xml);
        r
    } else {
        Err("Det här systemet saknar stöd för schemalagd sökning.".into())
    }
}

/// Turns the daily search off.
pub fn disable() -> Result<(), String> {
    if cfg!(target_os = "linux") {
        if !dry_run() { let _ = run("systemctl", &["--user", "disable", "--now", &format!("{UNIT}.timer")]); }
        let dir = systemd_dir();
        for ext in ["service", "timer"] { let _ = std::fs::remove_file(dir.join(format!("{UNIT}.{ext}"))); }
        if !dry_run() { let _ = run("systemctl", &["--user", "daemon-reload"]); }
        Ok(())
    } else if cfg!(target_os = "macos") {
        if !dry_run() {
            if let Ok(uid) = run("id", &["-u"]) { let _ = run("launchctl", &["bootout", &format!("gui/{}/{LABEL}", uid.trim())]); }
        }
        let _ = std::fs::remove_file(plist_path());
        Ok(())
    } else if cfg!(windows) {
        let _ = run("schtasks", &["/Delete", "/F", "/TN", WIN_TASK]);
        Ok(())
    } else { Ok(()) }
}

/// Whether the daily search is installed.
pub fn is_enabled() -> bool {
    if cfg!(target_os = "linux") {
        if dry_run() { return systemd_dir().join(format!("{UNIT}.timer")).exists(); }
        run("systemctl", &["--user", "is-enabled", &format!("{UNIT}.timer")]).is_ok_and(|s| s.trim() == "enabled")
    } else if cfg!(target_os = "macos") { plist_path().exists() }
    else if cfg!(windows) { run("schtasks", &["/Query", "/TN", WIN_TASK]).is_ok() }
    else { false }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemd_files_run_the_binary_on_weekdays() {
        let s = systemd_service(Path::new("/opt/Jobb sök/jobbsok"));
        assert!(s.contains("ExecStart=\"/opt/Jobb sök/jobbsok\" --search") && s.contains("Type=oneshot"));
        assert!(systemd_service(Path::new("/usr/bin/jobbsok")).contains("ExecStart=/usr/bin/jobbsok --search"));
        let t = systemd_timer(7);
        assert!(t.contains("OnCalendar=Mon..Fri 07:00") && t.contains("Persistent=true") && t.contains("WantedBy=timers.target"));
        assert!(systemd_timer(99).contains("23:00") && systemd_timer(-3).contains("00:00"), "hour is clamped");
    }

    #[test]
    fn launchd_plist_has_five_weekdays_and_escapes_the_path() {
        let p = launchd_plist(Path::new("/Applications/Jobb & Sök.app/Contents/MacOS/jobbsok"), 8);
        assert_eq!(p.matches("<key>Weekday</key>").count(), 5);
        assert!(p.contains("<key>Hour</key><integer>8</integer>") && p.contains("Jobb &amp; Sök") && p.contains("<string>--search</string>"));
        assert!(p.contains(LABEL));
    }

    #[test]
    fn windows_task_catches_up_after_a_missed_start() {
        let x = windows_task_xml(Path::new(r"C:\Program Files\Jobbsok\jobbsok.exe"), 7);
        for w in ["<StartWhenAvailable>true</StartWhenAvailable>", "T07:00:00", "<Friday/>", "<Arguments>--search</Arguments>", r"C:\Program Files\Jobbsok\jobbsok.exe", "LeastPrivilege"] { assert!(x.contains(w), "{w}"); }
        assert!(!x.contains("<Saturday/>"));
    }
}
