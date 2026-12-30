//! Word documents without any Word library: a .docx is a zip of XML files. Letters and tailored CVs, A4, Calibri.
use chrono::{Datelike, NaiveDate};
use serde_json::Value;
use std::io::Write;
use std::path::Path;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>
</Types>"#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>
</Relationships>"#;

const DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults>
<w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="sv-SE"/></w:rPr></w:rPrDefault>
<w:pPrDefault><w:pPr><w:spacing w:after="200" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault>
</w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
</w:styles>"#;

const ACCENT: &str = "0E6378";
const CV_TEXT_WIDTH: i64 = 9638;     // twips: A4 minus 2 cm margins

/// Escapes text for XML and drops characters XML cannot contain.
fn esc(s: &str) -> String {
    s.chars().filter(|c| !matches!(*c as u32, 0..=8 | 11 | 12 | 14..=31)).map(|c| match c {
        '&' => "&amp;".to_string(), '<' => "&lt;".to_string(), '>' => "&gt;".to_string(), c => c.to_string(),
    }).collect()
}

fn core_xml(title: &str, creator: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:title>{}</dc:title><dc:creator>{}</dc:creator>\n</cp:coreProperties>", esc(title), esc(creator))
}

fn package(path: &Path, styles: &str, document: &str, title: &str, creator: &str) -> std::io::Result<()> {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path)?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in [("[Content_Types].xml", CONTENT_TYPES.to_string()), ("_rels/.rels", ROOT_RELS.into()), ("word/_rels/document.xml.rels", DOC_RELS.into()),
                         ("word/styles.xml", styles.to_string()), ("word/document.xml", document.to_string()), ("docProps/core.xml", core_xml(title, creator))] {
        z.start_file(name, opts)?;
        z.write_all(body.as_bytes())?;
    }
    z.finish()?;
    Ok(())
}

fn doc(body: &str, margin: i64, header: i64) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"{margin}\" w:right=\"{margin}\" w:bottom=\"{margin}\" w:left=\"{margin}\" w:header=\"{header}\" w:footer=\"{header}\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>")
}

// ---------------------------------------------------------------- letter

/// A line of text; line breaks inside become `<w:br/>`.
fn run(text: &str, bold: bool) -> String {
    let inner: String = text.split('\n').enumerate().map(|(i, part)| format!("{}<w:t xml:space=\"preserve\">{}</w:t>", if i > 0 { "<w:br/>" } else { "" }, esc(part))).collect();
    format!("<w:r>{}{inner}</w:r>", if bold { "<w:rPr><w:b/></w:rPr>" } else { "" })
}

const MONTHS_SV: [&str; 12] = ["januari", "februari", "mars", "april", "maj", "juni", "juli", "augusti", "september", "oktober", "november", "december"];
const MONTHS_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub fn format_letter_date(d: NaiveDate, lang: &str) -> String {
    let i = d.month0() as usize;
    if lang == "en" { format!("{} {}, {}", MONTHS_EN[i], d.day(), d.year()) } else { format!("{} {} {}", d.day(), MONTHS_SV[i], d.year()) }
}

pub fn letter_xml(text: &str, subject: Option<&str>, sender: &[String], date_line: Option<&str>) -> String {
    let sender: Vec<&str> = sender.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let mut paras: Vec<String> = vec![];
    if let Some(first) = sender.first() {
        // The name in bold, the rest on their own lines in the same paragraph.
        let rest: String = sender[1..].iter().map(|l| format!("<w:r><w:br/></w:r>{}", run(l, false))).collect();
        paras.push(format!("<w:p><w:pPr><w:spacing w:after=\"280\"/></w:pPr>{}{rest}</w:p>", run(first, true)));
    }
    if let Some(d) = date_line { paras.push(format!("<w:p><w:pPr><w:spacing w:after=\"280\"/></w:pPr>{}</w:p>", run(d, false))); }
    if let Some(s) = subject { paras.push(format!("<w:p><w:pPr><w:spacing w:after=\"320\"/></w:pPr>{}</w:p>", run(s, true))); }
    for block in text.replace("\r\n", "\n").split("\n\n") {
        let b = block.trim_matches('\n').trim();
        if !b.is_empty() { paras.push(format!("<w:p>{}</w:p>", run(b, false))); }
    }
    doc(&paras.concat(), 1417, 708)
}

/// Writes the letter as an A4 document (Calibri 11, 2.5 cm margins), with the sender block (name in bold), date and subject on top.
pub fn write_letter_docx(path: &Path, text: &str, subject: Option<&str>, sender: &[String], date_line: Option<&str>) -> std::io::Result<()> {
    let creator = sender.iter().map(|s| s.trim()).find(|s| !s.is_empty()).unwrap_or("Jobbsök");
    package(path, STYLES, &letter_xml(text, subject, sender, date_line), subject.unwrap_or("Personligt brev"), creator)
}

