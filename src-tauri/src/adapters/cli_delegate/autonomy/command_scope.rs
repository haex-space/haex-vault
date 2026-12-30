//! Whether a Codex command text can be shown to stay inside the workspace (spec 009, the
//! `WorkspaceEscape` category). A heuristic over the text, not a sandbox: whatever it cannot read
//! or cannot rule out counts as leaving (variables, substitutions, `~`, outside paths, inline code
//! of other interpreters). A program of the workspace can still reach outside once it runs.

use std::path::{Component, Path, PathBuf};

use super::is_within_workspace;
use crate::files::local::edit::has_parent_part;

/// How deeply `sh -c` scripts inside scripts are followed.
const MAX_SCRIPT_DEPTH: usize = 4;
/// How many folders `cd` may leave the command in before the command counts as unreadable.
const MAX_FOLDERS: usize = 16;

/// Folders whose programs may be named by their full path as the program of a command.
const SYSTEM_PROGRAM_DIRS: &[&str] = &[
    "/bin/",
    "/sbin/",
    "/usr/bin/",
    "/usr/sbin/",
    "/usr/local/bin/",
    "/nix/store/",
    "/run/current-system/sw/bin/",
    "/opt/homebrew/bin/",
    "c:/windows/",
    "c:/program files/",
    "c:/program files (x86)/",
];
/// Output sinks outside every workspace that read and keep nothing.
const SINKS: &[&str] = &["/dev/null", "/dev/stdout", "/dev/stderr", "nul"];

/// `true` when nothing in `command`, run in `cwd`, points outside `workspace_root`. `windows`
/// says how the text is written: a backslash then separates folders instead of escaping.
pub(super) fn stays_in_workspace(
    command: &str,
    cwd: &Path,
    workspace_root: &Path,
    windows: bool,
) -> bool {
    let mut check = Check {
        root: workspace_root,
        windows,
        folders: vec![cwd.to_path_buf()],
        left: Vec::new(),
    };
    check.script(command, 0)
}

/// One command of a script: its words with quotes removed, and the separators after it (`&&`).
struct Command {
    words: Vec<String>,
    after: String,
}

/// The commands of a script; `None` when the text cannot be read or holds something that is only
/// known when it runs.
fn commands(text: &str, windows: bool) -> Option<Vec<Command>> {
    let mut all: Vec<Command> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quote == Some('\'') {
            if c == '\'' {
                quote = None;
            } else {
                word.push(c);
            }
            continue;
        }
        match c {
            '`' => return None,
            '$' if chars
                .peek()
                .is_some_and(|n| n.is_alphanumeric() || "_{(@*#?!$-'\"".contains(*n)) =>
            {
                // Inside double quotes a `$` right before a quote is literal.
                if quote == Some('"') && matches!(chars.peek(), Some('"' | '\'')) {
                    word.push(c);
                } else {
                    return None;
                }
            }
            '"' => {
                quote = if quote.is_some() { None } else { Some('"') };
                started = true;
            }
            '\'' if quote.is_none() => {
                quote = Some('\'');
                started = true;
            }
            '\\' if !windows => {
                let next = chars.next()?;
                // Inside double quotes only these are escaped.
                if quote.is_some() && !"\"\\$`\n".contains(next) {
                    word.push('\\');
                }
                if next != '\n' {
                    word.push(next);
                    started = true;
                }
            }
            '^' if windows && quote.is_none() => return None,
            ';' | '|' | '&' | '\n' | '\r' | '(' | ')' if quote.is_none() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
                if !words.is_empty() {
                    all.push(Command {
                        words: std::mem::take(&mut words),
                        after: String::new(),
                    });
                }
                if let Some(last) = all.last_mut() {
                    last.after.push(c);
                }
            }
            // A redirection ends a word, its target is the next one.
            c if quote.is_none() && (c.is_whitespace() || c == '<' || c == '>') => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            // Brace expansion can spell `..`; only the bare `{}` of `find` stays.
            '{' if quote.is_none() => {
                if chars.next() != Some('}') {
                    return None;
                }
                word.push_str("{}");
                started = true;
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if quote.is_some() {
        return None;
    }
    if started {
        words.push(word);
    }
    if !words.is_empty() {
        all.push(Command {
            words,
            after: String::new(),
        });
    }
    Some(all)
}

/// The program a word names, without folders and `.exe`, in lower case.
fn program_name(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_ascii_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')
    })
}

fn has_drive(path: &str) -> bool {
    let mut chars = path.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.next() == Some(':')
}

struct Check<'a> {
    root: &'a Path,
    windows: bool,
    /// Every folder the command may be in at this point.
    folders: Vec<PathBuf>,
    /// The folders a `cd` left for the commands joined to it with `&&`. They are possible again
    /// after the last of these commands, because the `cd` may have failed.
    left: Vec<PathBuf>,
}

