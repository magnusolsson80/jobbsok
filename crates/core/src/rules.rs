//! Search terms and filter rules. Defaults are embedded (exported from the Python app's `rules.py`);
//! the user's `rules.json` overrides them key by key.
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::paths;

const DEFAULTS: &str = include_str!("../data/default_rules.json");

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Rules {
    pub search_terms: Vec<String>,
    pub include_title_terms: Vec<String>,
    /// category name -> terms (insertion order kept, it decides which term is reported first)
    pub exclude_categories: Map<String, Value>,
    pub reject_rules: Vec<(String, Vec<String>)>,
    pub manual_rules: Vec<(String, Vec<String>)>,
    pub os_words: Vec<String>,
    pub stack_words: Vec<String>,
    pub ms_words: Vec<String>,
    pub degree_terms: Vec<String>,
    pub equivalent_terms: Vec<String>,
    pub score_title_strong: Vec<String>,
    pub score_title_medium: Vec<String>,
    pub score_title_senior: Vec<String>,
    #[serde(skip)]
    pub exclude_terms: Vec<String>,
    #[serde(skip)]
    pub breadth_wide: bool,
}

const BROAD_INCLUDE: &[&str] = &["it-tekniker", "systemtekniker", "drifttekniker", "it-support", "it support", "supporttekniker", "support engineer", "helpdesk",
    "service desk", "servicedesk", "it-konsult", "it-specialist", "driftspecialist", "databasadministratör", "database administrator",
    "nätverkstekniker", "network engineer", "nätverksingenjör", "säkerhetsanalytiker", "security analyst", "data engineer",
    "backend", "systemutvecklare", "it-samordnare", "teknisk specialist", "technical specialist", "it-ansvarig", "itsamordnare"];
const BROAD_UNEXCLUDE: &[&str] = &["helpdesk", "help desk", "servicedesk", "service desk", "support technician", "supporttekniker", "användarstöd", "användarsupport",
    "it-support", "it support", "1st line", "first line", "förstalinje", "windows", "microsoft 365", " m365", "office 365", "azure ad",
    " entra", " intune", "exchange", "sharepoint", "tester", "testare", "test engineer", " qa "];

fn terms_of(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn flatten(cats: &Map<String, Value>) -> Vec<String> { cats.values().flat_map(terms_of).collect() }

fn dedup(mut v: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| seen.insert(x.clone()));
    v
}

impl Rules {
    pub fn defaults() -> Rules { Self::from_value(serde_json::from_str(DEFAULTS).expect("embedded rules")) }

    fn from_value(v: Value) -> Rules {
        let mut r: Rules = serde_json::from_value(v).unwrap_or_default();
        r.exclude_terms = flatten(&r.exclude_categories);
        r
    }

    /// Defaults overlaid with the user's `rules.json`, widened when `wide` (search_breadth == "bred").
    pub fn load(wide: bool) -> Rules {
        let mut base: Map<String, Value> = serde_json::from_str(DEFAULTS).expect("embedded rules");
        if let Ok(text) = std::fs::read_to_string(paths::config_dir().join("rules.json")) {
            if let Ok(Value::Object(user)) = serde_json::from_str::<Value>(&text) {
                for (k, v) in user { base.insert(k, v); }
            }
        }
        let r = Self::from_value(Value::Object(base));
        if wide { r.widened() } else { r }
    }

    /// Broad search: nearby IT roles count and support/Windows is no longer excluded.
    pub fn widened(&self) -> Rules {
        let mut out = self.clone();
        out.breadth_wide = true;
        out.include_title_terms = dedup(self.include_title_terms.iter().cloned().chain(BROAD_INCLUDE.iter().map(|s| s.to_string())).collect());
        let mut cats = Map::new();
        for (name, terms) in &self.exclude_categories {
            let kept: Vec<Value> = terms_of(terms).into_iter().filter(|t| !BROAD_UNEXCLUDE.contains(&t.as_str())).map(Value::String).collect();
            cats.insert(name.clone(), Value::Array(kept));
        }
        out.exclude_terms = flatten(&cats);
        out.exclude_categories = cats;
        out.search_terms = dedup(self.search_terms.iter().cloned().chain(["it-tekniker", "systemtekniker", "it-support", "drifttekniker"].map(String::from)).collect());
        out
    }
}
