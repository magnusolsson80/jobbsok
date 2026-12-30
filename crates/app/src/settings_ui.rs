//! The settings window: fills it from the config files and writes everything back on Save.
use jobbsok_core::{backup, config, llm, secrets, paths, profile, rules::Rules, schedule, settings, Store};
use slint::{ComponentHandle, Weak};
use std::sync::Arc;

use crate::{MainWindow, SettingsWindow};

const MODELS: [&str; 3] = ["sonnet", "haiku", "opus"];
const PROVIDERS: [&str; 3] = ["claude", "gemini", "openai"];

fn file_status(path: &std::path::Path) -> String {
    if profile::read_text(path).is_empty() { "inte importerat".into() } else { "importerat".into() }
}

fn pick_document(title: &str) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().set_title(title).add_filter("Dokument", &["docx", "txt", "md"]).pick_file()
}

fn fill(w: &SettingsWindow) {
    let cfg = config::load();
    let rules = Rules::load(false);
    w.set_include_remote(cfg.include_remote);
    w.set_commute(cfg.commute_municipalities.join(", ").into());
    w.set_close_municipalities(cfg.close_municipalities.join(", ").into());
    w.set_nearby(cfg.nearby_municipalities.join(", ").into());
    w.set_full_scan(cfg.full_scan);
    w.set_breadth_wide(cfg.search_breadth == "bred");
    w.set_watched(cfg.watched_companies.join("\n").into());
    w.set_auto_hours(cfg.auto_refresh_hours as i32);
    w.set_follow_up_days(cfg.follow_up_days as i32);
    w.set_remind_deadlines(cfg.remind_deadlines);
    w.set_schedule_on(schedule::is_enabled());
    w.set_schedule_hour(cfg.schedule_hour as i32);
    w.set_auto_mail_check(cfg.auto_mail_check);
    w.set_akassa_mode(cfg.akassa_mode);
    w.set_akassa_min(cfg.akassa_min_jobs.max(1) as i32);
    w.set_akassa_since(cfg.akassa_registered_since.as_str().into());
    w.set_terms(rules.search_terms.join("\n").into());
    w.set_include_terms(settings::to_display(&rules.include_title_terms).into());
    w.set_exclude_terms(settings::to_display(&rules.exclude_terms).into());
    w.set_model_index(MODELS.iter().position(|m| *m == cfg.ai_model).unwrap_or(0) as i32);
    w.set_claude_path(cfg.claude_path.as_str().into());
    w.set_provider_index(PROVIDERS.iter().position(|p| *p == cfg.ai_provider).unwrap_or(0) as i32);
    let keys = secrets::load_file();
    w.set_gemini_key(keys.google_api_key.as_str().into());
    w.set_openai_key(keys.openai_api_key.as_str().into());
    w.set_gemini_model(cfg.gemini_model.as_str().into());
    w.set_openai_model(cfg.openai_model.as_str().into());
    w.set_top_n(cfg.ai_top_n as i32);
    w.set_auto_ai(cfg.auto_ai_count as i32);
    w.set_cv_status(file_status(&profile::cv_path()).into());
    w.set_sample_status(file_status(&paths::config_dir().join("brevmall.txt")).into());
    w.set_goal(cfg.goal_text.as_str().into());
    w.set_profile(std::fs::read_to_string(profile::profile_path()).unwrap_or_default().into());
    w.set_answer_salary(cfg.answer_salary.as_str().into());
    w.set_answer_start(cfg.answer_start.as_str().into());
    w.set_answer_security(cfg.answer_security.as_str().into());
    w.set_sender_name(cfg.sender_name.as_str().into());
    w.set_sender_address(cfg.sender_address.as_str().into());
    w.set_sender_phone(cfg.sender_phone.as_str().into());
    w.set_sender_email(cfg.sender_email.as_str().into());
    w.set_include_date(cfg.letter_include_date);
    w.set_private_words(cfg.private_words.join(", ").into());
    w.set_backup_dir(cfg.backup_dir.as_str().into());
    w.set_backup_auto(cfg.auto_backup);
    w.set_backup_last(backup::last_backup_text(&cfg).into());
}

