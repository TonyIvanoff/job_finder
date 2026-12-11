//! Full job descriptions from detail pages (spec §3.4).
//!
//! In order: the LinkedIn guest job page (description block + job-criteria
//! items, salary from a salary element or the text); a schema.org
//! `JobPosting` in JSON-LD (also inside `@graph` and arrays; `baseSalary`);
//! a `JobPosting` in microdata (`itemprop="description"`, as cvbankas uses);
//! else the page text without navigation, header, footer, aside, forms,
//! scripts and styles (taken from `<main>` when the page has one). Descriptions are cut to 12 000 characters.
//!
//! The page's apply link is read too: LinkedIn's hidden offsite `applyUrl`,
//! else the first short link whose text is an apply / send-CV phrase.

use crate::html::{element_text, html_to_text};
use crate::job::{Job, MAX_DESCRIPTION, apply_link, cut};
use crate::sites::linkedin;
use jf_core::salary::{RawSalary, from_api, parse_salary};
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

/// Elements left out of the fallback page text.
const FALLBACK_SKIP: &[&str] = &["nav", "header", "footer", "aside", "form"];

/// Elements left out of the `<main>` text.
const MAIN_SKIP: &[&str] = &["nav", "aside", "form"];

/// How deep the JSON-LD search for a `JobPosting` goes.
const MAX_DEPTH: usize = 8;

/// Lowercase phrases in a link text that mark an apply / send-CV link
/// (EN, LT, RU).
const APPLY_WORDS: &[&str] = &[
    "apply",
    "kandidatuoti",
    "kandidatavim",
    "siųsti cv",
    "siusti cv",
    "pateikti cv",
    "aplikuoti",
    "откликнуться",
    "отправить резюме",
    "отправить cv",
];

/// Lowercase words in a link text or target that mean it is not the
/// application itself (sign-up walls, AI auto-apply upsells).
const APPLY_SKIP: &[&str] = &[
    "auto-apply",
    "auto apply",
    "register",
    "signup",
    "sign-up",
    "login",
    "sign-in",
];

/// Longest link text taken as an apply button, in characters.
const MAX_APPLY_TEXT: usize = 40;

/// What a detail page adds to a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    /// Plain-text description, ≤ 12 000 characters.
    pub description: String,
    /// Salary, if the page states one in a structured way.
    pub salary: Option<RawSalary>,
    /// Where to apply / send a CV, if the page links to it.
    pub apply_url: Option<String>,
}

/// Whether a job still needs its detail page (its source gave no description).
pub fn needs_detail(job: &Job) -> bool {
    job.description.is_none()
}

/// The page to fetch for a job's description: LinkedIn's guest job API,
/// else the job URL.
pub fn detail_url(job: &Job) -> String {
    let num = job.id.rsplit(':').next().unwrap_or("");
    if is_linkedin(&job.site) && !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
        linkedin::detail_url(num)
    } else {
        job.url.clone()
    }
}

/// `linkedin` or `linkedin_eu`.
fn is_linkedin(site: &str) -> bool {
    site == linkedin::KEY || site == linkedin::KEY_EU
}

/// Parse a detail page of a job from `site`, fetched from `page_url`
/// (relative apply links resolve against it). `None` if no text was found.
pub fn parse_detail(site: &str, page_url: &str, html: &str) -> Option<Detail> {
    let doc = Html::parse_document(html);
    let found = (if is_linkedin(site) { from_linkedin(&doc) } else { None })
        .or_else(|| from_json_ld(&doc))
        .or_else(|| from_microdata(&doc))
        .or_else(|| fallback(&doc))?;
    let apply_url = (if is_linkedin(site) {
        linkedin_apply_url(html)
    } else {
        None
    })
    .or_else(|| apply_anchor(&doc, page_url));
    Some(Detail {
        description: cut(&found.description, MAX_DESCRIPTION).to_string(),
        salary: found.salary,
        apply_url,
    })
}

/// LinkedIn's offsite apply link: `<code id="applyUrl"><!--"https://…"--></code>`.
fn linkedin_apply_url(html: &str) -> Option<String> {
    let re = regex::Regex::new(r#"id="applyUrl"[^>]*>\s*<!--\s*"([^"]+)"\s*-->"#).ok()?;
    let raw = re.captures(html)?.get(1)?.as_str().replace("&amp;", "&");
    apply_link(None, &raw)
}

/// The first link whose short text is an apply phrase ([`APPLY_WORDS`]) and
/// that is not an in-page anchor or a sign-up wall ([`APPLY_SKIP`]).
fn apply_anchor(doc: &Html, page_url: &str) -> Option<String> {
    let sel = Selector::parse("a[href]").ok()?;
    doc.select(&sel).find_map(|a| {
        let text = a.text().collect::<Vec<_>>().join(" ");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let href = a.value().attr("href")?.trim();
        let target = href.to_lowercase();
        let wanted = text.chars().count() <= MAX_APPLY_TEXT
            && APPLY_WORDS.iter().any(|w| text.contains(w))
            && !href.starts_with('#')
            && !APPLY_SKIP.iter().any(|w| text.contains(w) || target.contains(w));
        if wanted { apply_link(Some(page_url), href) } else { None }
    })
}

/// The first element matching `sel`.
fn first<'a>(doc: &'a Html, sel: &str) -> Option<ElementRef<'a>> {
    Selector::parse(sel).ok().and_then(|s| doc.select(&s).next())
}

