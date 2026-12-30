//! Figures for the overview page, computed from the history of stage changes (`stage_events`) and Gmail replies.
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime};
use std::collections::HashMap;

use crate::store::{JobRow, StageEvent};

/// A stage that means the application was sent.
pub const APPLIED: [&str; 4] = ["sökt", "intervju", "erbjudande", "avslag"];
/// A stage that means the company answered.
pub const RESPONSES: [&str; 3] = ["intervju", "erbjudande", "avslag"];
/// Automatic confirmations do not count as answers.
pub const REAL_REPLY_KINDS: [&str; 4] = ["intervjuinbjudan", "avslag", "fråga", "erbjudande"];
pub const WEEKS: i64 = 8;
/// A stage change soon after the application is most likely a correction, not an answer from the company.
const CORRECTION_WINDOW_MIN: i64 = 30;

pub fn parse_dt(stamp: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M:%S").ok()
        .or_else(|| NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M:%S%.f").ok())
        .or_else(|| NaiveDate::parse_from_str(stamp, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)))
}

fn date_dt(d: &str) -> Option<NaiveDateTime> { NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().and_then(|x| x.and_hms_opt(0, 0, 0)) }

pub fn monday(d: NaiveDate) -> NaiveDate { d - Duration::days(d.weekday().num_days_from_monday() as i64) }

