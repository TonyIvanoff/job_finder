//! Dev-only fixture capture tool (plan task 4.0, decision D31). Not shipped.
//!
//! ```text
//! cargo run -p jf-sources --example capture -- <site>... | all  [--kw <keyword>] [--no-detail]
//! ```
//!
//! For each site: one listing page with the keyword (default "manager"), then
//! one detail page picked from the listing, all through the real polite
//! client (per-host pauses with jitter, back-off on 429/503/999, cooldown).
//! Files go to `fixtures/raw/<site>/` (gitignored): `listing.<ext>`,
//! `detail.html`, `meta.json`. They are anonymised by hand before being
//! copied to `fixtures/<site>/`. No other traffic is made.

use jf_net::clock::{Clock, SystemClock};
use jf_net::cooldown::CooldownStore;
use jf_net::events::NetEvent;
use jf_net::fetch::{Fetcher, ReqwestFetcher, Response};
use jf_net::limiter::{Limiter, RandomJitter, RateLimits};
use jf_net::retry::{PoliteClient, RetryPolicy};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The keyword used when `--kw` is not given (spec §3.2 test default).
const DEFAULT_KW: &str = "manager";

/// One built-in source as the capture tool sees it (spec §3.1).
#[derive(Debug, Clone, Copy)]
struct Site {
    /// Source key.
    key: &'static str,
    /// Listing URL; `{kw}` is replaced by the URL-encoded keyword.
    listing: &'static str,
    /// File extension for the listing body.
    ext: &'static str,
    /// Pattern an absolute URL must match to be taken as the detail page;
    /// empty = no detail page.
    detail: &'static str,
}

/// All built-in sources, in spec §3.1 order.
const SITES: &[Site] = &[
    Site {
        key: "linkedin",
        listing: "https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?keywords={kw}&location=Lithuania&f_TPR=r604800&start=0",
        ext: "html",
        detail: r"^https?://[a-z]+\.linkedin\.com/jobs/view/[^?#]*?(\d{6,})",
    },
    Site {
        key: "cvbankas",
        listing: "https://www.cvbankas.lt/?keyw={kw}&page=1",
        ext: "html",
        detail: r"^https?://(www\.)?cvbankas\.lt/[^/?#]+/\d+-\d+/?$",
    },
    Site {
        key: "cvonline",
        listing: "https://www.cvonline.lt/lt/search?keywords%5B0%5D={kw}&offset=0",
        ext: "html",
        // A Next.js page: jobs are in `__NEXT_DATA__`, not in links; the detail
        // URL is built from the first vacancy id (see `pick_detail`).
        detail: "next-data",
    },
    Site {
        key: "cvmarket",
        listing: "https://www.cvmarket.lt/joboffers.php?keyword={kw}&start=0",
        ext: "html",
        detail: r"^https?://(www\.)?cvmarket\.lt/[^?#]*-\d{6,}",
    },
    Site {
        key: "cvlt",
        listing: "https://www.cv.lt/jobs?keyword={kw}&start=0",
        ext: "html",
        detail: r"^https?://(www\.)?cv\.lt/[a-z0-9-]+-\d{7,}/?$",
    },
    Site {
        key: "linkedin_eu",
        listing: "https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?keywords={kw}&location=European%20Union&f_WT=2&f_TPR=r604800&start=0",
        ext: "html",
        // Same detail format as `linkedin`: not fetched twice.
        detail: "",
    },
    Site {
        key: "jobicy",
        listing: "https://jobicy.com/api/v2/remote-jobs?count=50&geo=europe&tag={kw}",
        ext: "json",
        detail: r"^https?://(www\.)?jobicy\.com/jobs/[^?#]+",
    },
    Site {
        key: "himalayas",
        listing: "https://himalayas.app/jobs/api/search?q={kw}",
        ext: "json",
        // The API carries the full description; job pages sit behind a bot
        // check (HTTP 403), so none is fetched.
        detail: "",
    },
    Site {
        key: "remoteok",
        listing: "https://remoteok.com/api",
        ext: "json",
        detail: r"(?i)^https?://(www\.)?remoteok\.com/remote-jobs/[^?#]+",
    },
    Site {
        key: "wwr",
        listing: "https://weworkremotely.com/categories/remote-management-and-finance-jobs.rss",
        ext: "xml",
        detail: r"^https?://(www\.)?weworkremotely\.com/remote-jobs/[^?#]+",
    },
];

