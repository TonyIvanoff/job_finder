//! Dev-only fixture anonymiser (plan task 4.0). Not shipped.
//!
//! ```text
//! cargo run -p jf-sources --example anonymise -- [<site>...]   # default: every site in fixtures/raw/
//! ```
//!
//! Reads `fixtures/raw/<site>/` and writes `fixtures/<site>/`:
//! - HTML: drops comments, styles, SVG, iframes, `<noscript>`, `<link>`,
//!   `<meta>` (except charset) and scripts — except `__NEXT_DATA__` (its
//!   vacancy list cut to 10) and JSON-LD, which parsers read.
//! - JSON: job arrays cut to 10 (Remote OK keeps its leading notice).
//! - RSS: the first 10 `<item>`s.
//! - Everywhere: e-mail addresses → `contactN@example.com`, phone numbers →
//!   `+370 600 00000`.
//!
//! - Personal names found in data fields (`firstName`/`lastName`, schema.org
//!   `Person` names) → `Vardas Pavardė`, everywhere in the file (also as a
//!   URL slug). Names only in prose are not detected: check by hand.

use regex::{Captures, Regex};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Jobs kept per listing.
const KEEP: usize = 10;

/// The replacement phone number.
const PHONE: &str = "+370 600 00000";

/// Image/asset extensions that look like an e-mail TLD (`logo@2x.png`).
const NOT_TLD: &[&str] = &["png", "jpg", "jpeg", "gif", "svg", "webp", "css", "js", "avif", "ico"];

/// Compiled patterns.
struct Patterns {
    /// E-mail addresses.
    email: Regex,
    /// Phone numbers (Lithuanian and international with `+`).
    phone: Regex,
    /// Tags dropped with their content.
    blocks: Vec<Regex>,
    /// `<link>` tags.
    link: Regex,
    /// `<meta>` tags.
    meta: Regex,
    /// Script elements.
    script: Regex,
    /// Runs of blank lines.
    blank: Regex,
    /// RSS items.
    item: Regex,
}

impl Patterns {
    /// Compile every pattern.
    fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            email: Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.([A-Za-z]{2,})")?,
            phone: Regex::new(
                r"\+\d{1,3}[\s.-]?\(?\d{1,4}\)?(?:[\s.-]?\d{2,4}){2,4}|\b8[\s-]?\(?6\d{2}\)?[\s-]?\d{2}[\s-]?\d{3}\b",
            )?,
            blocks: [
                r"(?s)<!--.*?-->",
                r"(?is)<style\b.*?</style\s*>",
                r"(?is)<svg\b.*?</svg\s*>",
                r"(?is)<noscript\b.*?</noscript\s*>",
                r"(?is)<iframe\b.*?</iframe\s*>",
                r"(?is)<form\b.*?</form\s*>",
            ]
            .iter()
            .map(|p| Regex::new(p))
            .collect::<Result<_, _>>()?,
            link: Regex::new(r"(?is)<link\b[^>]*>")?,
            meta: Regex::new(r"(?is)<meta\b[^>]*>")?,
            script: Regex::new(r"(?is)<script\b([^>]*)>(.*?)</script\s*>")?,
            blank: Regex::new(r"\n[ \t]*(?:\n[ \t]*)+")?,
            item: Regex::new(r"(?s)<item>.*?</item>")?,
        })
    }
}

/// Placeholder first and last name.
const NAME: (&str, &str) = ("Vardas", "Pavardė");

/// Personal names in data fields: `firstName`/`lastName` values and
/// schema.org `Person` names. Each name is split into its words.
fn find_names(text: &str) -> Vec<String> {
    let pats = [
        r#""(?:firstName|lastName|givenName|familyName)"\s*:\s*"([^"]{2,60})""#,
        r#""@type"\s*:\s*"Person"[^{}]*?"name"\s*:\s*"([^"]{2,80})""#,
        r#""name"\s*:\s*"([^"]{2,80})"[^{}]*?"@type"\s*:\s*"Person""#,
    ];
    let mut out: Vec<String> = Vec::new();
    for p in pats {
        let Ok(re) = Regex::new(p) else { continue };
        for c in re.captures_iter(text) {
            let Some(m) = c.get(1) else { continue };
            for w in m.as_str().split_whitespace() {
                if w.chars().count() >= 3 && !out.iter().any(|o| o == w) && w != NAME.0 && w != NAME.1 {
                    out.push(w.to_string());
                }
            }
        }
    }
    out
}

/// Replace every word of every found name (whole words, any case; also
/// lowercase in slugs) with the placeholder.
fn scrub_names(text: &str, names: &[String]) -> String {
    let mut t = text.to_string();
    for (i, n) in names.iter().enumerate() {
        let stand_in = if i % 2 == 0 { NAME.0 } else { NAME.1 };
        let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(n))) else {
            continue;
        };
        t = re.replace_all(&t, stand_in).into_owned();
    }
    t
}

