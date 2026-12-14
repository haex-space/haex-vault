//! Removing the personal details of the device from a text that leaves it (spec 117 research R9,
//! spec 111 FR-021): the home folder becomes `~`, the user name `<user>`, the host and device name
//! `<host>`, network addresses `<address>`, e-mail addresses `<email>`. Each value is also found
//! URL-encoded.
//!
//! The user, host and device names go as whole words (the neighbours are not letters or digits) from
//! two characters on; a name of one character only as a whole path segment, since in running text it
//! would erase every such letter. Where two values overlap, the longer one goes first. A placeholder
//! already written is never scrubbed again. This differs on purpose from
//! `agent_browser/redaction.rs`, whose values are secrets the session itself filled.
//!
//! The values come in as arguments ([`ScrubValues`]), so every platform's case is tested anywhere.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;

use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use regex::{Regex, RegexBuilder};

pub const HOME: &str = "~";
pub const USER: &str = "<user>";
pub const HOST: &str = "<host>";
pub const ADDRESS: &str = "<address>";
pub const EMAIL: &str = "<email>";

/// The placeholders a later pass leaves alone.
const PLACEHOLDERS: [&str; 4] = [USER, HOST, ADDRESS, EMAIL];

/// URL encoding as a browser writes a path or a query value: the unreserved characters stay.
const URL_ENCODED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

static EMAIL_ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[a-z0-9._%+-]+(?:@|%40)[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,}")
        .expect("the e-mail pattern")
});

/// Six pairs of hex digits, separated by `:`, `-` or an encoded `:`.
static MAC_ADDRESSES: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [r":", r"-", r"%3a"].map(|separator| {
        Regex::new(&format!(
            r"(?i)\b[0-9a-f]{{2}}(?:{separator}[0-9a-f]{{2}}){{5}}\b"
        ))
        .expect("the MAC pattern")
    })
});

/// What may be an IPv6 address, plain or with encoded colons; [`Ipv6Addr`] decides.
static IPV6_CANDIDATES: LazyLock<[Regex; 2]> = LazyLock::new(|| {
    [r":", r"%3a"].map(|separator| {
        Regex::new(&format!(r"(?i)[0-9a-f]*(?:{separator}[0-9a-f.]*){{2,}}"))
            .expect("the IPv6 pattern")
    })
});

static IPV4_CANDIDATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b").expect("the IPv4 pattern"));

/// The personal details of a device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScrubValues {
    /// Home folders; on Android the app's data folder stands for it.
    pub homes: Vec<String>,
    /// The user name of the account.
    pub user: Option<String>,
    /// The host name and the device name.
    pub hosts: Vec<String>,
}