/// Parsed command line.
#[derive(Debug, PartialEq)]
struct Args {
    /// Sites to capture.
    sites: Vec<Site>,
    /// Search keyword.
    kw: String,
    /// Fetch the detail page too.
    detail: bool,
}

/// Parse arguments (without the program name).
fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut sites = Vec::new();
    let mut kw = DEFAULT_KW.to_string();
    let mut detail = true;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--kw" => kw = it.next().ok_or("--kw needs a value")?.clone(),
            "--no-detail" => detail = false,
            "all" => sites.extend_from_slice(SITES),
            name => {
                let site = SITES
                    .iter()
                    .find(|s| s.key == name)
                    .ok_or_else(|| format!("unknown site {name:?}"))?;
                sites.push(*site);
            }
        }
    }
    if sites.is_empty() {
        return Err("name at least one site, or `all`".into());
    }
    sites.dedup_by_key(|s| s.key);
    Ok(Args { sites, kw, detail })
}

impl PartialEq for Site {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

/// The listing URL for a keyword.
fn listing_url(site: &Site, kw: &str) -> String {
    let enc: String = url::form_urlencoded::byte_serialize(kw.as_bytes()).collect();
    site.listing.replace("{kw}", &enc)
}

/// Every absolute URL in a body: `href`/`src`/`<link>` values resolved
/// against the page URL, plus bare `http(s)://` strings (JSON with `\/`
/// unescaped). In order of appearance, first occurrence only.
fn candidate_urls(body: &str, base: &str) -> Vec<String> {
    let Ok(base) = url::Url::parse(base) else {
        return Vec::new();
    };
    let text = body.replace("\\/", "/").replace("&amp;", "&");
    let attr =
        Regex::new(r#"(?i)(?:href|src)\s*=\s*["']([^"']+)["']|<link>\s*([^<\s]+)\s*</link>|(https?://[^\s"'<>\\]+)"#);
    let Ok(attr) = attr else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for c in attr.captures_iter(&text) {
        let Some(raw) = c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3)) else {
            continue;
        };
        let Ok(u) = base.join(raw.as_str().trim()) else {
            continue;
        };
        let s = u.to_string();
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// The detail page URL for a site from its listing, if one matches.
fn pick_detail(site: &Site, body: &str, listing: &str) -> Option<String> {
    if site.detail.is_empty() {
        return None;
    }
    if site.key == "cvonline" {
        let id = next_data_vacancy_id(body)?;
        return Some(format!("https://www.cvonline.lt/lt/vacancy/{id}"));
    }
    let re = Regex::new(site.detail).ok()?;
    let found = candidate_urls(body, listing)
        .into_iter()
        .find(|u| u != listing && re.is_match(u))?;
    if site.key == "linkedin" {
        // The guest API serves the detail block (spec §3.1).
        let num = re.captures(&found)?.get(1)?.as_str().to_string();
        return Some(format!("https://www.linkedin.com/jobs-guest/jobs/api/jobPosting/{num}"));
    }
    Some(found)
}

/// The first vacancy id in a cvonline page's `__NEXT_DATA__`
/// (`props.pageProps.searchResults.vacancies[0].id`).
fn next_data_vacancy_id(body: &str) -> Option<u64> {
    let start = body.find("<script id=\"__NEXT_DATA__\"")?;
    let json_start = start + body[start..].find('>')? + 1;
    let json_end = json_start + body[json_start..].find("</script>")?;
    let data: serde_json::Value = serde_json::from_str(&body[json_start..json_end]).ok()?;
    data.pointer("/props/pageProps/searchResults/vacancies/0/id")?.as_u64()
}

/// One saved response for `meta.json`.
fn meta_entry(kind: &str, url: &str, file: &str, resp: &Response) -> serde_json::Value {
    serde_json::json!({
        "kind": kind,
        "url": url,
        "file": file,
        "status": resp.status,
        "content_type": resp.header("content-type"),
        "bytes": resp.body.len(),
    })
}

/// Fetch and save one site. Returns a one-line summary.
async fn capture(client: &PoliteClient, site: &Site, args: &Args, dir: &Path) -> Result<String, String> {
    let out = dir.join(site.key);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let save = |name: &str, body: &str| std::fs::write(out.join(name), body).map_err(|e| format!("{name}: {e}"));
    let mut meta = Vec::new();

    let url = listing_url(site, &args.kw);
    println!("→ {} listing: {url}", site.key);
    let resp = client
        .get(&url)
        .await
        .map_err(|e| format!("listing: {e} ({})", e.code()))?;
    let file = format!("listing.{}", site.ext);
    save(&file, &resp.body)?;
    meta.push(meta_entry("listing", &url, &file, &resp));
    let mut summary = format!("listing HTTP {} {} bytes", resp.status, resp.body.len());

    if args.detail && resp.is_success() {
        match pick_detail(site, &resp.body, &url) {
            Some(durl) => {
                println!("→ {} detail: {durl}", site.key);
                match client.get(&durl).await {
                    Ok(d) => {
                        save("detail.html", &d.body)?;
                        meta.push(meta_entry("detail", &durl, "detail.html", &d));
                        summary.push_str(&format!(", detail HTTP {} {} bytes", d.status, d.body.len()));
                    }
                    Err(e) => summary.push_str(&format!(", detail failed: {e}")),
                }
            }
            None if !site.detail.is_empty() => summary.push_str(", no detail link found"),
            None => {}
        }
    }

    let meta = serde_json::json!({
        "site": site.key,
        "keyword": args.kw,
        "captured_at": SystemClock.wall().to_rfc3339(),
        "files": meta,
    });
    let text = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    save("meta.json", &text)?;
    Ok(summary)
}

/// `fixtures/raw/` at the workspace root.
fn raw_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/raw")
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse_args(&argv) {
        Ok(a) => a,
        Err(e) => {
            let keys: Vec<_> = SITES.iter().map(|s| s.key).collect();
            eprintln!("error: {e}\nusage: capture <site>... | all [--kw <keyword>] [--no-detail]");
            eprintln!("sites: {}", keys.join(", "));
            return std::process::ExitCode::from(2);
        }
    };
    let dir = raw_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("error: {}: {e}", dir.display());
        return std::process::ExitCode::FAILURE;
    }

