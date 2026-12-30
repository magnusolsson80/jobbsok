//! Career pages of watched companies. Reads the roles straight from the recruiting system's open feed, so jobs that are
//! never posted on Platsbanken show up too.
//! Supported (tried against real feeds in the Python app): Teamtailor, Greenhouse, SmartRecruiters, Personio, Ashby, Varbi
//! and Workday. Lever follows its documentation but has not been tried against a live company.
use chrono::DateTime;
use regex::Regex;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::config::Config;
use crate::jobtech::{make_job, strip_html, SearchError};
use crate::matching::{entry_name, entry_url};
use crate::rules::Rules;
use crate::store::Job;

const TT_NS: &str = "https://teamtailor.com/locations";
const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) jobbsok/2.0";
const MAX_DETAILS: usize = 60;          // at most this many detail calls per company and search
const MAX_BYTES: u64 = 8_000_000;

#[derive(Debug, Clone, Default)]
pub struct Posting {
    pub title: String, pub url: String, pub description: String, pub html: String, pub location: String,
    pub remote: bool, pub published: String,
    /// (system, url): the list has no description, fetch it from here for roles that may fit the place.
    pub detail: Option<(String, String)>,
    /// The feed has no place field (Varbi): look for a municipality in the text.
    pub locate_in_text: bool,
}

fn agent() -> ureq::Agent { ureq::AgentBuilder::new().timeout(Duration::from_secs(25)).user_agent(UA).build() }

fn get(url: &str, timeout: u64) -> Result<Vec<u8>, String> {
    let res = ureq::AgentBuilder::new().timeout(Duration::from_secs(timeout)).user_agent(UA).build().get(url)
        .set("Accept", "application/json, application/rss+xml, text/xml, */*").call().map_err(|e| e.to_string())?;
    let mut out = vec![];
    res.into_reader().take(MAX_BYTES).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn get_json(url: &str) -> Result<Value, String> { serde_json::from_slice(&get(url, 25)?).map_err(|e| e.to_string()) }

fn post_json(url: &str, payload: &Value) -> Result<Value, String> {
    let res = agent().post(url).set("Accept", "application/json").send_json(payload.clone()).map_err(|e| e.to_string())?;
    let mut out = vec![];
    res.into_reader().take(MAX_BYTES).read_to_end(&mut out).map_err(|e| e.to_string())?;
    serde_json::from_slice(&out).map_err(|e| e.to_string())
}

fn is_locale(s: &str) -> bool {
    let b: Vec<char> = s.chars().collect();
    let alpha = |c: &char| c.is_ascii_alphabetic();
    (b.len() == 2 && b.iter().all(alpha) && s.chars().all(|c| c.is_ascii_lowercase()))
        || (b.len() == 5 && (b[2] == '-' || b[2] == '_') && b[..2].iter().all(|c| c.is_ascii_lowercase()) && b[3..].iter().all(alpha))
}

/// (system, reference) when the link points at a known recruiting system. The reference is the feed address
/// (for Workday "host|tenant|site").
pub fn detect(link: &str) -> Option<(String, String)> {
    let u = url::Url::parse(&if link.contains("://") { link.to_string() } else { format!("https://{link}") }).ok()?;
    let host = u.host_str()?.to_lowercase();
    let parts: Vec<&str> = u.path().split('/').filter(|x| !x.is_empty()).collect();
    let first = parts.first().copied();
    let r = |a: &str, b: String| Some((a.to_string(), b));
    if host.ends_with(".teamtailor.com") { return r("teamtailor", format!("https://{host}/jobs.rss")); }
    if ["boards.greenhouse.io", "job-boards.greenhouse.io", "job-boards.eu.greenhouse.io"].contains(&host.as_str()) {
        return first.and_then(|f| r("greenhouse", format!("https://boards-api.greenhouse.io/v1/boards/{f}/jobs?content=true")));
    }
    if host == "jobs.lever.co" { return first.and_then(|f| r("lever", format!("https://api.lever.co/v0/postings/{f}?mode=json"))); }
    if host == "jobs.smartrecruiters.com" || host == "careers.smartrecruiters.com" { return first.and_then(|f| r("smartrecruiters", f.to_string())); }
    if host.ends_with(".jobs.personio.de") || host.ends_with(".jobs.personio.com") { return r("personio", format!("https://{host}/xml?language=en")); }
    if host == "jobs.ashbyhq.com" { return first.and_then(|f| r("ashby", format!("https://api.ashbyhq.com/posting-api/job-board/{f}"))); }
    if host.ends_with(".varbi.com") { return r("varbi", format!("https://{host}/what:rssfeed/")); }
    if host.ends_with(".myworkdayjobs.com") {
        let site = parts.iter().find(|x| !is_locale(x) && **x != "job" && **x != "details")?;
        return r("workday", format!("{host}|{}|{site}", host.split('.').next().unwrap_or("")));
    }
    None
}

/// Companies with their own domain can still run Teamtailor: try <site>/jobs.rss and see if the answer is a Teamtailor feed.
pub fn probe_teamtailor(link: &str) -> Option<String> {
    let u = url::Url::parse(&if link.contains("://") { link.to_string() } else { format!("https://{link}") }).ok()?;
    let feed = format!("{}://{}/jobs.rss", u.scheme(), u.host_str()?);
    let body = String::from_utf8_lossy(&get(&feed, 15).ok()?).into_owned();
    (body.contains("teamtailor.com/locations") && body.contains("<item>")).then_some(feed)
}

fn unescape(s: &str) -> String { html_escape::decode_html_entities(s).into_owned() }
fn plain(html: &str) -> String { strip_html(&unescape(html)) }
fn st(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }
fn child_text(n: roxmltree::Node, name: &str) -> String {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name && c.tag_name().namespace().is_none_or(|ns| ns.is_empty())).and_then(|c| c.text()).unwrap_or("").to_string()
}
fn rfc2822(s: &str) -> String { DateTime::parse_from_rfc2822(s.trim()).map(|d| d.format("%Y-%m-%dT%H:%M:%S").to_string()).unwrap_or_default() }
fn take(s: &str, n: usize) -> String { s.chars().take(n).collect() }

