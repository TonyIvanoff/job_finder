//! HTTP fetching (spec §4, plan task 3.2): the `Fetcher` trait every source
//! uses, and its `reqwest` implementation.
//!
//! TLS is rustls with `rustls-platform-verifier`, i.e. the operating system's
//! trust store — which is what the spec's "TLS fallback to the OS store"
//! asks for. No cookies are kept (reqwest's cookie store is not compiled in).

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use crate::ssrf::{HostResolver, PublicOnlyDns, SsrfError, check_url_syntax, redirect_allowed};

/// Desktop browser User-Agent sent with every request (spec §4).
pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                              (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// `Accept-Language` sent with every request (spec §4).
pub const ACCEPT_LANGUAGE: &str = "lt,en;q=0.8";

/// Timeout for a page or API request (spec §4).
pub const PAGE_TIMEOUT: Duration = Duration::from_secs(25);

/// Timeout for a `robots.txt` request (spec §4).
pub const ROBOTS_TIMEOUT: Duration = Duration::from_secs(15);

/// Most redirects followed for one request.
pub const MAX_REDIRECTS: usize = 5;

/// Largest response body read; anything longer is an error.
pub const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

/// An HTTP response. Every status is a response (the rate limiter decides
/// what 429/503/999 mean); only transport failures are errors.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Response {
    /// HTTP status code.
    pub status: u16,
    /// Headers by lowercase name; repeated headers joined with `, `.
    pub headers: BTreeMap<String, String>,
    /// Body decoded to text (charset from `Content-Type`, else UTF-8; invalid
    /// bytes replaced).
    pub body: String,
}

impl Response {
    /// A header value by name, case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(&name.to_ascii_lowercase()).map(String::as_str)
    }

    /// Whether the status is 2xx.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// A transport-level failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// The URL could not be requested (bad syntax or scheme).
    #[error("bad URL: {0}")]
    BadUrl(String),
    /// No complete response within the timeout.
    #[error("request timed out")]
    Timeout,
    /// The body exceeded [`MAX_BODY_BYTES`].
    #[error("response body too large")]
    BodyTooLarge,
    /// Connection, TLS, redirect-limit or protocol failure.
    #[error("network error: {0}")]
    Network(String),
}

impl FetchError {
    /// Stable error code for the UI and source status.
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadUrl(_) => "BAD_URL",
            Self::Timeout => "TIMEOUT",
            Self::BodyTooLarge => "BODY_TOO_LARGE",
            Self::Network(_) => "NETWORK",
        }
    }
}

/// A boxed, sendable fetch future.
pub type FetchFuture<'a> = Pin<Box<dyn Future<Output = Result<Response, FetchError>> + Send + 'a>>;

/// Something that performs one HTTP GET. Real sources get a
/// [`ReqwestFetcher`] behind the polite limiter; tests get fakes serving
/// fixtures.
pub trait Fetcher: Send + Sync {
    /// GET `url`, giving up after `timeout`.
    fn get<'a>(&'a self, url: &'a str, timeout: Duration) -> FetchFuture<'a>;
}

/// The real fetcher: one shared `reqwest` client (connection pooling, gzip
/// and brotli, HTTP/2, OS trust store, desktop headers, limited redirects).
#[derive(Debug, Clone)]
pub struct ReqwestFetcher {
    /// The shared client.
    client: reqwest::Client,
    /// Portal mode: refuse non-public URLs before sending (spec §3.2).
    ssrf_guard: bool,
}

impl ReqwestFetcher {
    /// Build the client for built-in sources. Installs rustls's `ring` crypto provider as the
    /// process default if none is installed yet.
    pub fn new() -> Result<Self, FetchError> {
        let client = Self::builder()
            .redirect(reqwest::redirect::Policy::limited(MAX_REDIRECTS))
            .build()
            .map_err(|e| FetchError::Network(e.to_string()))?;
        Ok(Self {
            client,
            ssrf_guard: false,
        })
    }

    /// The client for custom portals (spec §3.2): the initial URL and every
    /// redirect hop must pass [`check_url_syntax`], and every connection
    /// resolves through [`PublicOnlyDns`], so only public addresses are ever
    /// contacted. No proxy, so the resolver always applies.
    pub fn for_portals(resolver: Arc<dyn HostResolver>) -> Result<Self, FetchError> {
        let policy = reqwest::redirect::Policy::custom(|attempt| {
            match redirect_allowed(attempt.url().as_str(), attempt.previous().len(), MAX_REDIRECTS + 1) {
                Ok(()) => attempt.follow(),
                Err(msg) => attempt.error(msg),
            }
        });
        let client = Self::builder()
            .redirect(policy)
            .dns_resolver(Arc::new(PublicOnlyDns::new(resolver)))
            .no_proxy()
            .build()
            .map_err(|e| FetchError::Network(e.to_string()))?;
        Ok(Self {
            client,
            ssrf_guard: true,
        })
    }

