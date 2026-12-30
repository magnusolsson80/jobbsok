//! Parses a saved feed with the Rust parser. Usage: careers_parse <system> <file> [company]; prints the postings as JSON.
use jobbsok_core::careers::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let body = std::fs::read(&a[2]).unwrap();
    let json = || serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    let posts = match a[1].as_str() {
        "teamtailor" => parse_teamtailor(&body).unwrap(), "personio" => parse_personio(&body).unwrap(), "varbi" => parse_varbi(&body).unwrap(),
        "greenhouse" => parse_greenhouse(&json()), "lever" => parse_lever(&json()), "ashby" => parse_ashby(&json()),
        "smartrecruiters" => parse_smartrecruiters(&json(), a.get(3).map(String::as_str).unwrap_or("")),
        _ => panic!("system"),
    };
    let out: Vec<_> = posts.iter().map(|p| serde_json::json!({"title": p.title, "url": p.url, "description": p.description, "html": p.html, "location": p.location, "remote": p.remote, "published": p.published})).collect();
    println!("{}", serde_json::to_string(&out).unwrap());
}
