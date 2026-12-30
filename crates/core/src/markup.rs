//! Readable ad text. Ads arrive as HTML; they are stored as a light markup: `# heading`, `- bullet`, other lines are
//! paragraphs (blank lines between), `**bold**` and `_italic_` inside running text.
use regex::Regex;
use std::sync::OnceLock;

fn rx(cell: &'static OnceLock<Regex>, p: &str) -> &'static Regex { cell.get_or_init(|| Regex::new(p).unwrap()) }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block { pub kind: &'static str, pub text: String }

/// Turns the ad's HTML (p, ul/li, strong, em, br, heading tags) into blocks: h, p or li.
struct AdHtml { blocks: Vec<Block>, buf: String, kind: &'static str, strong: u32, in_block: bool, only_strong: bool }

impl AdHtml {
    fn new() -> Self { Self { blocks: vec![], buf: String::new(), kind: "p", strong: 0, in_block: false, only_strong: true } }

    fn start(&mut self, kind: &'static str) {
        self.flush();
        self.kind = kind;
        self.in_block = true;
        self.only_strong = true;
    }

    fn flush(&mut self) {
        static WS: OnceLock<Regex> = OnceLock::new();
        static NL: OnceLock<Regex> = OnceLock::new();
        let collapsed = rx(&WS, r"[ \t\u{00a0}]+").replace_all(&self.buf, " ");
        let text = collapsed.trim_matches([' ', '\n']);
        let text = rx(&NL, r" ?\n ?").replace_all(text, "\n").into_owned();
        if !text.is_empty() {
            let kind = if self.kind == "p" && self.only_strong && text.chars().count() < 120 { "h" } else { self.kind };
            let text = if kind == "h" { text.replace("**", "") } else { text };
            self.blocks.push(Block { kind, text });
        }
        self.buf.clear();
        self.only_strong = true;
        self.in_block = false;
    }

    fn start_tag(&mut self, tag: &str) {
        match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.start("h"),
            "p" | "div" => self.start("p"),
            "li" => self.start("li"),
            "ul" | "ol" => self.flush(),
            "br" => self.buf.push('\n'),
            "strong" | "b" => {
                self.strong += 1;
                if self.strong == 1 {
                    if !self.in_block { self.start("p"); }
                    self.buf.push_str("**");
                }
            }
            "em" | "i" => self.buf.push('_'),
            _ => {}
        }
    }

    fn end_tag(&mut self, tag: &str) {
        match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "li" | "ul" | "ol" => self.flush(),
            "strong" | "b" => {
                if self.strong == 1 { self.buf.push_str("**"); }
                self.strong = self.strong.saturating_sub(1);
            }
            "em" | "i" => self.buf.push('_'),
            _ => {}
        }
    }

    fn data(&mut self, raw: &str) {
        let data = html_escape::decode_html_entities(raw);
        let nonblank = !data.trim().is_empty();
        if nonblank && self.strong == 0 { self.only_strong = false; }
        if !self.in_block && nonblank { self.start("p"); }
        self.buf.push_str(&data);
    }
}

pub fn html_to_blocks(html: &str) -> Vec<Block> {
    static TOKEN: OnceLock<Regex> = OnceLock::new();
    let token = rx(&TOKEN, r"(?s)<!--.*?-->|<(/?)([A-Za-z][A-Za-z0-9]*)(?:\s[^>]*)?(/?)>");
    let mut p = AdHtml::new();
    let mut last = 0;
    for m in token.captures_iter(html) {
        let whole = m.get(0).unwrap();
        if whole.start() > last { p.data(&html[last..whole.start()]); }
        last = whole.end();
        let Some(tag) = m.get(2) else { continue };            // a comment
        let tag = tag.as_str().to_lowercase();
        let (closing, self_closing) = (m.get(1).is_some_and(|c| !c.as_str().is_empty()), m.get(3).is_some_and(|c| !c.as_str().is_empty()));
        if closing { p.end_tag(&tag); } else { p.start_tag(&tag); if self_closing { p.end_tag(&tag); } }
    }
    if last < html.len() { p.data(&html[last..]); }
    p.flush();
    p.blocks
}

/// The ad's HTML as light markup. Empty when there is no HTML.
pub fn html_to_markup(html: &str) -> String {
    if html.trim().is_empty() { return String::new(); }
    let mut out: Vec<String> = vec![];
    let mut prev = "";
    for b in html_to_blocks(html) {
        let text = b.text.replace("****", "");
        match b.kind {
            "h" => { out.extend([String::new(), format!("# {text}"), String::new()]); }
            "li" => out.push(format!("- {text}")),
            _ => {
                if prev == "li" { out.push(String::new()); }
                out.extend([text, String::new()]);
            }
        }
        prev = b.kind;
    }
    static NL3: OnceLock<Regex> = OnceLock::new();
    rx(&NL3, r"\n{3,}").replace_all(&out.join("\n"), "\n\n").trim().to_string()
}

/// Fallback for plain text (old ads, pasted ads): headings, bullets and paragraphs are guessed from the line breaks.
pub fn plain_to_markup(text: &str) -> String {
    static BULLET: OnceLock<Regex> = OnceLock::new();
    static END: OnceLock<Regex> = OnceLock::new();
    let bullet = rx(&BULLET, r"^\s*(?:[-•*–·]|\d{1,2}[.)])\s+(.*\S)\s*$");
    let end = rx(&END, r"[.!?,;]$");
    let lines: Vec<String> = text.replace("\r\n", "\n").split('\n').map(|l| l.trim_end().to_string()).collect();
    let mut out: Vec<String> = vec![];
    let mut after_colon = false;
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            if out.last().is_some_and(|l| !l.is_empty()) { out.push(String::new()); }
            after_colon = false;
            continue;
        }
        let b = bullet.captures(line);
        let next = lines[i + 1..].iter().map(|x| x.trim()).find(|x| !x.is_empty()).unwrap_or("");
        let looks_heading = line.chars().count() < 60 && !end.is_match(line) && !next.is_empty() && b.is_none() && line.split_whitespace().count() <= 8;
        if let Some(b) = b {
            out.push(format!("- {}", &b[1]));
        } else if looks_heading {
            if out.last().is_some_and(|l| !l.is_empty()) { out.push(String::new()); }
            out.extend([format!("# {}", line.trim_end_matches(':')), String::new()]);
            after_colon = line.ends_with(':');
        } else if after_colon {
            out.push(format!("- {line}"));                      // the lines after "We are looking for someone who has:" are bullets
        } else {
            out.extend([line.to_string(), String::new()]);
            after_colon = line.ends_with(':');
        }
    }
    static NL3: OnceLock<Regex> = OnceLock::new();
    rx(&NL3, r"\n{3,}").replace_all(&out.join("\n"), "\n\n").trim().to_string()
}