    /// The shared builder: crypto provider, User-Agent, Accept-Language.
    fn builder() -> reqwest::ClientBuilder {
        // Err only means a provider is already installed — fine either way.
        // `ring` is deprecated in rustls 0.23.48 only for lacking post-quantum
        // key exchange; it builds without a C toolchain on every target, unlike
        // aws-lc-rs (plan decision D26 — revisit for rustls 0.24).
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::ACCEPT_LANGUAGE,
            reqwest::header::HeaderValue::from_static(ACCEPT_LANGUAGE),
        );
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .default_headers(headers)
    }

    /// The request itself, without the overall timeout.
    async fn fetch(&self, url: &str, timeout: Duration) -> Result<Response, FetchError> {
        if self.ssrf_guard {
            check_url_syntax(url).map_err(|e| FetchError::BadUrl(e.to_string()))?;
        }
        let mut resp = self.client.get(url).timeout(timeout).send().await.map_err(map_error)?;
        let status = resp.status().as_u16();
        let mut headers: BTreeMap<String, String> = BTreeMap::new();
        for (name, value) in resp.headers() {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            headers
                .entry(name.as_str().to_string())
                .and_modify(|v| {
                    v.push_str(", ");
                    v.push_str(&value);
                })
                .or_insert(value);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(map_error)? {
            if bytes.len() + chunk.len() > MAX_BODY_BYTES {
                return Err(FetchError::BodyTooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        let body = decode(&bytes, headers.get("content-type").map(String::as_str));
        Ok(Response { status, headers, body })
    }
}

impl Fetcher for ReqwestFetcher {
    fn get<'a>(&'a self, url: &'a str, timeout: Duration) -> FetchFuture<'a> {
        Box::pin(async move {
            // The client timeout covers the body too, but bound the whole
            // operation as well so a trickling body cannot outlive it.
            tokio::time::timeout(timeout, self.fetch(url, timeout))
                .await
                .unwrap_or(Err(FetchError::Timeout))
        })
    }
}

/// Map a reqwest error onto [`FetchError`].
fn map_error(e: reqwest::Error) -> FetchError {
    if let Some(ssrf) = find_ssrf(&e) {
        FetchError::BadUrl(ssrf.to_string())
    } else if e.is_timeout() {
        FetchError::Timeout
    } else if e.is_builder() {
        FetchError::BadUrl(e.to_string())
    } else {
        FetchError::Network(e.to_string())
    }
}

/// An [`SsrfError`] anywhere in an error's source chain.
fn find_ssrf<'a>(e: &'a (dyn std::error::Error + 'static)) -> Option<&'a SsrfError> {
    let mut cur = Some(e);
    while let Some(err) = cur {
        if let Some(s) = err.downcast_ref::<SsrfError>() {
            return Some(s);
        }
        cur = err.source();
    }
    None
}

/// Decode a body by the `charset` parameter of its `Content-Type` (unknown or
/// missing → UTF-8), replacing invalid bytes; a UTF-8/UTF-16 BOM wins.
fn decode(bytes: &[u8], content_type: Option<&str>) -> String {
    let encoding = content_type
        .and_then(charset_param)
        .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

/// The `charset` parameter of a `Content-Type` value, unquoted.
fn charset_param(content_type: &str) -> Option<&str> {
    content_type.split(';').skip(1).find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| v.trim().trim_matches('"'))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serve one canned HTTP/1.1 response on 127.0.0.1 and return the base
    /// URL plus a handle yielding the raw request text.
    async fn serve_once(response: Vec<u8>) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await.unwrap();
            sock.write_all(&response).await.unwrap();
            sock.shutdown().await.ok();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        (format!("http://{addr}"), handle)
    }

    /// A raw response with the given status line, headers and body.
    fn raw(status: &str, headers: &[&str], body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for h in headers {
            out.push_str(h);
            out.push_str("\r\n");
        }
        out.push_str("\r\n");
        let mut bytes = out.into_bytes();
        bytes.extend_from_slice(body);
        bytes
    }

    /// Desktop headers go out; status, headers and body come back.
    #[tokio::test]
    async fn sends_headers_and_reads_response() {
        let (base, req) = serve_once(raw(
            "200 OK",
            &["Content-Type: text/html; charset=utf-8", "X-A: 1"],
            "Vadovė".as_bytes(),
        ))
        .await;
        let f = ReqwestFetcher::new().unwrap();
        let r = f.get(&format!("{base}/jobs?q=pm"), PAGE_TIMEOUT).await.unwrap();
        assert_eq!(r.status, 200);
        assert!(r.is_success());
        assert_eq!(r.body, "Vadovė");
        assert_eq!(r.header("x-a"), Some("1"));
        assert_eq!(r.header("Content-Type"), Some("text/html; charset=utf-8"));

        let request = req.await.unwrap().to_ascii_lowercase();
        assert!(request.starts_with("get /jobs?q=pm http/1.1"));
        assert!(request.contains(&format!("user-agent: {}", USER_AGENT.to_ascii_lowercase())));
        assert!(request.contains("accept-language: lt,en;q=0.8"));
        assert!(!request.contains("cookie:"));
    }

    /// Error statuses are responses, not errors (the limiter handles them).
    #[tokio::test]
    async fn error_status_is_a_response() {
        let (base, _req) = serve_once(raw("429 Too Many Requests", &["Retry-After: 120"], b"slow down")).await;
        let f = ReqwestFetcher::new().unwrap();
        let r = f.get(&base, PAGE_TIMEOUT).await.unwrap();
        assert_eq!(r.status, 429);
        assert!(!r.is_success());
        assert_eq!(r.header("retry-after"), Some("120"));
    }

    /// Legacy Lithuanian charset (windows-1257) is decoded.
    #[tokio::test]
    async fn decodes_declared_charset() {
        // "Vadovė" in windows-1257: ė = 0xEB.
        let body = b"Vadov\xEB";
        let (base, _req) = serve_once(raw(
            "200 OK",
            &["Content-Type: text/html; charset=\"windows-1257\""],
            body,
        ))
        .await;
        let r = ReqwestFetcher::new().unwrap().get(&base, PAGE_TIMEOUT).await.unwrap();
        assert_eq!(r.body, "Vadovė");
    }

    /// A server that never answers times out.
    #[tokio::test]
    async fn times_out() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _hold = tokio::spawn(async move {
            let (_sock, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        let err = ReqwestFetcher::new()
            .unwrap()
            .get(&format!("http://{addr}"), Duration::from_millis(300))
            .await
            .unwrap_err();
        assert_eq!(err, FetchError::Timeout);
        assert_eq!(err.code(), "TIMEOUT");
    }

    /// Bad URLs and refused connections are errors with codes.
    #[tokio::test]
    async fn bad_url_and_refused() {
        let f = ReqwestFetcher::new().unwrap();
        let err = f.get("not a url", PAGE_TIMEOUT).await.unwrap_err();
        assert_eq!(err.code(), "BAD_URL");
        // Bind then drop a listener to get a closed port.
        let port = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let err = f
            .get(&format!("http://127.0.0.1:{port}"), PAGE_TIMEOUT)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "NETWORK");
    }

    /// Charset parameter parsing and decoding fallbacks.
    #[test]
    fn charset_parsing() {
        assert_eq!(charset_param("text/html; charset=UTF-8"), Some("UTF-8"));
        assert_eq!(charset_param("text/html;Charset=\"iso-8859-13\""), Some("iso-8859-13"));
        assert_eq!(charset_param("text/html"), None);
        assert_eq!(decode("ąž".as_bytes(), None), "ąž");
        assert_eq!(decode("ąž".as_bytes(), Some("text/html; charset=bogus")), "ąž");
        assert_eq!(decode(b"a\xFFb", None), "a\u{FFFD}b");
    }

    /// A resolver sending every name to loopback (DNS rebinding).
    struct Rebind;

    impl HostResolver for Rebind {
        fn lookup(&self, _host: &str) -> crate::ssrf::LookupFuture {
            Box::pin(async { Ok(vec!["127.0.0.1".parse().unwrap()]) })
        }
    }

    /// Portal mode refuses a private IP literal before connecting.
    #[tokio::test]
    async fn portal_refuses_private_literal() {
        let (base, req) = serve_once(raw("200 OK", &[], b"secret")).await;
        let f = ReqwestFetcher::for_portals(Arc::new(Rebind)).unwrap();
        assert_eq!(f.get(&base, PAGE_TIMEOUT).await.unwrap_err().code(), "BAD_URL");
        assert_eq!(
            f.get("http://localhost/", PAGE_TIMEOUT).await.unwrap_err().code(),
            "BAD_URL"
        );
        req.abort();
    }

    /// Portal mode refuses a public-looking name that resolves to loopback,
    /// at connection time.
    #[tokio::test]
    async fn portal_refuses_rebinding() {
        let (base, req) = serve_once(raw("200 OK", &[], b"secret")).await;
        let port = base.rsplit(':').next().unwrap();
        let f = ReqwestFetcher::for_portals(Arc::new(Rebind)).unwrap();
        let err = f
            .get(&format!("http://jobs.example.com:{port}/"), PAGE_TIMEOUT)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "BAD_URL", "{err:?}");
        assert!(!req.is_finished(), "no connection was made");
        req.abort();
    }
}
