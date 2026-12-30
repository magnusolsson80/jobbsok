//! SQLite store. The schema is identical to the Python app's, so an existing `jobs.db` opens unchanged.
use chrono::Local;
use rusqlite::{params, params_from_iter, Connection, Row};
use serde_json::Value;
use std::path::Path;
use std::sync::Mutex;

/// Pipeline stages, furthest along first (this is the order of "Min lista").
pub const STAGES: [&str; 5] = ["erbjudande", "intervju", "sökt", "intresserad", "avslag"];
/// Extra rank for watched companies. It does not change an AI score.
pub const WATCH_BONUS: i64 = 8;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS runs (id INTEGER PRIMARY KEY AUTOINCREMENT, started TEXT, finished TEXT, failures INTEGER DEFAULT 0, found INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS jobs (
  id TEXT PRIMARY KEY, title TEXT, employer TEXT, city TEXT, region TEXT, employment TEXT,
  published TEXT, url TEXT, term TEXT, geo TEXT, status TEXT, reason TEXT, score INTEGER,
  description TEXT, first_run INTEGER, last_run INTEGER,
  user_state TEXT DEFAULT '', ai_json TEXT DEFAULT '', ai_at TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS activities (id INTEGER PRIMARY KEY AUTOINCREMENT, date TEXT, kind TEXT, counts INTEGER DEFAULT 0, who TEXT DEFAULT '', what TEXT DEFAULT '', how TEXT DEFAULT '', note TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS stage_events (id INTEGER PRIMARY KEY AUTOINCREMENT, job_id TEXT, stage TEXT, at TEXT);
";

const MIGRATIONS: [(&str, &str); 22] = [
    ("deadline", "TEXT DEFAULT ''"), ("notes", "TEXT DEFAULT ''"), ("letter", "TEXT DEFAULT ''"),
    ("stage_at", "TEXT DEFAULT ''"), ("ai_score", "INTEGER"), ("filtered_reason", "TEXT DEFAULT ''"),
    ("rescued", "INTEGER DEFAULT 0"), ("remind_after", "TEXT DEFAULT ''"), ("prep", "TEXT DEFAULT ''"),
    ("prep_at", "TEXT DEFAULT ''"), ("mail_json", "TEXT DEFAULT ''"), ("mail_checked_at", "TEXT DEFAULT ''"),
    ("mail_seen", "TEXT DEFAULT ''"), ("cv_json", "TEXT DEFAULT ''"), ("cv_at", "TEXT DEFAULT ''"),
    ("manual", "INTEGER DEFAULT 0"), ("watched", "TEXT DEFAULT ''"), ("source", "TEXT DEFAULT 'platsbanken'"),
    ("apply_json", "TEXT DEFAULT ''"), ("apply_mail", "TEXT DEFAULT ''"), ("description_fmt", "TEXT DEFAULT ''"),
    ("applied_at", "TEXT DEFAULT ''"),
];

/// A fresh ad from a search, before it is stored.
#[derive(Debug, Clone, Default)]
pub struct Job {
    pub id: String, pub title: String, pub employer: String, pub city: String, pub region: String,
    pub employment: String, pub published: String, pub url: String, pub term: String, pub geo: String,
    pub status: String, pub reason: String, pub score: i64, pub description: String,
    pub deadline: String, pub filtered: String, pub watched: String,
    pub source: String, pub apply_json: String, pub description_fmt: String,
}

/// An ad as shown in the lists and the detail view.
#[derive(Debug, Clone, Default)]
pub struct JobRow {
    pub id: String, pub title: String, pub employer: String, pub city: String, pub employment: String,
    pub published: String, pub url: String, pub geo: String, pub status: String, pub reason: String,
    /// The score that is shown: the AI score when the ad is assessed, else the rule score (+ watch bonus).
    pub score: i64,
    pub scored_by_ai: bool,
    pub description: String, pub description_fmt: String, pub deadline: String, pub user_state: String, pub notes: String,
    pub watched: String, pub filtered_reason: String, pub is_new: bool, pub expired: bool,
    pub ai: Option<Value>,
    pub letter: String,
    pub prep: Option<Value>,
    pub cv: Option<Value>,
    pub apply: Option<Value>,
    pub apply_mail: Option<Value>,
    pub applied_at: String,
    pub applied_via: String,
    pub stage_at: String,
    pub remind_after: String,
    pub mail: Option<Value>,
    pub mail_new: bool,
    pub mail_checked_at: String,
}

pub struct Store { db: Mutex<Connection> }

fn now() -> String { Local::now().format("%Y-%m-%dT%H:%M:%S").to_string() }
fn text(r: &Row, c: &str) -> String { r.get::<_, Option<String>>(c).ok().flatten().unwrap_or_default() }
fn int(r: &Row, c: &str) -> i64 { r.get::<_, Option<i64>>(c).ok().flatten().unwrap_or(0) }

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        Self::init(db)
    }

    pub fn in_memory() -> rusqlite::Result<Self> { Self::init(Connection::open_in_memory()?) }

    fn init(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch(SCHEMA)?;
        let mut have = std::collections::HashSet::new();
        {
            let mut st = db.prepare("PRAGMA table_info(jobs)")?;
            for name in st.query_map([], |r| r.get::<_, String>(1))? { have.insert(name?); }
        }
        for (col, decl) in MIGRATIONS {
            if !have.contains(col) { db.execute(&format!("ALTER TABLE jobs ADD COLUMN {col} {decl}"), [])?; }
        }
        if !have.contains("applied_via") {
            db.execute("ALTER TABLE jobs ADD COLUMN applied_via TEXT DEFAULT ''", [])?;
        }
        // Fill in the score column for rows assessed before it existed.
        let pending: Vec<(String, String)> = {
            let mut st = db.prepare("SELECT id, ai_json FROM jobs WHERE ai_json != '' AND ai_score IS NULL")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.filter_map(Result::ok).collect()
        };
        for (id, js) in pending {
            if let Some(s) = ai_score(&js) { db.execute("UPDATE jobs SET ai_score=? WHERE id=?", params![s, id])?; }
        }
        Ok(Self { db: Mutex::new(db) })
    }

    fn row(r: &Row) -> JobRow {
        let ai_text = text(r, "ai_json");
        let ai: Option<Value> = serde_json::from_str(&ai_text).ok();
        let ai_score: Option<i64> = r.get::<_, Option<i64>>("ai_score").ok().flatten();
        let rule = int(r, "score");
        let watched = text(r, "watched");
        let (score, by_ai) = match ai_score {
            Some(s) => (s, true),
            None if !watched.is_empty() => ((rule + WATCH_BONUS).min(100), false),
            None => (rule, false),
        };
        JobRow {
            id: text(r, "id"), title: text(r, "title"), employer: text(r, "employer"), city: text(r, "city"),
            employment: text(r, "employment"), published: text(r, "published"), url: text(r, "url"),
            geo: text(r, "geo"), status: text(r, "status"), reason: text(r, "reason"), score, scored_by_ai: by_ai,
            description: text(r, "description"), description_fmt: text(r, "description_fmt"), deadline: text(r, "deadline"), user_state: text(r, "user_state"),
            notes: text(r, "notes"), watched, filtered_reason: text(r, "filtered_reason"),
            is_new: false, expired: false, ai,
            letter: text(r, "letter"),
            prep: serde_json::from_str(&text(r, "prep")).ok(),
            cv: serde_json::from_str(&text(r, "cv_json")).ok(),
            apply: serde_json::from_str(&text(r, "apply_json")).ok(),
            apply_mail: serde_json::from_str(&text(r, "apply_mail")).ok(),
            applied_at: text(r, "applied_at"),
            applied_via: text(r, "applied_via"),
            stage_at: text(r, "stage_at"),
            remind_after: text(r, "remind_after"),
            mail_checked_at: text(r, "mail_checked_at"),
            mail_new: false,
            mail: None,
        }
    }

    /// Fills in the reply found in Gmail. An automatic confirmation ("we received your application") is information,
    /// not something to act on, so it never counts as new.
    fn with_mail(mut j: JobRow, r: &Row) -> JobRow {
        j.mail = serde_json::from_str(&text(r, "mail_json")).ok();
        let seen = text(r, "mail_seen");
        j.mail_new = j.mail.as_ref().is_some_and(|m| m["kind"] != "bekräftelse" && m["key"].as_str().unwrap_or("") != seen);
        j
    }

    fn latest_run(db: &Connection) -> i64 {
        db.query_row("SELECT id FROM runs WHERE finished IS NOT NULL ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap_or(0)
    }

    fn run_count(db: &Connection) -> i64 {
        db.query_row("SELECT COUNT(*) FROM runs WHERE finished IS NOT NULL", [], |r| r.get(0)).unwrap_or(0)
    }

    // ---- runs
    pub fn start_run(&self) -> rusqlite::Result<i64> {
        let db = self.db.lock().unwrap();
        db.execute("INSERT INTO runs(started) VALUES (?)", [now()])?;
        Ok(db.last_insert_rowid())
    }

    pub fn finish_run(&self, run_id: i64, jobs: &[Job], failures: i64) -> rusqlite::Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        for j in jobs {
            tx.execute(
                "INSERT INTO jobs(id,title,employer,city,region,employment,published,url,term,geo,status,reason,score,description,first_run,last_run,deadline,filtered_reason,watched,source,apply_json,description_fmt)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?15,?16,?17,?18,?19,?20,?21)
                 ON CONFLICT(id) DO UPDATE SET title=excluded.title, employer=excluded.employer, city=excluded.city,
                   region=excluded.region, employment=excluded.employment, published=excluded.published, url=excluded.url,
                   term=excluded.term, geo=excluded.geo, status=excluded.status, reason=excluded.reason,
                   score=excluded.score, description=excluded.description, last_run=excluded.last_run,
                   deadline=excluded.deadline,
                   filtered_reason=CASE WHEN jobs.rescued=1 THEN '' ELSE excluded.filtered_reason END,
                   watched=excluded.watched, source=excluded.source,
                   apply_json=CASE WHEN excluded.apply_json != '' THEN excluded.apply_json ELSE jobs.apply_json END,
                   description_fmt=CASE WHEN excluded.description_fmt != '' THEN excluded.description_fmt ELSE jobs.description_fmt END",
                params![j.id, j.title, j.employer, j.city, j.region, j.employment, j.published, j.url, j.term, j.geo,
                        j.status, j.reason, j.score, j.description, run_id, j.deadline, j.filtered, j.watched,
                        if j.source.is_empty() { "platsbanken" } else { j.source.as_str() }, j.apply_json, j.description_fmt],
            )?;
        }
        tx.execute("UPDATE runs SET finished=?, failures=?, found=? WHERE id=?", params![now(), failures, jobs.len() as i64, run_id])?;
        tx.commit()
    }

    // ---- ads
    /// `view`: "hitta" (inbox: current, not handled) or "lista" (my list: in the pipeline).
    /// `flt` (inbox only): "" | "bra" | "nya" | "distans" | "dolda" | "utsorterade" | "bevakade".
    pub fn list_jobs(&self, view: &str, text_filter: &str, flt: &str) -> rusqlite::Result<Vec<JobRow>> {
        let db = self.db.lock().unwrap();
        let latest = Self::latest_run(&db);
        let first_ever = Self::run_count(&db) <= 1;
        let mut wh: Vec<String> = vec![];
        let mut args: Vec<rusqlite::types::Value> = vec![];
        let marks = vec!["?"; STAGES.len()].join(",");
        if view == "lista" {
            wh.push(format!("user_state IN ({marks})"));
            args.extend(STAGES.iter().map(|s| rusqlite::types::Value::Text((*s).to_string())));
        } else if flt == "dolda" {
            wh.push("user_state = 'dold'".into());
        } else if flt == "utsorterade" {
            wh.extend(["(last_run = ? OR manual = 1)".into(), "user_state = ''".into(), "filtered_reason != ''".into()]);
            args.push(latest.into());
        } else {
            wh.extend(["(last_run = ? OR manual = 1)".into(), "user_state = ''".into(), "filtered_reason = ''".into()]);
            args.push(latest.into());
            match flt {
                "bra" => wh.push("(CASE WHEN ai_score IS NOT NULL THEN ai_score >= 70 ELSE status = 'BEHÅLL' END)".into()),
                "nya" => { wh.push("first_run = ?".into()); args.push(latest.into()); }
                "distans" => wh.push("geo = 'Distans'".into()),
                "bevakade" => wh.push("watched != ''".into()),
                _ => {}
            }
        }
        if !text_filter.is_empty() {
            wh.push("(title LIKE ? OR employer LIKE ? OR city LIKE ?)".into());
            for _ in 0..3 { args.push(format!("%{text_filter}%").into()); }
        }
        let rank = format!("COALESCE(ai_score, MIN(100, score + CASE WHEN watched != '' THEN {WATCH_BONUS} ELSE 0 END))");
        let order = if view == "lista" {
            let case: String = STAGES.iter().enumerate().map(|(i, s)| format!("WHEN '{s}' THEN {i}")).collect::<Vec<_>>().join(" ");
            format!("CASE user_state {case} END, {rank} DESC")
        } else {
            format!("{rank} DESC, published DESC")
        };
        let sql = format!("SELECT * FROM jobs WHERE {} ORDER BY {order}", wh.join(" AND "));
        let mut st = db.prepare(&sql)?;
        let mut rows: Vec<JobRow> = st.query_map(params_from_iter(args), |r| {
            let mut j = Self::with_mail(Self::row(r), r);
            let (first, last, manual) = (int(r, "first_run"), int(r, "last_run"), int(r, "manual"));
            j.is_new = !first_ever && first == latest && last == latest;
            j.expired = last != latest && manual == 0;
            Ok(j)
        })?.collect::<Result<_, _>>()?;
        if flt == "nya" && first_ever && view == "hitta" { rows.clear(); }
        Ok(rows)
    }

    /// Counts for the tab badges.
    pub fn counts(&self) -> rusqlite::Result<Counts> {
        let db = self.db.lock().unwrap();
        let latest = Self::latest_run(&db);
        let first_ever = Self::run_count(&db) <= 1;
        let one = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> i64 { db.query_row(sql, p, |r| r.get(0)).unwrap_or(0) };
        let marks = vec!["?"; STAGES.len()].join(",");
        let stage_args: Vec<&dyn rusqlite::ToSql> = STAGES.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        Ok(Counts {
            inbox: one("SELECT COUNT(*) FROM jobs WHERE (last_run=? OR manual=1) AND user_state='' AND filtered_reason=''", &[&latest]),
            new: if first_ever { 0 } else { one("SELECT COUNT(*) FROM jobs WHERE (last_run=? OR manual=1) AND first_run=? AND user_state='' AND filtered_reason=''", &[&latest, &latest]) },
            filtered: one("SELECT COUNT(*) FROM jobs WHERE last_run=? AND user_state='' AND filtered_reason!=''", &[&latest]),
            hidden: one("SELECT COUNT(*) FROM jobs WHERE user_state='dold'", &[]),
            mine: one(&format!("SELECT COUNT(*) FROM jobs WHERE user_state IN ({marks})"), &stage_args),
            watched: one("SELECT COUNT(*) FROM jobs WHERE (last_run=? OR manual=1) AND user_state='' AND filtered_reason='' AND watched!=''", &[&latest]),
        })
    }

    pub fn get_job(&self, id: &str) -> rusqlite::Result<Option<JobRow>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare("SELECT * FROM jobs WHERE id=?")?;
        let mut rows = st.query_map([id], |r| Ok(Self::with_mail(Self::row(r), r)))?;
        rows.next().transpose()
    }

    pub fn set_user_state(&self, id: &str, state: &str) -> rusqlite::Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let at = now();
        tx.execute("UPDATE jobs SET user_state=?, stage_at=?, remind_after='' WHERE id=?", params![state, at, id])?;
        tx.execute("INSERT INTO stage_events(job_id, stage, at) VALUES (?,?,?)", params![id, state, at])?;
        tx.commit()
    }

    /// Undo the last stage change completely, so a mis-clicked "Sökt" does not count as an application.
    pub fn revert_stage(&self, id: &str, previous: &str) -> rusqlite::Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM stage_events WHERE id=(SELECT id FROM stage_events WHERE job_id=? ORDER BY id DESC LIMIT 1)", [id])?;
        let at: String = tx.query_row("SELECT at FROM stage_events WHERE job_id=? ORDER BY id DESC LIMIT 1", [id], |r| r.get(0)).unwrap_or_default();
        tx.execute("UPDATE jobs SET user_state=?, stage_at=?, remind_after='' WHERE id=?", params![previous, at, id])?;
        tx.commit()
    }

    pub fn set_notes(&self, id: &str, notes: &str) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute("UPDATE jobs SET notes=? WHERE id=?", params![notes, id]).map(|_| ())
    }

    /// Keep a filtered-out ad. It is not filtered out again at the next search.
    pub fn rescue(&self, id: &str) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute(
            "UPDATE jobs SET filtered_reason='', rescued=1, status=CASE WHEN status='TA BORT' THEN 'MANUELL KONTROLL' ELSE status END WHERE id=?",
            [id]).map(|_| ())
    }

    /// Recomputes which stored ads belong to watched companies (after the list changed). Returns how many are watched.
    pub fn apply_watch_list(&self, names: &[String]) -> rusqlite::Result<usize> {
        let names: Vec<String> = names.iter().filter(|n| !n.trim().is_empty()).cloned().collect();
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let rows: Vec<(String, String, String)> = {
            let mut st = tx.prepare("SELECT id, employer, watched FROM jobs")?;
            let it = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, Option<String>>(2)?.unwrap_or_default())))?;
            it.collect::<Result<_, _>>()?
        };
        let mut count = 0;
        for (id, employer, current) in rows {
            let m = crate::matching::watched_match(&employer, &names);
            if !m.is_empty() { count += 1; }
            if m != current { tx.execute("UPDATE jobs SET watched=? WHERE id=?", params![m, id])?; }
        }
        tx.commit()?;
        Ok(count)
    }

    /// Saves a found reply. When nothing was found only the check time is updated (an earlier reply is kept).
    pub fn save_mail(&self, id: &str, result: Option<&Value>) -> rusqlite::Result<()> {
        let db = self.db.lock().unwrap();
        match result {
            Some(r) => db.execute("UPDATE jobs SET mail_json=?, mail_checked_at=? WHERE id=?", params![r.to_string(), now(), id]),
            None => db.execute("UPDATE jobs SET mail_checked_at=? WHERE id=?", params![now(), id]),
        }.map(|_| ())
    }

    /// Marks the current reply as read.
    pub fn dismiss_mail(&self, id: &str) -> rusqlite::Result<()> {
        if let Some(job) = self.get_job(id)? {
            if let Some(key) = job.mail.as_ref().and_then(|m| m["key"].as_str()) {
                self.db.lock().unwrap().execute("UPDATE jobs SET mail_seen=? WHERE id=?", params![key, id])?;
            }
        }
        Ok(())
    }

    /// Silences the reminder for an ad for `days` days.
    pub fn snooze(&self, id: &str, days: i64) -> rusqlite::Result<()> {
        let until = (chrono::Local::now().date_naive() + chrono::Duration::days(days)).format("%Y-%m-%d").to_string();
        self.db.lock().unwrap().execute("UPDATE jobs SET remind_after=? WHERE id=?", params![until, id]).map(|_| ())
    }

    pub fn latest_finished_run_time(&self) -> Option<String> {
        self.db.lock().unwrap().query_row("SELECT finished FROM runs WHERE finished IS NOT NULL ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).ok()
    }

    /// Adds an ad the user found themselves. It always shows in Nya jobb. The same ad gets the same id, so it is added once.
    pub fn add_manual(&self, j: &Job) -> rusqlite::Result<String> {
        let db = self.db.lock().unwrap();
        let latest = Self::latest_run(&db);
        db.execute(
            "INSERT OR IGNORE INTO jobs(id,title,employer,city,region,employment,published,url,term,geo,status,reason,score,description,first_run,last_run,deadline,filtered_reason,manual,description_fmt,apply_json)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?15,?16,'',1,?17,?18)",
            params![j.id, j.title, j.employer, j.city, j.region, j.employment, j.published, j.url, j.term, j.geo, j.status, j.reason, j.score,
                    j.description, latest, j.deadline, j.description_fmt, j.apply_json])?;
        Ok(j.id.clone())
    }

    /// Day and way of an application (for the search journal). An empty date means the day Sökt was marked.
    pub fn set_applied(&self, id: &str, applied_at: &str, via: &str) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute("UPDATE jobs SET applied_at=?, applied_via=? WHERE id=?", params![applied_at, via, id]).map(|_| ())
    }

    pub fn stage_events(&self) -> Vec<StageEvent> {
        let db = self.db.lock().unwrap();
        let Ok(mut st) = db.prepare("SELECT job_id, stage, at FROM stage_events ORDER BY id") else { return vec![] };
        st.query_map([], |r| Ok(StageEvent { job_id: r.get::<_, Option<String>>(0)?.unwrap_or_default(), stage: r.get::<_, Option<String>>(1)?.unwrap_or_default(), at: r.get::<_, Option<String>>(2)?.unwrap_or_default() }))
            .map(|it| it.filter_map(Result::ok).collect()).unwrap_or_default()
    }

    // ---- other activities (spontaneous applications, interviews, job fairs ...)
    pub fn add_activity(&self, date: &str, kind: &str, counts: bool, who: &str, what: &str, how: &str, note: &str) -> rusqlite::Result<i64> {
        let db = self.db.lock().unwrap();
        db.execute("INSERT INTO activities(date,kind,counts,who,what,how,note) VALUES (?,?,?,?,?,?,?)", params![date, kind, counts as i64, who, what, how, note])?;
        Ok(db.last_insert_rowid())
    }

    pub fn list_activities(&self) -> Vec<Activity> {
        let db = self.db.lock().unwrap();
        let Ok(mut st) = db.prepare("SELECT id, date, kind, counts, who, what, how, note FROM activities ORDER BY date, id") else { return vec![] };
        let s = |r: &Row, i: usize| r.get::<_, Option<String>>(i).ok().flatten().unwrap_or_default();
        st.query_map([], |r| Ok(Activity { id: r.get(0)?, date: s(r, 1), kind: s(r, 2), counts: r.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0, who: s(r, 4), what: s(r, 5), how: s(r, 6), note: s(r, 7) }))
            .map(|it| it.filter_map(Result::ok).collect()).unwrap_or_default()
    }

    pub fn delete_activity(&self, id: i64) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute("DELETE FROM activities WHERE id=?", [id]).map(|_| ())
    }

    pub fn save_apply_mail(&self, id: &str, mail: &Value) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute("UPDATE jobs SET apply_mail=? WHERE id=?", params![mail.to_string(), id]).map(|_| ())
    }

    pub fn set_letter(&self, id: &str, letter: &str) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute("UPDATE jobs SET letter=? WHERE id=?", params![letter, id]).map(|_| ())
    }

    pub fn save_prep(&self, id: &str, prep: &Value) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute("UPDATE jobs SET prep=?, prep_at=? WHERE id=?", params![prep.to_string(), now(), id]).map(|_| ())
    }

    pub fn save_cv(&self, id: &str, cv: &Value) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute("UPDATE jobs SET cv_json=?, cv_at=? WHERE id=?", params![cv.to_string(), now(), id]).map(|_| ())
    }

    pub fn save_description(&self, id: &str, text: &str) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute("UPDATE jobs SET description=? WHERE id=?", params![text, id]).map(|_| ())
    }

    pub fn get_json(&self, key: &str) -> Option<Value> {
        let db = self.db.lock().unwrap();
        let v: String = db.query_row("SELECT value FROM kv WHERE key=?", [key], |r| r.get(0)).ok()?;
        serde_json::from_str(&v).ok()
    }

    pub fn set_json(&self, key: &str, value: &Value) -> rusqlite::Result<()> {
        self.db.lock().unwrap().execute(
            "INSERT INTO kv(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value.to_string()]).map(|_| ())
    }

    pub fn save_ai(&self, id: &str, result: &Value) -> rusqlite::Result<()> {
        let js = result.to_string();
        self.db.lock().unwrap().execute("UPDATE jobs SET ai_json=?, ai_at=?, ai_score=? WHERE id=?", params![js, now(), ai_score(&js), id]).map(|_| ())
    }
}

