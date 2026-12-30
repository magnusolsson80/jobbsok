//! Support for unemployment insurance (a-kassa): a search journal per month, the goal, the deadline for the activity report
//! and the evidence. The rules come from Arbetsförmedlingen and Akademikernas a-kassa (December 2026): at least 6 suitable jobs per
//! month unless the action plan says otherwise, an activity report between the 1st and the 14th for the month before with every
//! job applied for and other activities, and evidence kept for at least three months. The user's own action plan on
//! Arbetsförmedlingen's pages always comes before this. The app never sends anything to Arbetsförmedlingen or the a-kassa.
use chrono::{Datelike, Local, NaiveDate};
use serde_json::json;
use std::io::Write;
use std::path::Path;

use crate::config::Config;
use crate::stats::{effective_applied_at, parse_dt, APPLIED};
use crate::store::{Activity, JobRow, Store};

pub const REPORT_DAY: u32 = 14;
pub const MONTHS: [&str; 12] = ["januari", "februari", "mars", "april", "maj", "juni", "juli", "augusti", "september", "oktober", "november", "december"];
pub const CHANNELS: [&str; 7] = ["E-post", "Webben / ansökningsformulär", "Via Arbetsförmedlingen", "Brev", "Telefon", "Personligt besök", "Annat"];
/// (key, name, counts as an applied-for job)
pub const ACTIVITY_KINDS: [(&str, &str, bool); 7] = [
    ("spontan", "Spontanansökan", true), ("anvisat", "Jobb som Arbetsförmedlingen anvisat", true), ("intervju", "Intervju", false),
    ("massa", "Jobbmässa", false), ("utbildning", "Utbildning eller kurs", false), ("kontakt", "Kontakt med arbetsgivare eller nätverk", false), ("annat", "Annan aktivitet", false)];

pub fn kind_name(kind: &str) -> &str { ACTIVITY_KINDS.iter().find(|k| k.0 == kind).map(|k| k.1).unwrap_or(kind) }

// ---------------------------------------------------------------- months
pub fn month_key(d: NaiveDate) -> String { format!("{}-{:02}", d.year(), d.month()) }

fn ym(s: &str) -> (i32, u32) {
    let mut it = s.split('-');
    (it.next().and_then(|x| x.parse().ok()).unwrap_or(1970), it.next().and_then(|x| x.parse().ok()).unwrap_or(1))
}

pub fn month_label(s: &str) -> String { let (y, m) = ym(s); format!("{} {y}", MONTHS[(m.clamp(1, 12) - 1) as usize]) }

pub fn shift_month(s: &str, delta: i32) -> String {
    let (y, m) = ym(s);
    let idx = y * 12 + (m as i32 - 1) + delta;
    format!("{}-{:02}", idx.div_euclid(12), idx.rem_euclid(12) + 1)
}

pub fn days_in_month(s: &str) -> u32 {
    let (y, m) = ym(s);
    let next = NaiveDate::from_ymd_opt(y + (m == 12) as i32, m % 12 + 1, 1).unwrap();
    (next - NaiveDate::from_ymd_opt(y, m, 1).unwrap()).num_days() as u32
}

// ---------------------------------------------------------------- applications and activities
pub fn default_channel(job: &JobRow) -> &'static str {
    if job.apply.as_ref().is_some_and(|a| !a["email"].as_str().unwrap_or("").is_empty()) { "E-post" } else { "Webben / ansökningsformulär" }
}

#[derive(Debug, Clone)]
pub struct Application { pub date: String, pub employer: String, pub title: String, pub via: String, pub reference: String, pub url: String, pub job_id: String, pub status: String }

/// Applications in the month: ads that got a stage meaning "applied" (or have their own application date).
pub fn applications(store: &Store, month: &str) -> Vec<Application> {
    let mut first: Vec<(String, String)> = vec![];          // job id, event time of the first applied stage
    for e in store.stage_events() {
        if APPLIED.contains(&e.stage.as_str()) && !first.iter().any(|(id, _)| *id == e.job_id) { first.push((e.job_id, e.at)); }
    }
    let mut rows: Vec<Application> = vec![];
    for (job_id, at) in first {
        let Some(job) = store.get_job(&job_id).ok().flatten() else { continue };
        let when = if !job.applied_at.is_empty() { job.applied_at.clone() } else {
            let Some(event_at) = parse_dt(&at) else { continue };
            effective_applied_at(Some(&job), event_at).format("%Y-%m-%d").to_string()
        };
        if !when.starts_with(month) { continue; }
        let g = |k: &str| job.apply.as_ref().and_then(|a| a[k].as_str()).unwrap_or("").to_string();
        rows.push(Application { date: when, employer: job.employer.clone(), title: job.title.clone(),
            via: if job.applied_via.is_empty() { default_channel(&job).to_string() } else { job.applied_via.clone() }, reference: g("reference"), url: job.url.clone(), job_id, status: job.user_state.clone() });
    }
    rows.sort_by(|a, b| (&a.date, &a.employer).cmp(&(&b.date, &b.employer)));
    rows
}

