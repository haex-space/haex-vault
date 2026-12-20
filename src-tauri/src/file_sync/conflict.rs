//! The name of a conflict copy (FR-012): `Name (Konflikt Gerätename Datum).Endung` beside the file,
//! with a number added when that name is taken. The word stays German in every language; it is part
//! of a file name, not of the window.

/// The name for the version of `path` that moves aside, made on `device` on `date` (`2026-10-27`).
/// `taken` says whether a path is used already on that side.
pub fn conflict_path(path: &str, device: &str, date: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let (folder, name) = path.rsplit_once('/').map_or(("", path), |(f, n)| (f, n));
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let safe = |value: &str| {
        value
            .chars()
            .map(|ch| {
                if crate::files::local::edit::FORBIDDEN.contains(&ch) || ch.is_control() {
                    '-'
                } else {
                    ch
                }
            })
            .collect::<String>()
    };
    let base_stem = safe(stem);
    let base_ext = safe(ext);
    let safe_device = safe(device);
    for n in 1.. {
        let counter = if n == 1 {
            String::new()
        } else {
            format!(" {n}")
        };
        let fixed_suffix = format!(" (Konflikt  {date}{counter})");
        let device_budget =
            64.min(255usize.saturating_sub(fixed_suffix.len() + base_ext.len() + 1));
        let device = safe_device
            .char_indices()
            .take_while(|(index, ch)| index + ch.len_utf8() <= device_budget)
            .map(|(_, ch)| ch)
            .collect::<String>();
        let ext_budget = 255usize.saturating_sub(fixed_suffix.len() + device.len() + 1);
        let ext = base_ext
            .char_indices()
            .take_while(|(index, ch)| index + ch.len_utf8() <= ext_budget)
            .map(|(_, ch)| ch)
            .collect::<String>();
        let suffix = format!(" (Konflikt {device} {date}{counter}){ext}");
        let stem_budget = 255usize.saturating_sub(suffix.len());
        let stem = base_stem
            .char_indices()
            .take_while(|(index, ch)| index + ch.len_utf8() <= stem_budget)
            .map(|(_, ch)| ch)
            .collect::<String>();
        let name = format!("{stem}{suffix}");
        let candidate = if folder.is_empty() {
            name
        } else {
            format!("{folder}/{name}")
        };
        if !taken(&candidate) {
            return candidate;
        }
    }
    unreachable!("some number is free")
}

#[cfg(test)]
#[path = "conflict_tests.rs"]
mod tests;
