#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

use jobbsok_core::{config, jobtech, paths, prep, rules::Rules, runner, tailor, JobRow, Store};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

slint::include_modules!();

mod about_ui;
mod add_ui;
mod journal_ui;
mod overview_ui;
mod reply_ui;
mod settings_ui;

fn stage_label(s: &str) -> &'static str {
    match s {
        "intresserad" => "Intresserad",
        "sökt" => "Sökt",
        "intervju" => "Intervju",
        "erbjudande" => "Erbjudande",
        "avslag" => "Avslag",
        "dold" => "Dold",
        _ => "",
    }
}

fn item(j: &JobRow) -> JobItem {
    JobItem {
        id: j.id.as_str().into(),
        title: j.title.as_str().into(),
        employer: j.employer.as_str().into(),
        place: j.city.as_str().into(),
        score: j.score as i32,
        stage: stage_label(&j.user_state).into(),
        is_new: j.is_new,
        expired: j.expired,
    }
}

fn ai_text(j: &JobRow, key: &str) -> SharedString {
    j.ai.as_ref().and_then(|a| a[key].as_str()).unwrap_or("").into()
}

fn stage_name(stage: &str) -> &'static str { stage_label(stage) }

fn mail_field(j: &JobRow, key: &str) -> SharedString { j.mail.as_ref().and_then(|m| m[key].as_str()).unwrap_or("").into() }

fn detail(j: &JobRow, first_applied: &str) -> JobDetail {
    let kind = j.mail.as_ref().and_then(|m| m["kind"].as_str()).unwrap_or("");
    let suggested = j.mail.as_ref().and_then(|m| m["suggested_stage"].as_str()).unwrap_or("");
    let ai_summary = j.ai.as_ref().map(|a| {
        let g = |k: &str| a[k].as_str().unwrap_or("").to_string();
        format!("{} · {} · {} · spärr: {} · {}/100", g("category"), g("match"), g("source_quality"), g("blocker"), j.score)
    }).unwrap_or_default();
    let via = if j.applied_via.is_empty() { jobbsok_core::akassa::default_channel(j) } else { j.applied_via.as_str() };
    JobDetail {
        show_applied: jobbsok_core::stats::APPLIED.contains(&j.user_state.as_str()),
        applied_date: if j.applied_at.is_empty() { first_applied.into() } else { j.applied_at.as_str().into() },
        applied_via: jobbsok_core::akassa::CHANNELS.iter().position(|c| *c == via).unwrap_or(0) as i32,
        show_mail: matches!(j.user_state.as_str(), "sökt" | "intervju") || j.mail.is_some(),
        has_mail: j.mail.is_some(),
        mail_kind: { let mut c = kind.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default().into() },
        mail_date: mail_field(j, "date"),
        mail_sender: { let s = mail_field(j, "sender"); if s.is_empty() { "Okänd avsändare".into() } else { s } },
        mail_subject: mail_field(j, "subject"),
        mail_summary: mail_field(j, "summary"),
        mail_new: j.mail_new,
        mail_stage: if !suggested.is_empty() && j.user_state != suggested { suggested.into() } else { "".into() },
        mail_stage_label: stage_name(suggested).into(),
        mail_thread: mail_field(j, "thread_id"),
        mail_checked: j.mail_checked_at.replace('T', " ").chars().take(16).collect::<String>().into(),
        mail_can_reply: matches!(kind, "fråga" | "intervjuinbjudan" | "erbjudande" | "annat"),
        has_ai: j.ai.is_some(),
        ai_recommendation: ai_text(j, "recommendation"),
        ai_summary: ai_summary.into(),
        ai_strength: ai_text(j, "strength"),
        ai_risk: ai_text(j, "risk"),
        ai_gap: ai_text(j, "profile_gap"),
        ai_reason: ai_text(j, "reason"),
        ai_model: ai_text(j, "_model"),
        id: j.id.as_str().into(),
        title: j.title.as_str().into(),
        employer: j.employer.as_str().into(),
        place: j.city.as_str().into(),
        published: j.published.chars().take(10).collect::<String>().into(),
        deadline: j.deadline.as_str().into(),
        url: j.url.as_str().into(),
        reason: j.reason.as_str().into(),
        description: j.description.as_str().into(),
        stage: j.user_state.as_str().into(),
        notes: j.notes.as_str().into(),
        score: j.score as i32,
    }
}