pub fn activities_in(store: &Store, month: &str) -> Vec<Activity> { store.list_activities().into_iter().filter(|a| a.date.starts_with(month)).collect() }

#[derive(Debug, Clone)]
pub struct Summary {
    pub month: String, pub label: String, pub applications: Vec<Application>, pub counting: Vec<Activity>, pub other: Vec<Activity>,
    pub total: usize, pub minimum: usize, pub missing: usize, pub met: bool,
}

pub fn summary(store: &Store, month: &str, cfg: &Config) -> Summary {
    let apps = applications(store, month);
    let acts = activities_in(store, month);
    let (counting, other): (Vec<_>, Vec<_>) = acts.into_iter().partition(|a| a.counts);
    let total = apps.len() + counting.len();
    let minimum = cfg.akassa_min_jobs.max(0) as usize;
    Summary { month: month.into(), label: month_label(month), applications: apps, counting, other, total, minimum, missing: minimum.saturating_sub(total), met: total >= minimum }
}

// ---------------------------------------------------------------- deadline and pace
pub fn reported_months(store: &Store) -> Vec<String> {
    store.get_json("akassa_reported").and_then(|v| v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())).unwrap_or_default()
}

pub fn set_reported(store: &Store, month: &str, value: bool) {
    let mut done = reported_months(store);
    done.retain(|m| m != month);
    if value { done.push(month.into()); }
    done.sort();
    let _ = store.set_json("akassa_reported", &json!(done));
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportState { Na, Done, Open, Overdue }

#[derive(Debug, Clone)]
pub struct ReportStatus { pub month: String, pub due: NaiveDate, pub days_left: i64, pub label: String, pub state: ReportState }

/// Where the activity report stands. The report for last month is due on the 14th.
/// If you registered only after the month ended there is nothing to report (Na). Without a registration date and with an empty
/// journal the app cannot know whether there was anything to report, so a late report is flagged only when there are entries.
pub fn report_status(today: NaiveDate, reported: &[String], has_entries: bool, registered_since: &str) -> ReportStatus {
    let target = shift_month(&month_key(today), -1);
    let due = NaiveDate::from_ymd_opt(today.year(), today.month(), REPORT_DAY).unwrap();
    let mk = |state| ReportStatus { month: target.clone(), due, days_left: (due - today).num_days(), label: month_label(&target), state };
    let end_of_target = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap() - chrono::Duration::days(1);
    if let Ok(since) = NaiveDate::parse_from_str(registered_since, "%Y-%m-%d") { if since > end_of_target { return mk(ReportState::Na); } }
    if reported.contains(&target) { return mk(ReportState::Done); }
    if today.day() <= REPORT_DAY { return mk(ReportState::Open); }
    if registered_since.is_empty() && !has_entries { return mk(ReportState::Na); }
    mk(ReportState::Overdue)
}

/// Short text about the pace towards the month's goal (current month only).
pub fn pace_text(s: &Summary, today: NaiveDate) -> String {
    if s.month != month_key(today) { return String::new(); }
    let left_days = days_in_month(&s.month) as i64 - today.day() as i64 + 1;
    if s.met { return format!("Målet är nått: {} av {}.", s.total, s.minimum); }
    if left_days > 1 {
        let per = left_days as f64 / s.missing as f64;
        format!("{} av {}. {} kvar på {} dagar, ungefär ett jobb var {}:e dag.", s.total, s.minimum, s.missing, left_days, (per as i64).max(1))
    } else { format!("{} av {}. {} kvar och det är sista dagen i månaden.", s.total, s.minimum, s.missing) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Todo { pub kind: &'static str, pub text: String }

fn capitalize(s: &str) -> String { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }

/// Lines for the overview and the morning notification. Empty when a-kassa mode is off.
pub fn todo_lines(store: &Store, cfg: &Config, today: Option<NaiveDate>) -> Vec<Todo> {
    if !cfg.akassa_mode { return vec![]; }
    let today = today.unwrap_or_else(|| Local::now().date_naive());
    let target = shift_month(&month_key(today), -1);
    let has_entries = !applications(store, &target).is_empty() || !activities_in(store, &target).is_empty();
    let st = report_status(today, &reported_months(store), has_entries, &cfg.akassa_registered_since);
    let mut out = vec![];
    match st.state {
        ReportState::Open => out.push(Todo { kind: "report", text: if st.days_left > 0 {
            format!("Aktivitetsrapporten för {} ska vara inne senast den {REPORT_DAY} {} ({} dagar kvar).", st.label, MONTHS[st.due.month0() as usize], st.days_left)
        } else { format!("Aktivitetsrapporten för {} ska vara inne i dag.", st.label) } }),
        ReportState::Overdue => out.push(Todo { kind: "report", text: format!("Aktivitetsrapporten för {} skulle varit inne den {REPORT_DAY}:e. Rapportera så fort du kan och kontakta a-kassan om den inte kom in.", st.label) }),
        _ => {}
    }
    let s = summary(store, &month_key(today), cfg);
    if !s.met { out.push(Todo { kind: "goal", text: format!("{}: {}", capitalize(&s.label), pace_text(&s, today)) }); }
    out
}

// ---------------------------------------------------------------- export
pub fn journal_rows(s: &Summary) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = s.applications.iter().map(|a| vec![a.date.clone(), a.employer.clone(), a.title.clone(), a.via.clone(), a.reference.clone(), a.url.clone()]).collect();
    rows.extend(s.counting.iter().map(|a| vec![a.date.clone(), a.who.clone(), activity_title(a), a.how.clone(), String::new(), a.note.clone()]));
    rows.sort_by(|a, b| a[0].cmp(&b[0]));       // stable, like Python's sorted(key=date)
    rows
}

/// "Kind: what" with a dangling colon trimmed, as in the Python app.
fn activity_title(a: &Activity) -> String { format!("{}: {}", kind_name(&a.kind), a.what).trim_matches([':', ' ']).to_string() }

/// Plain text to paste into Arbetsförmedlingen's activity report.
pub fn journal_text(s: &Summary) -> String {
    let mut lines = vec![format!("Aktivitetsrapport för {}", s.label), format!("Sökta jobb: {} (lägsta antal enligt din plan: {})", s.total, s.minimum), String::new(), "SÖKTA JOBB".into()];
    for r in journal_rows(s) {
        let (date, who, what, how, reference, link) = (&r[0], &r[1], &r[2], &r[3], &r[4], &r[5]);
        let parts = [date.clone(), if who.is_empty() { "okänd arbetsgivare".into() } else { who.clone() }, what.clone(),
                     if how.is_empty() { String::new() } else { format!("via {how}") }, if reference.is_empty() { String::new() } else { format!("referens {reference}") }, link.clone()];
        lines.push(parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" | "));
    }
    if s.applications.is_empty() && s.counting.is_empty() { lines.push("(inga)".into()); }
    lines.extend([String::new(), "ANDRA AKTIVITETER".into()]);
    for a in &s.other {
        lines.push([a.date.clone(), kind_name(&a.kind).to_string(), a.who.clone(), a.what.clone(), a.note.clone()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" | "));
    }
    if s.other.is_empty() { lines.push("(inga)".into()); }
    lines.join("\n") + "\n"
}

/// Semicolon-separated like Python's csv.writer (minimal quoting, CRLF line ends).
fn csv_line(fields: &[String]) -> String {
    let q = |f: &String| if f.contains([';', '"', '\r', '\n']) { format!("\"{}\"", f.replace('"', "\"\"")) } else { f.clone() };
    fields.iter().map(q).collect::<Vec<_>>().join(";") + "\r\n"
}

pub fn journal_csv(s: &Summary) -> String {
    let mut out = csv_line(&["Datum", "Arbetsgivare", "Tjänst / aktivitet", "Hur", "Referens", "Länk / anteckning"].map(String::from));
    for r in journal_rows(s) { out += &csv_line(&r); }
    for a in &s.other { out += &csv_line(&[a.date.clone(), a.who.clone(), activity_title(a), a.how.clone(), String::new(), a.note.clone()]); }
    out
}

fn slug(text: &str) -> String {
    let s: String = text.chars().map(|c| if c.is_alphanumeric() || " .-_".contains(c) { c } else { '_' }).collect::<String>().trim().chars().take(60).collect();
    if s.is_empty() { "okänd".into() } else { s }
}

/// A zip with evidence per application: ad text, application (mail/letter/CV) and reply. Returns the number of applications.
/// Arbetsförmedlingen can ask you to show that you applied; keep it for at least three months.
pub fn evidence_zip(store: &Store, s: &Summary, name: &str, path: &Path) -> std::io::Result<usize> {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path)?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut put = |n: &str, body: String| -> std::io::Result<()> { z.start_file(n, opts)?; z.write_all(body.as_bytes()) };
    put("00-journal.txt", journal_text(s))?;
    put("00-journal.csv", format!("\u{feff}{}", journal_csv(s)))?;
    for a in &s.applications {
        let Some(job) = store.get_job(&a.job_id).ok().flatten() else { continue };
        let folder = format!("{} {} - {}/", a.date, slug(&a.employer), slug(&a.title));
        let mut head = vec![format!("Tjänst: {}", job.title), format!("Arbetsgivare: {}", job.employer), format!("Ort: {}", job.city), format!("Länk: {}", job.url),
            format!("Sökt: {} via {}", a.date, a.via), format!("Sista ansökningsdag: {}", if job.deadline.is_empty() { "okänd" } else { &job.deadline })];
        if !a.reference.is_empty() { head.push(format!("Referens: {}", a.reference)); }
        put(&format!("{folder}annons.txt"), format!("{}\n\n{}\n", head.join("\n"), if job.description.is_empty() { "(annonstexten sparades inte)" } else { &job.description }))?;
        if let Some(m) = &job.apply_mail { put(&format!("{folder}ansökningsmejl.txt"), format!("Ämne: {}\n\n{}\n", m["subject"].as_str().unwrap_or(""), m["body"].as_str().unwrap_or("")))?; }
        if !job.letter.is_empty() { put(&format!("{folder}personligt-brev.txt"), format!("{}\n", job.letter))?; }
        if let Some(cv) = &job.cv { put(&format!("{folder}cv-anpassat.txt"), crate::tailor::to_text(cv, name))?; }
        if let Some(mm) = &job.mail {
            let g = |k: &str| mm[k].as_str().unwrap_or("").to_string();
            put(&format!("{folder}svar-i-gmail.txt"), format!("{} {}\nFrån: {}\nÄmne: {}\n\n{}\n", g("date"), g("kind"), g("sender"), g("subject"), g("summary")))?;
        }
    }
    z.finish()?;
    Ok(s.applications.len())
}

/// The journal as a Word document.
pub fn journal_docx(path: &Path, s: &Summary, sender: &[String]) -> std::io::Result<()> {
    let rows = journal_rows(s);
    let other: Vec<Vec<String>> = s.other.iter().map(|a| vec![a.date.clone(), format!("{}{}", kind_name(&a.kind), if a.what.is_empty() { String::new() } else { format!(": {}", a.what) }), a.who.clone(), a.note.clone()]).collect();
    crate::docx::write_journal_docx(path, &s.label, s.total, s.minimum, &rows, &other, sender)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate { NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap() }

    #[test]
    fn month_arithmetic() {
        assert_eq!((shift_month("2026-12", 1).as_str(), shift_month("2026-01", -1).as_str(), shift_month("2026-03", -14).as_str()), ("2027-01", "2025-12", "2025-01"));
        assert_eq!((days_in_month("2026-02"), days_in_month("2028-02"), days_in_month("2026-12")), (28, 29, 31));
        assert_eq!(month_label("2026-12"), "december 2026");
    }

    #[test]
    fn report_deadline_states() {
        assert_eq!(report_status(d("2026-12-10"), &[], true, "").state, ReportState::Open);
        assert_eq!(report_status(d("2026-12-10"), &["2026-11".into()], true, "").state, ReportState::Done);
        assert_eq!(report_status(d("2026-12-15"), &[], true, "").state, ReportState::Overdue);
        assert_eq!(report_status(d("2026-12-15"), &[], false, "").state, ReportState::Na, "nothing known to report");
        assert_eq!(report_status(d("2026-12-15"), &[], false, "2026-11-20").state, ReportState::Overdue, "registered in time");
        assert_eq!(report_status(d("2026-12-10"), &[], true, "2026-12-01").state, ReportState::Na, "registered after the month ended");
        assert_eq!(report_status(d("2026-12-10"), &[], true, "").days_left, 4);
    }

    fn summary_of(total: usize, minimum: usize, month: &str) -> Summary {
        Summary { month: month.into(), label: month_label(month), applications: vec![], counting: vec![], other: vec![], total, minimum, missing: minimum.saturating_sub(total), met: total >= minimum }
    }

    #[test]
    fn pace_text_for_the_current_month() {
        assert_eq!(pace_text(&summary_of(6, 6, "2026-12"), d("2026-12-10")), "Målet är nått: 6 av 6.");
        assert_eq!(pace_text(&summary_of(2, 6, "2026-12"), d("2026-12-10")), "2 av 6. 4 kvar på 22 dagar, ungefär ett jobb var 5:e dag.");
        assert_eq!(pace_text(&summary_of(2, 6, "2026-12"), d("2026-12-31")), "2 av 6. 4 kvar och det är sista dagen i månaden.");
        assert_eq!(pace_text(&summary_of(2, 6, "2026-11"), d("2026-12-10")), "");
    }

    #[test]
    fn csv_quotes_like_python() {
        assert_eq!(csv_line(&["a".into(), "b;c".into(), "d\"e".into(), "".into()]), "a;\"b;c\";\"d\"\"e\";\r\n");
        assert_eq!(slug("A/B: C*"), "A_B_ C_");
    }
}