/// Writes the window's values to the config files. Returns an error text instead of closing when something is invalid.
fn save(w: &SettingsWindow, store: &Store) -> Result<(), String> {
    let profile_text = w.get_profile().to_string();
    if let Some(err) = settings::validate_profile_csv(&profile_text) {
        w.set_tab("material".into());
        w.set_profile_error(err.clone().into());
        return Err(err);
    }
    let mut cfg = config::load();
    cfg.include_remote = w.get_include_remote();
    cfg.commute_municipalities = settings::split_list(&w.get_commute());
    cfg.close_municipalities = settings::split_list(&w.get_close_municipalities());
    cfg.nearby_municipalities = settings::split_list(&w.get_nearby());
    cfg.full_scan = w.get_full_scan();
    cfg.search_breadth = if w.get_breadth_wide() { "bred" } else { "smal" }.into();
    cfg.watched_companies = w.get_watched().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    cfg.auto_refresh_hours = w.get_auto_hours() as i64;
    cfg.follow_up_days = w.get_follow_up_days() as i64;
    cfg.remind_deadlines = w.get_remind_deadlines();
    cfg.auto_mail_check = w.get_auto_mail_check();
    cfg.akassa_mode = w.get_akassa_mode();
    cfg.akassa_min_jobs = w.get_akassa_min() as i64;
    let since = w.get_akassa_since().trim().to_string();
    cfg.akassa_registered_since = if regex::Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap().is_match(&since) { since } else { String::new() };
    let (want_on, hour) = (w.get_schedule_on(), w.get_schedule_hour() as i64);
    let (was_on, old_hour) = (schedule::is_enabled(), cfg.schedule_hour);
    cfg.schedule_hour = hour;
    cfg.ai_model = MODELS[(w.get_model_index().max(0) as usize).min(2)].into();
    cfg.claude_path = w.get_claude_path().trim().into();
    cfg.ai_provider = PROVIDERS[(w.get_provider_index().max(0) as usize).min(2)].into();
    cfg.gemini_model = w.get_gemini_model().trim().into();
    cfg.openai_model = w.get_openai_model().trim().into();
    let new_keys = secrets::Secrets { google_api_key: w.get_gemini_key().trim().into(), openai_api_key: w.get_openai_key().trim().into() };
    secrets::save(&new_keys).map_err(|e| format!("Kunde inte spara API-nycklarna: {e}"))?;      // always rewritten, so the file is owner-only
    cfg.ai_top_n = w.get_top_n() as i64;
    cfg.auto_ai_count = w.get_auto_ai() as i64;
    cfg.goal_text = w.get_goal().trim().into();
    cfg.answer_salary = w.get_answer_salary().trim().into();
    cfg.answer_start = w.get_answer_start().trim().into();
    cfg.answer_security = w.get_answer_security().trim().into();
    cfg.sender_name = w.get_sender_name().trim().into();
    cfg.sender_address = w.get_sender_address().trim().into();
    cfg.sender_phone = w.get_sender_phone().trim().into();
    cfg.sender_email = w.get_sender_email().trim().into();
    cfg.letter_include_date = w.get_include_date();
    cfg.private_words = settings::split_list(&w.get_private_words());
    cfg.backup_dir = w.get_backup_dir().trim().into();
    cfg.auto_backup = w.get_backup_auto();
    config::save(&cfg).map_err(|e| format!("Kunde inte spara inställningarna: {e}"))?;
    // Only touch the system's scheduler when the choice changed.
    if want_on && (!was_on || hour != old_hour) {
        let exe = std::env::current_exe().map_err(|e| format!("Hittar inte programfilen: {e}"))?;
        schedule::enable(&exe, hour).map_err(|e| format!("Kunde inte slå på den dagliga sökningen: {e}"))?;
    } else if !want_on && was_on {
        schedule::disable().map_err(|e| format!("Kunde inte slå av den dagliga sökningen: {e}"))?;
    }

    let search_terms: Vec<String> = w.get_terms().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    if !search_terms.is_empty() {
        settings::save_rule_overrides(&search_terms, &settings::from_display(&w.get_include_terms()), &settings::from_display(&w.get_exclude_terms()))
            .map_err(|e| format!("Kunde inte spara sökorden: {e}"))?;
    }
    let text = if profile_text.ends_with('\n') { profile_text } else { format!("{profile_text}\n") };
    std::fs::write(profile::profile_path(), text).map_err(|e| format!("Kunde inte spara profilen: {e}"))?;
    let _ = store.apply_watch_list(&cfg.watched_companies);
    Ok(())
}

