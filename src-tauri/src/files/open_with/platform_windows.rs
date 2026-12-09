//! The apps that can open a file on Windows: the programs registered for its extension, and starting one.

use super::{expand_env, split_command, OpenApp};
use std::os::windows::process::CommandExt;
use std::path::Path;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct Program {
    exe: String,
    name: String,
    command: String,
}

fn reg(args: &[&str]) -> String {
    std::process::Command::new("reg")
        .arg("query")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// The `(name, value)` pairs of the values `reg query` lists under one key.
fn values(output: &str) -> Vec<(String, String)> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let (name, rest) = line.split_once("    REG_")?;
            let (_, value) = rest.split_once("    ")?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect()
}

fn subkeys(output: &str, parent: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line
                .strip_prefix("HKEY_CLASSES_ROOT")
                .map(|rest| format!("HKCR{rest}"))
                .or_else(|| {
                    line.strip_prefix("HKEY_CURRENT_USER")
                        .map(|rest| format!("HKCU{rest}"))
                })
                .unwrap_or_else(|| line.to_string());
            line.strip_prefix(parent).map(str::to_string)
        })
        .map(|rest| rest.trim_start_matches('\\').to_string())
        .filter(|rest| !rest.is_empty() && !rest.contains('\\'))
        .collect()
}

fn program(exe: &str) -> Option<Program> {
    let key = format!("HKCR\\Applications\\{exe}");
    let command = values(&reg(&[&format!("{key}\\shell\\open\\command"), "/ve"]))
        .into_iter()
        .next()?
        .1;
    let name = values(&reg(&[&key, "/v", "FriendlyAppName"]))
        .into_iter()
        .next()
        .map(|(_, v)| v)
        .filter(|v| !v.starts_with('@'))
        .unwrap_or_else(|| {
            Path::new(exe)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| exe.to_string())
        });
    Some(Program {
        exe: exe.to_string(),
        name,
        command,
    })
}

fn recommended_exes(ext: &str) -> Vec<String> {
    let mut exes = Vec::new();
    for key in [
        format!("HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.{ext}\\OpenWithList"),
        format!("HKCR\\.{ext}\\OpenWithList"),
    ] {
        for (name, value) in values(&reg(&[&key])) {
            if name.len() == 1 && value.to_lowercase().ends_with(".exe") {
                exes.push(value);
            }
        }
        for sub in subkeys(&reg(&[&key]), &key) {
            if sub.to_lowercase().ends_with(".exe") {
                exes.push(sub);
            }
        }
    }
    exes
}

fn all_exes() -> Vec<String> {
    let parent = "HKCR\\Applications";
    subkeys(&reg(&[parent]), parent)
        .into_iter()
        .filter(|e| e.to_lowercase().ends_with(".exe"))
        .collect()
}

fn extension_of(file_name: &str) -> String {
    Path::new(file_name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn apps(file_name: &str) -> Vec<OpenApp> {
    let ext = extension_of(file_name);
    let fitting: Vec<String> = if ext.is_empty() {
        Vec::new()
    } else {
        recommended_exes(&ext)
    };
    let mut seen = std::collections::HashSet::new();
    let mut recommended = Vec::new();
    let mut others = Vec::new();
    let candidates = fitting
        .iter()
        .map(|e| (e.clone(), true))
        .chain(all_exes().into_iter().map(|e| (e, false)));
    for (exe, fits) in candidates {
        if !seen.insert(exe.to_lowercase()) {
            continue;
        }
        let Some(found) = program(&exe) else {
            continue;
        };
        let app = OpenApp {
            id: found.exe,
            name: found.name,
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

pub fn icon(id: &str) -> Option<(&'static str, Vec<u8>)> {
    if !id.to_lowercase().ends_with(".exe") || id.contains(['\\', '/']) {
        return None;
    }
    let found = program(id)?;
    let exe = expand_env(
        &split_command(&found.command, true).into_iter().next()?,
        |name| std::env::var(name).ok(),
    );
    if !Path::new(&exe).is_file() {
        return None;
    }
    let script = "Add-Type -AssemblyName System.Drawing; \
        $i = [System.Drawing.Icon]::ExtractAssociatedIcon($env:HAEX_ICON_EXE); \
        $m = New-Object System.IO.MemoryStream; \
        $i.ToBitmap().Save($m, [System.Drawing.Imaging.ImageFormat]::Png); \
        [Convert]::ToBase64String($m.ToArray())";
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("HAEX_ICON_EXE", &exe)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&output.stdout);
    let bytes =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, text.trim()).ok()?;
    Some(("image/png", bytes))
}

pub fn open(file_name: &str, path: &Path, id: &str) -> Result<(), ()> {
    let _ = file_name;
    if !id.to_lowercase().ends_with(".exe") || id.contains(['\\', '/']) {
        return Err(());
    }
    let found = program(id).ok_or(())?;
    let target = path.to_string_lossy();
    let mut words: Vec<String> = Vec::new();
    let mut used = false;
    for (index, word) in split_command(&found.command, true).into_iter().enumerate() {
        let word = expand_env(&word, |name| std::env::var(name).ok());
        if index == 0 {
            words.push(word);
        } else if word.contains("%1") || word.contains("%L") || word.contains("%l") {
            words.push(
                word.replace("%1", &target)
                    .replace("%L", &target)
                    .replace("%l", &target),
            );
            used = true;
        } else if !word.starts_with('%') {
            words.push(word);
        }
    }
    if !used {
        words.push(target.into_owned());
    }
    let (program, args) = words.split_first().ok_or(())?;
    let is_exe = program.to_lowercase().ends_with(".exe") && Path::new(program).is_file();
    if !is_exe || Path::new(program) == path {
        return Err(());
    }
    std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|_| ())
}
