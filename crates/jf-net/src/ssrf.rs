//! SSRF guard for custom portal URLs (spec §3.2, §14; plan task 3.8).
//!
//! A portal URL must be `http`/`https`, must not name `localhost`,
//! `*.localhost` or `*.local`, and every address it resolves to must be
//! public: no loopback, private, link-local, unique-local (ULA), CGNAT,
//! multicast, documentation or reserved ranges, IPv4 and IPv6 (including
//! IPv4 embedded in IPv6). One bad address rejects the host.
//!
//! [`check_portal_url`] runs the check up front (portal test / add). For the
//! fetches themselves, [`ReqwestFetcher::for_portals`](crate::fetch::ReqwestFetcher::for_portals)
//! re-checks on every request: the initial URL by syntax, every redirect hop
//! by syntax, and every connection through [`PublicOnlyDns`], so a name that
//! later resolves to a private address (DNS rebinding) is refused too.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;

/// Why a URL is refused. Every variant maps to the UI code `BAD_URL`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SsrfError {
    /// Not a parseable URL.
    #[error("not a valid URL")]
    Invalid,
    /// Scheme other than http/https.
    #[error("only http and https URLs are allowed")]
    BadScheme,
    /// No host in the URL.
    #[error("URL has no host")]
    NoHost,
    /// `localhost`, `*.localhost` or `*.local`.
    #[error("local host name {0} is not allowed")]
    LocalName(String),
    /// The host is or resolves to a non-public address.
    #[error("{0} is not a public address")]
    NotPublic(IpAddr),
    /// The name resolved to no address.
    #[error("host {0} has no address")]
    NoAddress(String),
    /// Name resolution failed.
    #[error("cannot resolve {host}: {message}")]
    Resolve {
        /// The host name.
        host: String,
        /// The resolver's message.
        message: String,
    },
}

impl SsrfError {
    /// Stable error code for the UI (spec §3.2).
    pub fn code(&self) -> &'static str {
        "BAD_URL"
    }
}

/// Whether an IPv4 address is publicly routable.
fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0                                   // "this network"
        || a == 10                             // private
        || a == 127                            // loopback
        || (a == 100 && (64..128).contains(&b)) // CGNAT
        || (a == 169 && b == 254)              // link-local
        || (a == 172 && (16..32).contains(&b)) // private
        || (a == 192 && b == 0 && c == 0)      // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2)      // documentation
        || (a == 192 && b == 168)              // private
        || (a == 198 && (b == 18 || b == 19))  // benchmarking
        || (a == 198 && b == 51 && c == 100)   // documentation
        || (a == 203 && b == 0 && c == 113)    // documentation
        || a >= 224) // multicast, reserved, broadcast
}

/// Whether an IPv6 address is publicly routable (embedded IPv4 checked as
/// IPv4).
fn is_public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    let s = ip.segments();
    // NAT64 64:ff9b::/96 → embedded IPv4.
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        return is_public_v4(embedded_v4(s[6], s[7]));
    }
    // 6to4 2002::/16 → IPv4 in segments 1–2.
    if s[0] == 0x2002 {
        return is_public_v4(embedded_v4(s[1], s[2]));
    }
    !(ip.is_unspecified()
        || ip.is_loopback()
        || s[0..6] == [0, 0, 0, 0, 0, 0]     // IPv4-compatible (deprecated)
        || (s[0] & 0xfe00) == 0xfc00         // ULA fc00::/7
        || (s[0] & 0xffc0) == 0xfe80         // link-local fe80::/10
        || (s[0] & 0xffc0) == 0xfec0         // site-local fec0::/10
        || (s[0] & 0xff00) == 0xff00         // multicast
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || s[0] == 0x0100) // discard-only 100::/64 (and the rest of 100::/16)
}

/// An IPv4 address from two IPv6 segments.
fn embedded_v4(hi: u16, lo: u16) -> Ipv4Addr {
    let [a, b] = hi.to_be_bytes();
    let [c, d] = lo.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

/// Whether an address is publicly routable.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

/// Whether a host name is local by name alone.
fn is_local_name(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "localhost" || h.ends_with(".localhost") || h == "local" || h.ends_with(".local")
}

/// Check a URL without DNS: scheme, host, local names, IP-literal hosts.
/// Returns the parsed URL.
pub fn check_url_syntax(url: &str) -> Result<reqwest::Url, SsrfError> {
    let u = reqwest::Url::parse(url.trim()).map_err(|_| SsrfError::Invalid)?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(SsrfError::BadScheme);
    }
    match u.host() {
        None => return Err(SsrfError::NoHost),
        Some(url::Host::Ipv4(ip)) if !is_public_v4(ip) => {
            return Err(SsrfError::NotPublic(IpAddr::V4(ip)));
        }
        Some(url::Host::Ipv6(ip)) if !is_public_v6(ip) => {
            return Err(SsrfError::NotPublic(IpAddr::V6(ip)));
        }
        Some(url::Host::Domain("")) => return Err(SsrfError::NoHost),
        Some(url::Host::Domain(d)) if is_local_name(d) => {
            return Err(SsrfError::LocalName(d.to_string()));
        }
        Some(_) => {}
    }
    Ok(u)
}