#[derive(Debug, Clone)]
pub struct StageEvent { pub job_id: String, pub stage: String, pub at: String }

#[derive(Debug, Clone)]
pub struct Activity { pub id: i64, pub date: String, pub kind: String, pub counts: bool, pub who: String, pub what: String, pub how: String, pub note: String }

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts { pub inbox: i64, pub new: i64, pub filtered: i64, pub hidden: i64, pub mine: i64, pub watched: i64 }

fn ai_score(ai_json: &str) -> Option<i64> {
    let v: Value = serde_json::from_str(ai_json).ok()?;
    let n = v.get("score")?;
    let n = n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).or_else(|| n.as_str()?.trim().parse().ok())?;
    Some(n.clamp(0, 100))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, score: i64, status: &str) -> Job {
        Job { id: id.into(), title: format!("Tjänst {id}"), employer: "Acme".into(), city: "Helsingborg".into(),
              status: status.into(), score, ..Default::default() }
    }

    fn store_with(jobs: &[Job]) -> Store {
        let s = Store::in_memory().unwrap();
        let run = s.start_run().unwrap();
        s.finish_run(run, jobs, 0).unwrap();
        s
    }

    #[test]
    fn hidden_ad_leaves_inbox_and_shows_under_dolda() {
        let s = store_with(&[job("a", 50, "BEHÅLL"), job("b", 60, "BEHÅLL")]);
        s.set_user_state("a", "dold").unwrap();
        let inbox: Vec<_> = s.list_jobs("hitta", "", "").unwrap().into_iter().map(|j| j.id).collect();
        let dolda: Vec<_> = s.list_jobs("hitta", "", "dolda").unwrap().into_iter().map(|j| j.id).collect();
        assert_eq!(inbox, ["b"]);
        assert_eq!(dolda, ["a"]);
        assert_eq!(s.counts().unwrap().hidden, 1);
    }

    #[test]
    fn revert_stage_leaves_no_trace() {
        let s = store_with(&[job("a", 50, "BEHÅLL")]);
        s.set_user_state("a", "sökt").unwrap();
        s.revert_stage("a", "").unwrap();
        assert_eq!(s.get_job("a").unwrap().unwrap().user_state, "");
        let n: i64 = s.db.lock().unwrap().query_row("SELECT COUNT(*) FROM stage_events", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn ai_score_overrides_rule_score_and_orders_list() {
        let s = store_with(&[job("a", 90, "BEHÅLL"), job("b", 40, "BEHÅLL")]);
        s.save_ai("b", &serde_json::json!({"score": 95})).unwrap();
        let ids: Vec<_> = s.list_jobs("hitta", "", "").unwrap().into_iter().map(|j| (j.id, j.score, j.scored_by_ai)).collect();
        assert_eq!(ids, [("b".into(), 95, true), ("a".into(), 90, false)]);
    }

    #[test]
    fn my_list_orders_furthest_stage_first() {
        let s = store_with(&[job("a", 50, "BEHÅLL"), job("b", 50, "BEHÅLL"), job("c", 50, "BEHÅLL")]);
        s.set_user_state("a", "intresserad").unwrap();
        s.set_user_state("b", "intervju").unwrap();
        s.set_user_state("c", "dold").unwrap();
        let ids: Vec<_> = s.list_jobs("lista", "", "").unwrap().into_iter().map(|j| j.id).collect();
        assert_eq!(ids, ["b", "a"]);
    }

    #[test]
    fn watch_list_flags_and_unflags_ads() {
        let s = store_with(&[Job { id: "a".into(), employer: "Axis Communications AB".into(), status: "BEHÅLL".into(), ..Default::default() }]);
        assert_eq!(s.apply_watch_list(&["Axis Communications".to_string()]).unwrap(), 1);
        assert_eq!(s.get_job("a").unwrap().unwrap().watched, "Axis Communications");
        assert_eq!(s.apply_watch_list(&[]).unwrap(), 0);
        assert_eq!(s.get_job("a").unwrap().unwrap().watched, "");
    }

    #[test]
    fn rescue_keeps_ad_out_of_filtered() {
        let mut j = job("a", 10, "TA BORT");
        j.filtered = "Fel yrkesområde".into();
        let s = store_with(&[j.clone()]);
        assert_eq!(s.list_jobs("hitta", "", "utsorterade").unwrap().len(), 1);
        s.rescue("a").unwrap();
        let run = s.start_run().unwrap();
        s.finish_run(run, &[j], 0).unwrap();
        assert_eq!(s.list_jobs("hitta", "", "utsorterade").unwrap().len(), 0);
        assert_eq!(s.list_jobs("hitta", "", "").unwrap().len(), 1);
    }
}
