//! Reads JSON lines of Jobtech-style hits on stdin and prints status/score/reason, for comparing with the Python matcher.
use jobbsok_core::{config::Config, matching::{assess_cv_match, score_job}, rules::Rules};
use std::io::BufRead;

fn main() {
    let (cfg, rules) = (Config::default(), Rules::defaults());
    for line in std::io::stdin().lock().lines() {
        let hit: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        let geo = hit["geo"].as_str().unwrap_or("Skåne").to_string();
        let cv = assess_cv_match(&hit, &rules);
        let score = score_job(&hit, &geo, &cv, &cfg, &rules);
        println!("{}", serde_json::json!({"status": cv.status, "reason": cv.reason, "os": cv.os, "stack": cv.stack, "score": score}));
    }
}