/// A detail with text, or `None` for blank text.
fn detail(description: String, salary: Option<RawSalary>) -> Option<Detail> {
    (!description.trim().is_empty()).then_some(Detail {
        description,
        salary,
        apply_url: None,
    })
}

/// The LinkedIn guest job page: description markup, then "Seniority level:
/// …" lines from the criteria list.
fn from_linkedin(doc: &Html) -> Option<Detail> {
    let body = first(doc, ".show-more-less-html__markup").or_else(|| first(doc, ".description__text"))?;
    let mut text = element_text(body, &["button"]);
    if let Ok(items) = Selector::parse(".description__job-criteria-item") {
        let criteria: Vec<String> = doc
            .select(&items)
            .filter_map(|li| {
                let head = crate::card::select_text(li, ".description__job-criteria-subheader");
                let value = crate::card::select_text(li, ".description__job-criteria-text");
                (!head.is_empty() && !value.is_empty()).then(|| format!("{head}: {value}"))
            })
            .collect();
        if !criteria.is_empty() {
            text = format!("{text}\n\n{}", criteria.join("\n"));
        }
    }
    let salary = first(doc, ".salary, .compensation__salary")
        .and_then(|e| parse_salary(&element_text(e, &[])))
        .or_else(|| parse_salary(&text));
    detail(text, salary)
}

/// Parse JSON-LD leniently: as is; with HTML entities decoded (some sites
/// escape the whole script); with raw control characters inside strings
/// turned into spaces.
pub fn parse_json_ld(text: &str) -> Option<Value> {
    let text = text.trim();
    if let Ok(v) = serde_json::from_str(text) {
        return Some(v);
    }
    let decoded = if text.contains("&quot;") {
        Html::parse_fragment(text).root_element().text().collect::<String>()
    } else {
        text.to_string()
    };
    if let Ok(v) = serde_json::from_str(&decoded) {
        return Some(v);
    }
    let spaced: String = decoded.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    serde_json::from_str(&spaced).ok()
}

/// Whether a JSON-LD node is a `JobPosting`.
fn is_job_posting(v: &Value) -> bool {
    match v.get("@type") {
        Some(Value::String(t)) => t == "JobPosting",
        Some(Value::Array(ts)) => ts.iter().any(|t| t.as_str() == Some("JobPosting")),
        _ => false,
    }
}

/// The first `JobPosting` node in a JSON-LD value (objects, arrays,
/// `@graph`).
pub fn find_job_posting(v: &Value) -> Option<&Value> {
    /// Depth-limited search.
    fn go(v: &Value, depth: usize) -> Option<&Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        match v {
            Value::Object(m) if is_job_posting(v) => Some(v).filter(|_| !m.is_empty()),
            Value::Object(m) => m.values().find_map(|x| go(x, depth + 1)),
            Value::Array(a) => a.iter().find_map(|x| go(x, depth + 1)),
            _ => None,
        }
    }
    go(v, 0)
}

/// A `baseSalary` (`MonetaryAmount`): `value` is a number or a
/// `QuantitativeValue` with `minValue`/`maxValue`/`value`/`unitText`.
pub fn base_salary(v: &Value) -> Option<RawSalary> {
    let currency = v.get("currency").and_then(Value::as_str);
    let value = v.get("value")?;
    let (min, max, unit) = if value.is_object() {
        let single = value.get("value").unwrap_or(&Value::Null);
        (
            value.get("minValue").unwrap_or(single),
            value.get("maxValue").unwrap_or(single),
            value.get("unitText").and_then(Value::as_str),
        )
    } else {
        (value, value, v.get("unitText").and_then(Value::as_str))
    };
    from_api(min, max, unit, currency)
}

/// A JSON-LD description as plain text (HTML, possibly entity-escaped).
fn ld_text(s: &str) -> String {
    let t = html_to_text(s);
    if t.contains('<') && t.contains('>') {
        html_to_text(&t)
    } else {
        t
    }
}

