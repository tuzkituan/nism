//! Data an app leaves behind after its package is gone: settings, caches and
//! saved files in the home folder, and state in /var/lib that no package owns
//! (Waydroid's Android images, for example).

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::{Inventory, Source, apps, run};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataDir {
    pub path: PathBuf,
    pub size: u64,
    /// Outside the home folder, or holds files someone else owns (a container's,
    /// for example); deleting it needs the password.
    pub root: bool,
}

/// Names shorter than this match too much by accident.
const MIN_KEY: usize = 4;

/// Folders that look like the data of package `i`, largest first.
pub fn find(inv: &Inventory, i: usize) -> Vec<DataDir> {
    let p = &inv.packages[i];
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if home.as_os_str().is_empty() {
        return Vec::new();
    }
    let mut keys: HashSet<String> = HashSet::new();
    keys.insert(key(&p.name));
    for a in inv.apps.iter().filter(|a| a.package == i) {
        keys.insert(key(&a.id));
        keys.insert(key(&a.name));
    }
    keys.retain(|k| k.len() >= MIN_KEY);

    let mut out: Vec<DataDir> = Vec::new();
    let mut add = |path: PathBuf, root: bool| {
        if !out.iter().any(|d| d.path == path) {
            let (size, foreign) = measure(&path);
            out.push(DataDir {
                size,
                path,
                root: root || foreign,
            });
        }
    };

    if p.source == Source::Flatpak {
        let dir = home.join(".var/app").join(&p.name);
        if dir.is_dir() {
            add(dir, false);
        }
    }
    let user = apps::user_data();
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or(home.join(".config"), PathBuf::from);
    let cache = std::env::var_os("XDG_CACHE_HOME").map_or(home.join(".cache"), PathBuf::from);
    let state = std::env::var_os("XDG_STATE_HOME").map_or(home.join(".local/state"), PathBuf::from);
    for base in [&config, &user, &cache, &state] {
        for path in children(base) {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| keys.contains(&key(n)))
            {
                add(path, false);
            }
        }
    }
    // ~/.<name>, e.g. ~/.mozilla for firefox would not match, but ~/.waydroid would.
    for path in children(&home) {
        if let Some(n) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix('.'))
            && keys.contains(&key(n))
        {
            add(path, false);
        }
    }
    // Launchers an app made for things inside it, like waydroid.com.android.settings.desktop.
    for (_, path) in apps::desktop_files(&user.join("applications")) {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if stem.starts_with(&format!("{}.", p.name)) && !p.desktop_files.contains(&path) {
            add(path, false);
        }
    }
    // State the package's own service created, which the package manager leaves.
    if matches!(p.source, Source::Pacman | Source::Apt | Source::Dnf) {
        let dir = Path::new("/var/lib").join(&p.name);
        if dir.is_dir() && !owned(p.source, &dir) {
            add(dir, true);
        }
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.size));
    out
}

/// `Mister Download Manager`, `misterdownloadmanager` and `mister-download-manager` all match.
fn key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn children(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn owned(source: Source, path: &Path) -> bool {
    let Some(p) = path.to_str() else {
        return true;
    };
    let out = match source {
        Source::Pacman => run::output("pacman", &["-Qqo", p]),
        Source::Apt => run::output("dpkg", &["-S", p]),
        Source::Dnf => run::output("rpm", &["-qf", p]),
        _ => return true,
    };
    // When the check can't run, assume owned: never delete what a package might need.
    out.is_none_or(|o| o.status.success())
}

/// Total size, and whether anything inside is not ours to delete (owned by
/// another user, or a folder we can't read).
fn measure(path: &Path) -> (u64, bool) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, false);
    };
    let me = fs::metadata("/proc/self").map_or(meta.uid(), |m| m.uid());
    let mut foreign = meta.uid() != me;
    if !meta.is_dir() {
        return (meta.len(), foreign);
    }
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            foreign = true;
            continue;
        };
        for e in entries.flatten() {
            match e.metadata() {
                Ok(m) => {
                    foreign |= m.uid() != me;
                    if m.is_dir() {
                        stack.push(e.path());
                    } else {
                        total += m.len();
                    }
                }
                Err(_) => foreign = true,
            }
        }
    }
    (total, foreign)
}

/// Deletes user-owned data; the rest goes through `run::privileged_then_remove`.
pub fn delete_user(dirs: &[DataDir]) -> Result<(), String> {
    for d in dirs.iter().filter(|d| !d.root) {
        let result = match fs::symlink_metadata(&d.path) {
            Ok(m) if m.is_dir() => fs::remove_dir_all(&d.path),
            Ok(_) => fs::remove_file(&d.path),
            Err(_) => Ok(()),
        };
        result.map_err(|e| format!("{}: {e}", d.path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_loosely() {
        assert_eq!(key("Mister Download Manager"), "misterdownloadmanager");
        assert_eq!(key("mister-download-manager"), "misterdownloadmanager");
        assert_eq!(key("org.gnome.Weather"), "orggnomeweather");
    }
}
