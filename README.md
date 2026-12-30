# Jobbsök (Rust + Slint)

Native rewrite of the Python/GTK app. No web view. One binary for Linux, macOS and Windows.
It reads the same `jobs.db`, `config.json`, `rules.json`, `profile.csv` and `cv.txt` as the Python app.

    cargo test --workspace
    cargo run -p jobbsok            # JOBSOK_DATA_DIR / JOBSOK_CONFIG_DIR override the folders

## Status of the port
Done: store (schema, lists, filters, counts, stages incl. "Inte intresserad"/Dolda, undo, notes, rescue, kv cache),
typed config, rules (embedded defaults + `rules.json` overrides + broad search), CV matching and scoring,
the Jobtech search (retries, paging, region/municipality/remote, watched companies, full IT scan, de-duplication),
and the Slint window with an Uppdatera/Avbryt button that searches in the background.

Verified against the Python app: the matcher gives identical status, score, reason and counts on all 184 stored ads,
and a live search returns the same 165 ads with the same status, score and filtered state (0 failed calls).

Not yet ported: career pages for watched companies (Teamtailor/Greenhouse/Lever), formatted ad text (`description_fmt`),
manual ads, the `claude -p` layer (assessment, letters, tailored CV, interview prep, Gmail reply detection, reply drafts),
settings dialogs, Sökjournal/Översikt, .docx export, backup, reminders, scheduler, packaging (CI template in `ci/build.yml`).
Constraints carried over: the app never sends anything; Gmail is read-only; no API key, only `claude -p`.