impl ScrubValues {
    /// The values of this device: its home folder, the account's user name, and its host and device
    /// names.
    pub fn from_device() -> Self {
        let home = dirs::home_dir().map(|path| path.to_string_lossy().into_owned());
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
            .filter(|user| !user.trim().is_empty())
            .or_else(|| home.as_deref().and_then(last_segment));
        let mut hosts: Vec<String> = Vec::new();
        for host in [
            crate::hardware::hostname::suggested_alias(),
            sysinfo::System::host_name(),
        ]
        .into_iter()
        .flatten()
        {
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        Self {
            homes: home.into_iter().filter(|home| usable_home(home)).collect(),
            user,
            hosts,
        }
    }

    /// Adds a folder that stands for the home folder (the app's data folder on Android).
    pub fn with_home(mut self, home: String) -> Self {
        if usable_home(&home) && !self.homes.contains(&home) {
            self.homes.push(home);
        }
        self
    }
}

/// `text` without the personal details of `values`.
pub fn scrub(text: &str, values: &ScrubValues) -> String {
    let text = homes(text, values);
    let text = outside_placeholders(&text, |part| {
        EMAIL_ADDRESS.replace_all(part, EMAIL).into_owned()
    });
    let text = outside_placeholders(&text, |part| {
        MAC_ADDRESSES.iter().fold(part.to_owned(), |part, mac| {
            mac.replace_all(&part, ADDRESS).into_owned()
        })
    });
    let text = outside_placeholders(&text, ipv6);
    let text = outside_placeholders(&text, ipv4);
    let text = outside_placeholders(&text, |part| names(part, values));
    outside_placeholders(&text, |part| user_segments(part, values))
}

/// A home folder says something: not the root, not a drive alone.
fn usable_home(home: &str) -> bool {
    let trimmed = home.trim().trim_end_matches(['/', '\\']);
    trimmed.contains(['/', '\\']) && trimmed.chars().any(char::is_alphanumeric)
}

fn last_segment(path: &str) -> Option<String> {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
}

/// Applies `f` to the parts of `text` between the placeholders.
fn outside_placeholders(text: &str, f: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((start, placeholder)) = PLACEHOLDERS
        .iter()
        .filter_map(|placeholder| rest.find(placeholder).map(|at| (at, *placeholder)))
        .min_by_key(|(at, _)| *at)
    {
        out.push_str(&f(&rest[..start]));
        out.push_str(placeholder);
        rest = &rest[start + placeholder.len()..];
    }
    out.push_str(&f(rest));
    out
}

/// `value` as written, URL-encoded, and with `+` for a space, the longest first.
fn spellings(value: &str) -> Vec<String> {
    let mut found = vec![
        value.to_owned(),
        utf8_percent_encode(value, URL_ENCODED).to_string(),
    ];
    if value.contains(' ') {
        found.push(value.replace(' ', "+"));
    }
    found.dedup();
    found
}

/// Case-insensitive alternatives, the longest first so it wins where two start at one place.
fn alternatives(spellings: &[(String, &'static str)]) -> Option<Regex> {
    if spellings.is_empty() {
        return None;
    }
    let pattern = spellings
        .iter()
        .map(|(spelling, _)| format!("({})", regex::escape(spelling)))
        .collect::<Vec<_>>()
        .join("|");
    RegexBuilder::new(&pattern)
        .case_insensitive(true)
        .build()
        .ok()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

/// Replaces each match of `spellings` that `fits` with its placeholder; a match that does not fit
/// is tried again one character later, so an overlapping one is not missed.
fn replace_matches(
    text: &str,
    spellings: &mut Vec<(String, &'static str)>,
    fits: impl Fn(&str, usize, usize) -> bool,
) -> String {
    spellings.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
    spellings.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    let Some(pattern) = alternatives(spellings) else {
        return text.to_owned();
    };
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut from) = (0, 0);
    while let Some(captures) = pattern.captures_at(text, from) {
        let whole = captures.get(0).expect("a match has its whole");
        let (start, end) = (whole.start(), whole.end());
        if fits(text, start, end) {
            let index = (1..captures.len())
                .find(|index| captures.get(*index).is_some())
                .expect("one alternative matched");
            out.push_str(&text[copied..start]);
            out.push_str(spellings[index - 1].1);
            (copied, from) = (end, end);
        } else {
            from = start + text[start..].chars().next().map_or(1, char::len_utf8);
        }
        if from >= text.len() {
            break;
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn before(text: &str, at: usize) -> Option<char> {
    text[..at].chars().next_back()
}

fn after(text: &str, at: usize) -> Option<char> {
    text[at..].chars().next()
}

/// The home folders become `~`, also with the other slash and URL-encoded; a longer folder name
/// that only starts like it stays.
fn homes(text: &str, values: &ScrubValues) -> String {
    let mut found = Vec::new();
    for home in values.homes.iter().filter(|home| usable_home(home)) {
        let home = home.trim().trim_end_matches(['/', '\\']);
        let mut forms = vec![home.to_owned()];
        if home.contains('\\') || home.as_bytes().get(1) == Some(&b':') {
            forms.push(home.replace('\\', "/"));
        }
        for form in forms {
            found.extend(
                spellings(&form)
                    .into_iter()
                    .map(|spelling| (spelling, HOME)),
            );
        }
    }
    replace_matches(text, &mut found, |text, _, end| {
        !after(text, end).is_some_and(is_word)
    })
}

/// The user name, the host name and the device name, as whole words from two characters on.
fn names(text: &str, values: &ScrubValues) -> String {
    let mut found = Vec::new();
    let named = values
        .user
        .iter()
        .map(|user| (user, USER))
        .chain(values.hosts.iter().map(|host| (host, HOST)));
    for (value, placeholder) in named {
        let value = value.trim();
        if value.chars().count() < 2 {
            continue;
        }
        found.extend(
            spellings(value)
                .into_iter()
                .map(|spelling| (spelling, placeholder)),
        );
    }
    replace_matches(text, &mut found, |text, start, end| {
        !before(text, start).is_some_and(is_word) && !after(text, end).is_some_and(is_word)
    })
}

/// A whole path segment equal to the user name, whatever its length.
fn user_segments(text: &str, values: &ScrubValues) -> String {
    let Some(user) = values
        .user
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    else {
        return text.to_owned();
    };
    let mut found: Vec<_> = spellings(user)
        .into_iter()
        .map(|spelling| (spelling, USER))
        .collect();
    replace_matches(text, &mut found, |text, start, end| {
        let head = &text[..start];
        let tail = &text[end..];
        let before = head.ends_with(['/', '\\'])
            || head
                .get(start.saturating_sub(3)..)
                .is_some_and(encoded_separator);
        let after = tail.is_empty()
            || tail.starts_with(['/', '\\'])
            || tail.starts_with(char::is_whitespace)
            || tail.get(..3).is_some_and(encoded_separator);
        before && after
    })
}

/// `%2F` or `%5C`, in any case.
fn encoded_separator(text: &str) -> bool {
    text.eq_ignore_ascii_case("%2f") || text.eq_ignore_ascii_case("%5c")
}

/// IPv6 addresses, plain or with encoded colons, that stand alone (not part of a word like
/// `std::fmt`).
fn ipv6(text: &str) -> String {
    IPV6_CANDIDATES
        .iter()
        .fold(text.to_owned(), |text, candidates| {
            let mut out = String::with_capacity(text.len());
            let (mut copied, mut from) = (0, 0);
            while let Some(found) = candidates.find_at(&text, from) {
                let raw = found.as_str().trim_end_matches(['.', ':']);
                let raw = raw
                    .strip_suffix("%3a")
                    .or(raw.strip_suffix("%3A"))
                    .unwrap_or(raw);
                let (start, end) = (found.start(), found.start() + raw.len());
                let decoded = percent_decode_str(raw).decode_utf8_lossy();
                let alone = !before(&text, start).is_some_and(|c| is_word(c) || c == '_')
                    && !after(&text, end).is_some_and(|c| is_word(c) || c == '_');
                if alone
                    && decoded.chars().any(|c| c.is_ascii_hexdigit())
                    && decoded.parse::<Ipv6Addr>().is_ok()
                {
                    out.push_str(&text[copied..start]);
                    out.push_str(ADDRESS);
                    (copied, from) = (end, end);
                } else {
                    from = start + text[start..].chars().next().map_or(1, char::len_utf8);
                }
                if from >= text.len() {
                    break;
                }
            }
            out.push_str(&text[copied..]);
            out
        })
}

fn ipv4(text: &str) -> String {
    IPV4_CANDIDATE
        .replace_all(text, |found: &regex::Captures<'_>| {
            let raw = &found[0];
            if raw.parse::<Ipv4Addr>().is_ok() {
                ADDRESS.to_owned()
            } else {
                raw.to_owned()
            }
        })
        .into_owned()
}

#[cfg(test)]
#[path = "scrub_tests.rs"]
mod tests;
