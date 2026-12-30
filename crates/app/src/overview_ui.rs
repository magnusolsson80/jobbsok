//! The overview window: what needs doing now, how the search is going and where everything stands.
use jobbsok_core::{config, overview, stats, Store};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use std::rc::Rc;
use std::sync::Arc;

use crate::{Bar, MainWindow, OverviewWindow, TodoRow};

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> { ModelRc::from(Rc::new(VecModel::from(v))) }

fn fill(w: &OverviewWindow, store: &Store) {
    let cfg = config::load();
    let o = overview::build(store, &cfg, None);
    w.set_akassa_todo(model(o.akassa.iter().map(|t| TodoRow {
        chip: if t.kind == "report" { "Rapport" } else { "Mål" }.into(), title: "".into(), text: t.text.as_str().into(), job_id: "".into(), soon: true }).collect()));
    w.set_todo(model(o.todo.iter().map(|t| TodoRow {
        chip: match t.kind { "mail" => "Svar", "deadline" => "Stänger snart", _ => "Följ upp" }.into(), title: t.title.as_str().into(),
        text: if t.employer.is_empty() { t.text.clone() } else { format!("{} · {}", t.employer, t.text) }.into(), job_id: t.job_id.as_str().into(), soon: t.kind != "mail" }).collect()));
    let s = &o.stats;
    w.set_has_stats(s.applied > 0);
    w.set_n_applied(s.applied.to_string().into());
    w.set_n_responded(s.responded.to_string().into());
    w.set_n_interviews(s.interviews.to_string().into());
    w.set_n_offers(s.offers.to_string().into());
    w.set_stat_lines(model(vec![
        SharedString::from(format!("Senaste 7 dagarna: {} · Senaste 30 dagarna: {}", s.last7, s.last30)),
        format!("Svarsfrekvens: {} · Tid till första svar (median): {}", stats::percent(s.response_rate), stats::days_text(s.median_days)).into(),
        format!("Väntar på svar: {} · Avslag: {}", s.waiting, s.rejected).into(),
    ]));
    let funnel = vec![("Ansökt", s.applied), ("Svar", s.responded), ("Intervju", s.interviews), ("Erbjudande", s.offers)];
    w.set_funnel_max(funnel.iter().map(|f| f.1).max().unwrap_or(1).max(1) as i32);
    w.set_funnel(model(funnel.into_iter().map(|(l, v)| Bar { label: l.into(), value: v as i32 }).collect()));
    w.set_weeks_max(s.weeks.iter().map(|x| x.count).max().unwrap_or(1).max(1) as i32);
    w.set_weeks(model(s.weeks.iter().map(|x| Bar { label: format!("v. {}", x.week).into(), value: x.count as i32 }).collect()));
    w.set_pipeline(model(o.pipeline.iter().map(|(st, n)| Bar { label: overview::stage_label(st).into(), value: *n as i32 }).collect()));
    w.set_search_lines(model(o.search_lines.iter().map(|l| SharedString::from(l.as_str())).collect()));
}

pub fn open(main: Weak<MainWindow>, store: Arc<Store>) {
    let Ok(w) = OverviewWindow::new() else { return };
    if let Ok(t) = std::env::var("JOBSOK_THEME") { w.invoke_apply_theme(t.into()); }
    fill(&w, &store);
    w.on_close_window({ let w = w.as_weak(); move || { if let Some(w) = w.upgrade() { let _ = w.hide(); } } });
    w.on_open_job({ let main = main.clone(); move |id| {
        if let Some(m) = main.upgrade() { m.set_view("lista".into()); m.set_filter("".into()); m.set_selected(id); m.invoke_refresh(); }
    } });
    w.on_open_journal({ let main = main.clone(); let store = store.clone(); move || { crate::journal_ui::open(main.clone(), store.clone()); } });
    if let Some(path) = std::env::var_os("JOBSOK_OVERVIEW_SNAPSHOT") {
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

thread_local! { static CURRENT: std::cell::RefCell<Option<OverviewWindow>> = const { std::cell::RefCell::new(None) }; }
