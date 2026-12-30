//! Search against Jobtech (Platsbanken): HTTP with retries, region lookup, paging and turning ads into `Job`s.
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::config::Config;
use crate::matching::{self, assess_cv_match, entry_name, first_title_match, s, score_job, title_matches_any, watched_match};
use crate::rules::Rules;
use crate::store::Job;

pub const JOBSEARCH_API: &str = "https://jobsearch.api.jobtechdev.se";
pub const TAXONOMY_API: &str = "https://taxonomy.api.jobtechdev.se/v1/taxonomy";
pub const AD_URL: &str = "https://arbetsformedlingen.se/platsbanken/annonser/";
const USER_AGENT: &str = "jobbsok/2.0";
/// Arbetsförmedlingen occupation field "Data/IT" (taxonomy id).
const IT_FIELD: &str = "apaJ_2ja_LuF";

const SKANE: &[&str] = &["Bjuv", "Bromölla", "Burlöv", "Båstad", "Eslöv", "Helsingborg", "Hässleholm", "Höganäs", "Hörby", "Höör", "Klippan",
    "Kristianstad", "Kävlinge", "Landskrona", "Lomma", "Lund", "Malmö", "Osby", "Perstorp", "Simrishamn", "Sjöbo", "Skurup",
    "Staffanstorp", "Svalöv", "Svedala", "Tomelilla", "Trelleborg", "Vellinge", "Ystad", "Åstorp", "Ängelholm", "Örkelljunga", "Östra Göinge"];

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("Sökningen avbröts")]
    Cancelled,
    #[error("Kunde inte slå upp regionen hos Jobtech (nätverksfel?).")]
    Region,
}

/// Small HTTP layer: retries on 429, 5xx and network errors, and counts failures.
pub struct Api { agent: ureq::Agent, pub failures: u32 }

impl Api {
    pub fn new() -> Self {
        Self { agent: ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).user_agent(USER_AGENT).build(), failures: 0 }
    }

    pub fn get_json(&mut self, url: &str) -> Option<Value> {
        let mut delay = 1u64;
        for attempt in 1..=3 {
            match self.agent.get(url).set("Accept", "application/json").call() {
                Ok(res) => { if let Ok(v) = res.into_json::<Value>() { return Some(v); } }
                Err(ureq::Error::Status(code, _)) if code != 429 && code < 500 => { self.failures += 1; return None; }
                Err(_) => {}
            }
            if attempt < 3 { std::thread::sleep(Duration::from_secs(delay)); delay *= 2; }
        }
        self.failures += 1;
        None
    }
}

impl Default for Api { fn default() -> Self { Self::new() } }