    let fetcher: Arc<dyn Fetcher> = match ReqwestFetcher::new() {
        Ok(f) => Arc::new(f),
        Err(e) => {
            eprintln!("error: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let limiter = Arc::new(Limiter::new(
        RateLimits::default(),
        Arc::clone(&clock),
        Arc::new(RandomJitter),
    ));
    let cooldowns = Arc::new(CooldownStore::load(dir.join("cooldown.json"), clock.wall()));
    let offset = *chrono::Local::now().offset();
    let client = PoliteClient::new(fetcher, limiter, clock, RetryPolicy::default())
        .with_cooldowns(cooldowns)
        .with_log(Arc::new(move |e: NetEvent| println!("  {}", e.line(offset))));

    let mut failed = 0;
    for site in &args.sites {
        match capture(&client, site, &args, &dir).await {
            Ok(s) => println!("✓ {}: {s}", site.key),
            Err(e) => {
                failed += 1;
                println!("✗ {}: {e}", site.key);
            }
        }
    }
    println!("\nSaved under {}", dir.display());
    if failed > 0 {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Strings to an argument vector.
    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_string()).collect()
    }

    /// The site with this key.
    fn site(key: &str) -> Site {
        *SITES.iter().find(|s| s.key == key).unwrap()
    }

    #[test]
    fn args() {
        let a = parse_args(&argv(&["cvbankas", "remoteok", "--kw", "project manager"])).unwrap();
        assert_eq!(
            a.sites.iter().map(|s| s.key).collect::<Vec<_>>(),
            ["cvbankas", "remoteok"]
        );
        assert_eq!(a.kw, "project manager");
        assert!(a.detail);
        let a = parse_args(&argv(&["all", "--no-detail"])).unwrap();
        assert_eq!(a.sites.len(), SITES.len());
        assert_eq!(a.kw, DEFAULT_KW);
        assert!(!a.detail);
        assert!(parse_args(&argv(&[])).is_err());
        assert!(parse_args(&argv(&["nosuch"])).is_err());
        assert!(parse_args(&argv(&["cvlt", "--kw"])).is_err());
    }