pub fn parse_teamtailor(xml: &[u8]) -> Result<Vec<Posting>, String> {
    let text = String::from_utf8_lossy(xml);
    let doc = roxmltree::Document::parse_with_options(&text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| e.to_string())?;
    let mut out = vec![];
    for item in doc.descendants().filter(|n| n.has_tag_name("item")) {
        let (title, link) = (child_text(item, "title").trim().to_string(), child_text(item, "link").trim().to_string());
        if title.is_empty() || link.is_empty() { continue; }
        let cities: Vec<String> = item.descendants().filter(|n| n.tag_name().name() == "location" && n.tag_name().namespace() == Some(TT_NS)).map(|loc| {
            let find = |name: &str| loc.children().find(|c| c.tag_name().name() == name && c.tag_name().namespace() == Some(TT_NS)).and_then(|c| c.text()).unwrap_or("").trim().to_string();
            let city = find("city");
            if city.is_empty() { find("name") } else { city }
        }).filter(|c| !c.is_empty()).collect();
        let remote = item.children().find(|c| c.tag_name().name() == "remoteStatus").and_then(|c| c.text()).unwrap_or("").to_lowercase() == "fully";
        let desc = child_text(item, "description");
        out.push(Posting { title, url: link, description: plain(&desc), html: unescape(&desc), location: cities.join(", "), remote, published: rfc2822(&child_text(item, "pubDate")), ..Default::default() });
    }
    Ok(out)
}

pub fn parse_greenhouse(data: &Value) -> Vec<Posting> {
    data["jobs"].as_array().into_iter().flatten().map(|j| {
        let loc = st(&j["location"]["name"]);
        let content = st(&j["content"]);
        let published = if st(&j["first_published"]).is_empty() { st(&j["updated_at"]) } else { st(&j["first_published"]) };
        Posting { title: st(&j["title"]), url: st(&j["absolute_url"]), description: plain(&content), html: unescape(&content),
                  remote: loc.to_lowercase().contains("remote") || loc.to_lowercase().contains("distans"), location: loc, published: take(&published, 19), ..Default::default() }
    }).collect()
}