/// All addresses, if every one is public.
pub fn all_public(host: &str, addrs: &[IpAddr]) -> Result<(), SsrfError> {
    if addrs.is_empty() {
        return Err(SsrfError::NoAddress(host.to_string()));
    }
    match addrs.iter().find(|ip| !is_public_ip(**ip)) {
        Some(bad) => Err(SsrfError::NotPublic(*bad)),
        None => Ok(()),
    }
}

/// A boxed lookup future.
pub type LookupFuture = Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send>>;

/// Name resolution, injectable for tests.
pub trait HostResolver: Send + Sync {
    /// Every address of `host`.
    fn lookup(&self, host: &str) -> LookupFuture;
}

/// The operating system's resolver.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemResolver;

impl HostResolver for SystemResolver {
    fn lookup(&self, host: &str) -> LookupFuture {
        let host = host.to_string();
        Box::pin(async move {
            let addrs = tokio::net::lookup_host((host.as_str(), 0)).await?;
            Ok(addrs.map(|a| a.ip()).collect())
        })
    }
}

/// Resolve `host` and require every address to be public.
async fn resolve_public(resolver: &dyn HostResolver, host: &str) -> Result<Vec<IpAddr>, SsrfError> {
    let addrs = resolver.lookup(host).await.map_err(|e| SsrfError::Resolve {
        host: host.to_string(),
        message: e.to_string(),
    })?;
    all_public(host, &addrs)?;
    Ok(addrs)
}

/// The full portal URL check: syntax, then DNS (every address public).
pub async fn check_portal_url(url: &str, resolver: &dyn HostResolver) -> Result<reqwest::Url, SsrfError> {
    let u = check_url_syntax(url)?;
    if let Some(url::Host::Domain(d)) = u.host() {
        resolve_public(resolver, d).await?;
    }
    Ok(u)
}

/// Whether a redirect to `next` after `hops` earlier redirects may be
/// followed: within the redirect limit and syntactically public.
pub fn redirect_allowed(next: &str, hops: usize, max: usize) -> Result<(), String> {
    if hops >= max {
        return Err("too many redirects".into());
    }
    check_url_syntax(next)
        .map(|_| ())
        .map_err(|e| format!("redirect refused: {e}"))
}

/// A `reqwest` resolver that only hands out public addresses.
pub struct PublicOnlyDns {
    /// The underlying resolver.
    inner: Arc<dyn HostResolver>,
}

impl std::fmt::Debug for PublicOnlyDns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicOnlyDns").finish_non_exhaustive()
    }
}

impl PublicOnlyDns {
    /// Wrap a resolver.
    pub fn new(inner: Arc<dyn HostResolver>) -> Self {
        Self { inner }
    }
}