// ---------------------------------------------------------------- CV

fn r(text: &str, bold: bool, size: Option<u32>, color: Option<&str>, italic: bool) -> String {
    let mut props = String::new();
    if bold { props += "<w:b/>"; }
    if italic { props += "<w:i/>"; }
    if let Some(c) = color { props += &format!("<w:color w:val=\"{c}\"/>"); }
    if let Some(s) = size { props += &format!("<w:sz w:val=\"{s}\"/><w:szCs w:val=\"{s}\"/>"); }
    format!("<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>", if props.is_empty() { String::new() } else { format!("<w:rPr>{props}</w:rPr>") }, esc(text))
}

fn plain(text: &str) -> String { r(text, false, None, None, false) }
fn tab() -> &'static str { "<w:r><w:tab/></w:r>" }

#[derive(Default)]
struct P<'a> { before: i64, after: i64, left: i64, hanging: i64, tabs: &'a str, border: bool, keep_next: bool }

fn p(runs: &str, o: P) -> String {
    let mut ppr = String::new();
    if o.keep_next { ppr += "<w:keepNext/>"; }
    if o.border { ppr += &format!("<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"2\" w:color=\"{ACCENT}\"/></w:pBdr>"); }
    if !o.tabs.is_empty() { ppr += &format!("<w:tabs>{}</w:tabs>", o.tabs); }
    ppr += &format!("<w:spacing w:before=\"{}\" w:after=\"{}\"/>", o.before, o.after);
    if o.left != 0 || o.hanging != 0 { ppr += &format!("<w:ind w:left=\"{}\" w:hanging=\"{}\"/>", o.left, o.hanging); }
    format!("<w:p><w:pPr>{ppr}</w:pPr>{runs}</w:p>")
}

fn heading(t: &str) -> String { p(&r(t, true, Some(23), Some(ACCENT), false), P { before: 180, after: 80, border: true, keep_next: true, ..Default::default() }) }
fn bullet(t: &str) -> String { p(&format!("{}{}{}", plain("•"), tab(), plain(t)), P { after: 30, left: 340, hanging: 340, tabs: "<w:tab w:val=\"left\" w:pos=\"340\"/>", ..Default::default() }) }
fn s(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }
fn strs(v: &Value) -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }

pub fn cv_xml(cv: &Value, sender: &[String]) -> String {
    let en = cv["_lang"] == "en";
    let h = |sv: &'static str, e: &'static str| if en { e } else { sv };
    let sender: Vec<&str> = sender.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
    let name = sender.first().copied().unwrap_or("");
    let mut out: Vec<String> = vec![];
    if !name.is_empty() { out.push(p(&r(name, true, Some(38), None, false), P { after: 30, ..Default::default() })); }
    if !s(&cv["headline"]).is_empty() { out.push(p(&r(&s(&cv["headline"]), false, Some(24), Some("444444"), false), P { after: 60, ..Default::default() })); }
    if sender.len() > 1 { out.push(p(&r(&sender[1..].join("   |   "), false, Some(19), Some("555555"), false), P { after: 60, ..Default::default() })); }
    out.push(heading(h("Profil", "Profile")));
    out.push(p(&plain(&s(&cv["profile"])), P { after: 80, ..Default::default() }));
    if cv["skills"].as_array().is_some_and(|a| !a.is_empty()) {
        out.push(heading(h("Kärnkompetenser", "Core skills")));
        for g in cv["skills"].as_array().unwrap() {
            out.push(p(&format!("{}{}", r(&format!("{}: ", s(&g["group"])), true, None, None, false), plain(&strs(&g["items"]).join(", "))), P { after: 50, ..Default::default() }));
        }
    }
    if cv["experience"].as_array().is_some_and(|a| !a.is_empty()) {
        out.push(heading(h("Arbetslivserfarenhet", "Work experience")));
        let right_tab = format!("<w:tab w:val=\"right\" w:pos=\"{CV_TEXT_WIDTH}\"/>");
        for pos in cv["experience"].as_array().unwrap() {
            let line = format!("{}{}{}{}", r(&s(&pos["title"]), true, None, None, false), plain(&format!("  |  {}", s(&pos["employer"]))), tab(), r(&s(&pos["period"]), false, None, Some("555555"), false));
            out.push(p(&line, P { before: 90, after: 30, tabs: &right_tab, keep_next: true, ..Default::default() }));
            out.extend(strs(&pos["bullets"]).iter().map(|b| bullet(b)));
        }
    }
    let intl = strs(&cv["international"]);
    if !intl.is_empty() { out.push(heading(h("Internationell erfarenhet", "International experience"))); out.extend(intl.iter().map(|x| bullet(x))); }
    if !s(&cv["languages"]).is_empty() { out.push(heading(h("Språk", "Languages"))); out.push(p(&plain(&s(&cv["languages"])), P { after: 80, ..Default::default() })); }
    if cv["projects"].as_array().is_some_and(|a| !a.is_empty()) {
        out.push(heading(h("Egna projekt", "Personal projects")));
        for pr in cv["projects"].as_array().unwrap() {
            let line = format!("{}{}{}{}", plain("•"), tab(), r(&format!("{}. ", s(&pr["name"])), true, None, None, false), plain(&s(&pr["description"])));
            out.push(p(&line, P { after: 50, left: 340, hanging: 340, tabs: "<w:tab w:val=\"left\" w:pos=\"340\"/>", ..Default::default() }));
        }
    }
    let refs = match &cv["references"] { Value::String(x) => vec![x.clone()], v => strs(v) };
    if !refs.is_empty() { out.push(heading(h("Referenser", "References"))); out.extend(refs.iter().map(|l| p(&plain(l), P { after: 30, ..Default::default() }))); }
    doc(&out.concat(), 1134, 567)
}

