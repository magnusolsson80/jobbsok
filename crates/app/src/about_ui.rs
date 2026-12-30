//! The About window: version, licence and the attribution that Slint's licence asks for (the AboutSlint box).
use slint::ComponentHandle;

use crate::AboutWindow;

pub fn open() {
    let Ok(w) = AboutWindow::new() else { return };
    if let Ok(t) = std::env::var("JOBSOK_THEME") { w.invoke_apply_theme(t.into()); }
    w.set_version(env!("CARGO_PKG_VERSION").into());
    w.on_close_window({ let w = w.as_weak(); move || { if let Some(w) = w.upgrade() { let _ = w.hide(); } } });
    if let Some(path) = std::env::var_os("JOBSOK_ABOUT_SNAPSHOT") {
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

thread_local! { static CURRENT: std::cell::RefCell<Option<AboutWindow>> = const { std::cell::RefCell::new(None) }; }