impl reqwest::dns::Resolve for PublicOnlyDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let inner = Arc::clone(&self.inner);
        let host = name.as_str().to_string();
        Box::pin(async move {
            if is_local_name(&host) {
                return Err(Box::new(SsrfError::LocalName(host)) as _);
            }
            let addrs = resolve_public(inner.as_ref(), &host).await?;
            let it: reqwest::dns::Addrs = Box::new(addrs.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(it)
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use reqwest::dns::Resolve;
    use std::collections::HashMap;

    /// A resolver with fixed answers.
    struct Fixed(HashMap<&'static str, Vec<IpAddr>>);

    impl HostResolver for Fixed {
        fn lookup(&self, host: &str) -> LookupFuture {
            let r = self
                .0
                .get(host)
                .cloned()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such host"));
            Box::pin(async move { r })
        }
    }

    /// Parse an address.
    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn public_and_private_addresses() {
        for s in [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "172.32.0.1",
            "100.128.0.1",
            "2606:4700::1111",
        ] {
            assert!(is_public_ip(ip(s)), "{s} should be public");
        }
        for s in [
            "0.0.0.0",
            "10.1.2.3",
            "127.0.0.1",
            "127.255.0.1",
            "100.64.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "192.0.2.5",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.9",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "192.0.0.8",
            "::",
            "::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "2002:c0a8:101::1",
            "::7f00:1",
            "100::1",
        ] {
            assert!(!is_public_ip(ip(s)), "{s} should be private");
        }
        assert!(is_public_ip(ip("::ffff:1.1.1.1")));
        assert!(is_public_ip(ip("64:ff9b::101:101")));
    }

    #[test]
    fn syntax_check() {
        assert!(check_url_syntax("https://jobs.example.com/careers?q=pm").is_ok());
        assert!(check_url_syntax("http://93.184.216.34/").is_ok());
        assert_eq!(
            check_url_syntax("ftp://example.com/").unwrap_err(),
            SsrfError::BadScheme
        );
        assert_eq!(
            check_url_syntax("file:///etc/passwd").unwrap_err(),
            SsrfError::BadScheme
        );
        assert_eq!(
            check_url_syntax("javascript:alert(1)").unwrap_err(),
            SsrfError::BadScheme
        );
        assert_eq!(check_url_syntax("not a url").unwrap_err(), SsrfError::Invalid);
        for u in [
            "http://localhost:8080/",
            "http://LOCALHOST./",
            "http://api.localhost/",
            "http://printer.local/",
        ] {
            assert!(matches!(check_url_syntax(u), Err(SsrfError::LocalName(_))), "{u}");
        }
        for u in [
            "http://127.0.0.1/",
            "http://[::1]/",
            "http://0x7f.1/",
            "http://2130706433/",
            "http://10.0.0.1:8080/x",
            "http://[fd00::1]/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::ffff:192.168.0.1]/",
        ] {
            assert!(matches!(check_url_syntax(u), Err(SsrfError::NotPublic(_))), "{u}");
        }
        assert_eq!(check_url_syntax("http://x").unwrap().host_str(), Some("x"));
        assert!(SsrfError::NoHost.code() == "BAD_URL");
    }

    #[test]
    fn redirects() {
        assert!(redirect_allowed("https://example.com/a", 0, 5).is_ok());
        assert!(redirect_allowed("https://example.com/a", 5, 5).is_err());
        assert!(redirect_allowed("http://127.0.0.1/", 1, 5).is_err());
        assert!(redirect_allowed("http://router.local/", 1, 5).is_err());
    }

    /// Fixed answers: a public host, a rebinding host, a mixed host, an empty
    /// host.
    fn resolver() -> Fixed {
        Fixed(HashMap::from([
            ("jobs.example.com", vec![ip("93.184.216.34"), ip("2606:2800:220:1::1")]),
            ("evil.example.com", vec![ip("127.0.0.1")]),
            ("mixed.example.com", vec![ip("93.184.216.34"), ip("10.0.0.5")]),
            ("empty.example.com", vec![]),
        ]))
    }

    #[tokio::test]
    async fn dns_check() {
        let r = resolver();
        assert!(check_portal_url("https://jobs.example.com/", &r).await.is_ok());
        assert_eq!(
            check_portal_url("https://evil.example.com/", &r).await.unwrap_err(),
            SsrfError::NotPublic(ip("127.0.0.1"))
        );
        assert_eq!(
            check_portal_url("https://mixed.example.com/", &r).await.unwrap_err(),
            SsrfError::NotPublic(ip("10.0.0.5")),
            "any bad address rejects"
        );
        assert!(matches!(
            check_portal_url("https://empty.example.com/", &r).await,
            Err(SsrfError::NoAddress(_))
        ));
        assert!(matches!(
            check_portal_url("https://nxdomain.example.com/", &r).await,
            Err(SsrfError::Resolve { .. })
        ));
        // IP literals skip DNS.
        assert!(check_portal_url("http://1.1.1.1/", &r).await.is_ok());
    }

    #[tokio::test]
    async fn public_only_dns() {
        let dns = PublicOnlyDns::new(Arc::new(resolver()));
        let addrs: Vec<_> = dns
            .resolve("jobs.example.com".parse().unwrap())
            .await
            .unwrap()
            .collect();
        assert_eq!(addrs.len(), 2);
        assert!(dns.resolve("evil.example.com".parse().unwrap()).await.is_err());
        assert!(dns.resolve("mixed.example.com".parse().unwrap()).await.is_err());
        assert!(dns.resolve("localhost".parse().unwrap()).await.is_err());
    }
}
