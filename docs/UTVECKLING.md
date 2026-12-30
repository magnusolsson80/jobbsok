# Jobbsök: utvecklaranteckningar (English)

Technical notes for developers: what was ported from the original Python app, how each part was verified against it, and the packaging details. The user-facing description is in the [README](../README.md) (Swedish).

## Jobbsök (Rust + Slint)

Native rewrite of the Python/GTK app. No web view. One binary for Linux, macOS and Windows.
It reads the same `jobs.db`, `config.json`, `rules.json`, `profile.csv` and `cv.txt` as the Python app.

    cargo test --workspace
    cargo run -p jobbsok            # JOBSOK_DATA_DIR / JOBSOK_CONFIG_DIR override the folders

## Status of the port
Done: store (schema, lists, filters, counts, stages incl. "Inte intresserad"/Dolda, undo, notes, rescue, kv cache),
typed config, rules (embedded defaults + `rules.json` overrides + broad search), CV matching and scoring,
the Jobtech search (retries, paging, region/municipality/remote, watched companies, full IT scan, de-duplication),
the `claude -p` transport (isolated calls; Gmail calls allow only the three read tools and block every write tool, with the
connector start-up check and retries), the candidate profile, and the AI assessment (prompt, schema, consistency guard,
batch with full-ad fetch and stop-on-fatal-error), and the Slint window with Uppdatera/Avbryt, Bedöm med AI / Bedöm översta
and an assessment panel in the detail view; cover letters (Swedish/English by ad language, private-detail and sample-copy
guards), interview preparation, and tailored CVs with the anti-fabrication validator (unknown skills removed, employers,
periods, figures and names flagged), generated and saved from a Dokument section (Brev / Intervju / Anpassat CV, Skapa, Kopiera,
editable letter); Gmail reply detection (read-only: Claude may only search and read threads; applications in Sökt/Intervju are checked in
chunks of 6; confirmations never count as new; thread ids are validated before they become a link; "Flytta till …",
"Öppna i Gmail", "Markera som läst") and reply drafts (a Svarsförslag window: your three saved answers are inserted by
code, the model writes only placeholders for them, amounts not from your own answer are replaced by [fyll i: belopp],
closing and signature are enforced by code, nothing is sent: Kopiera or Öppna som mejl), the daily background run (`jobbsok --search`, no window: search, optional auto-assessment of the best new ads, optional Gmail
check, reminders for follow-ups and deadlines, one run at a time via a lock file, desktop notifications on all three systems),
installed with the system's own scheduler from Settings (systemd user timer on Linux, launchd agent on macOS, Task Scheduler task
on Windows; weekdays at a chosen hour; missed runs are caught up), search at start when the last search is older than
`auto_refresh_hours`, today's reminders in the status line, Word export of the letter and the tailored CV (`docx.rs`, no Word library; Spara som Word with a save dialog; the XML is
byte-identical to the Python writer's), application mails for ads that say "apply by e-mail" (reference, closing and signature
ensured by code) and follow-up / thank-you mails (Uppföljning: thank-you at Intervju, follow-up otherwise), all editable and saved,
with Kopiera and Öppna som mejl (nothing is sent), career pages for watched companies (`careers.rs`: Teamtailor, Greenhouse, SmartRecruiters, Personio, Ashby, Varbi, Workday and
Lever, detected from the link in a watch-list entry "Name | link"; own-domain Teamtailor is probed), formatted ad text (headings,
bullets, paragraphs, stored as light markup and shown in the detail view), and manually added ads (Lägg till annons: a link whose
text is fetched, or pasted text; Claude reads out title, employer, place and deadline when you leave them empty; the same ad
is added once), the A-kassa mode (a settings page; a Sökjournal window per month with the goal and pace, the activity-report deadline and a
"sent" switch, other activities (spontaneous applications and assigned jobs count as applications; interviews, fairs and courses are
listed), and exports: text to paste into the activity report, CSV, Word and a zip of evidence per application; the day and channel
of an application are set in the ad under Ansökt; the report deadline and goal also appear in the morning notification),
the Översikt window (what needs doing now, numbers, funnel, weekly chart, Min lista and search status), backups (a zip with the database and your settings, CV and letter sample; a weekly automatic copy, the newest 8 kept, in the app's
folder or one you choose; "Kopiera nu"; restore from a copy, which is staged and applied at the next start, with today's state saved
as a copy first), and a Settings window (Sök, Sökord, AI, Material: places, coverage, watched companies, automation,
search-term lists with |whole-word| markers, model and Claude path with a status check, CV and letter import from .docx/.txt,
your goal text, candidate profile with validation, answers to employer questions, sender details). Saving is lossless:
unknown keys in `config.json` are kept, and Save without changes leaves config, rules and profile identical.

