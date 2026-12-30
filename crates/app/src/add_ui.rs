//! "Lägg till annons": an ad the user found themselves, from a link or pasted text.
use jobbsok_core::{config, manual, rules::Rules, Store};
use slint::{ComponentHandle, Weak};
use std::sync::Arc;

use crate::{AddAdWindow, MainWindow};

fn say(w: &AddAdWindow, msg: &str, error: bool) { w.set_status(msg.into()); w.set_status_error(error); }

pub fn open(main: Weak<MainWindow>, store: Arc<Store>) {
    let Ok(w) = AddAdWindow::new() else { return };
    w.on_cancel({ let w = w.as_weak(); move || { if let Some(w) = w.upgrade() { let _ = w.hide(); } } });

    w.on_fetch({ let w = w.as_weak(); move |link| {
        let Some(win) = w.upgrade() else { return };
        let link = link.trim().to_string();
        if link.is_empty() { say(&win, "Skriv eller klistra in en länk först.", true); return; }
        say(&win, "Hämtar sidan …", false);
        win.set_busy(true);
        let weak = w.clone();
        std::thread::spawn(move || {
            let result = manual::fetch_page_text(&link);
            let _ = slint::invoke_from_event_loop(move || {
                let Some(win) = weak.upgrade() else { return };
                win.set_busy(false);
                match result {
                    Ok(text) => { win.set_ad_text(text.into()); say(&win, "Texten är hämtad. Kontrollera den och tryck Lägg till.", false); }
                    Err(e) => say(&win, &e.0, true),
                }
            });
        });
    } });

    w.on_add({ let w = w.as_weak(); let main = main.clone(); let store = store.clone(); move |link, text, title, employer, city, deadline| {
        let Some(win) = w.upgrade() else { return };
        let (link, text, title, employer, city, deadline) = (link.trim().to_string(), text.trim().to_string(), title.trim().to_string(), employer.trim().to_string(), city.trim().to_string(), deadline.trim().to_string());
        if !deadline.is_empty() && !regex::Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap().is_match(&deadline) {
            say(&win, "Sista ansökningsdag ska skrivas ÅÅÅÅ-MM-DD, till exempel 2027-01-31.", true);
            return;
        }
        win.set_busy(true);
        say(&win, if title.is_empty() || employer.is_empty() { "Claude läser ut titel och arbetsgivare …" } else { "Lägger till …" }, false);
        let (weak, main, store) = (w.clone(), main.clone(), store.clone());
        std::thread::spawn(move || {
            let cfg = config::load();
            let rules = Rules::load(cfg.search_breadth == "bred");
            let (mut t, mut e, mut c, mut d) = (title, employer, city, deadline);
            let result: Result<String, String> = (|| {
                if t.is_empty() || e.is_empty() {
                    let info = manual::extract_ad(&cfg.model_spec(), &text, &cfg.claude_path).map_err(|e| format!("{} Fyll i titel och arbetsgivare själv om du vill hoppa över Claude.", e.0))?;
                    if t.is_empty() { t = info.title; }
                    if e.is_empty() { e = info.employer; }
                    if c.is_empty() { c = info.city; }
                    if d.is_empty() { d = info.deadline; }
                }
                let job = manual::make_manual_job(&t, &e, &c, &link, &text, &d, &cfg, &rules);
                store.add_manual(&job).map_err(|e| format!("Kunde inte spara: {e}"))
            })();
            let _ = slint::invoke_from_event_loop(move || {
                let Some(win) = weak.upgrade() else { return };
                win.set_busy(false);
                match result {
                    Ok(id) => {
                        let _ = win.hide();
                        if let Some(m) = main.upgrade() {
                            m.set_view("hitta".into());
                            m.set_filter("".into());
                            m.set_selected(id.into());
                            m.invoke_refresh();
                            m.set_search_status("Annonsen är tillagd".into());
                        }
                    }
                    Err(e) => say(&win, &e, true),
                }
            });
        });
    } });

    // Developer aid: JOBSOK_ADD_SNAPSHOT=file.ppm saves a picture of this window and quits.
    if let Some(path) = std::env::var_os("JOBSOK_ADD_SNAPSHOT") {
        w.set_link("https://career.teamtailor.com/jobs/8909399".into());
        w.set_ad_text("Customer Support Agent – vi söker dig som vill hjälpa våra kunder. Du arbetar nära teamet och svarar på frågor via chatt och e-post. Erfarenhet av kundtjänst är meriterande. Ansök senast i januari.".into());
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

thread_local! { static CURRENT: std::cell::RefCell<Option<AddAdWindow>> = const { std::cell::RefCell::new(None) }; }
