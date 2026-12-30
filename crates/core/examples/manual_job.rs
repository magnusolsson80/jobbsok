//! Reads JSON lines {title,employer,city,url,text,deadline}; prints the resulting manual ad as JSON, for comparing with Python.
use jobbsok_core::{config::Config, manual::make_manual_job, rules::Rules};
use std::io::BufRead;
fn main() {
    let (cfg, rules) = (Config::default(), Rules::defaults());
    for line in std::io::stdin().lock().lines() {
        let v: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        let g = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let j = make_manual_job(&g("title"), &g("employer"), &g("city"), &g("url"), &g("text"), &g("deadline"), &cfg, &rules);
        println!("{}", serde_json::json!({"id": j.id, "title": j.title, "status": j.status, "reason": j.reason, "score": j.score, "geo": j.geo, "desc": j.description, "fmt": j.description_fmt, "apply": j.apply_json}));
    }
}