/// Writes the tailored CV as an A4 document (Calibri 10). `sender`: name, address, phone, e-mail (empty ones are left out).
pub fn write_cv_docx(path: &Path, cv: &Value, sender: &[String]) -> std::io::Result<()> {
    let name = sender.first().map(|s| s.trim()).unwrap_or("");
    let title = if name.is_empty() { "CV".to_string() } else { format!("CV – {name}") };
    let styles = STYLES.replace("w:after=\"200\" w:line=\"276\"", "w:after=\"60\" w:line=\"247\"").replace("<w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/>", "<w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/>");
    package(path, &styles, &cv_xml(cv, sender), &title, if name.is_empty() { "Jobbsök" } else { name })
}

// ---------------------------------------------------------------- search journal (table)

fn cell(text: &str, width: i64, bold: bool, shade: Option<&str>) -> String {
    let shd = shade.map(|c| format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{c}\"/>")).unwrap_or_default();
    format!("<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/>{shd}</w:tcPr><w:p><w:pPr><w:spacing w:before=\"40\" w:after=\"40\"/></w:pPr>{}</w:p></w:tc>", r(text, bold, Some(18), None, false))
}

fn table(header: &[&str], rows: &[Vec<String>], widths: &[i64]) -> String {
    let border: String = ["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|side| format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BBBBBB\"/>")).collect();
    let grid: String = widths.iter().map(|w| format!("<w:gridCol w:w=\"{w}\"/>")).collect();
    let head: String = format!("<w:tr><w:trPr><w:tblHeader/></w:trPr>{}</w:tr>", header.iter().zip(widths).map(|(h, w)| cell(h, *w, true, Some("E6EEF1"))).collect::<String>());
    let body: String = rows.iter().map(|row| format!("<w:tr>{}</w:tr>", row.iter().zip(widths).map(|(c, w)| cell(c, *w, false, None)).collect::<String>())).collect();
    format!("<w:tbl><w:tblPr><w:tblW w:w=\"{}\" w:type=\"dxa\"/><w:tblBorders>{border}</w:tblBorders><w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{head}{body}</w:tbl>", widths.iter().sum::<i64>())
}

pub fn journal_xml(label: &str, total: usize, minimum: usize, rows: &[Vec<String>], other: &[Vec<String>], sender: &[String]) -> String {
    let sender: Vec<&str> = sender.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
    let mut paras: Vec<String> = vec![p(&r(&format!("Sökjournal – {label}"), true, Some(32), None, false), P { after: 60, ..Default::default() })];
    if !sender.is_empty() { paras.push(p(&r(&sender.join("   |   "), false, Some(19), Some("555555"), false), P { after: 120, ..Default::default() })); }
    paras.push(p(&format!("{}{}", r(&format!("Sökta jobb: {total}"), true, None, None, false), r(&format!("   (lägsta antal enligt handlingsplanen: {minimum})"), false, None, Some("555555"), false)), P { after: 160, ..Default::default() }));
    paras.push(heading("Sökta jobb"));
    let first5: Vec<Vec<String>> = rows.iter().map(|x| x.iter().take(5).cloned().collect()).collect();
    let none5 = vec![vec![String::new(), "(inga)".into(), String::new(), String::new(), String::new()]];
    paras.push(table(&["Datum", "Arbetsgivare", "Tjänst", "Hur", "Referens"], if first5.is_empty() { &none5 } else { &first5 }, &[1100, 2300, 3000, 1900, 1338]));
    paras.push(heading("Andra aktiviteter"));
    let none4 = vec![vec![String::new(), "(inga)".into(), String::new(), String::new()]];
    paras.push(table(&["Datum", "Aktivitet", "Med vem / var", "Anteckning"], if other.is_empty() { &none4 } else { other }, &[1100, 3000, 2600, 2938]));
    doc(&paras.concat(), 1134, 567)
}

