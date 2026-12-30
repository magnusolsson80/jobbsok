# Jobbsök (Rust + Slint)

Native rewrite of the Python/GTK app. No web view. One binary for Linux, macOS and Windows.
It reads the same `jobs.db`, `config.json`, `rules.json`, `profile.csv` and `cv.txt` as the Python app.

    cargo test --workspace
    cargo run -p jobbsok            # JOBSOK_DATA_DIR / JOBSOK_CONFIG_DIR override the folders

## Status of the port
Done: store (schema, lists, filters, counts, stages incl. "Inte intresserad"/Dolda, undo, notes, rescue),
typed config, Slint window (Nya jobb, Min lista, filters, search, detail view, stage buttons, notes).
Not yet ported: Jobtech search and rules/matching, `claude -p` layer (assessment, letters, tailored CV,
interview prep, Gmail reply detection and reply drafts), settings dialogs, Sökjournal/Översikt,
.docx export, backup, reminders, scheduler, packaging (CI template in `ci/build.yml`).
Constraints carried over: the app never sends anything; Gmail is read-only; no API key, only `claude -p`.
