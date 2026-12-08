//! Job cards on HTML listing pages (spec §3.3 "other HTML portals"): every
//! anchor matching a site's link pattern is a job; its card (the nearest
//! `<article>` around it, else the anchor) gives title, company and the
//! remaining text as details, with the salary parsed from those details.

use crate::html::text_chunks;
use crate::job::Job;
use jf_core::salary::parse_salary;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};

/// How one site's listing cards look.
#[derive(Debug, Clone, Copy)]
pub struct CardSite<'a> {
    /// Source key.
    pub key: &'a str,
    /// Base URL for relative links.
    pub base: &'a str,
    /// Absolute job URL pattern; group 1 = the job key.
    pub link: &'a Regex,
    /// URL substrings that mark non-job pages matching the pattern
    /// (e.g. employer pages).
    pub exclude: &'a [&'a str],
    /// Title element inside the card (else the anchor's first text chunk).
    pub title: &'a str,
    /// Company element inside the card.
    pub company: &'a str,
}

/// First text of the first element matching `sel` inside `el`, chunks
/// joined by a space; empty if none.
pub fn select_text(el: ElementRef<'_>, sel: &str) -> String {
    Selector::parse(sel)
        .ok()
        .and_then(|s| el.select(&s).next())
        .map(|e| text_chunks(e).join(" "))
        .unwrap_or_default()
}

/// The nearest `<article>` ancestor of `a`, else `a` itself.
fn card_of(a: ElementRef<'_>) -> ElementRef<'_> {
    a.ancestors()
        .filter_map(ElementRef::wrap)
        .find(|e| e.value().name() == "article")
        .unwrap_or(a)
}

/// Parse a listing page's job cards.
pub fn parse_cards(html: &str, site: &CardSite<'_>) -> Vec<Job> {
    let (Ok(anchors), Ok(base)) = (Selector::parse("a[href]"), url::Url::parse(site.base)) else {
        return Vec::new();
    };
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    for a in doc.select(&anchors) {
        let Some(href) = a.value().attr("href") else { continue };
        let Ok(abs) = base.join(href.trim()) else { continue };
        let mut abs = abs;
        abs.set_query(None);
        abs.set_fragment(None);
        let abs = abs.to_string();
        if site.exclude.iter().any(|x| abs.contains(x)) {
            continue;
        }
        let Some(key) = site
            .link
            .captures(&abs)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
        else {
            continue;
        };
        let card = card_of(a);
        let mut title = select_text(card, site.title);
        if title.is_empty() {
            title = text_chunks(a).first().cloned().unwrap_or_default();
        }
        let company = select_text(card, site.company);
        let mut rest: Vec<String> = Vec::new();
        for c in text_chunks(card) {
            if c != title && c != company && !rest.contains(&c) {
                rest.push(c);
            }
        }
        let salary = parse_salary(&rest.join(" "));
        out.push(
            Job::new(site.key, &key, &abs, &title)
                .company(&company)
                .details(&rest.join(" · "))
                .salary(salary),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn cards_and_fallbacks() {
        let link = Regex::new(r"^https://x\.lt/[a-z-]+-(\d{3,})$").unwrap();
        let site = CardSite {
            key: "x",
            base: "https://x.lt/",
            link: &link,
            exclude: &["-imones-"],
            title: "h2",
            company: ".co",
        };
        let html = r#"
            <article><a href="/pm-123?ref=list#top"><h2>PM</h2></a><span class="co">Acme</span>
              <span>Vilnius</span><span>2000 - 3000 €/mėn.</span><span>Vilnius</span></article>
            <a href="/acme-imones-55555">Acme</a>
            <a href="/bare-job-456">Bare job</a><a href="/x-1">short id</a>"#;
        let jobs = parse_cards(html, &site);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].id, "x:123");
        assert_eq!(jobs[0].url, "https://x.lt/pm-123");
        assert_eq!((jobs[0].title.as_str(), jobs[0].company.as_str()), ("PM", "Acme"));
        assert_eq!(jobs[0].details, "Vilnius · 2000 - 3000 €/mėn.");
        assert_eq!(jobs[0].salary.as_ref().unwrap().lo, 2000);
        assert_eq!(jobs[1].title, "Bare job");
        assert_eq!(jobs[1].details, "");
        assert!(parse_cards("", &site).is_empty());
    }
}