fn reload(win: &MainWindow, store: &Store) {
    let view = win.get_view().to_string();
    let flt = win.get_filter().to_string();
    let q = win.get_search().to_string();
    let rows = store.list_jobs(&view, &q, &flt).unwrap_or_default();
    if let Ok(c) = store.counts() {
        win.set_inbox_count(c.inbox as i32);
        win.set_mine_count(c.mine as i32);
        win.set_hidden_count(c.hidden as i32);
        win.set_filtered_count(c.filtered as i32);
    }
    win.set_akassa_on(config::load().akassa_mode);
    win.set_status_text(format!("{} annonser", rows.len()).into());
    win.set_jobs(ModelRc::from(Rc::new(VecModel::from(rows.iter().map(item).collect::<Vec<_>>()))));
    let selected = win.get_selected().to_string();
    match store.get_job(&selected).ok().flatten() {
        Some(j) => {
            let name = config::load().sender_name;
            let (text, warnings) = match win.get_doc_kind().as_str() {
                "prep" => (j.prep.as_ref().map(|p| prep::to_text(p, Some(&j))).unwrap_or_default(), String::new()),
                "cv" => match &j.cv {
                    Some(c) => (tailor::to_text(c, &name), c["warnings"].as_array().map(|w| w.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default()),
                    None => (String::new(), String::new()),
                },
                "apply" => (j.apply_mail.as_ref().map(|m| format!("Ämne: {}\n\n{}", m["subject"].as_str().unwrap_or(""), m["body"].as_str().unwrap_or(""))).unwrap_or_default(), String::new()),
                "followup" => (store.get_json(&format!("followup:{}", j.id)).and_then(|v| v.as_str().map(String::from)).unwrap_or_default(), String::new()),
                _ => (j.letter.clone(), String::new()),
            };
            let blocks: Vec<AdBlock> = jobbsok_core::markup::parse_markup(&jobbsok_core::markup::ad_markup(&j.description_fmt, &j.description)).into_iter()
                .map(|b| AdBlock { kind: b.kind.into(), text: jobbsok_core::markup::strip_inline(&b.text).into() }).collect();
            win.set_ad_blocks(ModelRc::from(Rc::new(VecModel::from(blocks))));
            win.set_doc_text(text.into());
            win.set_doc_warnings(warnings.into());
            let first = store.stage_events().into_iter().find(|e| e.job_id == j.id && jobbsok_core::stats::APPLIED.contains(&e.stage.as_str())).map(|e| e.at.chars().take(10).collect::<String>()).unwrap_or_default();
            win.set_detail(detail(&j, &first));
            win.set_has_detail(true);
        }
        None => { win.set_has_detail(false); }
    }
}

/// Runs the Jobtech search on a worker thread and reports back to the window.
fn start_search(win: &MainWindow, store: Arc<Store>, cancel: Arc<AtomicBool>) {
    cancel.store(false, Ordering::Relaxed);
    win.set_searching(true);
    win.set_search_status("Söker …".into());
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let cfg = config::load();
        let rules = Rules::load(cfg.search_breadth == "bred");
        let mut cache = store.get_json("taxonomy").and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let run = store.start_run();
        let progress_weak = weak.clone();
        let progress = move |done: usize, total: usize, term: &str, hits: usize| {
            let msg = format!("{done}/{total} · {term} · {hits} träffar");
            let w = progress_weak.clone();
            let _ = slint::invoke_from_event_loop(move || { if let Some(w) = w.upgrade() { w.set_search_status(msg.into()); } });
        };
        let result = jobtech::run_search(&cfg, &rules, &mut cache, Some(&progress), &cancel);
        let _ = store.set_json("taxonomy", &serde_json::Value::Object(cache));
        let message = match (&run, result) {
            (Ok(run), Ok((jobs, failures))) => match store.finish_run(*run, &jobs, failures as i64) {
                Ok(()) => format!("Klar: {} annonser{}", jobs.len(), if failures > 0 { format!(" ({failures} anrop misslyckades)") } else { String::new() }),
                Err(e) => format!("Kunde inte spara: {e}"),
            },
            (_, Err(e)) => e.to_string(),
            (Err(e), _) => format!("Databasfel: {e}"),
        };
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(w) = weak.upgrade() {
                w.set_searching(false);
                w.set_search_status(message.into());
                w.invoke_refresh();
            }
        });
    });
}