Verified against the Python app: the matcher gives identical status, score, reason and counts on all 184 stored ads,
and a live search returns the same 165 ads with the same status, score and filtered state (0 failed calls).

Verified with the real `claude -p`: one ad assessed end to end; letter, interview prep and tailored CV generated and saved
(CV validator: no warnings). A real read-only Gmail check of the 11 saved applications found the same 6 replies with identical
reply keys as the Python app; a real reply draft was produced from a real thread. The CV validator gives identical results to the Python one on 60 randomised cases (280 warnings).
The assessment goal text now lives in Settings (Mitt mål); an empty goal gives a generic text.

Verified: the generated systemd units pass `systemd-analyze verify`; a real `jobbsok --search` ran (121 ads) and both
notifications reached the desktop over D-Bus (search summary, and a follow-up reminder for an application made overdue in a
scratch copy). The macOS plist and the Windows task XML are generated and unit-tested but have not been run on those systems.

Verified against the Python app on real data: `html_to_markup` and `plain_to_markup` give identical text on 300 live ads and 450
stored ones; all seven feed parsers (Greenhouse, Lever, Ashby, Teamtailor, Personio, Varbi, SmartRecruiters) give identical postings on
real public feeds (Workday is untested live); the whole career-page pipeline gives the same 15 ads with identical status, score and
text as Python for a six-company watch list; manual ads are identical on 40 real texts; a real search stores formatted text for
all 165 ads, identical to the Python database. A real Teamtailor page was fetched and read out by Claude, and added.

Verified against the Python app on a copy of real data with added activities: journal text, CSV (with `;` and quotes in the data),
pace text, report status, to-do lines, journal Word XML and all 42 files in the evidence zip are identical for four month/date
scenarios; the overview figures (applications, answers, median, weeks, to-do items, pipeline) are identical at three dates.

Verified: backups are interchangeable with the Python app's in both directions (same layout; each app validates, stages and restores
the other's zip: 186 jobs, config and CV identical), and the real app applied a staged restore at start (database and settings
replaced, a safety copy of the previous state kept).

Verified: the generated .docx files open in LibreOffice (A4, two-page CV) and match the Python output byte for byte; real application
and follow-up mails were drafted with `claude -p`.

Not yet ported: a visual editor for the candidate profile (it is edited as CSV text in Settings, with validation). Everything else
the Python app does is ported.
Constraints carried over: the app never sends anything; Gmail is read-only; no API key, only `claude -p`.

## Packaging: one self-contained file per system
The deliverable is one file that you copy anywhere and run. A native app cannot be cross-compiled from one machine, so each system
builds on its own runner: `.github/workflows/build.yml` tests and builds on Linux, macOS and Windows, and publishes a GitHub release
when a tag like `v2.0.0` is pushed (copy this folder to its own repository, or move the workflow to the repository root).

| System | The file | What is inside / needed |
|---|---|---|
| Windows | `Jobbsok-<version>-windows-x64.exe` (just the exe, no installer) | Everything, including the C runtime, fonts, icon and certificates. Needs nothing installed. |
| macOS | `jobbsok-<version>-macos-universal` (one binary for Intel and Apple silicon); also `Jobbsok-<version>-macos-universal.dmg` with the same binary in an app bundle | Needs only macOS itself. Not Apple-signed (see below). |
| Linux | `jobbsok-<version>-linux-x86_64` (one binary); `.tar.gz`, `.deb` and `.rpm` with the same binary plus a menu entry | Needs only the C library (glibc) and a desktop with X11 or Wayland and an OpenGL driver; software rendering is the fallback. |