impl Check<'_> {
    fn script(&mut self, text: &str, depth: usize) -> bool {
        if depth > MAX_SCRIPT_DEPTH {
            return false;
        }
        match commands(text, self.windows) {
            Some(commands) if !commands.is_empty() => {
                let mut before = "";
                commands.iter().all(|command| {
                    // After `||` or `|` the `cd` may be skipped or happen in a subshell.
                    let runs = matches!(before, "" | "&&" | ";" | "\n");
                    let joined = runs && command.after == "&&";
                    before = &command.after;
                    let stays = self.command(&command.words, joined, depth);
                    if command.after != "&&" {
                        self.folders.append(&mut self.left);
                    }
                    stays && self.folders.len() <= MAX_FOLDERS
                })
            }
            _ => false,
        }
    }

    /// `joined`: the next command runs only when this one ran and succeeded.
    fn command(&mut self, words: &[String], joined: bool, depth: usize) -> bool {
        // Where the program stands, past assignments and programs that only start another one.
        let program = words.iter().position(|word| {
            !is_assignment(word)
                && !word.starts_with('-')
                && !matches!(
                    program_name(word).as_str(),
                    "env" | "nohup" | "nice" | "time" | "timeout" | "sudo" | "command" | "exec"
                )
                && !word.chars().all(|c| c.is_ascii_digit() || c == '.')
        });
        if let Some(at) = program {
            let name = program_name(&words[at]);
            if matches!(
                name.as_str(),
                "eval" | "xargs" | "source" | "iex" | "invoke-expression" | "popd"
            ) {
                return false;
            }
            if matches!(
                name.as_str(),
                "cd" | "chdir" | "pushd" | "set-location" | "sl"
            ) {
                // Behind another program (`env cd x`) nothing changes the folder.
                return self.change_folder(&words[at + 1..], joined && at == 0);
            }
        }
        for (at, word) in words.iter().enumerate() {
            let rest = &words[at + 1..];
            match program_name(word).as_str() {
                "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" => {
                    let flag = rest.iter().position(|w| {
                        w.starts_with('-') && !w.starts_with("--") && w.contains('c')
                    });
                    if let Some(flag) = flag {
                        let Some(script) = rest.get(flag + 1) else {
                            return false;
                        };
                        // Another option here would make a later word the script.
                        if script.starts_with(['-', '+']) {
                            return false;
                        }
                        return self.program_stays(&words[..=at], program)
                            && rest[..flag].iter().all(|w| self.word(w))
                            && self.script(script, depth + 1)
                            && rest[flag + 2..].iter().all(|w| self.word(w));
                    }
                    // A shell without a script to run reads what another command writes.
                    if program == Some(at) && rest.iter().all(|w| w.starts_with('-')) {
                        return false;
                    }
                }
                "powershell" | "pwsh" | "cmd" => {
                    let cmd = program_name(word) == "cmd";
                    for (i, w) in rest.iter().enumerate() {
                        let w = w.to_ascii_lowercase();
                        if !cmd && (w == "-e" || w == "-ec" || w.starts_with("-en")) {
                            return false;
                        }
                        if (cmd && (w == "/c" || w == "/k"))
                            || (!cmd && (w == "-c" || w.starts_with("-com")))
                        {
                            return self.program_stays(&words[..=at], program)
                                && rest[..i].iter().all(|w| self.word(w))
                                && self.script(&rest[i + 1..].join(" "), depth + 1);
                        }
                    }
                }
                // Code handed over as an argument can build any path while it runs.
                name if rest.iter().any(|w| inline_code_flag(name, w)) => return false,
                _ => {}
            }
        }
        words.iter().enumerate().all(|(at, word)| {
            if at > 0
                && words[at - 1] == "-name"
                && program.is_some_and(|i| program_name(&words[i]) == "find")
                && !word.contains(['/', '\\'])
            {
                // A find name predicate matches basenames, not a path operand.
                return true;
            }
            if program == Some(at) {
                self.program_stays(&words[..=at], program)
            } else {
                self.word(word)
            }
        })
    }

    /// The words up to the program: the program may be a system program named by its full path,
    /// everything else is checked like any word.
    fn program_stays(&self, words: &[String], program: Option<usize>) -> bool {
        words.iter().enumerate().all(|(at, word)| {
            let path = word.replace('\\', "/").to_ascii_lowercase();
            let system = program == Some(at)
                && !has_parent_part(&path)
                && SYSTEM_PROGRAM_DIRS.iter().any(|dir| path.starts_with(dir));
            system || self.word(word)
        })
    }

    /// `certain`: the next command runs only in the new folder.
    fn change_folder(&mut self, args: &[String], certain: bool) -> bool {
        let target = args
            .iter()
            .find(|a| *a != "--" && !(self.windows && a.eq_ignore_ascii_case("/d")));
        // Without a target `cd` goes home, `cd -` to wherever it was before.
        let Some(target) = target.filter(|t| !t.starts_with('-')) else {
            return false;
        };
        // `cd ..` behind a link leaves the link, not the folder it points to, so where it leads is
        // not certain.
        let certain = certain && !has_parent_part(&self.normalized(target));
        if !certain {
            self.folders.append(&mut self.left);
        }
        if !self.path(target)
            || !args
                .iter()
                .all(|arg| (self.windows && arg.eq_ignore_ascii_case("/d")) || self.word(arg))
        {
            return false;
        }
        let next: Vec<PathBuf> = self
            .folders
            .iter()
            .map(|folder| resolve(folder, &self.normalized(target)))
            .collect();
        if certain {
            self.left.append(&mut self.folders);
        }
        self.folders.extend(next);
        self.folders.len() + self.left.len() <= MAX_FOLDERS
    }

    fn normalized(&self, path: &str) -> String {
        if self.windows {
            path.replace('\\', "/")
        } else {
            path.to_owned()
        }
    }

    /// Whether everything in `word` that can be a path stays inside.
    fn word(&self, word: &str) -> bool {
        if self.windows {
            // `%NAME%` is only known when the command runs.
            if word.matches('%').count() >= 2 && !word.starts_with("--") {
                return false;
            }
            // A one-letter switch such as `/s`.
            if word.len() == 2 && word.starts_with('/') {
                return true;
            }
        }
        if word.to_ascii_lowercase().contains("file:") {
            return false;
        }
        if let Some(flag) = word.strip_prefix('-') {
            if let Some((_, value)) = flag.split_once('=') {
                return self.word(value);
            }
            let letters = flag.chars().take_while(char::is_ascii_alphabetic).count();
            let glued = &flag[letters..];
            // A value glued to short flags: `-o/etc/x`, `-xC..`.
            if (1..=3).contains(&letters) && glued.starts_with(['/', '~', '.', '\\']) {
                return self.path(glued);
            }
            return flag.get(1..).is_none_or(|value| self.path(value));
        }
        let path_like = word.starts_with(['/', '~', '.']) || (self.windows && has_drive(word));
        if path_like || (self.windows && word.starts_with('\\')) {
            return self.path(word);
        }
        let url = word.contains("://");
        word.split(|c: char| {
            c.is_whitespace() || "\"'()<>;,|&=".contains(c) || (c == ':' && !url && !self.windows)
        })
        .all(|part| self.path(part))
    }

    fn path(&self, path: &str) -> bool {
        if path.is_empty() || path.contains("://") {
            return true;
        }
        // `@` names a file to read in some programs: `-d @/etc/x`, `name@/etc/x`.
        if path.split('@').skip(1).any(|file| !self.path(file)) {
            return false;
        }
        let path = self.normalized(path);
        if path.starts_with('~') {
            return false;
        }
        if SINKS.iter().any(|sink| path.eq_ignore_ascii_case(sink)) {
            return true;
        }
        // `C:name` is relative to another drive's folder, `HKLM:/` is no folder at all; and a
        // drive means nothing this check can follow where it is not an absolute path.
        if self.windows {
            if has_drive(&path) && !Path::new(&path).is_absolute() {
                return false;
            }
            if path.split_once(":/").is_some_and(|(drive, _)| {
                drive.len() > 1 && drive.chars().all(|c| c.is_ascii_alphabetic())
            }) {
                return false;
            }
        }
        // A shell may expand a pattern to a symlink outside the workspace.
        if path.split('/').any(|part| part.contains(['*', '?', '['])) {
            return false;
        }
        self.folders.iter().all(|folder| {
            resolve(folder, &path)
                .to_str()
                .is_some_and(|resolved| is_within_workspace(resolved, self.root))
        })
    }
}