/// Assesses the given ads with Claude on a worker thread.
fn start_assess(win: &MainWindow, store: Arc<Store>, ids: Vec<String>, cancel: Arc<AtomicBool>) {
    if ids.is_empty() { win.set_search_status("De översta annonserna är redan bedömda".into()); return; }
    cancel.store(false, Ordering::Relaxed);
    win.set_ai_busy(true);
    let cfg = config::load();
    win.set_search_status(format!("AI-bedömning 0/{} · Claude {}", ids.len(), cfg.ai_model).into());
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let model = cfg.ai_model.clone();
        let progress_weak = weak.clone();
        let progress = move |n: usize, total: usize, _id: &str| {
            let (w, msg) = (progress_weak.clone(), format!("AI-bedömning {n}/{total} · Claude {model}"));
            let _ = slint::invoke_from_event_loop(move || { if let Some(w) = w.upgrade() { w.set_search_status(msg.into()); } });
        };
        let b = runner::assess_jobs(&store, &cfg, &ids, &cancel, &progress);
        let msg = if b.errors == 0 { format!("{} annonser bedömda", b.done) } else { format!("{} bedömda, {} fel: {}", b.done, b.errors, b.last_error) };
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(w) = weak.upgrade() { w.set_ai_busy(false); w.set_search_status(msg.into()); w.invoke_refresh(); }
        });
    });
}

/// Generates a letter, interview preparation or tailored CV on a worker thread.
fn start_doc(win: &MainWindow, store: Arc<Store>, id: String, kind: &str) {
    let doc = match kind { "prep" => runner::Doc::Prep, "cv" => runner::Doc::Cv, "apply" => runner::Doc::Apply, "followup" => runner::Doc::FollowUp, _ => runner::Doc::Letter };
    let label = match doc { runner::Doc::Prep => "Intervjuförberedelse", runner::Doc::Cv => "Anpassat CV", runner::Doc::Letter => "Brev", runner::Doc::Apply => "Ansökningsmejl", runner::Doc::FollowUp => "Uppföljning" };
    let cfg = config::load();
    win.set_ai_busy(true);
    win.set_search_status(format!("{label}: Claude {} arbetar …", cfg.ai_model).into());
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let msg = match runner::generate_doc(&store, &cfg, &id, doc, "") {
            Ok(_) => format!("{label} klart"),
            Err(e) => format!("{label}: {e}"),
        };
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(w) = weak.upgrade() { w.set_ai_busy(false); w.set_search_status(msg.into()); w.invoke_refresh(); }
        });
    });
}

