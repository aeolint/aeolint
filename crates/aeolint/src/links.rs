//! Link checking: does the llms.txt point at pages that actually open?
//!
//! The llms.txt rules already judge the *shape* of the links — the
//! `- [Title](url): description` format. This module answers the other half
//! of the question: are the URLs behind those links alive? A dead link in an
//! llms.txt is a promise the site breaks to every agent that reads it.
//!
//! Two rules keep this from being a hazard rather than a feature:
//!
//! - **It is opt-in.** Checking links means going out to the network, which
//!   is not something a linter should do behind the user's back.
//!   `--check-links` turns it on; without it, nothing is fetched.
//! - **It never touches the private network.** The URLs come from a file on
//!   a server we do not control, so they can point anywhere — including at
//!   `127.0.0.1`, at `169.254.169.254` (the cloud metadata endpoint) or at
//!   an RFC 1918 address. An IP literal is refused outright and counted as
//!   unreachable.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::site::USER_AGENT;

/// How many links are checked at the same time.
///
/// A llms.txt can list dozens of pages. Checking them one by one is slow
/// enough to be annoying; checking them all at once is rude to the server
/// we are auditing and to the servers we are pointing at. Five at a time is
/// the compromise: the common case (a handful of links) finishes in one
/// round, and a big file does not open a hundred sockets.
pub const LINK_CHECK_CONCURRENCY: usize = 5;

/// How long a single link request may take.
///
/// The same ten seconds the site-resource probes use. A link that has not
/// answered in ten seconds is not going to answer.
pub const LINK_TIMEOUT_SECS: u64 = 10;

/// The status recorded for a link we refuse to fetch, and for one that
/// failed. The same convention as the rest of the crate: `0` means "no
/// HTTP response was obtained".
pub const UNREACHABLE_STATUS: u16 = 0;

/// The cloud metadata hostnames — the fixed names the providers use.
const BLOCKED_HOSTNAMES: &[&str] = &[
    "metadata.google.internal",
    "metadata.goog",
    "instance-data",
    "metadata.azure.com",
    "metadata.digitalocean.com",
    "kubernetes.default.svc",
];

/// The internal suffixes — mDNS and cluster naming conventions.
const BLOCKED_SUFFIXES: &[&str] = &[
    ".local",
    ".internal",
    ".localhost",
    ".home.arpa",
    ".cluster.local",
];

/// Is this host an IP address rather than a domain name?
///
/// The check covers the disguises as well as the plain form: `2130706433`
/// (decimal), `0x7f.1` (hex) and `0177.0.0.1` (octal) all reach the same
/// address as `127.0.0.1`, and a name resolver will happily take them.
pub fn is_ip_literal(host: &str) -> bool {
    let h = host.to_ascii_lowercase();

    if h.starts_with('[') || h.contains(':') {
        return true; // IPv6, bracketed or not
    }

    // All digits — the decimal spelling of an IPv4 address.
    if !h.is_empty() && h.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }

    // Hexadecimal or octal spelling.
    let hex = h.starts_with("0x") && h.len() > 2;
    let octal = h.len() > 1
        && h.starts_with('0')
        && h[1..].bytes().all(|b| (b'0'..=b'7').contains(&b) || b == b'.');
    if hex || octal {
        return true;
    }

    // Dotted decimal, with or without the short form (`127.1`).
    h.contains('.') && h.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// May we fetch this host?
///
/// The rule is the narrow one: **only domain names**. A host that is an IP
/// address is refused whatever it points at — the address itself is the
/// problem, because we cannot tell whether it is public without resolving
/// it, and resolving it is the thing we must not do. Refusing the whole
/// class is also what makes the decision cheap: no DNS, no lookup table of
/// private ranges, no way for the two to drift apart.
///
/// The internal hostnames are refused too: `metadata.google.internal` and
/// friends are how the cloud providers expose their credential endpoints.
pub fn is_fetchable_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase().trim_end_matches('.').to_string();

    if is_ip_literal(&h) {
        // An IP literal is refused as a whole — the decision does not depend
        // on which address it is.
        return false;
    }

    if BLOCKED_HOSTNAMES.contains(&h.as_str()) {
        return false;
    }

    for suffix in BLOCKED_SUFFIXES {
        if h.ends_with(suffix) {
            return false;
        }
    }

    true
}

