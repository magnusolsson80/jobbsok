//! The search journal (for people who receive unemployment insurance): one month at a time, with the goal, the report deadline,
//! other activities and exports. The app never sends anything to Arbetsförmedlingen or the a-kassa.
use chrono::Local;
use jobbsok_core::akassa::{self, Summary};
use jobbsok_core::{config, Store};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::{ActivityWindow, JournalRow, JournalWindow, MainWindow};

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> { ModelRc::from(Rc::new(VecModel::from(v))) }

fn report_hint(month: &str, st: &akassa::ReportStatus) -> String {
    let today = Local::now().date_naive();
    if month == akassa::month_key(today) {
        let next = akassa::shift_month(month, 1);
        return format!("Lämnas mellan den 1:a och {}:e {}.", akassa::REPORT_DAY, akassa::month_label(&next).split(' ').next().unwrap_or(""));
    }
    if month != st.month { return "Markera när du lämnat rapporten för den här månaden.".into(); }
    match st.state {
        akassa::ReportState::Done => "Klart.".into(),
        akassa::ReportState::Open => if st.days_left > 0 { format!("Ska vara inne senast den {}:e ({} dagar kvar).", akassa::REPORT_DAY, st.days_left) } else { "Ska vara inne i dag.".into() },
        akassa::ReportState::Overdue => format!("Skulle varit inne den {}:e. Rapportera direkt.", akassa::REPORT_DAY),
        akassa::ReportState::Na => "Inget att rapportera för den här månaden.".into(),
    }
}

