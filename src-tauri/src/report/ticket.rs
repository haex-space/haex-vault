//! The draft of a bug ticket from an entry of the message history (spec 117 research R10, R11):
//! the title, the environment, the entry and its neighbours in fenced blocks, and the link to the
//! repository's new-issue form. Every text passes [`scrub`] first; building the draft opens and
//! sends nothing.
//!
//! The link is never longer than [`MAX_LINK`] characters after URL encoding. When the whole draft
//! does not fit, the link carries the environment and the entry only, the entry cut by its encoded
//! length with [`CUT_MARK`]; the whole draft stays in `body`, for the clipboard.

use url::Url;

use super::scrub::{scrub, ScrubValues};
use crate::message_history::types::{MessageHistoryEntry, MessageHistoryTicket};

/// The repository the tickets go to: its address is written once.
macro_rules! repository {
    () => {
        "https://github.com/haex-space/haex-vault"
    };
}
pub const REPOSITORY: &str = repository!();
pub const NEW_ISSUE: &str = concat!(repository!(), "/issues/new");
/// The repository's private vulnerability report, for a security finding.
pub const SECURITY_REPORT: &str = concat!(repository!(), "/security/advisories/new");
/// The longest link, counted after URL encoding.
pub const MAX_LINK: usize = 7_000;
/// The characters of the entry's title the ticket's title takes.
pub const TITLE_CHARS: usize = 80;
/// Ends an entry cut to fit the link.
pub const CUT_MARK: &str = "… (cut here: the full text is on the clipboard)";
/// Marks the entry itself among its neighbours.
pub const CURRENT: &str = "→ ";
pub const AROUND_HEADING: &str = "### Around it (±10 s)";

/// What the ticket says about the app and the system (research R11): no device name, no vault name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environment {
    pub app_version: String,
    /// `release` or `debug`.
    pub build: &'static str,
    pub arch: &'static str,
    /// The operating system's name and version.
    pub os: String,
    /// The level of the diagnostic log.
    pub log_level: String,
}

impl Environment {
    /// This app on this system, with the level of the diagnostic log.
    pub fn of_device(log_level: &str) -> Self {
        Self {
            app_version: crate::marketplace::app_version().to_string(),
            build: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
            arch: std::env::consts::ARCH,
            os: sysinfo::System::long_os_version()
                .unwrap_or_else(|| std::env::consts::OS.to_owned()),
            log_level: log_level.to_owned(),
        }
    }

    /// One line each.
    pub fn text(&self) -> String {
        format!(
            "- App: {} ({})\n- Architecture: {}\n- Operating system: {}\n- Diagnostic log: {}",
            self.app_version, self.build, self.arch, self.os, self.log_level
        )
    }
}

/// The draft of a ticket about `entry`, with `neighbours` (the entry among them is marked).
pub fn draft(
    entry: &MessageHistoryEntry,
    neighbours: &[MessageHistoryEntry],
    environment: &Environment,
    values: &ScrubValues,
) -> MessageHistoryTicket {
    let clean = |text: &str| scrub(text, values);
    let first_line = entry.title.lines().next().unwrap_or_default();
    let title = format!(
        "[{}] {}",
        entry.kind.as_str(),
        clean(first_line)
            .chars()
            .take(TITLE_CHARS)
            .collect::<String>()
    );
    let environment = clean(&environment.text());
    let header = header(entry);
    let content = clean(&content(entry));
    let around = clean(
        &neighbours
            .iter()
            .map(|near| {
                let mark = if near.source == entry.source && near.key == entry.key {
                    CURRENT
                } else {
                    "  "
                };
                neighbour(mark, near)
            })
            .collect::<Vec<_>>()
            .join("\n"),
    );

    let short = |content: &str| {
        format!(
            "### Environment\n\n{environment}\n\n### Entry\n\n{}\n",
            fenced(&format!("{header}\n{content}"))
        )
    };
    let body = if neighbours.is_empty() {
        short(&content)
    } else {
        format!(
            "{}\n{AROUND_HEADING}\n\n{}\n",
            short(&content),
            fenced(&around)
        )
    };
    let link = link(&title, &body);
    if link.len() <= MAX_LINK {
        return ticket(title, environment, body.clone(), body, link, false);
    }
    let whole = short(&content);
    let link_body = if self::link(&title, &whole).len() <= MAX_LINK {
        whole
    } else {
        let chars: Vec<char> = content.chars().collect();
        let cut = |kept: usize| {
            let kept: String = chars[..kept].iter().collect();
            short(&format!("{}\n{CUT_MARK}", kept.trim_end()))
        };
        // The longest part of the entry whose link still fits.
        let (mut fits, mut too_long) = (0, chars.len());
        while fits + 1 < too_long {
            let middle = (fits + too_long) / 2;
            if self::link(&title, &cut(middle)).len() <= MAX_LINK {
                fits = middle;
            } else {
                too_long = middle;
            }
        }
        cut(fits)
    };
    let link = self::link(&title, &link_body);
    ticket(title, environment, body, link_body, link, true)
}

fn ticket(
    title: String,
    environment: String,
    body: String,
    link_body: String,
    link: String,
    shortened: bool,
) -> MessageHistoryTicket {
    MessageHistoryTicket {
        title,
        environment,
        body,
        link_body,
        link,
        shortened,
        security_link: SECURITY_REPORT.to_owned(),
    }
}

/// The new-issue form with `title`, `body` and the label `bug`.
fn link(title: &str, body: &str) -> String {
    Url::parse_with_params(
        NEW_ISSUE,
        [("title", title), ("body", body), ("labels", "bug")],
    )
    .map(String::from)
    .unwrap_or_else(|_| NEW_ISSUE.to_owned())
}

/// The time, the level and the source of an entry: never cut.
fn header(entry: &MessageHistoryEntry) -> String {
    let level = entry
        .level
        .clone()
        .unwrap_or_else(|| entry.kind.as_str().to_uppercase());
    let repeats = match entry.repeats {
        Some(count) if count > 1 => format!(" ({count}×)"),
        _ => String::new(),
    };
    format!(
        "{} {level} [{}]{repeats}",
        time(entry.at),
        entry.source.as_str()
    )
}

/// The origin, the title and the text of an entry: what a short link may cut.
fn content(entry: &MessageHistoryEntry) -> String {
    match &entry.text {
        Some(text) => format!("{}\n{}\n{text}", entry.origin, entry.title),
        None => format!("{}\n{}", entry.origin, entry.title),
    }
}

/// One neighbour: its header, origin and title on one line, its text indented below.
fn neighbour(mark: &str, entry: &MessageHistoryEntry) -> String {
    let line = format!("{mark}{} {}: {}", header(entry), entry.origin, entry.title);
    match &entry.text {
        Some(text) => {
            let indented: Vec<_> = text.lines().map(|line| format!("    {line}")).collect();
            format!("{line}\n{}", indented.join("\n"))
        }
        None => line,
    }
}

/// UTC, so the ticket does not tell the time zone.
fn time(at: i64) -> String {
    jiff::Timestamp::from_millisecond(at)
        .map(|at| at.to_string())
        .unwrap_or_else(|_| at.to_string())
}

/// `text` in a fenced block whose fence is longer than any run of backticks in it.
fn fenced(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}text\n{text}\n{fence}")
}

#[cfg(test)]
#[path = "ticket_tests.rs"]
mod tests;