/// Replace e-mails and phones; e-mails get stable numbered stand-ins.
fn scrub(text: &str, p: &Patterns, emails: &mut BTreeMap<String, String>) -> String {
    let t = p.email.replace_all(text, |c: &Captures| {
        let all = c.get(0).map_or("", |m| m.as_str());
        let tld = c.get(1).map_or("", |m| m.as_str()).to_ascii_lowercase();
        if NOT_TLD.contains(&tld.as_str()) || all.ends_with("example.com") {
            return all.to_string();
        }
        let n = emails.len() + 1;
        emails
            .entry(all.to_ascii_lowercase())
            .or_insert_with(|| format!("contact{n}@example.com"))
            .clone()
    });
    p.phone.replace_all(&t, PHONE).into_owned()
}

/// Remove `<meta>` tags other than the charset declaration.
fn drop_meta(html: &str, p: &Patterns) -> String {
    p.meta
        .replace_all(html, |c: &Captures| {
            let tag = c.get(0).map_or("", |m| m.as_str());
            if tag.to_ascii_lowercase().contains("charset") {
                tag.to_string()
            } else {
                String::new()
            }
        })
        .into_owned()
}

/// `__NEXT_DATA__` page props the parsers read; every other prop (page
/// state copies, translations, "similar jobs") is dropped.
const NEXT_KEEP: &[&str] = &["searchResults", "vacancy"];

/// Keep only [`NEXT_KEEP`] page props and cut
/// `props.pageProps.searchResults.vacancies` to [`KEEP`].
fn trim_next_data(json: &str) -> Option<String> {
    let mut v: Value = serde_json::from_str(json).ok()?;
    if let Some(Value::Object(props)) = v.pointer_mut("/props/pageProps") {
        props.retain(|k, _| NEXT_KEEP.contains(&k.as_str()));
    }
    if let Some(Value::Array(a)) = v.pointer_mut("/props/pageProps/searchResults/vacancies") {
        a.truncate(KEEP);
    }
    // Keep `</` from closing the script element early.
    Some(serde_json::to_string(&v).ok()?.replace("</", "<\\/"))
}

/// Trim an HTML page.
fn trim_html(html: &str, p: &Patterns) -> String {
    let mut s = html.to_string();
    for b in &p.blocks {
        s = b.replace_all(&s, "").into_owned();
    }
    s = p
        .script
        .replace_all(&s, |c: &Captures| {
            let attrs = c.get(1).map_or("", |m| m.as_str());
            let body = c.get(2).map_or("", |m| m.as_str());
            if attrs.contains("__NEXT_DATA__") {
                let body = trim_next_data(body).unwrap_or_else(|| body.to_string());
                format!("<script{attrs}>{body}</script>")
            } else if attrs.contains("application/ld+json") {
                format!("<script{attrs}>{body}</script>")
            } else {
                String::new()
            }
        })
        .into_owned();
    s = p.link.replace_all(&s, "").into_owned();
    s = drop_meta(&s, p);
    p.blank.replace_all(&s, "\n").into_owned()
}

/// Cut job arrays in a JSON listing.
fn trim_json(text: &str) -> Option<String> {
    let mut v: Value = serde_json::from_str(text).ok()?;
    match &mut v {
        // Remote OK: a leading notice object, then jobs.
        Value::Array(a) => a.truncate(KEEP + 1),
        Value::Object(o) => {
            if let Some(Value::Array(a)) = o.get_mut("jobs") {
                a.truncate(KEEP);
            }
        }
        _ => {}
    }
    serde_json::to_string_pretty(&v).ok()
}

/// Keep the first [`KEEP`] RSS items.
fn trim_rss(text: &str, p: &Patterns) -> String {
    let items: Vec<_> = p.item.find_iter(text).collect();
    let (Some(first), Some(last)) = (items.first(), items.last()) else {
        return text.to_string();
    };
    let kept: Vec<&str> = items.iter().take(KEEP).map(|m| m.as_str()).collect();
    format!(
        "{}{}{}",
        &text[..first.start()],
        kept.join("\n    "),
        &text[last.end()..]
    )
}

/// Anonymise one site folder. Returns a summary line.
fn site(raw: &Path, out: &Path, p: &Patterns) -> Result<String, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut emails = BTreeMap::new();
    let mut parts = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(raw)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        let trimmed = match path.extension().and_then(|e| e.to_str()) {
            Some("html") => trim_html(&text, p),
            Some("json") if name == "meta.json" => text.clone(),
            Some("json") => trim_json(&text).unwrap_or_else(|| text.clone()),
            Some("xml") => trim_rss(&text, p),
            _ => continue,
        };
        let names = find_names(&trimmed);
        let clean = scrub_names(&scrub(&trimmed, p, &mut emails), &names);
        std::fs::write(out.join(&name), &clean).map_err(|e| format!("{name}: {e}"))?;
        parts.push(format!("{name} {}→{} KB", text.len() / 1024, clean.len() / 1024));
    }
    Ok(format!("{} ({} e-mails replaced)", parts.join(", "), emails.len()))
}