/// Writes the search journal as an A4 document with two tables.
pub fn write_journal_docx(path: &Path, label: &str, total: usize, minimum: usize, rows: &[Vec<String>], other: &[Vec<String>], sender: &[String]) -> std::io::Result<()> {
    let styles = STYLES.replace("w:after=\"200\" w:line=\"276\"", "w:after=\"60\" w:line=\"247\"");
    package(path, &styles, &journal_xml(label, total, minimum, rows, other, sender), &format!("Sökjournal – {label}"), sender.iter().map(|s| s.trim()).find(|s| !s.is_empty()).unwrap_or("Jobbsök"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Read;

    fn read_part(path: &Path, part: &str) -> String {
        let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut out = String::new();
        z.by_name(part).unwrap().read_to_string(&mut out).unwrap();
        out
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("jobbsok-docx-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    #[test]
    fn dates_in_both_languages() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        assert_eq!((format_letter_date(d, "sv").as_str(), format_letter_date(d, "en").as_str()), ("30 december 2026", "December 30, 2026"));
    }

    #[test]
    fn letter_has_sender_date_subject_and_paragraphs_and_escapes_text() {
        let xml = letter_xml("Hej!\n\nJag & du <3\n\nVänliga hälsningar,\nTest", Some("Ansökan: Linux"), &["Test Person".into(), "".into(), "070-1".into()], Some("30 december 2026"));
        assert!(xml.contains("<w:b/>") && xml.contains("Test Person") && xml.contains("070-1") && xml.contains("30 december 2026") && xml.contains("Ansökan: Linux"));
        assert!(xml.contains("Jag &amp; du &lt;3") && !xml.contains("Jag & du"));
        assert_eq!(xml.matches("<w:p>").count(), 6, "sender, date, subject and three body paragraphs");
        assert_eq!(xml.matches("<w:p><w:pPr>").count(), 3, "of which sender, date and subject carry spacing");
        assert!(xml.contains("<w:br/>"), "line break inside a paragraph");
    }

    #[test]
    fn written_letter_is_a_valid_zip_with_all_parts() {
        let path = tmp("brev.docx");
        write_letter_docx(&path, "Hej!\n\nText", Some("Ansökan: X"), &["Test Person".into()], None).unwrap();
        for part in ["[Content_Types].xml", "_rels/.rels", "word/_rels/document.xml.rels", "word/styles.xml", "word/document.xml", "docProps/core.xml"] { assert!(!read_part(&path, part).is_empty(), "{part}"); }
        assert!(read_part(&path, "docProps/core.xml").contains("<dc:creator>Test Person</dc:creator>"));
        // what we wrote can be read back with the CV importer
        let text = crate::settings::docx_to_text(&path).unwrap();
        assert!(text.contains("Test Person") && text.contains("Ansökan: X") && text.contains("Hej!") && text.contains("Text"), "{text}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn cv_has_all_sections_in_the_right_language() {
        let cv = json!({"_lang": "sv", "headline": "Linux-ingenjör", "profile": "Jag gör drift.", "skills": [{"group": "Verktyg", "items": ["Ansible", "Bash"]}],
            "experience": [{"title": "System Engineer", "employer": "Acme IT", "period": "2006–2026", "bullets": ["Drift av servrar", "Automation"]}],
            "international": ["Kina"], "languages": "Svenska, engelska", "projects": [{"name": "Eget", "description": "Plattform"}], "references": ["Lämnas på begäran"]});
        let xml = cv_xml(&cv, &["Test Person".into(), "a@b.se".into()]);
        for w in ["Profil", "Kärnkompetenser", "Arbetslivserfarenhet", "Internationell erfarenhet", "Språk", "Egna projekt", "Referenser", "Ansible, Bash", "Acme IT", "2006–2026", "Test Person", "a@b.se", "Lämnas på begäran"] { assert!(xml.contains(w), "{w}"); }
        assert_eq!(xml.matches("<w:tab w:val=\"left\" w:pos=\"340\"/>").count(), 4, "three bullets + one project");
        let en = cv_xml(&json!({"_lang": "en", "profile": "p", "skills": [], "experience": [], "references": []}), &[]);
        assert!(en.contains("Profile") && !en.contains("Kärnkompetenser"));
        let path = tmp("cv.docx");
        write_cv_docx(&path, &cv, &["Test Person".into()]).unwrap();
        assert!(read_part(&path, "docProps/core.xml").contains("CV – Test Person"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn xml_unsafe_characters_are_removed() { assert_eq!(esc("a\u{0}b\u{8}c\td"), "abc\td"); }
}