/// After Lever's documented format (not tried against a real company).
pub fn parse_lever(data: &Value) -> Vec<Posting> {
    data.as_array().into_iter().flatten().map(|j| {
        let loc = st(&j["categories"]["location"]);
        let created = j["createdAt"].as_f64().and_then(|ms| DateTime::from_timestamp((ms / 1000.0) as i64, 0)).map(|d| d.with_timezone(&chrono::Local).naive_local().format("%Y-%m-%dT%H:%M:%S").to_string()).unwrap_or_default();
        let desc = if st(&j["descriptionPlain"]).is_empty() { plain(&st(&j["description"])) } else { st(&j["descriptionPlain"]) };
        Posting { title: st(&j["text"]), url: st(&j["hostedUrl"]), description: desc, remote: loc.to_lowercase().contains("remote") || st(&j["workplaceType"]).to_lowercase() == "remote", location: loc, published: created, ..Default::default() }
    }).collect()
}

pub fn parse_smartrecruiters(data: &Value, company: &str) -> Vec<Posting> {
    data["content"].as_array().into_iter().flatten().map(|p| {
        let loc = &p["location"];
        let full = if !st(&loc["fullLocation"]).is_empty() { st(&loc["fullLocation"]) } else { [st(&loc["city"]), st(&loc["region"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ") };
        Posting { title: st(&p["name"]), url: format!("https://jobs.smartrecruiters.com/{company}/{}", st(&p["id"])), location: full, remote: loc["remote"].as_bool().unwrap_or(false),
                  published: take(&st(&p["releasedDate"]), 19), detail: Some(("smartrecruiters".into(), st(&p["ref"]))), ..Default::default() }
    }).collect()
}

fn apply_smartrecruiters_detail(p: &mut Posting, data: &Value) {
    let sections = &data["jobAd"]["sections"];
    let keys = ["jobDescription", "qualifications", "additionalInformation"];
    let present: Vec<&str> = keys.into_iter().filter(|k| sections.get(k).is_some_and(|v| !v.is_null() && v.as_object().is_none_or(|o| !o.is_empty()))).collect();
    p.description = present.iter().map(|k| plain(&st(&sections[k]["text"]))).collect::<Vec<_>>().join("\n\n");
    p.html = present.iter().map(|k| st(&sections[k]["text"])).collect();
    if !st(&data["postingUrl"]).is_empty() { p.url = st(&data["postingUrl"]); }
}

pub fn parse_personio(xml: &[u8]) -> Result<Vec<Posting>, String> {
    let text = String::from_utf8_lossy(xml);
    let doc = roxmltree::Document::parse_with_options(&text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| e.to_string())?;
    let mut out = vec![];
    for pos in doc.descendants().filter(|n| n.has_tag_name("position")) {
        let (title, pid) = (child_text(pos, "name").trim().to_string(), child_text(pos, "id").trim().to_string());
        if title.is_empty() { continue; }
        let descs: Vec<roxmltree::Node> = pos.children().filter(|c| c.has_tag_name("jobDescriptions")).flat_map(|j| j.children().filter(|c| c.has_tag_name("jobDescription"))).collect();
        let parts: Vec<String> = descs.iter().map(|d| format!("{}\n{}", child_text(*d, "name").trim(), plain(&child_text(*d, "value")))).collect();
        let html: String = descs.iter().map(|d| format!("<strong>{}</strong>{}", child_text(*d, "name").trim(), child_text(*d, "value"))).collect();
        let office = child_text(pos, "office").trim().to_string();
        let extra: Vec<String> = pos.children().filter(|c| c.has_tag_name("additionalOffices")).flat_map(|a| a.children().filter(|c| c.has_tag_name("office"))).map(|o| o.text().unwrap_or("").trim().to_string()).collect();
        let loc = std::iter::once(office).chain(extra).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
        let apply = child_text(pos, "applyUrl").trim().to_string();
        out.push(Posting { title: title.clone(), url: if apply.is_empty() { format!("https://jobs.personio.de/job/{pid}") } else { apply },
            description: parts.join("\n\n"), html, remote: format!("{loc} {title}").to_lowercase().contains("remote"), location: loc,
            published: take(&child_text(pos, "createdAt"), 19), ..Default::default() });
    }
    Ok(out)
}

pub fn parse_ashby(data: &Value) -> Vec<Posting> {
    data["jobs"].as_array().into_iter().flatten().filter(|j| j["isListed"] != json!(false)).map(|j| {
        let mut places: Vec<String> = vec![st(&j["location"]), st(&j["address"]["postalAddress"]["addressLocality"])];
        places.extend(j["secondaryLocations"].as_array().into_iter().flatten().filter(|s| s.is_object()).map(|s| st(&s["location"])));
        let mut seen = HashSet::new();
        let loc = places.into_iter().filter(|x| !x.is_empty() && seen.insert(x.clone())).collect::<Vec<_>>().join(", ");
        let url = if !st(&j["jobUrl"]).is_empty() { st(&j["jobUrl"]) } else { st(&j["applyUrl"]) };
        let desc = if !st(&j["descriptionPlain"]).is_empty() { st(&j["descriptionPlain"]) } else { plain(&st(&j["descriptionHtml"])) };
        Posting { title: st(&j["title"]), url, description: desc, html: st(&j["descriptionHtml"]), location: loc,
                  remote: j["isRemote"].as_bool().unwrap_or(false) || st(&j["workplaceType"]).to_lowercase() == "remote", published: take(&st(&j["publishedAt"]), 19), ..Default::default() }
    }).collect()
}

/// Varbi's RSS has no place field: the place is looked for in the text.
pub fn parse_varbi(xml: &[u8]) -> Result<Vec<Posting>, String> {
    let text = String::from_utf8_lossy(xml);
    let doc = roxmltree::Document::parse_with_options(&text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| e.to_string())?;
    Ok(doc.descendants().filter(|n| n.has_tag_name("item")).filter_map(|item| {
        let (title, link) = (child_text(item, "title").trim().to_string(), child_text(item, "link").trim().to_string());
        if title.is_empty() || link.is_empty() { return None; }
        Some(Posting { title, url: link, description: plain(&child_text(item, "description")), published: rfc2822(&child_text(item, "pubDate")), locate_in_text: true, ..Default::default() })
    }).collect())
}

pub fn parse_workday_list(data: &Value, host: &str, tenant: &str, site: &str) -> Vec<Posting> {
    data["jobPostings"].as_array().into_iter().flatten().filter_map(|p| {
        let (path, title) = (st(&p["externalPath"]), st(&p["title"]));
        if path.is_empty() || title.is_empty() { return None; }
        let loc = st(&p["locationsText"]);
        Some(Posting { title, url: format!("https://{host}/{site}{path}"), remote: loc.to_lowercase().contains("remote"), location: loc,
                       detail: Some(("workday".into(), format!("https://{host}/wday/cxs/{tenant}/{site}{path}"))), ..Default::default() })
    }).collect()
}

fn apply_workday_detail(p: &mut Posting, data: &Value) {
    let info = &data["jobPostingInfo"];
    let mut where_: Vec<String> = vec![st(&info["location"])];
    where_.extend(info["additionalLocations"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)));
    let joined = where_.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
    if !joined.is_empty() { p.location = joined; }
    p.remote = p.remote || st(&info["remoteType"]).to_lowercase().contains("remote") || p.location.to_lowercase().contains("remote");
    p.description = plain(&st(&info["jobDescription"]));
    p.html = st(&info["jobDescription"]);
    if !st(&info["externalUrl"]).is_empty() { p.url = st(&info["externalUrl"]); }
    p.published = if st(&info["startDate"]).is_empty() { String::new() } else { format!("{}T00:00:00", st(&info["startDate"])) };
}

pub fn fetch_postings(system: &str, reference: &str) -> Result<Vec<Posting>, String> {
    match system {
        "smartrecruiters" => {
            let (mut out, mut offset) = (vec![], 0u64);
            while offset < 300 {
                let data = get_json(&format!("https://api.smartrecruiters.com/v1/companies/{reference}/postings?limit=100&offset={offset}"))?;
                out.extend(parse_smartrecruiters(&data, reference));
                offset += 100;
                if offset >= data["totalFound"].as_u64().unwrap_or(0) { break; }
            }
            Ok(out)
        }
        "workday" => {
            let parts: Vec<&str> = reference.split('|').collect();
            let [host, tenant, site] = parts[..] else { return Err("ogiltig Workday-adress".into()) };
            let (mut out, mut offset, mut total) = (vec![], 0u64, 1u64);
            while offset < total.min(300) {
                let data = post_json(&format!("https://{host}/wday/cxs/{tenant}/{site}/jobs"), &json!({"appliedFacets": {}, "limit": 20, "offset": offset, "searchText": ""}))?;
                if offset == 0 { total = data["total"].as_u64().unwrap_or(0); }     // Workday gives the total on the first page only
                let page = parse_workday_list(&data, host, tenant, site);
                if page.is_empty() { break; }
                out.extend(page);
                offset += 20;
            }
            Ok(out)
        }
        "teamtailor" => parse_teamtailor(&get(reference, 25)?),
        "personio" => parse_personio(&get(reference, 25)?),
        "varbi" => parse_varbi(&get(reference, 25)?),
        "greenhouse" => Ok(parse_greenhouse(&get_json(reference)?)),
        "lever" => Ok(parse_lever(&get_json(reference)?)),
        "ashby" => Ok(parse_ashby(&get_json(reference)?)),
        other => Err(format!("okänt system: {other}")),
    }
}

/// Fetches the description (and sometimes more places) for systems whose list lacks them.
pub fn load_detail(p: &mut Posting) -> Result<(), String> {
    let Some((kind, url)) = p.detail.clone() else { return Ok(()) };
    let data = get_json(&url)?;
    if kind == "smartrecruiters" { apply_smartrecruiters_detail(p, &data); } else { apply_workday_detail(p, &data); }
    Ok(())
}

/// (geo label, municipality) when the role is in the commuting area or remote, else None.
pub fn place_for(p: &Posting, cfg: &Config) -> Option<(String, String)> {
    let mut loc = p.location.to_lowercase();
    if p.locate_in_text { loc = format!("{} {}", p.title, take(&p.description, 1200)).to_lowercase(); }
    for m in &cfg.commute_municipalities {
        let re = Regex::new(&format!(r"(?:^|[^a-zåäö]){}(?:[^a-zåäö]|$)", regex::escape(&m.to_lowercase()))).ok()?;
        if re.is_match(&loc) { return Some(("Skåne".into(), m.clone())); }
    }
    if p.remote && cfg.include_remote { return Some(("Distans".into(), String::new())); }
    None
}

pub fn to_hit(p: &Posting, employer: &str, cfg: &Config) -> Option<(Value, String)> {
    let (geo, municipality) = place_for(p, cfg)?;
    let uid = format!("ats-{}", &hex(&Sha1::digest(p.url.as_bytes()))[..12]);
    let hit = json!({"id": uid, "headline": p.title, "description": {"text": p.description, "text_formatted": p.html}, "employer": {"name": employer},
        "workplace_address": {"municipality": municipality, "region": if municipality.is_empty() { String::new() } else { cfg.region_label.clone() }},
        "publication_date": p.published, "webpage_url": p.url});
    Some((hit, geo))
}

pub fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }

/// Fetches the career pages of watched companies that have a link. Returns (ads, failed fetches).
pub fn fetch_all(cfg: &Config, rules: &Rules, seen: &mut HashSet<String>, cancel: &AtomicBool) -> Result<(Vec<Job>, u32), SearchError> {
    let (mut jobs, mut failures) = (vec![], 0u32);
    let more = Regex::new(r"^\d+\s+locations").unwrap();
    for entry in &cfg.watched_companies {
        let (name, link) = (entry_name(entry), entry_url(entry));
        if name.is_empty() || link.is_empty() { continue; }
        if cancel.load(Ordering::Relaxed) { return Err(SearchError::Cancelled); }
        let found = detect(link).or_else(|| probe_teamtailor(link).map(|f| ("teamtailor".to_string(), f)));
        let Some((system, reference)) = found else { failures += 1; continue };      // unknown system: the user learns it from "calls failed"
        let postings = match fetch_postings(&system, &reference) { Ok(p) => p, Err(_) => { failures += 1; continue } };
        let mut details = 0;
        for mut posting in postings {
            if posting.detail.is_some() {
                // The list lacks the description (and sometimes places): fetch details only for roles that may fit the place.
                let maybe_here = place_for(&posting, cfg).is_some() || more.is_match(&posting.location.to_lowercase());
                if !maybe_here || details >= MAX_DETAILS { continue; }
                if load_detail(&mut posting).is_err() { failures += 1; continue; }
                details += 1;
            }
            let Some((hit, geo)) = to_hit(&posting, name, cfg) else { continue };
            if let Some(job) = make_job(&hit, cfg, rules, "ats", "karriärsida", seen, name, false, &geo, "karriärsida") { jobs.push(job); }
        }
    }
    Ok((jobs, failures))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_recognised() {
        assert_eq!(detect("https://axis.teamtailor.com/jobs").unwrap(), ("teamtailor".into(), "https://axis.teamtailor.com/jobs.rss".into()));
        assert_eq!(detect("boards.greenhouse.io/acme/jobs/1").unwrap().1, "https://boards-api.greenhouse.io/v1/boards/acme/jobs?content=true");
        assert_eq!(detect("https://jobs.lever.co/acme").unwrap().0, "lever");
        assert_eq!(detect("https://jobs.smartrecruiters.com/Acme").unwrap(), ("smartrecruiters".into(), "Acme".into()));
        assert_eq!(detect("https://foo.jobs.personio.de/").unwrap().1, "https://foo.jobs.personio.de/xml?language=en");
        assert_eq!(detect("https://jobs.ashbyhq.com/acme").unwrap().1, "https://api.ashbyhq.com/posting-api/job-board/acme");
        assert_eq!(detect("https://x.varbi.com/").unwrap().1, "https://x.varbi.com/what:rssfeed/");
        assert_eq!(detect("https://acme.wd3.myworkdayjobs.com/en-US/Careers/job/x").unwrap().1, "acme.wd3.myworkdayjobs.com|acme|Careers");
        assert!(detect("https://example.com/careers").is_none() && detect("https://jobs.lever.co/").is_none());
    }

    #[test]
    fn teamtailor_feed_is_parsed_with_namespaced_locations() {
        let xml = r#"<?xml version="1.0"?><rss xmlns:tt="https://teamtailor.com/locations" version="2.0"><channel><item>
          <title>Linux Engineer</title><link>https://x.teamtailor.com/jobs/1</link><pubDate>Mon, 14 Dec 2026 09:30:00 +0100</pubDate>
          <description>&lt;p&gt;Vi söker &lt;strong&gt;dig&lt;/strong&gt; &amp;amp; Linux&lt;/p&gt;</description><remoteStatus>none</remoteStatus>
          <tt:locations><tt:location><tt:city>Lund</tt:city><tt:name>Kontoret</tt:name></tt:location></tt:locations></item>
          <item><title></title><link>x</link></item></channel></rss>"#;
        let p = parse_teamtailor(xml.as_bytes()).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].title.as_str(), p[0].location.as_str(), p[0].published.as_str()), ("Linux Engineer", "Lund", "2026-12-14T09:30:00"));
        assert!(p[0].description.contains("Vi söker") && p[0].description.contains("& Linux") && p[0].html.contains("<strong>dig</strong>"));
        assert!(!p[0].remote);
    }

    #[test]
    fn json_systems_are_parsed() {
        let g = parse_greenhouse(&json!({"jobs": [{"title": "SRE", "absolute_url": "https://g/1", "content": "&lt;p&gt;Hej&lt;/p&gt;", "location": {"name": "Remote - Sweden"}, "first_published": "2026-12-01T10:00:00-05:00"}]}));
        assert!(g[0].remote && g[0].description == "Hej" && g[0].published == "2026-12-01T10:00:00");
        let a = parse_ashby(&json!({"jobs": [{"title": "A", "jobUrl": "u", "isListed": false}, {"title": "B", "jobUrl": "u2", "location": "Malmö", "secondaryLocations": [{"location": "Lund"}, {"location": "Malmö"}], "descriptionHtml": "<p>x</p>", "isRemote": false}]}));
        assert_eq!((a.len(), a[0].location.as_str()), (1, "Malmö, Lund"));
        let l = parse_lever(&json!([{"text": "Dev", "hostedUrl": "h", "categories": {"location": "Lund"}, "descriptionPlain": "plain", "workplaceType": "remote", "createdAt": 1_800_000_000_000.0}]));
        assert!(l[0].remote && l[0].description == "plain" && l[0].published.starts_with("2027"));
        let s = parse_smartrecruiters(&json!({"content": [{"name": "Eng", "id": "7", "ref": "https://api/7", "location": {"city": "Lund", "region": "Skåne"}, "releasedDate": "2026-12-02T08:00:00.000Z"}]}), "Acme");
        assert_eq!((s[0].url.as_str(), s[0].location.as_str()), ("https://jobs.smartrecruiters.com/Acme/7", "Lund, Skåne"));
        let w = parse_workday_list(&json!({"jobPostings": [{"title": "T", "externalPath": "/job/x", "locationsText": "2 Locations"}, {"title": "", "externalPath": "/y"}]}), "h.myworkdayjobs.com", "h", "Site");
        assert_eq!((w.len(), w[0].url.as_str()), (1, "https://h.myworkdayjobs.com/Site/job/x"));
    }

    #[test]
    fn personio_and_varbi_xml_are_parsed() {
        let p = parse_personio(br#"<workzag-jobs><position><id>9</id><name>Admin</name><office>Malmo</office><additionalOffices><office>Lund</office></additionalOffices>
            <jobDescriptions><jobDescription><name>Om</name><value>&lt;p&gt;Text&lt;/p&gt;</value></jobDescription></jobDescriptions><createdAt>2026-12-03T10:00:00+00:00</createdAt></position></workzag-jobs>"#).unwrap();
        assert_eq!((p[0].location.as_str(), p[0].url.as_str()), ("Malmo, Lund", "https://jobs.personio.de/job/9"));
        assert!(p[0].description.starts_with("Om\nText"));
        let v = parse_varbi(b"<rss><channel><item><title>Tekniker</title><link>https://v/1</link><description>Arbetsplats Helsingborg</description><pubDate>Tue, 15 Dec 2026 08:00:00 GMT</pubDate></item></channel></rss>").unwrap();
        assert!(v[0].locate_in_text);
        let mut cfg = Config::default();
        cfg.commute_municipalities = vec!["Helsingborg".into()];
        assert_eq!(place_for(&v[0], &cfg).unwrap().1, "Helsingborg");
    }

    #[test]
    fn place_rules_and_hit_ids() {
        let mut cfg = Config::default();
        cfg.commute_municipalities = vec!["Lund".into(), "Malmö".into()];
        let mk = |loc: &str, remote: bool| Posting { title: "T".into(), url: "https://u/1".into(), location: loc.into(), remote, ..Default::default() };
        assert_eq!(place_for(&mk("Lund, Sweden", false), &cfg).unwrap(), ("Skåne".into(), "Lund".into()));
        assert!(place_for(&mk("Lundby", false), &cfg).is_none(), "whole words only");
        assert_eq!(place_for(&mk("Berlin", true), &cfg).unwrap().0, "Distans");
        cfg.include_remote = false;
        assert!(place_for(&mk("Berlin", true), &cfg).is_none());
        let (hit, geo) = to_hit(&mk("Lund", false), "Acme", &cfg).unwrap();
        assert_eq!(geo, "Skåne");
        assert!(hit["id"].as_str().unwrap().starts_with("ats-") && hit["id"].as_str().unwrap().len() == 16);
    }
}
