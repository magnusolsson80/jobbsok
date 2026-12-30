//! The reply-draft window. It reads the employer's mail through Claude (read-only) and shows a proposal to edit.
//! Nothing is ever sent: the user copies the text or opens it in their own mail program.
use jobbsok_core::{config, mail, runner, Store};
use slint::ComponentHandle;
use std::sync::Arc;

use crate::ReplyWindow;

fn questions_text(r: &mail::Reply) -> String {
    if r.questions.is_empty() { return String::new(); }
    let set = r.questions.iter().filter(|q| q.answered).count();
    let other = r.questions.iter().filter(|q| q.topic == "other").count();
    let missing = r.missing.len();
    let mut parts = vec![format!("{} frågor i mejlet", r.questions.len())];
    if set > 0 { parts.push(format!("{set} med dina svar från inställningarna")); }
    if other > 0 { parts.push(format!("{other} besvarade ur CV och annons")); }
    if missing > 0 { parts.push(format!("{missing} saknar svar i inställningarna")); }
    let list: Vec<String> = r.questions.iter().map(|q| format!("• {}", q.question)).collect();
    format!("{}\n{}", parts.join(" · "), list.join("\n"))
}

fn hint_text(r: &mail::Reply) -> String {
    let n = r.body.matches("[fyll i").count();
    if n == 0 { String::new() } else { format!("{n} ställe(n) i texten är markerade [fyll i …] och måste du fylla i själv innan du använder svaret.") }
}

fn generate(w: &ReplyWindow, id: String, store: Arc<Store>) {
    w.set_busy(true);
    w.set_error("".into());
    w.set_message("".into());
    let weak = w.as_weak();
    std::thread::spawn(move || {
        let result = runner::draft_reply_for(&store, &config::load(), &id);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(w) = weak.upgrade() else { return };
            w.set_busy(false);
            match result {
                Ok(r) => {
                    w.set_info("Utkast: ändra fritt. Appen skickar inget; du kopierar texten eller öppnar den som mejl.".into());
                    w.set_questions(questions_text(&r).into());
                    w.set_hint(hint_text(&r).into());
                    w.set_to(r.to.as_str().into());
                    w.set_subject(r.subject.as_str().into());
                    w.set_body(r.body.as_str().into());
                }
                Err(e) => w.set_error(e.0.into()),
            }
        });
    });
}

pub fn open(id: String, store: Arc<Store>) {
    let Ok(w) = ReplyWindow::new() else { return };
    w.on_regenerate({ let w = w.as_weak(); let (id, store) = (id.clone(), store.clone()); move || { if let Some(w) = w.upgrade() { generate(&w, id.clone(), store.clone()); } } });
    w.on_close_window({ let w = w.as_weak(); move || { if let Some(w) = w.upgrade() { let _ = w.hide(); } } });
    w.on_copy_body({ let w = w.as_weak(); move |t| {
        let ok = arboard::Clipboard::new().and_then(|mut c| c.set_text(t.to_string())).is_ok();
        if let Some(w) = w.upgrade() { w.set_message(if ok { "Kopierat" } else { "Kunde inte kopiera" }.into()); }
    } });
    w.on_open_mail({ let w = w.as_weak(); move |to, subject, body| {
        let valid = !to.contains(['\n', '\r', '?', '&', ' ']) && to.contains('@');
        if !valid { return; }
        let message = crate::open_mail_draft(&to, &subject, &body);
        if let Some(w) = w.upgrade() { w.set_message(message.into()); }
    } });
    generate(&w, id, store);
    let _ = w.show();
    CURRENT.with(|c| *c.borrow_mut() = Some(w));
}

thread_local! { static CURRENT: std::cell::RefCell<Option<ReplyWindow>> = const { std::cell::RefCell::new(None) }; }