/// Whether `word` makes `program` run code from the command line or from its input, including
/// attached short flags such as `-c'...'` and long options such as `--eval=...`.
fn inline_code_flag(program: &str, word: &str) -> bool {
    let program = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let letters: &[char] = match program {
        "python" | "pypy" | "node" | "nodejs" | "deno" | "bun" | "perl" | "ruby" | "lua" => {
            &['c', 'e', 'E', 'p', 'r']
        }
        "php" => &['c', 'e', 'E', 'p', 'r', 'B', 'R'],
        _ => return false,
    };
    matches!(word, "eval" | "-")
        || word.starts_with("--eval")
        || word.starts_with("--print")
        || (!word.starts_with("--")
            && word
                .strip_prefix('-')
                .is_some_and(|flags| flags.contains(letters)))
}

/// `path` seen from `folder`. A `..` leaves the folder a link really points to, as the system
/// does, not the folder the link stands in.
fn resolve(folder: &Path, path: &str) -> PathBuf {
    let mut resolved = folder.to_path_buf();
    for component in Path::new(path).components() {
        match component {
            Component::ParentDir => {
                resolved = resolved.canonicalize().unwrap_or(resolved);
                resolved.pop();
            }
            Component::CurDir => {}
            other => resolved.push(other.as_os_str()),
        }
    }
    resolved
}

#[cfg(test)]
#[path = "command_scope_tests.rs"]
mod tests;