fn fill(w: &JournalWindow, store: &Store, month: &str) -> Summary {
    let cfg = config::load();
    let today = Local::now().date_naive();
    let s = akassa::summary(store, month, &cfg);
    w.set_month_label({ let l = akassa::month_label(month); let mut c = l.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }.into());
    w.set_can_next(month < akassa::month_key(today).as_str());
    w.set_goal_line(format!("{} av {} sökta jobb", s.total, s.minimum).into());
    w.set_progress((s.total as f32 / s.minimum.max(1) as f32).min(1.0));
    let pace = akassa::pace_text(&s, today);
    w.set_pace(if !pace.is_empty() { pace } else if !s.met { format!("Lägsta antal enligt din plan var {}.", s.minimum) } else { String::new() }.into());
    let prev = akassa::shift_month(&akassa::month_key(today), -1);
    let has = !akassa::applications(store, &prev).is_empty() || !akassa::activities_in(store, &prev).is_empty();
    let st = akassa::report_status(today, &akassa::reported_months(store), has, &cfg.akassa_registered_since);
    w.set_report_title(format!("Aktivitetsrapporten för {} är inskickad", akassa::month_label(month)).into());
    w.set_report_hint(report_hint(month, &st).into());
    w.set_reported(akassa::reported_months(store).iter().any(|m| m == month));
    w.set_apps(model(s.applications.iter().map(|a| JournalRow {
        title: format!("{}: {}", if a.employer.is_empty() { "Okänd arbetsgivare" } else { &a.employer }, a.title).into(),
        sub: [a.date.clone(), a.via.clone(), if a.reference.is_empty() { String::new() } else { format!("referens {}", a.reference) }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ").into(),
        job_id: a.job_id.as_str().into(), counts: false, id: 0 }).collect()));
    let acts = akassa::activities_in(store, month);
    w.set_acts(model(acts.iter().map(|a| JournalRow {
        title: format!("{}: {}", akassa::kind_name(&a.kind), a.what).trim_matches([':', ' ']).to_string().into(),
        sub: [a.date.clone(), a.who.clone(), a.how.clone(), a.note.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ").into(),
        job_id: "".into(), counts: a.counts, id: a.id as i32 }).collect()));
    s
}

fn save_dialog(title: &str, name: &str, filter: &str, ext: &str) -> Option<std::path::PathBuf> {
    let mut p = rfd::FileDialog::new().set_title(title).set_file_name(name).add_filter(filter, &[ext]).save_file()?;
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) { p.set_extension(ext); }
    Some(p)
}

pub fn open(main: Weak<MainWindow>, store: Arc<Store>) {
    let Ok(w) = JournalWindow::new() else { return };
    if let Ok(t) = std::env::var("JOBSOK_THEME") { w.invoke_apply_theme(t.into()); }
    let month = Rc::new(RefCell::new(akassa::month_key(Local::now().date_naive())));
    fill(&w, &store, &month.borrow());
    let say = |w: &JournalWindow, m: &str| w.set_message(m.into());

    w.on_close_window({ let w = w.as_weak(); move || { if let Some(w) = w.upgrade() { let _ = w.hide(); } } });
    w.on_prev({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move || {
        let n = akassa::shift_month(&m.borrow(), -1); *m.borrow_mut() = n;
        if let Some(w) = w.upgrade() { fill(&w, &s, &m.borrow()); }
    } });
    w.on_next({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move || {
        let n = akassa::shift_month(&m.borrow(), 1); *m.borrow_mut() = n;
        if let Some(w) = w.upgrade() { fill(&w, &s, &m.borrow()); }
    } });
    w.on_toggle_reported({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move |v| {
        akassa::set_reported(&s, &m.borrow(), v);
        if let Some(w) = w.upgrade() { fill(&w, &s, &m.borrow()); w.set_message(if v { "Markerad som inskickad" } else { "Markeringen är borttagen" }.into()); }
    } });
    w.on_open_job({ let main = main.clone(); move |id| {
        if let Some(m) = main.upgrade() { m.set_view("lista".into()); m.set_filter("".into()); m.set_selected(id); m.invoke_refresh(); }
    } });
    w.on_delete_activity({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move |id| {
        let _ = s.delete_activity(id as i64);
        if let Some(w) = w.upgrade() { fill(&w, &s, &m.borrow()); }
    } });
    w.on_add_activity({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move || { open_activity(w.clone(), s.clone(), m.clone()); } });
    w.on_copy_text({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move || {
        let text = akassa::journal_text(&akassa::summary(&s, &m.borrow(), &config::load()));
        let ok = arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok();
        if let Some(w) = w.upgrade() { say(&w, if ok { "Texten är kopierad. Klistra in den i aktivitetsrapporten." } else { "Kunde inte kopiera" }); }
    } });
    w.on_export_csv({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move || {
        let Some(path) = save_dialog("Exportera sökjournal", &format!("Sökjournal {}.csv", m.borrow()), "CSV (.csv)", "csv") else { return };
        let csv = akassa::journal_csv(&akassa::summary(&s, &m.borrow(), &config::load()));
        let r = std::fs::write(&path, format!("\u{feff}{csv}"));
        if let Some(w) = w.upgrade() { say(&w, &match r { Ok(()) => "Journalen är sparad som CSV".to_string(), Err(e) => format!("Kunde inte spara filen: {e}") }); }
    } });
    w.on_export_docx({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move || {
        let Some(path) = save_dialog("Exportera sökjournal", &format!("Sökjournal {}.docx", m.borrow()), "Word (.docx)", "docx") else { return };
        let cfg = config::load();
        let sender = [cfg.sender_name.clone(), cfg.sender_address.clone(), cfg.sender_phone.clone(), cfg.sender_email.clone()];
        let r = akassa::journal_docx(&path, &akassa::summary(&s, &m.borrow(), &cfg), &sender);
        if let Some(w) = w.upgrade() { say(&w, &match r { Ok(()) => "Journalen är sparad som Word-dokument".to_string(), Err(e) => format!("Kunde inte spara filen: {e}") }); }
    } });
    w.on_export_zip({ let (w, s, m) = (w.as_weak(), store.clone(), month.clone()); move || {
        let Some(path) = save_dialog("Samla underlag", &format!("Underlag {}.zip", m.borrow()), "Zip (.zip)", "zip") else { return };
        let cfg = config::load();
        let r = akassa::evidence_zip(&s, &akassa::summary(&s, &m.borrow(), &cfg), &cfg.sender_name, &path);
        if let Some(w) = w.upgrade() { say(&w, &match r { Ok(n) => format!("Underlag för {n} ansökningar är sparat. Spara filen minst tre månader."), Err(e) => format!("Kunde inte spara filen: {e}") }); }
    } });

    if let Some(path) = std::env::var_os("JOBSOK_JOURNAL_SNAPSHOT") {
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
    CURRENT.with(|c| *c.borrow_mut() = Some(w));
}

fn open_activity(journal: Weak<JournalWindow>, store: Arc<Store>, month: Rc<RefCell<String>>) {
    let Ok(w) = ActivityWindow::new() else { return };
    let today = Local::now().date_naive();
    let m = month.borrow().clone();
    let default_date = if akassa::month_key(today) == m { today.format("%Y-%m-%d").to_string() } else { format!("{m}-{:02}", akassa::days_in_month(&m)) };
    w.set_kinds(model(akassa::ACTIVITY_KINDS.iter().map(|k| SharedString::from(k.1)).collect()));
    w.set_channels(model(akassa::CHANNELS.iter().map(|c| SharedString::from(*c)).collect()));
    w.set_date(default_date.into());
    w.on_cancel({ let w = w.as_weak(); move || { if let Some(w) = w.upgrade() { let _ = w.hide(); } } });
    w.on_save({ let w = w.as_weak(); move || {
        let Some(win) = w.upgrade() else { return };
        let when = win.get_date().trim().to_string();
        if !regex::Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap().is_match(&when) { win.set_error("Datum skrivs ÅÅÅÅ-MM-DD, till exempel 2026-12-14.".into()); return; }
        let (who, what) = (win.get_who().trim().to_string(), win.get_what().trim().to_string());
        if who.is_empty() && what.is_empty() { win.set_error("Fyll i arbetsgivare eller vad du gjorde.".into()); return; }
        let (key, _name, counts) = akassa::ACTIVITY_KINDS[(win.get_kind_index().max(0) as usize).min(akassa::ACTIVITY_KINDS.len() - 1)];
        let how = akassa::CHANNELS[(win.get_channel_index().max(0) as usize).min(akassa::CHANNELS.len() - 1)];
        let _ = store.add_activity(&when, key, counts, &who, &what, how, win.get_note().trim());
        if let Some(j) = journal.upgrade() { fill(&j, &store, &month.borrow()); }
        let _ = win.hide();
    } });
    let _ = w.show();
    ACTIVITY.with(|c| *c.borrow_mut() = Some(w));
}

thread_local! {
    static CURRENT: RefCell<Option<JournalWindow>> = const { RefCell::new(None) };
    static ACTIVITY: RefCell<Option<ActivityWindow>> = const { RefCell::new(None) };
}