pub fn open(main: Weak<MainWindow>, store: Arc<Store>) {
    let Ok(w) = SettingsWindow::new() else { return };
    fill(&w);
    w.set_claude_status("".into());

    w.on_cancel({ let w = w.as_weak(); move || { if let Some(w) = w.upgrade() { let _ = w.hide(); } } });
    w.on_save({ let w = w.as_weak(); let main = main.clone(); let store = store.clone(); move || {
        let Some(w) = w.upgrade() else { return };
        w.set_profile_error("".into());
        match save(&w, &store) {
            Ok(()) => {
                let _ = w.hide();
                if let Some(m) = main.upgrade() { m.invoke_refresh(); m.set_search_status("Inställningarna är sparade".into()); }
            }
            Err(e) => w.set_message(e.into()),
        }
    } });
    w.on_pick_cv({ let w = w.as_weak(); move || {
        let Some(w) = w.upgrade() else { return };
        if let Some(path) = pick_document("Välj ditt CV (.docx, .txt)") {
            match settings::import_document(&path, &profile::cv_path()) {
                Ok(n) => { w.set_cv_status(format!("importerat ({n} tecken)").into()); w.set_message("".into()); }
                Err(e) => w.set_message(format!("Kunde inte läsa filen: {e}").into()),
            }
        }
    } });
    w.on_pick_sample({ let w = w.as_weak(); move || {
        let Some(w) = w.upgrade() else { return };
        if let Some(path) = pick_document("Välj ett tidigare personligt brev (.docx, .txt)") {
            match settings::import_document(&path, &paths::config_dir().join("brevmall.txt")) {
                Ok(n) => { w.set_sample_status(format!("importerat ({n} tecken)").into()); w.set_message("".into()); }
                Err(e) => w.set_message(format!("Kunde inte läsa filen: {e}").into()),
            }
        }
    } });
    w.on_pick_backup_dir({ let w = w.as_weak(); move || {
        let Some(w) = w.upgrade() else { return };
        if let Some(dir) = rfd::FileDialog::new().set_title("Välj mapp för säkerhetskopior").pick_folder() {
            w.set_backup_dir(dir.display().to_string().into());
            let mut cfg = config::load();
            cfg.backup_dir = dir.display().to_string();
            w.set_backup_last(backup::last_backup_text(&cfg).into());
        }
    } });
    w.on_backup_now({ let w = w.as_weak(); move || {
        let Some(w) = w.upgrade() else { return };
        let mut cfg = config::load();
        cfg.backup_dir = w.get_backup_dir().trim().into();
        match backup::create_backup(&cfg) {
            Ok(p) => { w.set_backup_last(backup::last_backup_text(&cfg).into()); w.set_message(format!("Sparad: {}", p.file_name().and_then(|n| n.to_str()).unwrap_or("")).into()); }
            Err(e) => w.set_message(format!("Säkerhetskopian misslyckades: {e}").into()),
        }
    } });
    // A restore is confirmed in the window itself (the same on every system): the file is validated first, then the warning shows.
    let staged: std::rc::Rc<std::cell::RefCell<Option<std::path::PathBuf>>> = Default::default();
    w.on_restore_backup({ let w = w.as_weak(); let staged = staged.clone(); move || {
        let Some(w) = w.upgrade() else { return };
        let mut cfg = config::load();
        cfg.backup_dir = w.get_backup_dir().trim().into();
        let start = backup::backup_dir(&cfg, &backup::Dirs::current());
        let Some(path) = rfd::FileDialog::new().set_title("Välj säkerhetskopia att återställa").add_filter("Jobbsök-kopia (.zip)", &["zip"]).set_directory(start).pick_file() else { return };
        if let Some(err) = backup::validate_backup(&path) { w.set_message(err.into()); return; }
        w.set_message("".into());
        w.set_restore_path(path.display().to_string().into());
        *staged.borrow_mut() = Some(path);
    } });
    w.on_cancel_restore({ let w = w.as_weak(); let staged = staged.clone(); move || {
        *staged.borrow_mut() = None;
        if let Some(w) = w.upgrade() { w.set_restore_path("".into()); }
    } });
    w.on_confirm_restore({ let w = w.as_weak(); let staged = staged.clone(); move || {
        let Some(w) = w.upgrade() else { return };
        let Some(path) = staged.borrow_mut().take() else { return };
        w.set_restore_path("".into());
        match backup::stage_restore(&path) {
            Ok(()) => w.set_message("Klart. Stäng och starta Jobbsök igen för att slutföra återställningen.".into()),
            Err(e) => w.set_message(e.into()),
        }
    } });
    w.on_check_ai({ let w = w.as_weak(); move || {
        let Some(win) = w.upgrade() else { return };
        win.set_claude_status("Kollar …".into());
        let idx = win.get_provider_index().max(0) as usize;
        let (spec, key) = match idx { 1 => (format!("gemini:{}", win.get_gemini_model().trim()), Some(win.get_gemini_key().to_string())), 2 => (format!("openai:{}", win.get_openai_model().trim()), Some(win.get_openai_key().to_string())), _ => ("claude".to_string(), None) };
        let path = win.get_claude_path().to_string();
        let weak = w.clone();
        std::thread::spawn(move || {
            let (_, msg) = llm::check_available(&spec, &path, key.as_deref());
            let _ = slint::invoke_from_event_loop(move || { if let Some(w) = weak.upgrade() { w.set_claude_status(msg.into()); } });
        });
    } });
    w.on_fetch_models({ let w = w.as_weak(); move || {
        let Some(win) = w.upgrade() else { return };
        let (provider, key) = match win.get_provider_index() { 1 => (llm::Provider::Gemini, win.get_gemini_key().to_string()), 2 => (llm::Provider::OpenAi, win.get_openai_key().to_string()), _ => return };
        win.set_claude_status("Hämtar modeller …".into());
        let weak = w.clone();
        std::thread::spawn(move || {
            let result = llm::list_models(provider, &key);
            let _ = slint::invoke_from_event_loop(move || {
                let Some(w) = weak.upgrade() else { return };
                match result {
                    Ok(list) => {
                        w.set_claude_status(format!("{} modeller hittades. Välj en i listan.", list.len()).into());
                        w.set_models(slint::ModelRc::from(std::rc::Rc::new(slint::VecModel::from(list.into_iter().map(slint::SharedString::from).collect::<Vec<_>>()))));
                    }
                    Err(e) => w.set_claude_status(e.0.into()),
                }
            });
        });
    } });
    w.on_reset_terms({ let w = w.as_weak(); move || {
        let Some(w) = w.upgrade() else { return };
        let d = Rules::defaults();
        w.set_terms(d.search_terms.join("\n").into());
        w.set_include_terms(settings::to_display(&d.include_title_terms).into());
        w.set_exclude_terms(settings::to_display(&d.exclude_terms).into());
        w.set_message("Standardlistorna är tillbaka. De sparas när du trycker Spara.".into());
    } });

    // Developer aids: JOBSOK_SETTINGS_SNAPSHOT=file.ppm [JOBSOK_TAB=ai] saves a picture of the window and quits;
    // JOBSOK_SETTINGS_SAVE=1 runs Save without changing anything, to check that settings round-trip.
    if std::env::var_os("JOBSOK_SETTINGS_SAVE").is_some() {
        println!("save: {:?}", save(&w, &store));
    }
    if let Some(path) = std::env::var_os("JOBSOK_SETTINGS_SNAPSHOT") {
        if let Ok(tab) = std::env::var("JOBSOK_TAB") { w.set_tab(tab.into()); }
        let weak = w.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(800), move || {
            if let Some(w) = weak.upgrade() {
                if let Ok(buf) = w.window().take_snapshot() {
                    let mut out = format!("P6\n{} {}\n255\n", buf.width(), buf.height()).into_bytes();
                    for p in buf.as_slice() { out.extend([p.r, p.g, p.b]); }
                    let _ = std::fs::write(&path, out);
                }
                let _ = slint::quit_event_loop();
            }
        });
    }
    let _ = w.show();
    // The window is dropped (and so closed) when it is replaced by the next one opened.
    CURRENT.with(|c| *c.borrow_mut() = Some(w));
}

thread_local! { static CURRENT: std::cell::RefCell<Option<SettingsWindow>> = const { std::cell::RefCell::new(None) }; }