What is built into every binary: the database engine (SQLite), the HTTPS stack and its root certificates, the Open Sans font
(Apache-2.0, `crates/app/ui/fonts/`), the app icon and all images. Fontconfig is loaded only if present, so the Linux binary does
not link it. The program does not need Python, a web view, a runtime or any other library installed.

What a program cannot carry inside itself, and so is still needed on the machine:
- **Claude Code** (the `claude` command, logged in) for the AI features. The app calls it; there is no API key. Without it,
  searching, filtering, notes, documents from your own text, backups and the journal still work. On Windows use the native
  `claude.exe`; a `.cmd` wrapper from npm mangles the quoting of the arguments.
- The system's own services: a browser and mail program to open links and drafts, the file dialog (Linux: xdg-desktop-portal,
  present on GNOME and KDE), a notification service, and the scheduler (systemd user timer, launchd, Task Scheduler).
- **The daily search points at the file's location.** Put the file where it will stay before you switch on "Sök automatiskt varje vardag".

Local Linux build: `./packaging/build-release.sh && ./packaging/linux/build-linux.sh` (output in `dist/linux/`). The release script
remaps local folder names, so the binary does not carry your home folder or project path; a plain `cargo build --release` does.
The `.rpm` has the same package name as the Python version's, so installing it would upgrade that one.
Trying the app on your real data: see `docs/CLICK-THROUGH.md`.

Not code signed: macOS asks you to confirm the first start (right-click, Open) and Windows SmartScreen shows a warning ("More info",
"Run anyway"). Signing needs an Apple developer certificate (set `CODESIGN_IDENTITY`, then notarize) and a Windows code-signing certificate.
Verified here (Linux): the binary needs only libc/libm/libgcc_s; it starts and renders identically when fontconfig cannot be loaded;
the packages (file lists, desktop file, AppStream) and the binary extracted from the `.deb` run. The macOS and Windows scripts and the
workflow are syntax-checked only; they have not been run on those systems.

## AI providers (Claude, Google Gemini, OpenAI)
`llm.rs` is the one door to the AI. The model is a string: `sonnet`/`haiku`/`opus` (Claude Code, the user's login, no key),
`gemini:<model>` or `openai:<model>` (the web APIs with the user's own key). `Config::model_spec()` builds it from `ai_provider`,
`ai_model`, `gemini_model` and `openai_model`; every call site goes through `llm::run`, which has the same arguments and result shape
as `claude::run` (`result` text, plus `structured_output` when a schema was given), so the rest of the program is unchanged.
- Gemini: `generateContent` with `systemInstruction`, `responseMimeType: application/json` and a `responseSchema` (types upper-cased,
  value ranges removed). OpenAI: chat completions with a strict `json_schema` (every object `additionalProperties: false`, all
  fields required); if the API refuses the schema, one retry in plain JSON mode with the schema in the prompt.
- Keys: `secrets.json` (mode 0600 on Linux and macOS, created with that mode), never in `config.json`, never in backups; the
  environment variables GEMINI_API_KEY / GOOGLE_API_KEY / OPENAI_API_KEY win. A key with spaces or non-ASCII characters is
  rejected with a clear message before any request.
- Errors are explained in Swedish (rejected key, quota, unknown model, blocked answer); limit and key errors stop a batch.
- Gmail calls always go to Claude Code (its Gmail connector, read-only), whatever provider is chosen.
- Verified: unit tests of the request/response shapes, schema adaptation, model-list filtering and error mapping, plus end-to-end
  calls against a local mock server (header, address, strict-schema fallback). **Not verified against the real services**, since that
  needs a key: run `GEMINI_API_KEY=... cargo run -p jobbsok-core --example llm_check -- gemini` (or `openai`) to try one.
