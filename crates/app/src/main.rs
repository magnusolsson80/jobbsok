use jobbsok_core::{config, jobtech, paths, prep, rules::Rules, runner, tailor, JobRow, Store};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

slint::include_modules!();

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

fn detail(j: &JobRow) -> JobDetail {
    let ai_summary = j.ai.as_ref().map(|a| {
        let g = |k: &str| a[k].as_str().unwrap_or("").to_string();
        format!("{} · {} · {} · spärr: {} · {}/100", g("category"), g("match"), g("source_quality"), g("blocker"), j.score)
    }).unwrap_or_default();
    JobDetail {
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
                _ => (j.letter.clone(), String::new()),
            };
            win.set_doc_text(text.into());
            win.set_doc_warnings(warnings.into());
            win.set_detail(detail(&j));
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
    let doc = match kind { "prep" => runner::Doc::Prep, "cv" => runner::Doc::Cv, _ => runner::Doc::Letter };
    let label = match doc { runner::Doc::Prep => "Intervjuförberedelse", runner::Doc::Cv => "Anpassat CV", runner::Doc::Letter => "Brev" };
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

fn copy_to_clipboard(text: &str) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).is_ok()
}

fn open_url(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) { return; }
    #[cfg(target_os = "linux")] let cmd = "xdg-open";
    #[cfg(target_os = "macos")] let cmd = "open";
    #[cfg(target_os = "windows")] let cmd = "explorer";
    let _ = std::process::Command::new(cmd).arg(url).spawn();
}

fn main() -> Result<(), slint::PlatformError> {
    let store = Arc::new(Store::open(&paths::db_path()).expect("could not open the database"));
    let win = MainWindow::new()?;
    reload(&win, &store);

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
    win.on_save_letter({ let s = store.clone(); move |id, t| { let _ = s.set_letter(&id, &t); } });
    win.on_open_settings({ let w = win.as_weak(); let s = store.clone(); move || { settings_ui::open(w.clone(), s.clone()); } });
    win.on_open_url(|u| open_url(&u));
    win.on_save_notes({ let s = store.clone(); move |id, t| { let _ = s.set_notes(&id, &t); } });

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
