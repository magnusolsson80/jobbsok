//! Reminders: time to follow up an application, and the last application day for ads marked interesting.
use chrono::{NaiveDate, NaiveDateTime};

use crate::store::JobRow;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind { FollowUp, Deadline }

fn days_since(stamp: &str, today: NaiveDate) -> Option<i64> {
    let d = NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M:%S").map(|d| d.date())
        .or_else(|_| NaiveDate::parse_from_str(&stamp.chars().take(10).collect::<String>(), "%Y-%m-%d")).ok()?;
    Some((today - d).num_days())
}

/// The reminder due for this ad today, if any.
pub fn reminder_for(job: &JobRow, today: NaiveDate, follow_up_days: i64, deadline_alerts: bool) -> Option<(Kind, String)> {
    // A reply exists: no follow-up is needed.
    if job.user_state == "sökt" && follow_up_days > 0 && job.mail.is_none() {
        let days = days_since(&job.stage_at, today)?;
        let snoozed = job.remind_after.as_str() > today.format("%Y-%m-%d").to_string().as_str();
        if days >= follow_up_days && !snoozed { return Some((Kind::FollowUp, format!("Du sökte för {days} dagar sedan. Dags att följa upp?"))); }
    }
    if job.user_state == "intresserad" && deadline_alerts && !job.deadline.is_empty() {
        let left = (NaiveDate::parse_from_str(&job.deadline, "%Y-%m-%d").ok()? - today).num_days();
        match left {
            0 => return Some((Kind::Deadline, "Sista ansökningsdag är idag och du har inte sökt.".into())),
            1 => return Some((Kind::Deadline, "Sista ansökningsdag är imorgon och du har inte sökt.".into())),
            _ => {}
        }
    }
    None
}

pub fn due_reminders<'a>(jobs: &'a [JobRow], follow_up_days: i64, deadline_alerts: bool, today: NaiveDate) -> Vec<(&'a JobRow, Kind, String)> {
    jobs.iter().filter_map(|j| reminder_for(j, today, follow_up_days, deadline_alerts).map(|(k, t)| (j, k, t))).collect()
}

/// Lines for the morning notification.
pub fn summary_lines(due: &[(&JobRow, Kind, String)], today: NaiveDate) -> Vec<String> {
    due.iter().map(|(job, kind, _)| {
        let who = if job.employer.is_empty() { job.title.clone() } else { format!("{} ({})", job.title, job.employer) };
        match kind {
            Kind::FollowUp => format!("Följ upp: {who} – sökt för {} dagar sedan", days_since(&job.stage_at, today).unwrap_or(0)),
            Kind::Deadline => {
                let left = NaiveDate::parse_from_str(&job.deadline, "%Y-%m-%d").map(|d| (d - today).num_days()).unwrap_or(0);
                format!("{}: {who}", if left == 0 { "Sista dag idag" } else { "Sista dag imorgon" })
            }
        }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate { NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap() }
    fn job(state: &str) -> JobRow { JobRow { id: "a".into(), title: "Linux".into(), employer: "Acme".into(), user_state: state.into(), ..Default::default() } }

    #[test]
    fn follow_up_after_the_set_number_of_days() {
        let mut j = job("sökt");
        j.stage_at = "2026-12-01T09:00:00".into();
        assert!(reminder_for(&j, d("2026-12-07"), 7, true).is_none());
        let (k, t) = reminder_for(&j, d("2026-12-08"), 7, true).unwrap();
        assert_eq!(k, Kind::FollowUp);
        assert!(t.contains("7 dagar"));
        assert!(reminder_for(&j, d("2026-12-08"), 0, true).is_none(), "0 = off");
    }

    #[test]
    fn snooze_and_existing_reply_silence_the_follow_up() {
        let mut j = job("sökt");
        j.stage_at = "2026-12-01T09:00:00".into();
        j.remind_after = "2026-12-10".into();
        assert!(reminder_for(&j, d("2026-12-09"), 7, true).is_none());
        assert!(reminder_for(&j, d("2026-12-10"), 7, true).is_some());
        j.mail = Some(serde_json::json!({"kind": "avslag"}));
        assert!(reminder_for(&j, d("2026-12-20"), 7, true).is_none());
    }

    #[test]
    fn deadline_reminders_only_for_interested_ads_today_or_tomorrow() {
        let mut j = job("intresserad");
        j.deadline = "2026-12-20".into();
        assert!(reminder_for(&j, d("2026-12-18"), 7, true).is_none());
        assert!(reminder_for(&j, d("2026-12-19"), 7, true).unwrap().1.contains("imorgon"));
        assert!(reminder_for(&j, d("2026-12-20"), 7, true).unwrap().1.contains("idag"));
        assert!(reminder_for(&j, d("2026-12-20"), 7, false).is_none());
        j.user_state = "sökt".into();
        j.stage_at = "2026-12-19T09:00:00".into();
        assert!(reminder_for(&j, d("2026-12-20"), 7, true).is_none());
    }

    #[test]
    fn summary_lines_read_well() {
        let mut j = job("sökt");
        j.stage_at = "2026-12-01T09:00:00".into();
        let jobs = [j];
        let due = due_reminders(&jobs, 7, true, d("2026-12-09"));
        assert_eq!(summary_lines(&due, d("2026-12-09")), ["Följ upp: Linux (Acme) – sökt för 8 dagar sedan"]);
    }
}
