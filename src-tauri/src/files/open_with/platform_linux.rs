//! The apps that can open a file on Linux: the desktop entries of the MIME type, and starting one.

use super::{split_command, OpenApp};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

struct Entry {
    id: String,
    name: String,
    exec: String,
    mimes: Vec<String>,
    icon: Option<String>,
}

fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        Some(home) => dirs.push(PathBuf::from(home)),
        None => {
            if let Some(home) = std::env::var_os("HOME") {
                dirs.push(PathBuf::from(home).join(".local/share"));
            }
        }
    }
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    dirs.extend(
        system
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/flatpak/exports/share"));
    }
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share"));
    dirs
}

/// The mime type of a file name from the shared mime database's glob list.
fn mime_of(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut best: Option<(u32, usize, String)> = None;
    for dir in data_dirs() {
        let Ok(text) = std::fs::read_to_string(dir.join("mime/globs2")) else {
            continue;
        };
        for line in text.lines() {
            let mut parts = line.splitn(3, ':');
            let (Some(weight), Some(mime), Some(glob)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Some(suffix) = glob.strip_prefix('*') else {
                continue;
            };
            if suffix.contains(['*', '?', '[']) || !lower.ends_with(&suffix.to_lowercase()) {
                continue;
            }
            let weight = weight.parse().unwrap_or(50);
            let rank = (weight, suffix.len());
            if best.as_ref().is_none_or(|b| rank > (b.0, b.1)) {
                best = Some((rank.0, rank.1, mime.to_string()));
            }
        }
    }
    best.map_or_else(|| "application/octet-stream".to_string(), |b| b.2)
}

fn locale_keys() -> Vec<String> {
    let raw = std::env::var("LC_MESSAGES")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    let base = raw.split('.').next().unwrap_or("").to_string();
    let mut keys = Vec::new();
    if !base.is_empty() {
        keys.push(base.clone());
        if let Some((lang, _)) = base.split_once('_') {
            keys.push(lang.to_string());
        }
    }
    keys
}

fn parse(id: &str, text: &str, locales: &[String]) -> Option<Entry> {
    let mut in_entry = false;
    let (mut name, mut exec, mut icon, mut mimes) = (None, None, None, Vec::new());
    let mut localized: HashMap<String, String> = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Type" if value != "Application" => return None,
            "NoDisplay" | "Hidden" | "Terminal" if value == "true" => return None,
            "Name" => name = Some(value.to_string()),
            "Exec" => exec = Some(value.to_string()),
            "Icon" => icon = Some(value.to_string()),
            "MimeType" => {
                mimes = value
                    .split(';')
                    .filter(|m| !m.is_empty())
                    .map(str::to_string)
                    .collect()
            }
            key => {
                if let Some(locale) = key
                    .strip_prefix("Name[")
                    .and_then(|rest| rest.strip_suffix(']'))
                {
                    localized.insert(locale.to_string(), value.to_string());
                }
            }
        }
    }
    let name = locales
        .iter()
        .find_map(|l| localized.get(l).cloned())
        .or(name)?;
    let exec = exec?;
    if !exec.contains("%f") && !exec.contains("%F") && !exec.contains("%u") && !exec.contains("%U")
    {
        return None;
    }
    Some(Entry {
        id: id.to_string(),
        name,
        exec,
        mimes,
        icon,
    })
}

fn entries() -> Vec<Entry> {
    let locales = locale_keys();
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for dir in data_dirs() {
        let apps = dir.join("applications");
        let Ok(read) = std::fs::read_dir(&apps) else {
            continue;
        };
        for file in read.flatten() {
            let path = file.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
            else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(entry) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| parse(&id, &text, &locales))
            {
                found.push(entry);
            }
        }
    }
    found
}

fn matches(entry: &Entry, mime: &str) -> bool {
    let group = mime.split('/').next().unwrap_or("");
    entry.mimes.iter().any(|m| {
        m == mime
            || (mime.starts_with("text/") && m == "text/plain")
            || m.strip_suffix("/*").is_some_and(|g| g == group)
    })
}