/// When the application was sent: the date given in the ad, else Gmail's confirmation if it is older than what was marked,
/// else when Sökt was marked.
pub fn effective_applied_at(job: Option<&JobRow>, event_at: NaiveDateTime) -> NaiveDateTime {
    let Some(job) = job else { return event_at };
    if !job.applied_at.is_empty() { if let Some(d) = date_dt(&job.applied_at) { return d; } }
    let conf = job.mail.as_ref().filter(|m| m["kind"] == "bekräftelse").and_then(|m| date_dt(m["date"].as_str().unwrap_or("")));
    match conf { Some(c) if c < event_at => c, _ => event_at }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Week { pub start: NaiveDate, pub week: u32, pub count: usize }

#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    pub applied: usize, pub last7: usize, pub last30: usize, pub responded: usize, pub response_rate: Option<f64>, pub median_days: Option<f64>,
    pub interviews: usize, pub offers: usize, pub rejected: usize, pub waiting: usize, pub weeks: Vec<Week>,
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() { return None; }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

/// `events` in time order; `jobs`: id -> ad row.
pub fn compute(events: &[StageEvent], jobs: &HashMap<String, JobRow>, today: Option<NaiveDate>) -> Stats {
    let today = today.unwrap_or_else(|| Local::now().date_naive());
    let mut by_job: Vec<(String, Vec<(String, NaiveDateTime)>)> = vec![];
    for e in events {
        let Some(at) = parse_dt(&e.at) else { continue };
        match by_job.iter_mut().find(|(id, _)| *id == e.job_id) { Some((_, v)) => v.push((e.stage.clone(), at)), None => by_job.push((e.job_id.clone(), vec![(e.stage.clone(), at)])) }
    }
    let mut applied: Vec<NaiveDateTime> = vec![];
    let (mut response_days, mut responded, mut interviews, mut offers, mut rejected, mut waiting) = (vec![], 0, 0, 0, 0, 0);
    for (job_id, evs) in &by_job {
        let Some((_, event_at)) = evs.iter().find(|(s, _)| APPLIED.contains(&s.as_str())).cloned() else { continue };
        let job = jobs.get(job_id);
        let applied_at = effective_applied_at(job, event_at);
        applied.push(applied_at);
        // first answer: a later change to interview/offer/rejection, or a real mail reply
        let step_responses: Vec<NaiveDateTime> = evs.iter().filter(|(s, t)| RESPONSES.contains(&s.as_str()) && *t > event_at).map(|(_, t)| *t).collect();
        let mut candidates = step_responses.clone();
        if let Some(m) = job.and_then(|j| j.mail.as_ref()).filter(|m| REAL_REPLY_KINDS.contains(&m["kind"].as_str().unwrap_or(""))) {
            if let Some(md) = parse_dt(m["date"].as_str().unwrap_or("")) { if md.date() >= applied_at.date() { candidates.push(md); } }
        }
        if !candidates.is_empty() {
            responded += 1;
            let first = *candidates.iter().min().unwrap();
            let only_correction = !step_responses.is_empty() && first == *step_responses.iter().min().unwrap()
                && first - event_at < Duration::minutes(CORRECTION_WINDOW_MIN) && candidates.len() == step_responses.len();
            if !only_correction { response_days.push(((first - applied_at).num_milliseconds() as f64 / 86_400_000.0).max(0.0)); }
        }
        let stages: Vec<&str> = evs.iter().map(|(s, _)| s.as_str()).collect();
        interviews += stages.contains(&"intervju") as usize;
        offers += stages.contains(&"erbjudande") as usize;
        rejected += stages.contains(&"avslag") as usize;
        if candidates.is_empty() && job.is_some_and(|j| j.user_state == "sökt") { waiting += 1; }
    }
    let week_start = monday(today);
    let weeks = (0..WEEKS).rev().map(|i| {
        let ws = week_start - Duration::weeks(i);
        Week { start: ws, week: ws.iso_week().week(), count: applied.iter().filter(|t| ws <= t.date() && t.date() < ws + Duration::days(7)).count() }
    }).collect();
    let n = applied.len();
    Stats {
        applied: n, last7: applied.iter().filter(|t| (today - t.date()).num_days() < 7).count(), last30: applied.iter().filter(|t| (today - t.date()).num_days() < 30).count(),
        responded, response_rate: (n > 0).then(|| responded as f64 / n as f64), median_days: median(&mut response_days), interviews, offers, rejected, waiting, weeks,
    }
}

#[derive(Debug, Clone)]
pub struct TodoItem { pub job_id: String, pub title: String, pub employer: String, pub kind: &'static str, pub text: String }

/// What needs doing now: an unread reply, a follow-up, a last application day. Most urgent first.
pub fn todo_items(jobs_in_list: &[JobRow], follow_up_days: i64, deadline_alerts: bool, today: NaiveDate) -> Vec<TodoItem> {
    let mut items: Vec<TodoItem> = vec![];
    for job in jobs_in_list {
        let mk = |kind: &'static str, text: String| TodoItem { job_id: job.id.clone(), title: job.title.clone(), employer: job.employer.clone(), kind, text };
        if let Some(m) = job.mail.as_ref().filter(|m| job.mail_new && m["kind"] != "bekräftelse") {
            let summary: String = m["summary"].as_str().unwrap_or("").chars().take(90).collect();
            items.push(mk("mail", format!("Nytt svar i Gmail ({}): {summary}", m["kind"].as_str().unwrap_or(""))));
            continue;
        }
        if let Some((k, text)) = crate::reminders::reminder_for(job, today, follow_up_days, deadline_alerts) {
            items.push(mk(if k == crate::reminders::Kind::Deadline { "deadline" } else { "followup" }, text));
        }
    }
    let rank = |k: &str| match k { "mail" => 0, "deadline" => 1, _ => 2 };
    items.sort_by_key(|i| rank(i.kind));       // stable
    items
}

pub fn percent(v: Option<f64>) -> String { v.map(|x| format!("{} %", (x * 100.0).round_ties_even() as i64)).unwrap_or_else(|| "–".into()) }

pub fn days_text(v: Option<f64>) -> String {
    match v {
        None => "–".into(),
        Some(x) if x < 1.0 => "mindre än en dag".into(),
        Some(x) => { let r = x.round_ties_even() as i64; if r == 1 { "1 dag".into() } else { format!("{r} dagar") } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(job: &str, stage: &str, at: &str) -> StageEvent { StageEvent { job_id: job.into(), stage: stage.into(), at: at.into() } }
    fn d(s: &str) -> NaiveDate { NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap() }

    #[test]
    fn applications_responses_and_waiting_are_counted() {
        let events = vec![ev("a", "sökt", "2026-12-01T09:00:00"), ev("a", "intervju", "2026-12-05T09:00:00"), ev("b", "sökt", "2026-12-02T09:00:00"),
                          ev("c", "intresserad", "2026-12-02T09:00:00"), ev("d", "sökt", "2026-12-03T09:00:00"), ev("d", "avslag", "2026-12-03T09:10:00")];
        let mut jobs = HashMap::new();
        for (id, state) in [("a", "intervju"), ("b", "sökt"), ("c", "intresserad"), ("d", "avslag")] { jobs.insert(id.to_string(), JobRow { id: id.into(), user_state: state.into(), ..Default::default() }); }
        let s = compute(&events, &jobs, Some(d("2026-12-10")));
        assert_eq!((s.applied, s.responded, s.interviews, s.rejected, s.waiting), (3, 2, 1, 1, 1));
        assert_eq!(s.median_days, Some(4.0), "d's quick change is a correction and is left out of the median");
        assert_eq!(s.weeks.len(), 8);
        assert_eq!(s.weeks.iter().map(|w| w.count).sum::<usize>(), 3);
    }

    #[test]
    fn the_date_given_in_the_ad_wins_then_gmail_confirmation() {
        let at = parse_dt("2026-12-05T10:00:00").unwrap();
        let mut j = JobRow { applied_at: "2026-12-01".into(), ..Default::default() };
        assert_eq!(effective_applied_at(Some(&j), at).date(), d("2026-12-01"));
        j.applied_at.clear();
        j.mail = Some(serde_json::json!({"kind": "bekräftelse", "date": "2026-12-03"}));
        assert_eq!(effective_applied_at(Some(&j), at).date(), d("2026-12-03"));
        j.mail = Some(serde_json::json!({"kind": "bekräftelse", "date": "2026-12-09"}));
        assert_eq!(effective_applied_at(Some(&j), at), at, "a confirmation later than the mark is ignored");
    }

    #[test]
    fn texts() {
        assert_eq!((percent(None).as_str(), percent(Some(0.456)).as_str()), ("–", "46 %"));
        assert_eq!((days_text(Some(0.4)).as_str(), days_text(Some(1.2)).as_str(), days_text(Some(2.5)).as_str(), days_text(None).as_str()), ("mindre än en dag", "1 dag", "2 dagar", "–"));
        assert_eq!(monday(d("2026-12-30")), d("2026-12-28"));
    }
}
