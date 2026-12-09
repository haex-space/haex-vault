//! The apps that can open a file on macOS: the application bundles that claim it, and starting one.

use super::OpenApp;
use std::path::{Path, PathBuf};

struct Bundle {
    path: PathBuf,
    name: String,
    extensions: Vec<String>,
    icon: Option<String>,
}

fn bundles() -> Vec<Bundle> {
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/Applications/Utilities"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    let mut found = Vec::new();
    for root in roots {
        let Ok(read) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("app") {
                continue;
            }
            let Ok(info) = plist::Value::from_file(path.join("Contents/Info.plist")) else {
                continue;
            };
            let Some(dict) = info.as_dictionary() else {
                continue;
            };
            let name = ["CFBundleDisplayName", "CFBundleName"]
                .iter()
                .find_map(|k| dict.get(k).and_then(|v| v.as_string()))
                .map(str::to_string)
                .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .unwrap_or_default();
            let extensions = dict
                .get("CFBundleDocumentTypes")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|t| t.as_dictionary())
                .filter_map(|t| t.get("CFBundleTypeExtensions"))
                .filter_map(|v| v.as_array())
                .flatten()
                .filter_map(|v| v.as_string())
                .map(str::to_lowercase)
                .collect();
            let icon = dict
                .get("CFBundleIconFile")
                .and_then(|v| v.as_string())
                .map(str::to_string);
            found.push(Bundle {
                path,
                name,
                extensions,
                icon,
            });
        }
    }
    found
}

fn extension_of(file_name: &str) -> String {
    Path::new(file_name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn apps(file_name: &str) -> Vec<OpenApp> {
    let ext = extension_of(file_name);
    let mut recommended = Vec::new();
    let mut others = Vec::new();
    for bundle in bundles() {
        let fits = !ext.is_empty() && bundle.extensions.iter().any(|e| *e == ext || e == "*");
        let app = OpenApp {
            id: bundle.path.to_string_lossy().into_owned(),
            name: bundle.name,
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
    let bundle = bundles()
        .into_iter()
        .find(|b| b.path.to_string_lossy() == id)?;
    let mut file = bundle.path.join("Contents/Resources").join(bundle.icon?);
    if file.extension().is_none() {
        file.set_extension("icns");
    }
    let out = std::env::temp_dir().join(format!("haex-icon-{}.png", uuid::Uuid::new_v4()));
    let converted = std::process::Command::new("sips")
        .args(["-s", "format", "png", "-Z", "64"])
        .arg(&file)
        .arg("--out")
        .arg(&out)
        .output()
        .ok()
        .filter(|o| o.status.success());
    let bytes = converted.and_then(|_| std::fs::read(&out).ok());
    let _ = std::fs::remove_file(&out);
    bytes.map(|b| ("image/png", b))
}

pub fn open(file_name: &str, path: &Path, id: &str) -> Result<(), ()> {
    let _ = file_name;
    if !bundles().iter().any(|b| b.path.to_string_lossy() == id) {
        return Err(());
    }
    let status = std::process::Command::new("open")
        .arg("-a")
        .arg(id)
        .arg(path)
        .status()
        .map_err(|_| ())?;
    if status.success() {
        Ok(())
    } else {
        Err(())
    }
}