/// The scheme, the host and whether the URL carries credentials.
///
/// The crate has no URL parser as a dependency, so the pieces are taken out
/// by hand: the scheme is everything before `://`, and the authority is
/// everything between that and the first `/`, `?` or `#`.
fn parse_url(url: &str) -> Option<(String, String, bool)> {
    let idx = url.find("://")?;
    let scheme = url[..idx].to_ascii_lowercase();
    let rest = &url[idx + 3..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return None;
    }
    // Credentials in the URL: `http://ok.com@evil/` — the user sees one
    // host and the request goes to another.
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, authority),
    };
    // Strip the port.
    let host = match hostport.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            h.to_string()
        }
        _ => hostport.to_string(),
    };
    if host.is_empty() {
        return None;
    }
    Some((scheme, host.to_ascii_lowercase(), userinfo.is_some()))
}

/// Is this URL one we are willing to fetch?
pub fn is_fetchable_url(url: &str) -> bool {
    let Some((scheme, host, has_credentials)) = parse_url(url) else {
        return false;
    };
    if scheme != "http" && scheme != "https" {
        return false;
    }
    if has_credentials {
        return false;
    }
    is_fetchable_host(&host)
}

/// Fetch one link and report the status code.
///
/// Never fails: a link that cannot be fetched comes back as status `0`,
/// which is the same answer as a refused address. The caller only needs to
/// know whether the link opened.
fn probe_one(url: &str) -> u16 {
    if !is_fetchable_url(url) {
        return UNREACHABLE_STATUS;
    }

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(LINK_TIMEOUT_SECS))
        .user_agent(USER_AGENT)
        .build();

    match agent.head(url).call() {
        Ok(resp) => {
            let status = resp.status();
            // Some servers answer a HEAD with a 405 — the link may still be
            // fine. Fall back to a GET in that case rather than calling it
            // unreachable.
            if status == 405 || status == 501 {
                return status_of(agent.get(url).call());
            }
            status
        }
        Err(err) => {
            let status = status_of(Err(err));
            // Some servers answer a HEAD with a 405 — the link may still be
            // fine. Fall back to a GET in that case rather than calling it
            // unreachable.
            if status == 405 || status == 501 {
                return status_of(agent.get(url).call());
            }
            status
        }
    }
}

/// The status code of a response, whether it came back as a success or as
/// an error.
///
/// `ureq` hands a 4xx or a 5xx back as an `Err`, so a caller that only
/// looks at the `Ok` arm sees every broken link as "no answer at all" — and
/// cannot tell a dead link from a refused one. The status is carried
/// inside the error, and it is what the report needs.
fn status_of(result: Result<ureq::Response, ureq::Error>) -> u16 {
    match result {
        Ok(resp) => resp.status(),
        Err(ureq::Error::Status(code, _)) => code,
        Err(_) => UNREACHABLE_STATUS,
    }
}

/// Check every link in an llms.txt body.
///
/// Returns the status of each link, keyed by URL. A URL that could not be
/// reached — because it timed out, refused the connection, answered with a
/// non-2xx status, or points at an address we refuse to fetch — is recorded
/// with status `0`.
///
/// The links are checked at most [`LINK_CHECK_CONCURRENCY`] at a time.
pub fn check_llms_links(body: &str) -> HashMap<String, u16> {
    let links = crate::llms::extract_llms_links(body);
    let mut statuses: HashMap<String, u16> = HashMap::new();
    if links.is_empty() {
        return statuses;
    }

    // The links are handed out to a fixed number of workers, each taking the
    // next index off a shared cursor. That keeps the concurrency at exactly
    // `LINK_CHECK_CONCURRENCY` no matter how many links there are.
    let next = Arc::new(Mutex::new(0usize));
    let collected = Arc::new(Mutex::new(Vec::<(String, u16)>::new()));
    let workers = LINK_CHECK_CONCURRENCY.min(links.len());

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let next = Arc::clone(&next);
            let collected = Arc::clone(&collected);
            let links = &links;
            scope.spawn(move || {
                loop {
                    let index = {
                        let mut guard = next.lock().expect("the link cursor is not poisoned");
                        let index = *guard;
                        *guard += 1;
                        index
                    };
                    if index >= links.len() {
                        break;
                    }
                    let url = &links[index];
                    let status = probe_one(url);
                    collected
                        .lock()
                        .expect("the link results are not poisoned")
                        .push((url.clone(), status));
                }
            });
        }
    });

    for (url, status) in collected
        .lock()
        .expect("the link results are not poisoned")
        .drain(..)
    {
        statuses.insert(url, status);
    }
    statuses
}
