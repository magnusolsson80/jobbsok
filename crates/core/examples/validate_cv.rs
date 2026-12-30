//! Reads {"cv","result","lang"} JSON lines on stdin; prints {"result","warnings"} for comparing with the Python validator.
use std::io::BufRead;
fn main() {
    for line in std::io::stdin().lock().lines() {
        let v: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        let mut r = v["result"].as_object().unwrap().clone();
        let w = jobbsok_core::tailor::validate_cv(v["cv"].as_str().unwrap(), &mut r, v["lang"].as_str().unwrap());
        println!("{}", serde_json::json!({"result": r, "warnings": w}));
    }
}