/// The `fixtures/` folder at the workspace root.
fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn main() -> std::process::ExitCode {
    let p = match Patterns::new() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let root = fixtures_dir();
    let raw = root.join("raw");
    let mut sites: Vec<String> = std::env::args().skip(1).collect();
    if sites.is_empty() {
        sites = std::fs::read_dir(&raw)
            .map(|d| {
                d.filter_map(Result::ok)
                    .filter(|e| e.path().is_dir())
                    .filter_map(|e| e.file_name().to_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        sites.sort();
    }
    let mut failed = false;
    for s in &sites {
        match site(&raw.join(s), &root.join(s), &p) {
            Ok(line) => println!("✓ {s}: {line}"),
            Err(e) => {
                failed = true;
                println!("✗ {s}: {e}");
            }
        }
    }
    if failed {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn scrubs_emails_and_phones() {
        let p = Patterns::new().unwrap();
        let mut m = BTreeMap::new();
        let out = scrub(
            "Write to Jonas.P@firma.lt or jonas.p@firma.lt, hr@other.com; call +370 612 34567 or 8 612 34567. logo@2x.png",
            &p,
            &mut m,
        );
        assert_eq!(
            out,
            "Write to contact1@example.com or contact1@example.com, contact2@example.com; call +370 600 00000 or +370 600 00000. logo@2x.png"
        );
        assert_eq!(scrub("+1 (415) 555-0134", &p, &mut m), PHONE);
        assert_eq!(
            scrub("salary 2800-3500 EUR, id 1685784", &p, &mut m),
            "salary 2800-3500 EUR, id 1685784"
        );
    }

    #[test]
    fn trims_html_keeping_data_scripts() {
        let p = Patterns::new().unwrap();
        let next = format!(
            r#"{{"props":{{"pageProps":{{"initialState":{{"big":1}},"searchResults":{{"vacancies":[{}]}}}}}}}}"#,
            (0..15)
                .map(|i| format!(r#"{{"id":{i},"t":"</b>"}}"#))
                .collect::<Vec<_>>()
                .join(",")
        );
        let html = format!(
            "<html><head><meta charset=\"utf-8\"><meta name=\"csrf\" content=\"x\"><link rel=stylesheet href=a.css>\
             <style>.a{{}}</style><script>track()</script><script type=\"application/ld+json\">{{\"@type\":\"JobPosting\"}}</script>\
             <script id=\"__NEXT_DATA__\" type=\"application/json\">{next}</script></head>\n\n\n<body><!-- c --><svg><path/></svg><a href=\"/j/1\">Job</a></body></html>"
        );
        let out = trim_html(&html, &p);
        assert!(out.contains("<meta charset=\"utf-8\">"));
        assert!(!out.contains("csrf") && !out.contains("stylesheet") && !out.contains("track()"));
        assert!(!out.contains("<svg") && !out.contains("<!--") && !out.contains(".a{"));
        assert!(out.contains("JobPosting") && out.contains("<a href=\"/j/1\">Job</a>"));
        assert!(out.contains(r#""id":9,"#) && !out.contains(r#""id":10,"#));
        assert!(out.contains(r"<\/b>"));
        assert!(!out.contains("initialState"));
    }

    #[test]
    fn scrubs_names_from_data_fields() {
        let t = r#"{"contacts":{"firstName":"Rūta","lastName":"Jonaitienė"}} Kontaktinis asmuo Rūta Jonaitienė
            {"@type":"Person","@id":"https://x.lt/#/Person/tomas-kalnas","name":"Tomas Kalnas"} Kalnasdaris stays"#;
        let names = find_names(t);
        assert_eq!(names, ["Rūta", "Jonaitienė", "Tomas", "Kalnas"]);
        let out = scrub_names(t, &names);
        assert!(!out.contains("Rūta") && !out.contains("Jonaitienė") && !out.contains("tomas-kalnas"));
        assert!(out.contains("Kontaktinis asmuo Vardas Pavardė") && out.contains("Kalnasdaris stays"));
        assert!(find_names(r#"{"@type":"Organization","name":"Acme UAB"}"#).is_empty());
    }

    #[test]
    fn trims_json_and_rss() {
        let p = Patterns::new().unwrap();
        let arr = format!("[{}]", (0..20).map(|i| i.to_string()).collect::<Vec<_>>().join(","));
        let v: Value = serde_json::from_str(&trim_json(&arr).unwrap()).unwrap();
        assert_eq!(v.as_array().unwrap().len(), KEEP + 1);
        let obj = format!(r#"{{"totalCount":20,"jobs":{arr}}}"#);
        let v: Value = serde_json::from_str(&trim_json(&obj).unwrap()).unwrap();
        assert_eq!(v["jobs"].as_array().unwrap().len(), KEEP);
        let rss = format!(
            "<rss><channel><title>x</title>{}</channel></rss>",
            (0..12)
                .map(|i| format!("<item><title>{i}</title></item>"))
                .collect::<String>()
        );
        let out = trim_rss(&rss, &p);
        assert_eq!(out.matches("<item>").count(), KEEP);
        assert!(out.starts_with("<rss><channel><title>x</title><item>") && out.ends_with("</channel></rss>"));
    }
}