pub fn apps(file_name: &str) -> Vec<OpenApp> {
    let mime = mime_of(file_name);
    let mut recommended = Vec::new();
    let mut others = Vec::new();
    for entry in entries() {
        let fits = matches(&entry, &mime);
        let app = OpenApp {
            id: entry.id,
            name: entry.name,
            recommended: fits,
        };
        if fits {
            recommended.push(app);
        } else {
            others.push(app);
        }
    }
    recommended.sort_by_cached_key(|a| a.name.to_lowercase());
    others.sort_by_cached_key(|a| a.name.to_lowercase());
    recommended.extend(others);
    recommended
}

fn command_of(entry: &Entry, path: &Path) -> Vec<String> {
    let target = path.to_string_lossy();
    let mut words = Vec::new();
    let mut used = false;
    for word in split_command(&entry.exec, false) {
        let mut out = String::new();
        let mut chars = word.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('f' | 'F' | 'u' | 'U') => {
                    out.push_str(&target);
                    used = true;
                }
                Some('c') => out.push_str(&entry.name),
                Some('%') => out.push('%'),
                _ => {}
            }
        }
        if !out.is_empty() || !word.contains('%') {
            words.push(out);
        }
    }
    if !used {
        words.push(target.into_owned());
    }
    words
}

fn icon_file(name: &str) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.is_absolute() {
        return direct.is_file().then(|| direct.to_path_buf());
    }
    let mut best: Option<(u32, PathBuf)> = None;
    let mut consider = |path: PathBuf, size: u32| {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let rank = match ext {
            "svg" => 1000,
            "png" => 1000 - size.abs_diff(64).min(900),
            _ => return,
        };
        if best.as_ref().is_none_or(|b| rank > b.0) {
            best = Some((rank, path));
        }
    };
    for dir in data_dirs() {
        let icons = dir.join("icons");
        let Ok(themes) = std::fs::read_dir(&icons) else {
            continue;
        };
        for theme in themes.flatten() {
            for first in std::fs::read_dir(theme.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                let first_name = first.file_name().to_string_lossy().into_owned();
                let size_of = |s: &str| s.split('x').next().and_then(|n| n.parse::<u32>().ok());
                for second in std::fs::read_dir(first.path())
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    let second_name = second.file_name().to_string_lossy().into_owned();
                    let (apps, size) = if second_name == "apps" {
                        (second.path(), size_of(&first_name))
                    } else if first_name == "apps" {
                        (second.path(), size_of(&second_name))
                    } else {
                        continue;
                    };
                    let size = size.unwrap_or(64);
                    for ext in ["svg", "png"] {
                        let file = apps.join(format!("{name}.{ext}"));
                        if file.is_file() {
                            consider(file, size);
                        }
                    }
                }
            }
        }
    }
    for dir in data_dirs() {
        for ext in ["svg", "png"] {
            let file = dir.join("pixmaps").join(format!("{name}.{ext}"));
            if file.is_file() {
                consider(file, 48);
            }
        }
    }
    best.map(|b| b.1)
}

pub fn icon(id: &str) -> Option<(&'static str, Vec<u8>)> {
    let entry = entries().into_iter().find(|e| e.id == id)?;
    let file = icon_file(&entry.icon?)?;
    let mime = if file.extension().and_then(|e| e.to_str()) == Some("svg") {
        "image/svg+xml"
    } else {
        "image/png"
    };
    let bytes = std::fs::read(file).ok()?;
    (bytes.len() <= 1 << 20).then_some((mime, bytes))
}

pub fn open(file_name: &str, path: &Path, id: &str) -> Result<(), ()> {
    let _ = file_name;
    let entry = entries().into_iter().find(|e| e.id == id).ok_or(())?;
    let words = command_of(&entry, path);
    let (program, args) = words.split_first().ok_or(())?;
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