/// The first JSON-LD `JobPosting` with a description.
fn from_json_ld(doc: &Html) -> Option<Detail> {
    let sel = Selector::parse(r#"script[type="application/ld+json"]"#).ok()?;
    doc.select(&sel).find_map(|script| {
        let v = parse_json_ld(&script.text().collect::<String>())?;
        let job = find_job_posting(&v)?;
        let text = ld_text(job.get("description").and_then(Value::as_str).unwrap_or(""));
        detail(text, job.get("baseSalary").and_then(base_salary))
    })
}

/// A microdata `JobPosting`'s `description` element.
fn from_microdata(doc: &Html) -> Option<Detail> {
    let el = first(doc, r#"[itemtype*="schema.org/JobPosting"] [itemprop="description"]"#)?;
    detail(element_text(el, &[]), None)
}

/// The page text without navigation and page chrome: the `<main>` element
/// if there is one (a `<header>` inside it belongs to the job), else the
/// whole body.
fn fallback(doc: &Html) -> Option<Detail> {
    if let Some(main) = first(doc, "main") {
        let text = element_text(main, MAIN_SKIP);
        if !text.trim().is_empty() {
            return detail(text, None);
        }
    }
    let root = first(doc, "body").unwrap_or_else(|| doc.root_element());
    detail(element_text(root, FALLBACK_SKIP), None)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use jf_core::salary::SalaryPeriod;
    use serde_json::json;

    /// A captured detail page (plan 4.0).
    fn fixture(site: &str) -> String {
        let path = format!("{}/../../fixtures/{site}/detail.html", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn linkedin_page() {
        let d = parse_detail(linkedin::KEY, "https://x.lt/j/1", &fixture("linkedin")).unwrap();
        assert!(
            d.description.starts_with("Location: Kaunas, Lithuania (Hybrid)"),
            "{}",
            d.description
        );
        assert!(d.description.contains("Seniority level: Not Applicable"));
        assert!(d.description.contains("Industries: Software Development"));
        assert!(!d.description.contains("Show more"));
        insta::assert_snapshot!("linkedin_detail", d.description);
    }

    #[test]
    fn json_ld_pages() {
        // @graph (cvmarket), entity-escaped script (cvonline), raw newlines (wwr),
        // several scripts (jobicy, remoteok).
        for site in ["cvmarket", "cvonline", "wwr", "jobicy", "remoteok"] {
            let d = parse_detail(site, "https://x.lt/j/1", &fixture(site)).unwrap();
            assert!(d.description.len() > 300, "{site}: {}", d.description);
            assert!(
                !d.description.contains("<p>") && !d.description.contains("&lt;"),
                "{site}"
            );
        }
        let jobicy = parse_detail("jobicy", "https://x.lt/j/1", &fixture("jobicy")).unwrap();
        let sal = jobicy.salary.unwrap();
        assert_eq!(sal.currency.as_deref(), Some("GBP"));
        assert_eq!(sal.period, SalaryPeriod::Year);
        let remoteok = parse_detail("remoteok", "https://x.lt/j/1", &fixture("remoteok")).unwrap();
        assert!(remoteok.description.starts_with("The weaponization of AI"));
        assert_eq!(remoteok.salary.unwrap().lo, 110_000);
        let wwr = parse_detail("wwr", "https://x.lt/j/1", &fixture("wwr")).unwrap();
        insta::assert_snapshot!("wwr_detail", wwr.description);
    }

    #[test]
    fn microdata_and_fallback_pages() {
        let cvbankas = parse_detail("cvbankas", "https://x.lt/j/1", &fixture("cvbankas")).unwrap();
        assert!(cvbankas.description.len() > 200);
        insta::assert_snapshot!("cvbankas_detail", cvbankas.description);
        let cvlt = parse_detail("cvlt", "https://x.lt/j/1", &fixture("cvlt")).unwrap();
        assert!(cvlt.description.starts_with("Mėsininkas"), "{}", cvlt.description);
        insta::assert_snapshot!("cvlt_detail", cvlt.description);
        assert!(cvlt.description.chars().count() <= MAX_DESCRIPTION);
    }

    /// Apply links from the captured pages: absolute (cvbankas), relative
    /// (cv.lt, cvmarket, Remote OK), a sign-up wall skipped (WWR), an in-page
    /// anchor skipped (Jobicy); LinkedIn's hidden offsite link.
    #[test]
    fn apply_links() {
        let at = |site: &str, url: &str| parse_detail(site, url, &fixture(site)).unwrap().apply_url;
        assert_eq!(
            at("cvbankas", "https://www.cvbankas.lt/x/1-14198416").as_deref(),
            Some("https://www.cvbankas.lt/kandidatuoti-neuzsiregistravus-14198416")
        );
        let cvlt = at("cvlt", "https://www.cv.lt/x-428808960").unwrap();
        assert!(
            cvlt.starts_with("https://www.cv.lt/jobs/428808960/apply-2-ats?redirect="),
            "{cvlt}"
        );
        let cvmarket = at("cvmarket", "https://www.cvmarket.lt/x/2312329").unwrap();
        assert!(
            cvmarket.starts_with("https://www.cvmarket.lt/application-split?job_id="),
            "{cvmarket}"
        );
        assert_eq!(
            at("remoteok", "https://remoteok.com/remote-jobs/x-1138681").as_deref(),
            Some("https://remoteok.com/l/1138681")
        );
        assert_eq!(at("wwr", "https://weworkremotely.com/remote-jobs/x"), None);
        let jobicy = at("jobicy", "https://jobicy.com/jobs/1").unwrap();
        assert!(jobicy.starts_with("https://jobicy.com/jobs/"), "{jobicy}");

        let li = r#"<html><body><code id="applyUrl" style="display: none"><!--"https://ats.example.com/apply?id=1&amp;s=li"--></code>
            <div class="show-more-less-html__markup">Lead a team.</div></body></html>"#;
        let d = parse_detail(linkedin::KEY, "https://www.linkedin.com/jobs/view/1/", li).unwrap();
        assert_eq!(d.apply_url.as_deref(), Some("https://ats.example.com/apply?id=1&s=li"));
        let plain = r##"<main><p>Job text</p><a href="#form">Apply</a><a href="javascript:go()">Apply now</a>
            <a href="/about">Apply your skills at a great company that values your growth and career</a></main>"##;
        assert_eq!(
            parse_detail("cvlt", "https://www.cv.lt/x-1", plain).unwrap().apply_url,
            None
        );
    }

    #[test]
    fn json_ld_shapes() {
        let graph = json!({"@graph": [{"@type": "Organization"}, [{"@type": ["Thing", "JobPosting"], "title": "x"}]]});
        assert_eq!(find_job_posting(&graph).unwrap()["title"], "x");
        assert!(find_job_posting(&json!({"@type": "Product"})).is_none());
        let s = base_salary(
            &json!({"currency": "EUR", "value": {"minValue": 3000, "maxValue": 4000, "unitText": "MONTH"}}),
        )
        .unwrap();
        assert_eq!((s.lo, s.hi, s.period), (3000, 4000, SalaryPeriod::Month));
        let s = base_salary(&json!({"currency": "USD", "value": {"value": 40, "unitText": "HOUR"}})).unwrap();
        assert_eq!((s.lo, s.hi, s.period), (40, 40, SalaryPeriod::Hour));
        let s = base_salary(&json!({"currency": "EUR", "value": 60000, "unitText": "YEAR"})).unwrap();
        assert_eq!(s.period, SalaryPeriod::Year);
        assert!(base_salary(&json!({"currency": "EUR"})).is_none());
        assert!(parse_json_ld("{&quot;a&quot;:1}").is_some());
        assert!(parse_json_ld("{\"a\":\"x\ny\"}").is_some());
        assert!(parse_json_ld("nope").is_none());
    }

    #[test]
    fn fallback_skips_chrome_and_urls() {
        let html = r#"<html><body><nav>Menu</nav><header>Logo</header><main><h1>PM</h1><p>Lead a team.</p>
            <form>Search</form></main><aside>Ads</aside><footer>©</footer><script>x()</script></body></html>"#;
        assert_eq!(
            parse_detail("cvlt", "https://x.lt/j/1", html).unwrap().description,
            "PM\n\nLead a team."
        );
        let no_main = "<body><header>Logo</header><div>Job text</div><footer>©</footer></body>";
        assert_eq!(
            parse_detail("cvlt", "https://x.lt/j/1", no_main).unwrap().description,
            "Job text"
        );
        assert_eq!(
            parse_detail("cvlt", "https://x.lt/j/1", "<html><body><nav>Menu</nav></body></html>"),
            None
        );
        let li = Job::new(
            linkedin::KEY,
            "4496665425",
            "https://www.linkedin.com/jobs/view/4496665425/",
            "PM",
        );
        assert_eq!(
            detail_url(&li),
            "https://www.linkedin.com/jobs-guest/jobs/api/jobPosting/4496665425"
        );
        let other = Job::new("cvlt", "428808960", "https://www.cv.lt/x-428808960", "PM");
        assert_eq!(detail_url(&other), "https://www.cv.lt/x-428808960");
        assert!(needs_detail(&other));
        assert!(!needs_detail(&other.description("text")));
    }
}