    #[test]
    fn site_patterns_compile_and_urls_encode() {
        for s in SITES {
            if !s.detail.is_empty() {
                Regex::new(s.detail).unwrap();
            }
        }
        assert_eq!(
            listing_url(&site("cvbankas"), "projektų vadovas"),
            "https://www.cvbankas.lt/?keyw=projekt%C5%B3+vadovas&page=1"
        );
        assert_eq!(listing_url(&site("remoteok"), "x"), "https://remoteok.com/api");
    }

    #[test]
    fn candidates_from_html_and_json() {
        let html = r#"<a href="/vadybininkas-vilniuje/1234567-89">x</a> <a href='https://www.cvbankas.lt/?page=2&amp;keyw=a'>2</a>"#;
        let c = candidate_urls(html, "https://www.cvbankas.lt/?keyw=a");
        assert_eq!(
            c,
            [
                "https://www.cvbankas.lt/vadybininkas-vilniuje/1234567-89",
                "https://www.cvbankas.lt/?page=2&keyw=a"
            ]
        );
        let json = r#"[{"legal":"x"},{"url":"https:\/\/remoteOK.com\/remote-jobs\/remote-pm-acme-1093","x":"https://remoteok.com/remote-jobs/remote-pm-acme-1093"}]"#;
        // Host case is normalised, so both spellings are one URL.
        assert_eq!(
            candidate_urls(json, "https://remoteok.com/api"),
            ["https://remoteok.com/remote-jobs/remote-pm-acme-1093"]
        );
        let rss = "<item><title>A: B</title><link>https://weworkremotely.com/remote-jobs/acme-b</link></item>";
        assert_eq!(
            candidate_urls(rss, "https://weworkremotely.com/x.rss"),
            ["https://weworkremotely.com/remote-jobs/acme-b"]
        );
    }

    #[test]
    fn detail_picks() {
        let html = r#"<a href="https://www.cvbankas.lt/?keyw=a">self</a><a href="/apie">about</a><a href="/vadovas/1234567-89">job</a>"#;
        assert_eq!(
            pick_detail(&site("cvbankas"), html, "https://www.cvbankas.lt/?keyw=a").as_deref(),
            Some("https://www.cvbankas.lt/vadovas/1234567-89")
        );
        let li = r#"<a class="base-card__full-link" href="https://lt.linkedin.com/jobs/view/project-manager-at-acme-4012345678?position=1&amp;refId=x">"#;
        assert_eq!(
            pick_detail(&site("linkedin"), li, "https://www.linkedin.com/jobs-guest/x").as_deref(),
            Some("https://www.linkedin.com/jobs-guest/jobs/api/jobPosting/4012345678")
        );
        let json = r#"{"jobs":[{"url":"https:\/\/jobicy.com\/jobs\/123-remote-pm"}]}"#;
        assert_eq!(
            pick_detail(&site("jobicy"), json, "https://jobicy.com/api/v2/remote-jobs").as_deref(),
            Some("https://jobicy.com/jobs/123-remote-pm")
        );
        assert_eq!(
            pick_detail(&site("linkedin_eu"), li, "https://www.linkedin.com/x"),
            None
        );
        assert_eq!(
            pick_detail(&site("cvlt"), "<a href='/about'>a</a>", "https://www.cv.lt/jobs"),
            None
        );
        let cvlt = r#"<img src="/job_logos/thmb-160-160-2312234-7d9db0e8.png"><a href="/media-project-manager-vilnius-uab-428808953">"#;
        assert_eq!(
            pick_detail(&site("cvlt"), cvlt, "https://www.cv.lt/jobs").as_deref(),
            Some("https://www.cv.lt/media-project-manager-vilnius-uab-428808953")
        );
        let next = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"searchResults":{"vacancies":[{"id":1685784,"positionTitle":"PM"}]}}}}</script>"#;
        assert_eq!(
            pick_detail(&site("cvonline"), next, "https://www.cvonline.lt/lt/search").as_deref(),
            Some("https://www.cvonline.lt/lt/vacancy/1685784")
        );
        assert_eq!(next_data_vacancy_id("<html></html>"), None);
        assert_eq!(
            pick_detail(&site("himalayas"), json, "https://himalayas.app/jobs/api"),
            None
        );
    }
}