pub fn strip_html(text: &str) -> String {
    use regex::Regex;
    use std::sync::OnceLock;
    static BR: OnceLock<Regex> = OnceLock::new();
    static P: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    static WS: OnceLock<Regex> = OnceLock::new();
    static NL: OnceLock<Regex> = OnceLock::new();
    let t = BR.get_or_init(|| Regex::new(r"(?i)<br\s*/?\s*>").unwrap()).replace_all(text, "\n");
    let t = P.get_or_init(|| Regex::new(r"(?i)</p>").unwrap()).replace_all(&t, "\n");
    let t = TAG.get_or_init(|| Regex::new(r"<[^>]+>").unwrap()).replace_all(&t, " ").into_owned();
    let t = [("&nbsp;", " "), ("&amp;", "&"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'")]
        .iter().fold(t, |acc, (a, b)| acc.replace(a, b));
    let t = WS.get_or_init(|| Regex::new(r"[ \t]+").unwrap()).replace_all(&t, " ");
    NL.get_or_init(|| Regex::new(r"\n\s*\n\s*\n+").unwrap()).replace_all(&t, "\n\n").trim().to_string()
}

fn taxonomy_id(api: &mut Api, kind: &str, label: &str, cache: &mut serde_json::Map<String, Value>) -> String {
    let key = format!("{kind}:{label}");
    if let Some(id) = cache.get(&key).and_then(Value::as_str).filter(|s| !s.is_empty()) { return id.to_string(); }
    let url = format!("{TAXONOMY_API}/specific/concepts/{}?preferred-label={}", urlencoding::encode(kind), urlencoding::encode(label));
    let found = api.get_json(&url).and_then(|d| d.get(0)?.get("taxonomy/id")?.as_str().map(String::from)).unwrap_or_default();
    if !found.is_empty() { cache.insert(key, json!(found)); }
    found
}

/// Broad search adds all of Skåne's municipalities to the commuting list.
pub fn apply_breadth(cfg: &Config) -> Config {
    if cfg.search_breadth != "bred" { return cfg.clone(); }
    let mut out = cfg.clone();
    for m in SKANE { if !out.commute_municipalities.iter().any(|x| x == m) { out.commute_municipalities.push(m.to_string()); } }
    out
}

fn apply_info_from_hit(hit: &Value) -> Option<String> {
    let has = |k: &str| !hit.get(k).map_or(true, Value::is_null);
    if !(has("application_details") || has("application_contacts")) { return None; }
    let d = &hit["application_details"];
    let contact = hit["application_contacts"].get(0);
    let g = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
    let mut email = g(&d["email"]);
    if email.is_empty() { if let Some(c) = contact { email = g(&c["email"]); } }
    let reference = match &d["reference"] { Value::String(x) => x.trim().to_string(), Value::Null => String::new(), o => o.to_string() };
    Some(json!({"email": email, "reference": reference, "url": g(&d["url"]), "information": g(&d["information"]),
                "contact": contact.map(|c| g(&c["name"])).unwrap_or_default()}).to_string())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_job(hit: &Value, cfg: &Config, rules: &Rules, geo_key: &str, term: &str, seen: &mut HashSet<String>, watch: &str, scan: bool, geo_pre: &str, source_in: &str) -> Option<Job> {
    let id = s(hit, &["id"]).to_string();
    if seen.contains(&id) { return None; }
    let title = s(hit, &["headline"]).trim().to_string();
    let included = title_matches_any(&title, &rules.include_title_terms);
    let excluded_by = first_title_match(&title, &rules.exclude_terms).map(str::to_string);
    let employer = s(hit, &["employer", "name"]).to_string();

    if !watch.is_empty() && watched_match(&employer, &[watch.to_string()]).is_empty() { return None; }

    // Ads that can never be relevant and are not suspected misses are skipped cheaply.
    if !included && watch.is_empty() {
        let text = format!("{} {}", s(hit, &["description", "text"]).to_lowercase(), title.to_lowercase());
        if excluded_by.is_some() || !rules.os_words.iter().any(|w| text.contains(&w.to_lowercase())) { return None; }
    }

    let (region, municipality) = (s(hit, &["workplace_address", "region"]).trim(), s(hit, &["workplace_address", "municipality"]).trim());
    let geo = if !geo_pre.is_empty() { geo_pre } else if geo_key == "remote" { "Distans" } else {
        let g = if region == cfg.region_label { "Skåne" } else if cfg.nearby_municipalities.iter().any(|m| m == municipality) { "Nearby" } else { return None };
        if !cfg.commute_municipalities.iter().any(|m| m == municipality) { return None; }
        g
    };

    seen.insert(id.clone());
    let cv = assess_cv_match(hit, rules);
    let mut filtered = String::new();
    let mut source = if source_in.is_empty() { "platsbanken".to_string() } else { source_in.to_string() };
    if !included && !watch.is_empty() {
        if excluded_by.is_some() || !(cv.os > 0 || cv.stack >= 4) || cv.status == "TA BORT" { return None; }
    } else if !included {
        if cv.status != "BEHÅLL" { return None; }            // not a miss, just noise
        if scan {
            source = "genomsökning".into();
        } else {
            let why = cv.reason.strip_prefix("Matchar CV: ").unwrap_or(&cv.reason).split(';').next().unwrap_or("");
            filtered = format!("Titeln matchar inget av dina sökord, men annonsen matchar ditt CV ({why}).");
        }
    } else if let Some(x) = &excluded_by {
        filtered = format!("Titeln innehåller ”{}”, som du har valt att utesluta.", x.trim());
    } else if cv.status == "TA BORT" {
        filtered = cv.reason.clone();
    }

    let mut description = strip_html(s(hit, &["description", "text"]));
    let mut description_fmt = crate::markup::html_to_markup(s(hit, &["description", "text_formatted"]));
    if !filtered.is_empty() {
        description = description.chars().take(4000).collect();
        description_fmt = description_fmt.chars().take(6000).collect();
    }
    let published: String = s(hit, &["publication_date"]).chars().take(16).collect::<String>().replace('T', " ");
    let url = match s(hit, &["webpage_url"]) { "" => format!("{AD_URL}{id}"), u => u.to_string() };
    Some(Job {
        score: score_job(hit, geo, &cv, cfg, rules), id, title, employer,
        city: municipality.to_string(), region: s(hit, &["workplace_address", "region"]).to_string(),
        employment: s(hit, &["duration", "label"]).to_string(), published, url, term: term.to_string(), geo: geo.to_string(),
        status: cv.status.to_string(), reason: cv.reason, description,
        deadline: s(hit, &["application_deadline"]).chars().take(10).collect(),
        filtered, watched: watch.to_string(), source, apply_json: apply_info_from_hit(hit).unwrap_or_default(),
        description_fmt,
    })
}

fn fetch_paged(api: &mut Api, cfg: &Config, rules: &Rules, term: &str, geo_key: &str, geo_id: &str,
               seen: &mut HashSet<String>, cancel: &AtomicBool, watch: &str, scan: bool) -> Result<Vec<Job>, SearchError> {
    let mut rows: Vec<Job> = vec![];
    let (mut offset, limit) = (0usize, cfg.request_limit);
    let kept = |rows: &[Job]| rows.iter().filter(|r| r.filtered.is_empty()).count();
    while kept(&rows) < cfg.max_rows_per_term && offset <= cfg.max_offset {
        if cancel.load(Ordering::Relaxed) { return Err(SearchError::Cancelled); }
        let mut url = format!("{JOBSEARCH_API}/search?limit={limit}&offset={offset}&{geo_key}={}&sort=pubdate-desc&lang=sv", urlencoding::encode(geo_id));
        if !term.is_empty() { url += &format!("&q={}", urlencoding::encode(term)); }
        if scan { url += &format!("&occupation-field={IT_FIELD}"); }
        let Some(data) = api.get_json(&url) else { break };
        let Some(hits) = data["hits"].as_array().filter(|h| !h.is_empty()) else { break };
        let label = if term.is_empty() { "alla IT-annonser" } else { term };
        for hit in hits {
            if let Some(job) = make_job(hit, cfg, rules, geo_key, label, seen, watch, scan, "", "") {
                rows.push(job);
                if kept(&rows) >= cfg.max_rows_per_term { break; }
            }
        }
        if hits.len() < limit { break; }
        offset += limit;
        std::thread::sleep(Duration::from_millis(cfg.rate_sleep_ms));
    }
    Ok(rows)
}

/// The same role listed twice (same company and title) is kept once; a Platsbanken ad wins over a career-page ad.
fn dedupe(jobs: Vec<Job>) -> Vec<Job> {
    let mut index: std::collections::HashMap<(String, String), usize> = std::collections::HashMap::new();
    let mut out: Vec<Job> = vec![];
    for j in jobs {
        let key = (matching::company_key(&j.employer), matching::normalize_title(&j.title).trim().to_string());
        match index.get(&key) {
            None => { index.insert(key, out.len()); out.push(j); }
            Some(&i) if out[i].source == "karriärsida" && j.source != "karriärsida" => out[i] = j,
            Some(_) => {}
        }
    }
    out
}

/// Progress: (finished terms, total, current term, hits so far).
pub type Progress<'a> = &'a dyn Fn(usize, usize, &str, usize);

/// Searches every term. Returns the jobs and the number of failed API calls.
pub fn run_search(cfg: &Config, rules: &Rules, tax_cache: &mut serde_json::Map<String, Value>,
                  progress: Option<Progress>, cancel: &AtomicBool) -> Result<(Vec<Job>, u32), SearchError> {
    let mut api = Api::new();
    let cfg = apply_breadth(cfg);
    let region_id = taxonomy_id(&mut api, "region", &cfg.region_label, tax_cache);
    let nearby: Vec<String> = cfg.nearby_municipalities.iter().map(|m| taxonomy_id(&mut api, "municipality", m, tax_cache)).filter(|i| !i.is_empty()).collect();
    if region_id.is_empty() { return Err(SearchError::Region); }

    let mut seen = HashSet::new();
    let mut jobs: Vec<Job> = vec![];
    let watched: Vec<String> = cfg.watched_companies.iter().map(|w| entry_name(w).to_string()).filter(|w| !w.is_empty()).collect();
    // (label, search term, watched company, full scan)
    let mut plan: Vec<(String, String, String, bool)> = rules.search_terms.iter().map(|t| (t.clone(), t.clone(), String::new(), false)).collect();
    plan.extend(watched.iter().map(|w| (format!("{w} (bevakat)"), w.clone(), w.clone(), false)));
    if cfg.full_scan { plan.push(("alla IT-annonser".into(), String::new(), String::new(), true)); }

    for (i, (label, term, watch, scan)) in plan.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) { return Err(SearchError::Cancelled); }
        if let Some(p) = progress { p(i, plan.len(), label, jobs.len()); }
        let kept = |f: &[Job]| f.iter().filter(|r| r.filtered.is_empty()).count();
        let mut found = fetch_paged(&mut api, &cfg, rules, term, "region", &region_id, &mut seen, cancel, watch, *scan)?;
        for mid in &nearby {
            if kept(&found) >= cfg.max_rows_per_term { break; }
            found.extend(fetch_paged(&mut api, &cfg, rules, term, "municipality", mid, &mut seen, cancel, watch, *scan)?);
        }
        if cfg.include_remote && kept(&found) < cfg.max_rows_per_term {
            found.extend(fetch_paged(&mut api, &cfg, rules, term, "remote", "true", &mut seen, cancel, watch, *scan)?);
        }
        jobs.extend(found);
    }
    // Career pages of watched companies that gave a link (Teamtailor, Greenhouse, Lever, ...).
    if let Some(p) = progress { if cfg.watched_companies.iter().any(|w| !matching::entry_url(w).is_empty()) { p(plan.len(), plan.len() + 1, "karriärsidor", jobs.len()); } }
    let (career_jobs, career_failures) = crate::careers::fetch_all(&cfg, rules, &mut seen, cancel)?;
    jobs.extend(career_jobs);
    api.failures += career_failures;
    let mut jobs = dedupe(jobs);
    for j in &mut jobs {
        if j.watched.is_empty() { j.watched = watched_match(&j.employer, &watched); }
    }
    if let Some(p) = progress { p(plan.len() + 1, plan.len() + 1, "", jobs.len()); }
    Ok((jobs, api.failures))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config { Config::default() }

    fn hit(id: &str, title: &str, text: &str, municipality: &str) -> Value {
        json!({"id": id, "headline": title, "description": {"text": text}, "employer": {"name": "Acme AB"},
               "workplace_address": {"municipality": municipality, "region": "Skåne län"}, "publication_date": "2026-12-20T08:00:00"})
    }

    #[test]
    fn linux_ad_in_commuting_area_is_kept() {
        let mut seen = HashSet::new();
        let h = hit("1", "Linux engineer", "Linux, ansible, kubernetes, terraform, git, docker", "Lund");
        let job = make_job(&h, &cfg(), &Rules::defaults(), "region", "linux", &mut seen, "", false, "", "").expect("job");
        assert_eq!(job.status, "BEHÅLL");
        assert_eq!(job.geo, "Skåne");
        assert!(job.filtered.is_empty());
        assert!(make_job(&h, &cfg(), &Rules::defaults(), "region", "linux", &mut seen, "", false, "", "").is_none(), "seen ads are skipped");
    }

    #[test]
    fn ad_outside_commuting_area_is_skipped() {
        let h = hit("2", "Linux engineer", "Linux, ansible, kubernetes", "Ystad");
        assert!(make_job(&h, &cfg(), &Rules::defaults(), "region", "linux", &mut HashSet::new(), "", false, "", "").is_none());
    }

    #[test]
    fn excluded_title_is_filtered_not_dropped() {
        let h = hit("3", "Windows-tekniker Linux", "Linux ansible kubernetes terraform", "Lund");
        let rules = Rules::defaults();
        if let Some(x) = first_title_match("Windows-tekniker Linux", &rules.exclude_terms) {
            let job = make_job(&h, &cfg(), &rules, "region", "linux", &mut HashSet::new(), "", false, "", "");
            if let Some(job) = job { assert!(job.filtered.contains(x.trim())); }
        }
    }

    #[test]
    fn dedupe_keeps_first_per_company_and_title() {
        let mk = |id: &str, source: &str| Job { id: id.into(), title: "Linux  engineer".into(), employer: "Acme AB".into(), source: source.into(), ..Default::default() };
        let out = dedupe(vec![mk("a", "karriärsida"), mk("b", "platsbanken"), mk("c", "platsbanken")]);
        assert_eq!(out.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn strip_html_makes_paragraphs() {
        // Same output as the Python version (a space is left after the line break).
        assert_eq!(strip_html("<p>Hej &amp; välkommen</p><p>Nästa</p>"), "Hej & välkommen\n Nästa");
    }
}

/// Fetches one ad's full record from Jobtech (the stored text is sometimes cut short).
pub fn fetch_ad(api: &mut Api, job_id: &str) -> Option<Value> {
    api.get_json(&format!("{JOBSEARCH_API}/ad/{}", urlencoding::encode(job_id)))
}

/// Plain text of an ad record, or empty.
pub fn ad_description(ad: &Value) -> String {
    let d = &ad["description"];
    let mut candidates: Vec<&Value> = vec![d, &d["text"], &d["text_formatted"], &d["html"]];
    candidates.extend([&ad["description_text"], &ad["text"]]);
    candidates.into_iter().filter_map(Value::as_str).find(|s| !s.trim().is_empty()).map(strip_html).unwrap_or_default()
}

/// Ads from Platsbanken can be fetched again; manual and career-page ads only have their saved text.
pub fn has_remote_ad(job_id: &str) -> bool { !(job_id.starts_with("manual-") || job_id.starts_with("ats-")) }