/// Saves the letter or the tailored CV as a Word document, asking where.
fn save_docx(win: &MainWindow, store: &Store, id: &str, kind: &str) {
    let Some(job) = store.get_job(id).ok().flatten() else { return };
    let cfg = config::load();
    let sender = [cfg.sender_name.clone(), cfg.sender_address.clone(), cfg.sender_phone.clone(), cfg.sender_email.clone()];
    let who = safe_file_name(&if job.employer.is_empty() { job.title.clone() } else { job.employer.clone() });
    let lang = jobbsok_core::letter::detect_language(if job.description.is_empty() { &job.title } else { &job.description });
    let (title, name) = if kind == "cv" {
        ("Spara CV som Word-dokument", safe_file_name(&format!("CV – {} – {who}.docx", cfg.sender_name)))
    } else {
        ("Spara brevet som Word-dokument", safe_file_name(&format!("{} – {who}.docx", if lang == "en" { "Cover letter" } else { "Personligt brev" })))
    };
    let Some(mut path) = rfd::FileDialog::new().set_title(title).set_file_name(&name).add_filter("Word-dokument (.docx)", &["docx"]).save_file() else { return };
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("docx")) { path.set_extension("docx"); }
    let result = if kind == "cv" {
        match &job.cv { Some(cv) => jobbsok_core::docx::write_cv_docx(&path, cv, &sender), None => return }
    } else {
        let date = cfg.letter_include_date.then(|| jobbsok_core::docx::format_letter_date(chrono::Local::now().date_naive(), lang));
        let subject = format!("{} {}", if lang == "en" { "Application:" } else { "Ansökan:" }, job.title);
        jobbsok_core::docx::write_letter_docx(&path, &job.letter, Some(&subject), &sender, date.as_deref())
    };
    win.set_search_status(match result { Ok(()) => format!("Sparat: {}", path.display()), Err(e) => format!("Kunde inte spara filen: {e}") }.into());
}

fn copy_to_clipboard(text: &str) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).is_ok()
}

/// Looks for replies in Gmail (read-only) for one application or all of them.
fn start_mail(win: &MainWindow, store: Arc<Store>, ids: Option<Vec<String>>) {
    if runner::mail_candidates(&store, ids.as_deref()).is_empty() {
        win.set_search_status("Inga ansökningar att kolla. Markera en annons som Sökt eller Intervju först.".into());
        return;
    }
    win.set_mail_busy(true);
    win.set_search_status("Claude söker i din Gmail (bara läsning) …".into());
    let cfg = config::load();
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let progress_weak = weak.clone();
        let progress = move |n: usize, total: usize| {
            let (w, msg) = (progress_weak.clone(), format!("Gmail: {n}/{total} ansökningar kontrollerade"));
            let _ = slint::invoke_from_event_loop(move || { if let Some(w) = w.upgrade() { w.set_search_status(msg.into()); } });
        };
        let run = runner::check_mail_for(&store, &cfg, ids.as_deref(), &progress);
        let news = run.new_replies.iter().filter(|r| r["kind"] != "bekräftelse").count();
        let msg = if !run.error.is_empty() { run.error.clone() }
            else if news > 0 { format!("{} ansökningar kontrollerade, {news} nya svar", run.checked) }
            else { format!("{} ansökningar kontrollerade, inga nya svar", run.checked) };
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(w) = weak.upgrade() { w.set_mail_busy(false); w.set_search_status(msg.into()); w.invoke_refresh(); }
        });
    });
}

/// Opens a link or a mailto: address with the system's own mechanism (the default browser or mail program on Linux,
/// macOS and Windows). Only http(s) and mailto are ever opened.
fn open_external(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) { return; }
    let _ = open::that_detached(url);
}

/// Longest `mailto:` link that every system opens intact (Windows cuts links at about 2000 characters).
const MAX_MAILTO: usize = 1800;

/// Opens the user's mail program with a draft. If the text is too long for a link it is put on the clipboard instead, and
/// the returned message says so. Nothing is ever sent by the app.
pub fn open_mail_draft(to: &str, subject: &str, body: &str) -> String {
    let full = jobbsok_core::mail::mailto_uri(to, subject, body);
    if full.len() <= MAX_MAILTO {
        open_external(&full);
        return "Öppnade ditt mejlprogram. Inget har skickats.".into();
    }
    let copied = copy_to_clipboard(body);
    open_external(&jobbsok_core::mail::mailto_uri(to, subject, ""));
    if copied { "Texten är för lång för en mejllänk. Den är kopierad: klistra in den i mejlet. Inget har skickats.".into() }
    else { "Texten är för lång för en mejllänk och kunde inte kopieras. Använd Kopiera och klistra in den i mejlet.".into() }
}