/// Light markup -> blocks: h (heading), p (paragraph) or li (bullet).
pub fn parse_markup(markup: &str) -> Vec<Block> {
    let mut blocks = vec![];
    let mut para: Vec<String> = vec![];
    fn flush(para: &mut Vec<String>, blocks: &mut Vec<Block>) {
        if !para.is_empty() { blocks.push(Block { kind: "p", text: para.join("\n") }); para.clear(); }
    }
    for line in markup.split('\n') {
        if let Some(h) = line.strip_prefix("# ") { flush(&mut para, &mut blocks); blocks.push(Block { kind: "h", text: h.trim().to_string() }); }
        else if let Some(li) = line.strip_prefix("- ") { flush(&mut para, &mut blocks); blocks.push(Block { kind: "li", text: li.trim().to_string() }); }
        else if line.trim().is_empty() { flush(&mut para, &mut blocks); }
        else { para.push(line.trim().to_string()); }
    }
    flush(&mut para, &mut blocks);
    blocks
}

/// The text to show: the saved formatted text, else a guess from the plain text.
pub fn ad_markup(description_fmt: &str, description: &str) -> String {
    if description_fmt.is_empty() { plain_to_markup(description) } else { description_fmt.to_string() }
}

/// Removes the inline markers (**bold**, _italic_) for places that show plain text.
pub fn strip_inline(text: &str) -> String {
    static B: OnceLock<Regex> = OnceLock::new();
    static I: OnceLock<Regex> = OnceLock::new();
    let t = rx(&B, r"(?s)\*\*(.+?)\*\*").replace_all(text, "$1");
    rx(&I, r"(?s)(?:^|[^\w])_(.+?)_(?:[^\w]|$)").replace_all(&t, |c: &regex::Captures| c[0].replace('_', "")).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_headings_paragraphs_and_bullets() {
        let md = html_to_markup("<p><strong>Om tjänsten</strong></p><p>Vi söker en <strong>Linux</strong>-tekniker.<br/>Spännande!</p><ul><li>Ansible</li><li>Bash &amp; Python</li></ul><p>Slut.</p>");
        assert_eq!(md, "# Om tjänsten\n\nVi söker en **Linux**-tekniker.\nSpännande!\n\n- Ansible\n- Bash & Python\n\nSlut.");
    }

    #[test]
    fn long_bold_paragraph_is_not_a_heading() {
        let long = "x".repeat(130);
        assert!(html_to_markup(&format!("<p><strong>{long}</strong></p>")).starts_with("**"));
        assert!(html_to_markup("<h2>Krav</h2><p>text</p>").starts_with("# Krav"));
        assert_eq!(html_to_markup("   "), "");
    }

    #[test]
    fn plain_text_is_guessed_into_structure() {
        let md = plain_to_markup("Om oss\nVi bygger saker.\n\nVi söker dig som har:\nLinux\nAnsible\n\n- Bash\n2) Python");
        assert_eq!(md, "# Om oss\n\nVi bygger saker.\n\n# Vi söker dig som har\n\n# Linux\n\n# Ansible\n\n- Bash\n- Python");  // same as the Python version: short lines are headings
    }

    #[test]
    fn markup_round_trips_through_blocks() {
        let b = parse_markup("# Rubrik\n\nStycke ett\nrad två\n\n- punkt\n- punkt två");
        let kinds: Vec<_> = b.iter().map(|x| x.kind).collect();
        assert_eq!(kinds, ["h", "p", "li", "li"]);
        assert_eq!(b[1].text, "Stycke ett\nrad två");
        assert_eq!(ad_markup("", "Rubrik\ntext"), plain_to_markup("Rubrik\ntext"));
        assert_eq!(strip_inline("en **fet** och _kursiv_ rad"), "en fet och kursiv rad");
    }
}
