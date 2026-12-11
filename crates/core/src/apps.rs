//! Launchers (desktop entries) and the package each came from.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{App, Package};

pub struct Entry {
    pub name: String,
    pub comment: String,
    pub icon: Option<String>,
    pub exec: Option<String>,
    pub shown: bool,
}

pub fn find(packages: &[Package]) -> Vec<App> {
    let owners: HashMap<&Path, usize> = packages
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.desktop_files.iter().map(move |f| (f.as_path(), i)))
        .collect();

    // The first directory holding an ID decides how it looks; a package may
    // own a copy further down (a user override of a system launcher).
    let mut seen: HashMap<String, (Entry, Option<usize>)> = HashMap::new();
    let mut order = Vec::new();
    for dir in data_dirs() {
        for (id, path) in desktop_files(&dir.join("applications")) {
            let owner = owners.get(path.as_path()).copied();
            if let Some((_, o)) = seen.get_mut(&id) {
                if o.is_none() {
                    *o = owner;
                }
                continue;
            }
            let Some(entry) = fs::read_to_string(&path).ok().and_then(|t| parse(&t)) else {
                continue;
            };
            order.push(id.clone());
            seen.insert(id, (entry, owner));
        }
    }

    let mut apps: Vec<App> = order
        .into_iter()
        .filter_map(|id| {
            let (e, owner) = seen.remove(&id)?;
            if !e.shown {
                return None;
            }
            Some(App {
                id,
                name: e.name,
                comment: e.comment,
                icon: e.icon,
                package: owner?,
            })
        })
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// `$XDG_DATA_HOME`, usually `~/.local/share`.
pub fn user_data() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
}

fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut dirs = vec![user_data()];
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let sys = if sys.is_empty() {
        "/usr/local/share:/usr/share".into()
    } else {
        sys
    };
    dirs.extend(sys.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    for flatpak in [
        home.join(".local/share/flatpak/exports/share"),
        "/var/lib/flatpak/exports/share".into(),
    ] {
        if !dirs.contains(&flatpak) {
            dirs.push(flatpak);
        }
    }
    // Trailing slashes would make /usr/share/ and /usr/share look different.
    let mut out: Vec<PathBuf> = Vec::new();
    for d in dirs {
        let d: PathBuf = d.components().collect();
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// Desktop file IDs under an applications dir: `kde/foo.desktop` is `kde-foo`.
pub fn desktop_files(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Some(rel) = path.strip_prefix(root).ok().and_then(|r| r.to_str())
                && let Some(id) = rel.strip_suffix(".desktop")
            {
                out.push((id.replace('/', "-"), path.clone()));
            }
        }
    }
    out
}

pub fn parse(text: &str) -> Option<Entry> {
    let mut in_main = false;
    let mut kv: HashMap<&str, &str> = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
        } else if in_main && let Some((k, v)) = line.split_once('=') {
            kv.entry(k.trim()).or_insert(v.trim());
        }
    }
    if kv.get("Type") != Some(&"Application") {
        return None;
    }
    let yes = |k: &str| kv.get(k) == Some(&"true");
    let current = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let ours = |k: &str| {
        kv.get(k).is_some_and(|v| {
            v.split(';')
                .any(|d| !d.is_empty() && current.split(':').any(|c| c == d))
        })
    };
    let for_us = (!kv.contains_key("OnlyShowIn") || ours("OnlyShowIn")) && !ours("NotShowIn");
    Some(Entry {
        name: kv.get("Name")?.to_string(),
        comment: kv.get("Comment").or(kv.get("GenericName")).unwrap_or(&"").to_string(),
        icon: kv.get("Icon").filter(|i| !i.is_empty()).map(|i| i.to_string()),
        exec: kv.get("Exec").map(|e| e.to_string()),
        shown: !yes("NoDisplay") && !yes("Hidden") && for_us,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entry() {
        let e = parse(
            "# c\n[Desktop Entry]\nType=Application\nName=Weather\nName[vi]=Thời tiết\nComment=Forecasts\nIcon=org.gnome.Weather\n\n\
             [Desktop Action new]\nName=New\n",
        )
        .unwrap();
        assert_eq!(e.name, "Weather");
        assert_eq!(e.comment, "Forecasts");
        assert_eq!(e.icon.as_deref(), Some("org.gnome.Weather"));
        assert!(e.shown);
        assert!(
            !parse("[Desktop Entry]\nType=Application\nName=X\nNoDisplay=true\n")
                .unwrap()
                .shown
        );
        assert!(parse("[Desktop Entry]\nType=Link\nName=X\n").is_none());
    }
}