/// A file name that every system accepts (Windows rejects \ / : * ? " < > | and control characters).
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim().to_string();
    trimmed.chars().take(120).collect()
}

fn open_url(url: &str) { open_external(url); }

/// Shows today's reminders (follow-ups, deadlines) in the status line at start.
fn show_reminders(win: &MainWindow, store: &Store) {
    let lines = jobbsok_core::background::reminder_lines(store, &config::load());
    if !lines.is_empty() { win.set_search_status(lines.join("\n").into()); }
}

/// A desktop notification (Linux, macOS and Windows). Failing to show one never fails the run.
fn notify(title: &str, body: &str) {
    let _ = notify_rust::Notification::new().appname("Jobbsök").summary(title).body(body).show();
}

/// `jobbsok --search`: the daily run without a window, started by the system's scheduler.
fn run_background() -> ! {
    let report = jobbsok_core::background::run();
    println!("{}", report.search);
    notify("Jobbsök", &report.search);
    if !report.reminders.is_empty() {
        println!("{}", report.reminders.join("\n"));
        notify("Jobbsök – påminnelser", &report.reminders.join("\n"));
    }
    std::process::exit(report.exit_code);
}

/// Searches at start when the last search is older than `auto_refresh_hours` (0 = never).
fn maybe_auto_refresh(win: &MainWindow, store: &Arc<Store>, cancel: &Arc<AtomicBool>) {
    let hours = config::load().auto_refresh_hours;
    if hours <= 0 || std::env::var_os("JOBSOK_NO_AUTO").is_some() { return; }
    let stale = match store.latest_finished_run_time().and_then(|t| chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S").ok()) {
        Some(t) => (chrono::Local::now().naive_local() - t).num_hours() >= hours,
        None => true,
    };
    if stale { start_search(win, store.clone(), cancel.clone()); }
}

