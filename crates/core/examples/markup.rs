//! Reads JSON lines {"html","plain"} on stdin and prints {"html_md","plain_md"} for comparing with the Python converters.
use std::io::BufRead;
fn main() {
    for line in std::io::stdin().lock().lines() {
        let v: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        println!("{}", serde_json::json!({"html_md": jobbsok_core::markup::html_to_markup(v["html"].as_str().unwrap_or("")), "plain_md": jobbsok_core::markup::plain_to_markup(v["plain"].as_str().unwrap_or(""))}));
    }
}