fn main() -> Result<(), slint::PlatformError> {
    if std::env::args().any(|a| a == "--search") { run_background(); }
    // Lets the desktop match the window to its .desktop file (icon, grouping) on Wayland and X11.
    let _ = slint::set_xdg_app_id("io.github.magnusolsson80.Jobbsok");
    // A restore staged in Settings is applied before the database is opened.
    if jobbsok_core::backup::apply_pending_restore(&config::load()) { eprintln!("Återställning från säkerhetskopia genomförd."); }
    let store = Arc::new(Store::open(&paths::db_path()).expect("could not open the database"));
    let win = MainWindow::new()?;
    if let Ok(t) = std::env::var("JOBSOK_THEME") { win.invoke_apply_theme(t.into()); }
    reload(&win, &store);
    show_reminders(&win, &store);

    win.on_refresh({ let w = win.as_weak(); let s = store.clone(); move || { if let Some(w) = w.upgrade() { reload(&w, &s); } } });
    win.on_select({ let w = win.as_weak(); let s = store.clone(); move |id: SharedString| {
        if let Some(w) = w.upgrade() { w.set_selected(id); reload(&w, &s); }
    } });
    win.on_set_stage({ let w = win.as_weak(); let s = store.clone(); move |id: SharedString, stage: SharedString| {
        let _ = s.set_user_state(&id, &stage);
        if let Some(w) = w.upgrade() {
            // An ad that left the current list is no longer selected.
            w.set_selected(SharedString::new());
            reload(&w, &s);
        }
    } });
    let cancel = Arc::new(AtomicBool::new(false));
    win.on_start_search({ let w = win.as_weak(); let s = store.clone(); let c = cancel.clone(); move || {
        if let Some(w) = w.upgrade() { start_search(&w, s.clone(), c.clone()); }
    } });
    win.on_cancel_search({ let c = cancel.clone(); move || c.store(true, Ordering::Relaxed) });
    win.on_assess_one({ let w = win.as_weak(); let s = store.clone(); let c = cancel.clone(); move |id| {
        if let Some(w) = w.upgrade() { start_assess(&w, s.clone(), vec![id.to_string()], c.clone()); }
    } });
    win.on_assess_top({ let w = win.as_weak(); let s = store.clone(); let c = cancel.clone(); move || {
        if let Some(w) = w.upgrade() {
            let n = config::load().ai_top_n.max(1) as usize;
            let ids: Vec<String> = s.list_jobs("hitta", "", "").unwrap_or_default().into_iter().filter(|j| j.ai.is_none()).take(n).map(|j| j.id).collect();
            start_assess(&w, s.clone(), ids, c.clone());
        }
    } });
    win.on_doc_changed({ let w = win.as_weak(); let s = store.clone(); move || { if let Some(w) = w.upgrade() { reload(&w, &s); } } });
    win.on_generate_doc({ let w = win.as_weak(); let s = store.clone(); move |id, kind| {
        if let Some(w) = w.upgrade() { start_doc(&w, s.clone(), id.to_string(), &kind); }
    } });
    win.on_copy_text({ let w = win.as_weak(); move |t| {
        let ok = copy_to_clipboard(&t);
        if let Some(w) = w.upgrade() { w.set_search_status(if ok { "Kopierat" } else { "Kunde inte kopiera" }.into()); }
    } });
    win.on_save_docx({ let w = win.as_weak(); let s = store.clone(); move |id, kind| { if let Some(w) = w.upgrade() { save_docx(&w, &s, &id, &kind); } } });
    win.on_mail_doc({ let w = win.as_weak(); let s = store.clone(); move |id, text| {
        let to = s.get_job(&id).ok().flatten().and_then(|j| j.apply).and_then(|a| a["email"].as_str().map(String::from)).unwrap_or_default();
        let to = if to.contains('@') && !to.contains(['\n', '\r', ' ', '?', '&']) { to } else { String::new() };
        let (subject, body) = jobbsok_core::compose::split_subject(&text);
        let message = open_mail_draft(&to, &subject, &body);
        if let Some(w) = w.upgrade() { w.set_search_status(message.into()); }
    } });
    win.on_save_doc_edit({ let s = store.clone(); move |id, kind, t| {
        match kind.as_str() {
            "letter" => { let _ = s.set_letter(&id, &t); }
            "followup" => { let _ = s.set_json(&format!("followup:{id}"), &serde_json::json!(t.to_string())); }
            "apply" => {
                let (subject, body) = jobbsok_core::compose::split_subject(&t);
                let lang = s.get_job(&id).ok().flatten().and_then(|j| j.apply_mail).and_then(|m| m["_lang"].as_str().map(String::from)).unwrap_or_else(|| "sv".into());
                let _ = s.save_apply_mail(&id, &serde_json::json!({"subject": subject, "body": body, "_lang": lang}));
            }
            _ => {}
        }
    } });
    win.on_open_about(|| about_ui::open());
    win.on_open_overview({ let w = win.as_weak(); let s = store.clone(); move || { overview_ui::open(w.clone(), s.clone()); } });
    win.on_open_journal({ let w = win.as_weak(); let s = store.clone(); move || { journal_ui::open(w.clone(), s.clone()); } });
    win.on_save_applied({ let w = win.as_weak(); let s = store.clone(); move |id, date, via| {
        let date = date.trim().to_string();
        if !date.is_empty() && !regex::Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap().is_match(&date) {
            if let Some(w) = w.upgrade() { w.set_search_status("Datum skrivs ÅÅÅÅ-MM-DD.".into()); }
            return;
        }
        let first = s.stage_events().into_iter().find(|e| e.job_id == id.as_str() && jobbsok_core::stats::APPLIED.contains(&e.stage.as_str())).map(|e| e.at.chars().take(10).collect::<String>()).unwrap_or_default();
        let channel = jobbsok_core::akassa::CHANNELS.get(via.max(0) as usize).copied().unwrap_or("Annat");
        let _ = s.set_applied(&id, if date == first { "" } else { &date }, channel);
        if let Some(w) = w.upgrade() { w.set_search_status(if config::load().akassa_mode { "Sparat. Ligger i sökjournalen." } else { "Sparat." }.into()); }
    } });
    win.on_open_add_ad({ let w = win.as_weak(); let s = store.clone(); move || { add_ui::open(w.clone(), s.clone()); } });
    win.on_open_settings({ let w = win.as_weak(); let s = store.clone(); move || { settings_ui::open(w.clone(), s.clone()); } });
    win.on_check_mail({ let w = win.as_weak(); let s = store.clone(); move |id| { if let Some(w) = w.upgrade() { start_mail(&w, s.clone(), Some(vec![id.to_string()])); } } });
    win.on_check_all_mail({ let w = win.as_weak(); let s = store.clone(); move || { if let Some(w) = w.upgrade() { start_mail(&w, s.clone(), None); } } });
    win.on_open_gmail(|tid| {
        // The thread id was validated (hex, 12-20 characters) when the result was saved, but check again before building a link.
        if tid.len() >= 12 && tid.len() <= 20 && tid.chars().all(|c| c.is_ascii_hexdigit()) { open_url(&format!("https://mail.google.com/mail/u/0/#all/{tid}")); }
    });
    win.on_dismiss_mail({ let w = win.as_weak(); let s = store.clone(); move |id| { let _ = s.dismiss_mail(&id); if let Some(w) = w.upgrade() { reload(&w, &s); } } });
    win.on_open_reply({ let s = store.clone(); move |id| { reply_ui::open(id.to_string(), s.clone()); } });
    maybe_auto_refresh(&win, &store, &cancel);
    // A weekly backup, made in the background a little after start.
    if std::env::var_os("JOBSOK_NO_AUTO").is_none() {
        let weak = win.as_weak();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            if let Ok(Some(_)) = jobbsok_core::backup::maybe_auto_backup(&config::load()) {
                let _ = slint::invoke_from_event_loop(move || { if let Some(w) = weak.upgrade() { if w.get_search_status().is_empty() { w.set_search_status("Säkerhetskopia sparad".into()); } } });
            }
        });
    }
    win.on_open_url(|u| open_url(&u));
    win.on_save_notes({ let s = store.clone(); move |id, t| { let _ = s.set_notes(&id, &t); } });

    if std::env::var_os("JOBSOK_OPEN_ABOUT").is_some() { about_ui::open(); }
    if std::env::var_os("JOBSOK_OPEN_OVERVIEW").is_some() { overview_ui::open(win.as_weak(), store.clone()); }
    if std::env::var_os("JOBSOK_OPEN_JOURNAL").is_some() { journal_ui::open(win.as_weak(), store.clone()); }
    if std::env::var_os("JOBSOK_OPEN_ADD").is_some() { add_ui::open(win.as_weak(), store.clone()); }
    if std::env::var_os("JOBSOK_OPEN_SETTINGS").is_some() { settings_ui::open(win.as_weak(), store.clone()); }
    // Developer aid: JOBSOK_SNAPSHOT=file.ppm saves the first frame and exits.
    if let Some(path) = std::env::var_os("JOBSOK_SNAPSHOT") {
        if let Ok(sel) = std::env::var("JOBSOK_SELECT") { win.invoke_select(sel.into()); }
        let w = win.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(800), move || {
            if let Some(w) = w.upgrade() {
                if let Ok(buf) = w.window().take_snapshot() {
                    let mut out = format!("P6\n{} {}\n255\n", buf.width(), buf.height()).into_bytes();
                    for p in buf.as_slice() { out.extend([p.r, p.g, p.b]); }
                    let _ = std::fs::write(&path, out);
                }
                let _ = slint::quit_event_loop();
            }
        });
    }
    win.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_valid_on_every_system() {
        assert_eq!(safe_file_name("CV – Test – A/B: C*D?.docx"), "CV – Test – A-B- C-D-.docx");
        assert_eq!(safe_file_name("  rapport...  "), "rapport");
        assert_eq!(safe_file_name("a\u{0}b\"c<d>e|f\\g"), "a-b-c-d-e-f-g");
        assert_eq!(safe_file_name(&"x".repeat(300)).chars().count(), 120);
    }
}
